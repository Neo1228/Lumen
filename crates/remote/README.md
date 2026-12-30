# lumen-remote

Native SSH remote access for Lumen: transport, authentication, host keys, channel framing and lifecycle. Applications supply a channel factory so the SSH layer stays independent of UI state.

## Public surface

- `serve_blocking`, `RemoteConfig`, `RemoteChannel`, `PtySize`, `OUTPUT_QUEUE_CHUNKS`
- Key and password files: `ensure_host_key`, `ensure_password_file`, `add_authorized_key`, `load_authorized_keys`
- `RemoteError`

## Dependencies

`lumen-common`, `russh`, `rand`, `tokio`, `thiserror`.

## Test

```sh
cargo test -p lumen-remote
```

## Status

Stable; enabled by the `ssh` feature of `lumen-cli` and the `lumen` app.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
