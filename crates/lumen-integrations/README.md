# lumen-integrations

Third-party integrations for Lumen: forge APIs (GitHub, Linear, Jira), CDP browser control and sleep inhibition.

## Public surface

- `forge`: GitHub, Linear and Jira clients over a shared HTTP layer
- `browser`: Chrome DevTools Protocol discovery, sessions, events, emulation and history
- `keepawake`: `KeepAwakeGuard`, `KeepAwakeMode`
- `IntegrationsError`

## Dependencies

`lumen-i18n`, `lumen-input`, `lumen-common`, `lumen-core`, `serde`, `serde_json`, `ureq`, `native-tls`, `keepawake`, `thiserror`.

## Test

```sh
cargo test -p lumen-integrations
```

## Status

Stable; network paths need credentials or a running browser.

See [docs/architecture/crates.md](../../docs/architecture/crates.md) for the workspace map.
