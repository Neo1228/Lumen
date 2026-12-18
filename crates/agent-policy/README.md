# lumen-agent-policy

Default-deny policy evaluation for a single agent tool call. The engine is pure and never touches the filesystem, network, credentials or a provider.

## Public surface

- `PolicyEngine::evaluate(&AgentSpec, &ToolCall) -> PolicyDecision`
- `path_in_scope` and `url_in_scope` scope checks used by the runtime
- Rules cover shell, file read/write, network, secret access and unknown tools

## Dependencies

`lumen-agent-core`.

## Test

```sh
cargo test -p lumen-agent-policy
```

## Status

Policy is enforced by `lumen-agent-runtime`; the runtime fails closed when evaluation fails.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
