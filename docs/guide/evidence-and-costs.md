# Evidence, cheaper models and cost per task

## The evidence ledger

Lumen keeps a record for each chat of what its turns were asked, ran, changed, were allowed to do and spent. `/evidence` opens it; `/evidence export` also writes it out.

Each record is one of:

| Record | Holds |
| --- | --- |
| Prompt | The request, with the provider and model |
| Tool call | The tool, the command line, the exit status, the test or build result and the end of the output |
| File change | The path and the lines added and removed. A file that changed during the turn without any tool reporting it says so: another program may have written it |
| Approval | What was allowed or denied, and who answered: this computer, a paired phone, a conversation, a coordinator, or nobody in time |
| Usage | Tokens and cost, by model and by what the request was for |
| Turn end | What the reply claimed and whether the record backs it up |

The ledger stays on your computer, in `evidence/` inside the data folder, readable only by you. Secrets and home folder paths are masked before anything is written. Masking is pattern based, so treat an export as sensitive before you share it. One chat keeps up to 8 MB (20,000 records) and all chats together up to 128 MB; the oldest records go first. Deleting a chat removes its ledger once the delete can no longer be undone, in every open window and command. Turn recording off under Settings, Usage.

Each turn on the Evidence page starts with its verdict: how many claims the record does not back up, or that it backs them all, and which criteria failed. The record of the turn follows.

### Claims that the record does not back up

When a reply says that tests pass, the build succeeds, lint is clean, or that it committed or pushed, Lumen compares that with the ledger. A note appears under the reply when:

- no matching command ran in this chat;
- the latest matching command failed;
- it succeeded, but files changed afterwards;
- a pipe or `||` hid its exit status.

The check is a set of text rules for English and Korean replies, not a model. It skips sentences that hedge ("should pass", "run this to verify"). It recognises common build tools. So no note does not prove a reply is right, and a command run through a custom script is reported as not run. Changes you make outside Lumen are not seen.

Turns run by `/spawn` agents are recorded in the chat they were started from. Agent CLIs are recorded as far as they report their tool calls.

### Orchestration runs

A run whose tasks have [acceptance criteria](orchestration.md) keeps its own ledger: each criterion that was judged, by which command or by whom, and what the command printed. It follows the same masking, limits and Settings switch, also for runs driven from the command line.

## Cheaper models for side work

Under Settings, Usage you can pick a model for:

- **Exploration subagents** (`scout`). They only read. When the cheaper model fails, the chat's model does the task once, within the same subagent token budget.
- **Summaries and commit messages**. These requests have no tools. When the cheaper model fails or answers nothing, the chat's model is asked.

Both are off until you pick one. A pick applies only to chats on the same provider, so no request goes to a new service. Exploration routing works with the built-in agent. The ledger lists what each model did, and the Stats page prices routed subagents at their own model. Chat titles come from your first message and use no model.

Whether this saves money depends on your task and provider. A subagent has its own context, so routing it does not disturb the chat's prompt cache. A cheaper model that needs more steps or fails can cost more. Measure it before you rely on it.

## Cost per successful task

`lumen-costbench` runs a set of tasks through the built-in agent several times and reports what each success cost, failed runs included.

```sh
cargo run -p lumen-provider --bin lumen-costbench -- --fake
```

`--fake` uses a scripted local model with made-up prices. It checks the harness and measures nothing real. To measure a real OpenAI-compatible endpoint, put the key in `LUMEN_BENCH_API_KEY` and confirm that you accept the spend:

```sh
cargo run -p lumen-provider --bin lumen-costbench -- \
  --base https://your-endpoint/v1 --model MODEL --explore-b CHEAPER_MODEL --confirm-spend
```

It refuses real endpoints when `CI` is set, and stops starting runs after `--max-spend` dollars (default 2).

- The first model is measured twice under two names (A/A). A difference between setups that is not larger than the difference between those two is noise.
- Cold runs change the start of the system prompt so that the provider's prompt cache cannot match it. Warm runs repeat a request after one priming run, which is paid for and listed apart. The cached column shows what the provider actually counted.
- Failed runs cost money and are part of the cost per success.
- A run is refused any command and any tool other than file edits and subagents, and starts no MCP servers or hooks. `--allow-commands` lets the model run commands on this computer; use a throwaway machine.

A task file is a JSON list. Each task has an `id`, a `prompt`, the `files` of a fresh workspace and `checks` that must all hold:

```json
[
  {
    "id": "fix-typo",
    "prompt": "In greeting.txt, correct the misspelled word.",
    "files": { "greeting.txt": "Welcom.\n" },
    "checks": [{ "file_contains": { "path": "greeting.txt", "text": "Welcome." } }]
  }
]
```

A task may add `followups`, a list of further prompts sent in the same chat after each reply; the checks read the last reply and every turn is paid for.

The other checks are `file_lacks`, `reply_contains` and `command` (needs `--allow-commands`). The report is written to `.local/costbench/report.md` and `report.json`.

## What the prompt cache costs

A provider charges less for a prompt it has cached, and a change early in the history makes it read the rest again. [Trimming older context](agent-chat.md#trimming-older-context) weighs that before it changes anything. Direct Anthropic turns price cache writes at 1.25 times the input rate, as do direct OpenAI turns on models that bill them. List prices live in the model table with the date they were read; Haiku 5.5 is priced at its rate up to 100,000 input tokens.

## Related

- [Agent chat](agent-chat.md)
- [Sessions and history](sessions.md)
