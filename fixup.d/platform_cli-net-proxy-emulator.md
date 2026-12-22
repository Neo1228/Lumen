# PlatformCli — Cargo edits made in place (please keep)

The shared proxy helper and the emulator CLI needed three manifest changes, made directly so the
workspace builds; they only change feature flags and dependency edges (no new package in `Cargo.lock`):

- `Cargo.toml` — `ureq` gains the `socks-proxy` feature (a flag with no extra dependency in
  ureq 3.6.0) so `socks5://` proxies in Settings work.
- `crates/common/Cargo.toml` — `ureq.workspace = true` (the `net_proxy` module builds a `ureq::Proxy`).
- `crates/lumen-agents/Cargo.toml` — `lumen-common.workspace = true` (its release check uses
  `lumen_common::net_proxy::apply`).

`docs/architecture/crates.md` row for `lumen-common` should list `net_proxy`, and the
`lumen-platform` row `emulator` (simctl/adb control behind `lumen emulator`).
