# lumen-editor

Code-editing backend with no UI or `State` coupling: text buffer, Vim modal state, LSP client, external formatter runner, DAP framing and compiler diagnostics.

## Public surface

- `editor`: buffer, encoding, cursors and edits
- `vim`: modal editing state machine
- `lsp` and `editor_tools`: client, URIs, framing, formatter and diagnostics mapping
- `dap` and `debug`: debug adapter message framing and the client
- `brackets`, `indent`, `search`, `diagnostics`

## Dependencies

`lumen-common`, `lumen-i18n`, `lumen-input`, `lumen-core`, `serde`, `serde_json`, `unicode-segmentation`; dev: `lumen-core` with `test-support`. Also `regex`.

## Test

```sh
cargo test -p lumen-editor
```

## Status

Stable; driven by `lumen-state`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
