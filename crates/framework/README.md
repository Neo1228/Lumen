# lumen-framework

Lumen native GPU-rendered Rust UI framework with a retained element runtime and first-class headless tooling. Drives a real window or a deterministic headless session from the same view function.

## Public surface

- `run`, `try_run`, `AppSpec`, `SceneEntry`, `SceneList`, `Announce`
- Re-exports of the element, layout, input and theme API from `lumen-ui` and `lumen-input`
- `render` module, `set_clipboard`, `install_host_services`
- Errors: `RunError`, `ScriptError`, `UsageError`
- Runnable starters: `starters/hello.rs`, `starters/forms.rs`

## Dependencies

`lumen-ui`, `lumen-render`, `lumen-input`, `wgpu`, `winit`, `accesskit`, `accesskit_winit`, `arboard`, `pollster`, `serde_json`, `thiserror`, `unicode-segmentation`; macOS: `muda`, `objc2`, `objc2-app-kit`, `objc2-foundation`, `fmv-macos-events`; Linux and BSD: `x11rb`, `wayland-client`.

## Test

```sh
cargo test -p lumen-framework
```

## Status

Primary framework crate; the desktop app links it through `apps/lumen`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
