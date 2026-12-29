# lumen-store

The on-disk session store: schema, journal, backup, removal, checkpoints and the window registry. No dependency on `lumen-state`.

## Dependencies

`lumen-common`, `lumen-core`, `lumen-input`, `lumen-i18n`, `lumen-platform`, `lumen-workspace`, `lumen-companion`, `lumen-agent-status`.

## Test

```sh
cargo test -p lumen-store
```

## Status

Manifest only: the code still lives in `lumen-state` and moves here in the separation pass.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
