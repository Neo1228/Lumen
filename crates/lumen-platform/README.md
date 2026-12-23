# lumen-platform

Platform services independent of the UI: the signed self-updater, opt-in telemetry, crash reports, the private local control endpoint (IPC) and the MCP server mode.

## Public surface

- `updater`: `check`, `prepare`, `install::{plan, write_helper, launch, rollback_plan}`, `verify` (SHA-256, Ed25519 and minisign), `schedule`, channels and release parsers
- `telemetry`: `Telemetry` (consent, local log, outbox, upload), the closed event registry `EVENTS`
- `crash`: `Store`, `Report`, `crumb`, `install_hook`, `upload`
- `ipc`: `Server`, `Client`, capability `Cap`, `TokenStore`
- `mcp`: `Server<B: Backend>` over any `BufRead` and `Write`, `tools::TOOLS`
- `http`: `check_endpoint` (https only, loopback `http`), redirect-safe `get`
- `testing` (feature `test-support`): `FakeServer`, archive builders
- `process`: `stdout_of`, a helper command for background workers
- `notifier` (macOS): `deliver` and `click_file`, banners whose click returns to Lumen

## Dependencies

`lumen-common`, `lumen-core`, `serde`, `serde_json`, `thiserror`, `ureq`, `sha2`, `rand`, `ed25519-dalek`, `blake2`, `flate2`.

## Test

```sh
cargo test -p lumen-platform --features test-support
```

## Status

New in 0.1.0. See [docs/architecture/platform-services.md](../../docs/architecture/platform-services.md) and the workspace map in [docs/architecture/crates.md](../../docs/architecture/crates.md).
