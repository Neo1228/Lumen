# lumen-git

Git reads, the diff model, conflicts and line authorship behind the source-control views. No dependency on `lumen-state`.

## Dependencies

`lumen-common`, `lumen-core`, `lumen-editor`, `lumen-i18n`.

## Test

```sh
cargo test -p lumen-git
```

## Status

Manifest only: the code still lives in `lumen-state` and moves here in the separation pass.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
