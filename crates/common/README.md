# lumen-common

Neutral shared leaf for process, status and safety helpers. Depends on no other first-party crate so framework-named and Lumen crates can both use it.

## Public surface

- `ToolStatus` (wire status of a tool call)
- `proc` (bounded child-process helpers and process trees)
- `hash`, `trust` and `url_policy` helpers

## Dependencies

`serde`, `serde_json`, `sha2`, `thiserror`, `ureq`; Windows: `dunce`.

## Test

```sh
cargo test -p lumen-common
```

## Status

Stable leaf; re-exported by `lumen-core` as `proc`.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
