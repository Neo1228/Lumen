# lumen-agent-status

Agent status: hook installation and reception, payload normalisation and the status store. No dependency on `lumen-state`.

## Dependencies

`lumen-common`, `lumen-core`, `lumen-i18n`, `lumen-terminal`.

## Test

```sh
cargo test -p lumen-agent-status
```

## Status

Manifest only: the code still lives in `lumen-state` and moves here in the separation pass.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
