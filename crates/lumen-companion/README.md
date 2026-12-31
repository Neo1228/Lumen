# lumen-companion

Local-first PWA companion server and file-backed CLI queue for remote access from a phone or tablet on the same network.

## Public surface

- `companion`: server configuration and lifecycle
- `pwa`: HTTP server, asset serving, API, event stream, pairing and token auth
- `tailscale`: `tailscale` CLI detection (`status --json`) and the `serve` / `cert` command builders and certificate files
- `tailnet`: what those answers mean: the missing setup step, what port 443 already serves, the tailnet's computers and the Serve identity header
- `mdns`: `_lumen._tcp` advertisement through `dns-sd` (macOS) or `avahi-publish-service` (Linux)
- `cli_queue`: file-backed queue bridging companion requests and CLI actions

## Dependencies

`lumen-core`, `serde`, `serde_json`, `sha2`, `rustls` (aws-lc-rs provider) and `rcgen` for built-in HTTPS on network binds. Also `lumen-common`, `lumen-platform`, `lumen-share`, `ureq`.

## Test

```sh
cargo test -p lumen-companion
```

## Status

Stable; never depends on app state. Network binds serve HTTPS with a local CA and fingerprint-pinned pairing; reverse-proxy and Tailscale notes in docs/architecture/companion-tls.md.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
