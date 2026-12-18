# lumen-ui

Retained element tree, flex layout, analytic springs, input runtime, themes and a renderer-agnostic scene. The same runtime drives a native window or a headless session.

## Public surface

- Elements: `El`, `NodeKind`, `IconSpec`, `InputSpec`, `el`, `col`, `row`, `text`
- Layout and geometry: `Rect`, `Size`, `Edges`, `Align`, `Justify`, `Direction`, `Position`
- Runtime and scene: `Runtime`, `Cx`, `Scene`, `ViewFn`, `build_scene`, `HitInfo`, `HitTarget`
- Styling: `Theme`, `tok`, `type_`, `Style`, `Color`, `Motion`, `Overflow`, `ScrollRegion`
- Accessibility and text field: `AccessInfo`, `Live`, `NumericValue`, `TextField`

## Dependencies

`lumen-input`, `unicode-segmentation`, `unicode-width`.

## Test

```sh
cargo test -p lumen-ui
```

## Status

Stable; public API re-exported by `lumen-framework`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
