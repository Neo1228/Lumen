# lumen-render

Native wgpu renderer and headless PNG snapshot path for Lumen scenes. Surface-agnostic: the same pipeline renders to a window swapchain or an offscreen texture.

## Public surface

- `Renderer`, `TextureStats`, `WindowShape`
- Headless path: `render_headless`, `render_headless_shaped`, `write_png`, `Snapshot`
- Text and images: `measure_text`, `ellipsize_to_width`, `decode_png`, `prewarm_fonts`
- `RenderError`, `Result`

## Dependencies

`lumen-ui`, `lumen-input`, `wgpu`, `glyphon`, `bytemuck`, `tiny-skia`, `png`, `roxmltree`, `pollster`, `thiserror`, `unicode-segmentation`.

## Test

```sh
cargo test -p lumen-render
```

## Status

Stable; used by `lumen-framework` and `apps/agent-console`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
