# lumen-agent-core

Shared contracts for the Lumen agent platform: identifiers, specs, policy decisions, runs, traces and costs. Pure data types with no filesystem, network or provider access.

## Public surface

- `Workspace`, `AgentSpec`, `Capability`, `SandboxProfile`, `Session`, `Run`, `RunStatus`
- `ToolCall`, `ToolKind`, `PolicyDecision`, `ToolOutcome`, `ApprovalRequest`
- `TraceEvent`, `TraceKind`, `CostRecord`, `Usd` (fixed-point millionths of a dollar)
- `AgentFramework`, `RegistryCard`, `Discovery`, `Error`, `Result`

## Dependencies

`thiserror` only; no first-party crates.

## Test

```sh
cargo test -p lumen-agent-core
```

## Status

Stable contracts consumed by `lumen-agent-policy`, `lumen-agent-runtime` and `lumen-agent-console`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
