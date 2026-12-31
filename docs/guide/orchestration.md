# Multi-agent orchestration

Orchestration coordinates several agent CLI sessions on one goal: a coordinator turns the goal into a task graph with dependencies, each task runs in its own git worktree, and tests/review gates decide whether it passes.

## Start in the app

Open the Orchestration page and press **New run** (or run **Start an orchestration run** from the command palette). Type the goal, adjust the base branch, agent kind, budget and agents at once, then **Plan**. No worker starts until you have read the plan, edited or removed tasks and pressed **Go**.

## Quick start

```sh
lumen orchestrate config --worker-agent claude --worker-args "-p" --reviewer-agent claude --reviewer-args "-p" --concurrency 3
lumen orchestrate run --goal "Ship the 0.2 release notes" --repo ~/code/project --timeout 1800
lumen orchestrate status --json
```

![Orchestration page with a task graph, task states, a waiting review gate, a permission request and a message](../screenshots/orchestration.png)

`--plan plan.json` skips the coordinator and loads a graph directly:

```json
{"tasks":[
  {"id":"inspect","title":"Inspect changes","prompt":"Summarise merged pull requests","gate":"none"},
  {"id":"write","title":"Write notes","prompt":"Draft the release notes","deps":["inspect"],"gate":"tests","test_command":"cargo test"},
  {"id":"review","title":"Review","prompt":"Review the notes","deps":["write"],"gate":"review"}
]}
```

## Task graph and scheduling

Tasks have a unique `id`, a `prompt`, optional `deps` (which must form a DAG), an optional `agent` program override, `max_retries` and `timeout_secs`. Pending tasks become `ready` when every dependency is `passed`; a failed or cancelled dependency cancels them. Ready tasks are dispatched in insertion order up to `max_concurrent` active tasks. A run that fails starts nothing more: with worktrees being made meanwhile, a task that would have run beside the failing one may never start. States: `pending`, `ready`, `running`, `verifying`, `review`, `passed`, `failed`, `cancelled`.

## Worktrees and agents

When a run has a repository, each task gets its own worktree and branch `lumen-orchestrate-<run>-<task>` created by the existing worktree service. No Git hook runs when the engine creates or removes a run's worktree; a worktree you create or remove yourself runs the repository's hooks as usual, so a `post-checkout` setup step does not run for a run's tasks. Without a repository the task runs in the workspace directory. The configured agent launches as `program args... <prompt>` with no shell, in the worktree directory, with orchestration environment variables. A worker reports its result by printing a JSON line (`{"status":"ok|failed","summary":"..."}`) or by calling `lumen orchestrate done`.

### Agent kind: command or provider

The worker and the reviewer each have a kind, `command` or `provider`.

- `command` (the default) is the launch above. **It is ungated**: Lumen checks only the
  administrator's rule for the command line. It sees none of the agent's tool calls, asks no
  approvals and records no usage, cost or changed files.
- `provider` runs the agent as a turn of a Lumen provider, with the administrator policy,
  repository gates, approvals, usage and cost, and the run's evidence ledger. The agent program
  names the provider: `claude`, `codex`, `acp-<id>` or any provider id such as `opengateway`.
  Among the agent arguments only `--model <id>` (also `-m <id>` for Codex) is used.

Choose the kinds under **How agents run** at the bottom of the Orchestration page
(**Command · ungated** or **Provider · gated**), or from the command line:

```sh
lumen orchestrate config --worker-kind provider --reviewer-kind provider
```

The choice applies to runs started afterwards.

A provider agent's tool approvals wait in the run's permission queue, on the Orchestration page,
in the phone's approvals list and in `lumen orchestrate permission`. There is no default answer.
While an agent waits, its task's time does not run. After ten minutes (`ask_wait_secs` in
`config.json`, 0 to wait on) the engine ends the agent and frees its slot; the request stays open,
and your answer starts the task again with the question and the answer in its prompt. When coordinators may answer the queue, a request that only a
person may decide (a repository hook asking for one, or a protected file) is denied instead. A
provider agent can only be answered yes or no: its questions and plan reviews are declined.

**Allow** stays off until the whole request has been on screen: choose **Show all** on a long one
and read it to the last part. The same holds for long commands, plans and diffs in chat. A diff too
large for its preview to hold can only be denied.

A request is stored and allowed whole. One longer than 16 KiB is refused rather than cut, and so
is a new request while 256 others of the run still wait; either refusal appears in the run's
messages. Answered requests do not count against that limit, and a long run keeps only the newest
ones once its log is compacted. If the process that asked stops (the app or `lumen orchestrate`
is closed or killed, or a `permission request --wait` is interrupted), the request leaves the
list and can no longer be allowed. A `--wait` that runs out of time leaves the request open for
a later `permission status`.

Restore copies of the files a provider agent changed are kept in `<data dir>/restore/orchestration-<run>/`,
readable only by your account, and removed after 30 days or, oldest first, past 512 MiB in all.

## Gates, retries and timeouts

A task may have gates in order: `tests` runs a command argv in the worktree (exit 0 passes) and `review` launches the reviewer agent, which must answer `{"approved":true|false,"summary":"..."}`. Only a boolean `approved` counts. A `claude -p` or `codex exec` reviewer is also handed this shape as a JSON schema (`--json-schema`, `--output-schema`). A review gate can also be resolved with `lumen orchestrate gate --task ID --approve|--reject`. A failed tests command runs once more on the same work (`gate_rerun`); a pass then counts and marks the task flaky.

Failed work (a reported failure, a rejected gate) retries at once up to `max_retries` after the first attempt, and the next prompt carries the start and the end of the failing output; a worker exceeding `timeout_secs` is ended and counts as a failed attempt. An agent that could not start, a reviewer without a decision or a provider error costs no attempt: it is tried again after 5 seconds, doubling to 5 minutes, and after eight in a row the task waits for you.

A task also waits for you when its folder holds something that runs commands and has not been reviewed, or when an earlier process of it may still run. It goes on by itself once the folder is reviewed or the process is gone.

## Acceptance criteria (spec gate)

A task can carry a goal, non-goals and numbered acceptance criteria. Each criterion may name a check command. The task passes only when every check passes and every other criterion is approved.

In a plan file, add `spec` to the task. `check` is a command line split at spaces, or a list of words; no shell is involved, so write `sh -c "..."` (or `cmd /C` on Windows) when you need one.

```json
{"tasks":[
  {"id":"retry","prompt":"Retry failed uploads","spec":{
    "goal":"A dropped connection does not lose the file",
    "non_goals":["Changing the server protocol"],
    "criteria":[
      {"text":"Upload tests pass","check":"cargo test -p upload"},
      {"text":"The progress bar resumes where it stopped"}
    ],
    "verify":"person"
  }}
]}
```

`lumen orchestrate add-task --acceptance criteria.json` takes the same object from a file. A spec comes after any other gate of the task, or can be written in `gates` as `{"kind":"spec", ...}`.

- The checks run first, in the task's worktree, with the task's timeout. A failing check fails the attempt; the worker is told which criteria failed and why.
- When the checks pass, the other criteria wait for approval. With `"verify":"person"` (the default) you answer with **Approve** or **Reject** on the Orchestration page or with `lumen orchestrate gate`. A waiting task takes no agent slot, does not time out and survives a restart. `run` keeps waiting for your answer.
- With `"verify":"session"` the reviewer agent is started afresh to judge those criteria one by one. A criterion it does not approve by number fails. You may still answer first.
- An approval never replaces a check, and an agent of the run cannot approve a gate with `lumen orchestrate gate`.

Commands that a planning agent put into its plan, or that an agent added with a task, wait for your yes; your settings' own test command and your plan files do not. The app's **Go** is that yes. `run` in a terminal lists them and asks once; without a terminal, pass `--allow-plan-commands` (also on `tick`), else nothing of those tasks starts. Over a running app, approve in its window. An agent can never say yes, also for a run it started itself. An agent's plan names only known or configured agents; your own plan file may name a program by path.

Check commands, including those of `tests` gates, run like an agent's own commands. The [administrator policy](administrator-policy.md) can refuse them, the trusted [hook gates](agent-chat.md) of the repository can deny them (a hook that asks for a person counts as a denial), and they run under the [command sandbox](agent-chat.md) level you chose. A command that cannot be confined does not run.

Each judgement is recorded in the run's [evidence ledger](evidence-and-costs.md). **View evidence** on the Orchestration page opens it.

## Results and working folders

When a worker reports success, what it left in its worktree becomes one commit on the task's branch (also kept at `refs/lumen/orchestrate/<run>/<task>`), so the worktree is clean and your own checkout is not touched. New key and `.env` files and files over 20 MB stay out of the commit. A task starts from its dependency's commit, or from a merge of several; a conflict blocks it.

Its dependents wait for you when a task changed or removed existing tests or a file that decides what a check runs, left files out, or the commit may be incomplete. Accept with **Accept** on its card under **Needs you**, or `lumen orchestrate gate --task ID --approve`; **Cancel waiting tasks** keeps the work out of the rest of the run. `status` also says when added tests pass without the change, and which results conflict. Nothing is merged for you: take a result with `git merge --squash <branch>`. Once a run has ended, **Apply to my files** puts the finished tasks' changes into your checkout with a plain `git apply` after `git apply --check`, so nothing is staged or committed and a mismatch changes nothing. **View changes** on a result or held card, and **View all changes** on the results card, open the diff first. **Undo apply** takes them back, and refuses when one of those files was edited since.

Only one task works in a folder at a time, across runs; without a repository that makes tasks take turns. A run started by an agent in its task's folder works under that task's hold.

## Cost and capacity

Each dispatch records what its agent reported. For an agent that reports no cost, or was stopped before it could, the money set aside for it counts against the budget and is shown as assumed. With nothing yet known of such an agent, that is what is left divided by the tasks not finished, at least $0.50. `status` shows the run's total as an estimate at API list price; agents that report nothing (command agents) are "not measured", never zero.

A retry or an answered question goes on in the earlier session where the backend keeps one. Claude Code is handed its share as a cap (`--max-budget-usd`); for other backends Lumen stops only after the turn's usage arrives.

`lumen orchestrate config --budget 5` limits what a run, with the runs nested under it, may cost (0: no limit). Each dispatch sets part of what is left aside; below $0.50 nothing more starts and ready tasks say so. `lumen orchestrate budget --add 2` raises one run's budget, typed at a terminal. An agent stopped at its share is started once more, then the task waits for you.

A usage limit or a sign-in problem holds every task of that agent until the time the provider names, or until you retry; Claude Code is not left waiting out a limit by itself.

A run keeps the budget, the number of tasks at once, the number of agents and the agent kinds it was started with; the saved settings are only their defaults. A run started by an agent can only be tighter than the run above it. To let a run cost more, add to its budget.

At most `max_agents` agents run at once on this computer, over all runs (4, or 2 with 8 GB of memory or less). Runs queue for a free slot in order of arrival, reviewers first. A nested run borrows its parent's slot for one agent.

A new installation runs workers and reviewers through the provider backends; set `--worker-kind command` to launch the program itself.

## Who may do what

Settings that decide what runs or who may allow it need a person: the test command, agent programs, arguments and kinds, turning coordinator or terminal approvals on, turning the tests or review step off, and raising a limit (tasks at once, agents, retries, depth, timeout, budget). Prompts and lowered limits are free. At a terminal `config` asks you to type a code back; without one pass `--confirm`; while the app runs, its window asks and the command reports that nothing changed yet. A caller recognised as an agent is refused.

Every surface (the command line, MCP, the HTTP API and the app's control endpoint) is held to the same rules.

- **The app window** is you.
- **A command agent** holds the key of its running dispatch (`LUMEN_ORCHESTRATION_DISPATCH_PROOF`). It sends and reads as its own task, reports its own result and asks for permissions. It never approves, judges or changes settings. An unknown or finished key is refused.
- **Everything else** is the coordinator. It cannot send as a task, report or judge a task an agent is working on, judge a gate that is a person's, turn approvals on, or accept a folder review.
- **At a terminal** you can give a person's answer: `gate`, `permission allow --user`, `config --coordinator-approvals on` and `trust --accept` ask you to type a code back, and the record says "from a terminal, not verified". While the app runs, answer in its window. Set `terminal_approvals` to false in `config.json` to refuse these.

`lumen orchestrate trust` shows what a folder can run that you have not accepted; `trust --accept` accepts it.

A run an agent starts nests under its task: it is one level deeper (`--max-depth`, `max_worker_depth`), its limits are never above those of the parent run, and the agent can drive and change only the runs its own dispatch started.

## Messaging

Every run has a mailbox stored in the run log. Agents read `lumen orchestrate inbox --agent <task>` and send with `lumen orchestrate send --from <task> --to <task|coordinator|*> --subject ... --body ...`. The human can read the same log in the task graph page or through `status --json`.

A task's agent writes to the coordinator and to the tasks it depends on or that depend on it. A message holds at most 16 KiB, an agent sends at most 20, and nothing more is added for a recipient with 50 unread. The same message again within ten minutes is kept and delivered to nobody. `--key` makes a repeated send add nothing, and `--reply-to ID` answers a message; `status` lists the questions to the coordinator that have no reply under "needs you".

What an agent wrote reaches another agent marked with its sender and as information, not as your instruction. A task is started again for mail that arrived while it ran at most three times.

`config --coordinator-prompt`, `--worker-prompt` and `--reviewer-prompt` add instructions per role. The coordinator prompt once reached workers and reviewers too and no longer does: if yours was meant for them, set theirs (`status` says so once). A plan the coordinator returns that cannot be used is asked for once more, with what was wrong.

## Settings and dashboard

Settings → Orchestration edits `<data>/orchestration/config.json`: maximum parallel tasks, retries, timeout, nesting limit, default coordinator/worker/reviewer agents, default tests/review gates, worktree auto-release and the coordinator prompt. The Orchestration page (`/orchestration` command or Settings → Orchestration → Open task graph) shows the task graph with states, waiting gates, messages and stored runs. What waits for you (permission requests and tasks to review) is listed first, under **Needs you**, and the other tasks follow grouped as Problem, Working, Waiting and Done; an answered request says who answered it, or that it timed out. Requests of workers and of bots also appear above the chat composer, with **Allow** and **Deny**. When one is answered somewhere else (a paired phone, another window) or times out, it stays there briefly as resolved, with no buttons. The page steps through stored runs, cancels a running one (press twice) and approves or rejects a task that waits for review. Launch `lumen orchestrate serve` for the bearer-token loopback API (`api.json`) or `lumen orchestrate mcp` for the standalone MCP tools.

`start` and `run` work on `--repo`, else on the Git checkout around the shell's folder. When the desktop app is running, every `lumen orchestrate` verb goes through its control endpoint (`orchestration.*` methods) so the app owns the engine and its dashboard stays current; the app also exposes the same operations as `lumen_orchestration_*` MCP tools when `lumen mcp serve --caps orchestrate` (plus `lumen ipc issue --caps orchestrate` for a scoped token) grants that capability. Read-only `lumen_orchestration_list|status|config` need only `read`. Without the app, the CLI uses the JSONL store directly as before.

## Quitting

Quitting Lumen ends the agents, reviewers, gate commands and planner the app itself started, with everything they started: closing the window, **Quit**, `SIGTERM`, `SIGHUP` and a restart for an update all do. While they work, the quit question says so. Lumen first marks the runs as ended on purpose, then asks what works to leave (`SIGTERM`; a provider agent is cancelled as **Stop** does) and kills what is left after 2 seconds, one bound for all of them. Quitting takes at most about 5 seconds longer, also when another process holds the store's lock, and no longer when nothing runs: what is killed is killed at once for all of them, and Lumen does not wait for a killed process to be gone, so one that hangs in the system holds no quit up. On Windows there is no polite request for a command agent or a gate command: its process tree is killed at once. A plan that was being made is dropped, and a worktree that was being checked out is taken back.

An agent or a gate command that ends while Lumen quits was ended by the quit, also when the same signal reached it before Lumen could ask: its task is not failed, and no attempt is used. Only a result that says the work is done still counts.

At the next start the inbox names the runs that a quit stopped before they finished, also a run that waits for your answer as well. **Resume** continues them: interrupted workers go on in their worktrees as they left them, without using an attempt.

`lumen orchestrate start`, `run`, `tick`, `recover --drive`, `done`, `serve` and `mcp`, and `lumen serve`, treat Ctrl+C, `SIGTERM` and `SIGHUP` the same way for what they started; `lumen orchestrate recover --run ID --drive` carries such a run on. A second Ctrl+C or `SIGTERM`, a second or more after the first, ends the command at once and leaves its agents running. What comes sooner belongs to the first, and so does every `SIGHUP`: a closing terminal sends two. On Windows, Ctrl+C in a console goes to the command only, which then ends its agents itself; any second signal ends the command. What another running process drives is never touched.

After a crash or `kill -9` nothing can be ended: the agents keep running until **Resume** or `recover` ends them.

## Recovery

`lumen orchestrate retry --task ID`, or **Retry** on the Orchestration page, runs a failed or cancelled task again.

All run state is the JSONL log `<data>/orchestration/runs/<run>/events.v2.jsonl`. One process drives a run at a time. After a crash or restart, **Resume** (or `lumen orchestrate recover --run ID`) ends what the earlier driver left running, puts interrupted workers back to `ready` without using an attempt, and asks a lost reviewer again. Finished work is not repeated: a gate command that was cut off runs again only when you resume, or fails when you reject the gate. A task whose process is lost three times fails; quitting the app on purpose does not count. A record cut short at the end of the log is dropped on replay, and a run a newer Lumen wrote into opens read only.
