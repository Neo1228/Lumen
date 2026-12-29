# lumen-dictation

Dictation: microphone capture, voice activity detection, WAV encoding and the worker. No dependency on `lumen-state`.

## Dependencies

`lumen-common`, `lumen-core`, `lumen-provider`, `lumen-i18n`, `cpal`.

## Test

```sh
cargo test -p lumen-dictation
```

## Status

Manifest only: the code still lives in `lumen-state` and moves here in the separation pass.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
