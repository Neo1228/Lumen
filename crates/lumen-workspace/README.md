# lumen-workspace

Workspace-level services with no `State` coupling: fuzzy file index, git-worktree projects, plugin discovery and trust, event hooks, workspace search and scheduled automations.

## Public surface

- `quick`: fuzzy file index and queries
- `projects`, `worktree`, `worktree_scan`: repository and worktree discovery
- `plugins`: manifest (`lumen-plugin.json`) discovery and trust
- `hooks`, `automations`: event hooks and cron-style schedules with history
- `search`, `ports`, `WorkspaceError`

## Dependencies

`lumen-i18n`, `lumen-common`, `lumen-core`, `lumen-editor`, `serde`, `serde_json`, `sha2`, `thiserror`; dev: `lumen-core` with `test-support`. Also `ed25519-dalek`, `flate2`, `toml_edit`; Windows: `jiff-tzdb`.

## Test

```sh
cargo test -p lumen-workspace
```

## Status

Stable; used by `lumen-state` and `lumen-cli`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
