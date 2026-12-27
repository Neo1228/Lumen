# lumen-core

Lumen foundation: pure text, layout, tab, dock and workbench models plus shared filesystem, git, job and path helpers. No UI, renderer or app-state coupling.

## Public surface

- Models: `dock` (split dock tree and geometry), `layout`, `tabs`, `session`, `workbench`, `branch`
- Text: `text`, `textfield`, `textutil`, `markdown`
- Environment: `env`, `paths`, `fsutil`, `git`, `hash`, `jobs`, `timeutil`
- `proc` (re-exported from `lumen-common`), `session::ToolStatus`
- Feature `test-support`: inspection helpers for other crates' tests

## Dependencies

`lumen-common`, `serde`, `unicode-segmentation`; dev: `serde_json`. Also `signal-hook`.

## Test

```sh
cargo test -p lumen-core
```

## Status

Stable foundation for every Lumen crate.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
