# lumen-state

Lumen application state: sessions, persistence, slash commands, provider requests, background event polling, and keyboard/scroll input. One `State` struct and its reducers drive the app's views.

## Public surface

- `State` with reducers for chat, agents, approvals, browser, editor, files, git, terminal and workspace search
- Persistence (`persist`), settings and keymap tables, slash command registry
- Background tick, file jobs, turn machine and automation triggers
- Re-exports for view code: `StatusKind`, `AgentRole`, `ApprovalMode`, `BrowserUi`, `MenuAction` and more
- Feature `test-support`: `State::raw`, `apply_scene`, `seed_*` hooks

## Dependencies

`lumen-agent-history`, `lumen-agent-status`, `lumen-agents`, `lumen-bots`, `lumen-common`, `lumen-companion`, `lumen-computer`, `lumen-core`, `lumen-dictation`, `lumen-editor`, `lumen-git`, `lumen-i18n`, `lumen-input`, `lumen-integrations`, `lumen-keymap`, `lumen-orchestration`, `lumen-platform`, `lumen-provider`, `lumen-share`, `lumen-store`, `lumen-terminal`, `lumen-workspace`, `serde`, `serde_json`, `unicode-segmentation`, `rand`, `cpal`; dev: `lumen-core` with `test-support`.

## Test

```sh
cargo test -p lumen-state
```

## Status

Stable; the largest crate and the main test target for app behaviour.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
