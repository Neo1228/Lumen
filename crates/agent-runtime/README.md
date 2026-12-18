# lumen-agent-runtime

Local execution core for the agent platform: a headless harness proposes tool calls, the platform evaluates policy, enforces the sandbox, asks for approval, records a trace and cost, and keeps the run recoverable.

## Public surface

- `Platform`, `PendingCall`, `StepOutcome`
- `ScriptedHarness` (deterministic local tool-call source)
- `SandboxExecutor` (workspace-scoped execution boundary)

## Dependencies

`lumen-agent-core`, `lumen-agent-policy`.

## Test

```sh
cargo test -p lumen-agent-runtime
```

## Status

No provider or network is contacted; the harness is scripted and deterministic.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
