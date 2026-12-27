# lumen-cli

Headless entry points for Lumen: the scriptable CLI, companion utilities, the `serve` daemon and (feature `ssh`) the `remote` SSH REPL.

## Public surface

- `dispatch(&[String]) -> Option<i32>` (used by the desktop binary; `None` starts the GUI)
- `help_text() -> String`
- Subcommands: `status`, `sessions` (`ls`), `ask` (`run`, `send`), `session send`, `file open`, `open`, `workspaces`, `approvals`, `ipc`, `mcp serve`, `update`, `telemetry`, `crash`, `worktree list|create|remove`, `serve`, `completions`, `companion`, `remote`
- Flags: `--json` error bodies; exit codes `2` usage error, `1` runtime failure

## Dependencies

`lumen-core`, `lumen-state`, `lumen-companion`, `lumen-workspace`, `lumen-provider`, `lumen-platform`, `serde_json`, optional `lumen-remote` (feature `ssh`, default on). Also `lumen-common`, `lumen-integrations`, `lumen-orchestration`.

## Test

```sh
cargo test -p lumen-cli
```

## Status

Stable; `--no-default-features` builds without SSH.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
