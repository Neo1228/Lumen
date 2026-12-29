# lumen-input

Host-independent input and host-service types shared by the windowing layer and app logic. No dependency on winit, wgpu or any first-party crate.

## Public surface

- Key and pointer events: `KeyInput`, `PointerDown`, `RawChord`, `ChordKey`, `ChordMods`
- Chords and focus: `Chord`, `ChordKey`, `ChordMods`, `FocusRequest`, `FocusTarget`, `ImeEvent`
- `chord`: chord text: parsing, canonical form, matching and the key caps shown
- `CursorKind`, `WindowCommand`, `TreeId`
- Host services: `Clipboard`, `TextMeasure`, `TextMeasureCache` and their install/lookup functions

## Dependencies

No dependencies.

## Test

```sh
cargo test -p lumen-input
```

## Status

Stable leaf; re-exported in full by `lumen-framework`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
