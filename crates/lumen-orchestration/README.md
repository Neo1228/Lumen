# lumen-orchestration

Multi-agent orchestration for Lumen: a coordinator decomposes a goal into a dependency-checked task graph, the runtime schedules ready tasks under a concurrency limit, dispatches each task to its configured agent CLI in its own git worktree, evaluates tests and reviewer gates, retries failed attempts and kills timed-out workers. A JSONL event store keeps runs recoverable after restart, a mailbox and optional bearer-token loopback HTTP API coordinate agents, and an MCP stdio surface exposes the operations to other clients.

See [the architecture guide](../../docs/architecture/crates.md) and the [orchestration guide](../../docs/guide/orchestration.md).

## Dependencies

`lumen-agents`, `lumen-share`, `lumen-common`, `lumen-core`, `lumen-workspace`, `rand`, `serde`, `serde_json`.
