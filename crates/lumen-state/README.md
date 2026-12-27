# lumen-state

Lumen application state: sessions, persistence, slash commands, provider requests, background event polling, and keyboard/scroll input. One `State` struct and its reducers drive the app's views.

## Public surface

- `State` with reducers for chat, agents, approvals, browser, editor, files, git, terminal and workspace search
- Persistence (`persist`), settings and keymap tables, slash command registry
- Background tick, file jobs, turn machine and automation triggers
- Re-exports for view code: `StatusKind`, `AgentRole`, `ApprovalMode`, `BrowserUi`, `MenuAction` and more
- Feature `test-support`: `State::raw`, `apply_scene`, `seed_*`, `prime_tooltip` hooks

## Dependencies

`lumen-core`, `lumen-terminal`, `lumen-editor`, `lumen-workspace`, `lumen-integrations`, `lumen-companion`, `lumen-input`, `lumen-common`, `lumen-provider`, `serde`, `serde_json`, `unicode-segmentation`; dev: `lumen-core` with `test-support`. Also `lumen-share`, `lumen-orchestration`, `lumen-computer`, `lumen-agent-history`, `lumen-agents`, `lumen-bots`, `lumen-platform`, `rand`, `toml_edit`, `cpal`.

## Test

```sh
cargo test -p lumen-state
```

## Status

Stable; the largest crate and the main test target for app behaviour.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
