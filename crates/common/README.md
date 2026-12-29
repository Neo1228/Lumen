# lumen-common

Neutral shared leaf for process, status and safety helpers. Depends on no other first-party crate so framework-named and Lumen crates can both use it.

## Public surface

- `ToolStatus` (wire status of a tool call)
- `proc` (bounded child-process helpers and process trees)
- `proc::env_policy` (what a child process may inherit; Lumen's own secrets are withheld)
- `secrets` (OS credential stores with a `0600` file fallback; `constant_time_eq`)
- `fs_atomic` (write to a unique temp file, fsync, rename), `random` (CSPRNG bytes and hex),
  `base64`, `percent`, `civil` (calendar dates)
- `safe_mode` (the process-wide safe-mode flag)
- `hash`, `trust` and `url_policy` helpers

## Dependencies

`serde`, `serde_json`, `sha2`, `rand`, `zeroize`, `thiserror`, `ureq`; Windows: `dunce`, `win32job`.

## Test

```sh
cargo test -p lumen-common
```

## Status

Stable leaf; re-exported by `lumen-core` as `proc`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
