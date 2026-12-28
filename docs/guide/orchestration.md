# Multi-agent orchestration

Orchestration coordinates several agent CLI sessions on one goal: a coordinator turns the goal into a task graph with dependencies, each task runs in its own git worktree, and tests/review gates decide whether it passes.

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

Tasks have a unique `id`, a `prompt`, optional `deps` (which must form a DAG), an optional `agent` program override, `max_retries` and `timeout_secs`. Pending tasks become `ready` when every dependency is `passed`; a failed or cancelled dependency cancels them. Ready tasks are dispatched in insertion order up to `max_concurrent` active tasks. States: `pending`, `ready`, `running`, `verifying`, `review`, `passed`, `failed`, `cancelled`.

## Worktrees and agents

When a run has a repository, each task gets its own worktree and branch `lumen-orchestrate-<run>-<task>` created by the existing worktree service; without a repository the task runs in the workspace directory. The configured agent launches as `program args... <prompt>` with no shell, in the worktree directory, with orchestration environment variables. A worker reports its result by printing a JSON line (`{"status":"ok|failed","summary":"..."}`) or by calling `lumen orchestrate done`.

## Gates, retries and timeouts

A task may have gates in order: `tests` runs a command argv in the worktree (exit 0 passes) and `review` launches the reviewer agent, which must answer `{"approved":true|false,"summary":"..."}`. A review gate can also be resolved with `lumen orchestrate gate --task ID --approve|--reject`. Failed workers or gates retry up to `max_retries` after the first attempt; a worker exceeding `timeout_secs` is killed and counts as a failed attempt.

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

Check commands, including those of `tests` gates, run like an agent's own commands. The [administrator policy](../reference/admin-policy.md) can refuse them, the trusted [hook gates](agent-chat.md) of the repository can deny them (a hook that asks for a person counts as a denial), and they run under the [command sandbox](agent-chat.md) level you chose. A command that cannot be confined does not run.

Each judgement is recorded in the run's [evidence ledger](evidence-and-costs.md). **View evidence** on the Orchestration page opens it.

## Messaging

Every run has a mailbox stored in the run log. Agents read `lumen orchestrate inbox --agent <task>` and send with `lumen orchestrate send --from <task> --to <task|coordinator|*> --subject ... --body ...`. The human can read the same log in the task graph page or through `status --json`.

## Settings and dashboard

Settings → Agents (Orchestration section) edits `<data>/orchestration/config.json`: maximum parallel tasks, retries, timeout, nesting limit, default coordinator/worker/reviewer agents, default tests/review gates, worktree auto-release and the coordinator prompt. The Orchestration page (`/orchestration` command or Settings → Agents → Open task graph) shows the task graph with states, waiting gates, messages and stored runs. The page steps through stored runs, cancels a running one (press twice) and approves or rejects a task that waits for review. Launch `lumen orchestrate serve` for the bearer-token loopback API (`api.json`) or `lumen orchestrate mcp` for the standalone MCP tools.

`start` and `run` work on `--repo`, else on the Git checkout around the shell's folder. When the desktop app is running, every `lumen orchestrate` verb goes through its control endpoint (`orchestration.*` methods) so the app owns the engine and its dashboard stays current; the app also exposes the same operations as `lumen_orchestration_*` MCP tools when `lumen mcp serve --caps orchestrate` (plus `lumen ipc issue --caps orchestrate` for a scoped token) grants that capability. Read-only `lumen_orchestration_list|status|config` need only `read`. Without the app, the CLI uses the JSONL store directly as before.

## Recovery

`lumen orchestrate retry --task ID`, or **Retry** on the Orchestration page, runs a failed or cancelled task again.

All run state is the JSONL log `<data>/orchestration/runs/<run>/events.jsonl`. After a crash or restart, `lumen orchestrate recover --run ID` (or starting `run`/`tick --wait` in a new process) marks interrupted dispatches as `interrupted`, refunds the attempt and returns those tasks to `ready`. A trailing line without a newline is dropped on replay.
