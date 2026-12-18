# lumen-companion

Local-first PWA companion server and file-backed CLI queue for remote access from a phone or tablet on the same network.

## Public surface

- `companion`: server configuration and lifecycle
- `pwa`: HTTP server, asset serving, API, event stream, pairing and token auth
- `cli_queue`: file-backed queue bridging companion requests and CLI actions

## Dependencies

`lumen-core`, `serde`, `serde_json`, `sha2`.

## Test

```sh
cargo test -p lumen-companion
```

## Status

Stable; never depends on app state. TLS notes in docs/architecture/companion-tls.md.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
