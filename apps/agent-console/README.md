# lumen-agent-console

Native control-room shell for the agent runtime: a winit window that renders a live scene over the runtime through the shared renderer and UI crates.

## Public surface

- Binary `lumen-agent-console`
- `src/main.rs`: window creation, input handling, keyboard shortcuts and headless snapshot mode
- `src/scene.rs`: control-room scene composed from `lumen-ui` elements

## Dependencies

`lumen-agent-core`, `lumen-agent-runtime`, `lumen-render`, `lumen-ui`, `wgpu`, `winit`, `pollster`, `thiserror`.

## Test

```sh
cargo test -p lumen-agent-console
```

## Status

Standalone tool binary; not shipped in the desktop app.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
