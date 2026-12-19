# Quality gates

## `scripts/check.sh`

| Mode | Runs |
| --- | --- |
| Default | `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, nextest (falls back to `cargo test`), `cargo test --workspace --doc`, `cargo machete`, `cargo deny` |
| `--quick` | Format and clippy |
| `--gate` | Default plus `scripts/regression_gate.sh check` against `tests/pixel-gate-baseline.txt` |
| `--doc` | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` only |
| `--flaky [N]` | Run the whole suite N times (default 20) under the `flaky-hunt` nextest profile |

Environment variables:

| Variable | Default | Effect |
| --- | --- | --- |
| `LOCKED=1` | 0 | Add `--locked` (CI) |
| `OFFLINE=1` | 1 when `.local/toolchain` exists | Add `--offline` |
| `NEXTEST_PROFILE` | `ci` when `$CI` is set, else `default` | nextest profile |
| `GATE_BASELINE` | `tests/pixel-gate-baseline.txt` | Pixel gate baseline |
| `CARGO` | `.local/toolchain/bin/cargo` or `PATH` | Cargo binary |

Offline, `cargo deny` checks licenses, bans, and sources only (advisories need the network). Without nextest, the script falls back to `cargo test` and says so.

## CI (`.github/workflows/ci.yml`)

| Job | Runner | Contents |
| --- | --- | --- |
| `fmt` | Ubuntu | `cargo fmt --all --check` |
| `clippy` | Ubuntu | Install Linux system packages, then `cargo clippy --locked --workspace --all-targets -- -D warnings` |
| `nextest` | macOS + Ubuntu matrix | `cargo nextest run --locked --workspace --profile ci --no-fail-fast`, `cargo test --doc`, upload JUnit artifact |
| `smoke` | macOS, Ubuntu, Windows matrix | Build `lumen`, run `--version` and `--help`; Linux also captures one headless scene (`--scene home --snap ...`) under `xvfb-run` when available (Mesa Vulkan drivers provide the software adapter) |
| `doc` | Ubuntu | `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` |
| `machete` | Ubuntu | `cargo machete` |
| `deny` | Ubuntu | `EmbarkStudios/cargo-deny-action` |
| `flaky-hunt` | Ubuntu, nightly schedule and manual | `LOCKED=1 OFFLINE=0 scripts/check.sh --flaky 15` |
| `pixel-gate` | macOS, every push and pull request | `scripts/regression_gate.sh check-structure tests/pixel-gate-structure-baseline.txt`; uploads `target/pixel-gate/` (rendered tree outputs and `mismatches.txt`) on failure. Not a required check yet |
| `real-tools` | macOS, manual opt-in | `scripts/real-tools.sh` |

- Global env: `CARGO_INCREMENTAL=0`, `RUSTFLAGS=-D warnings`.
- Linux system packages: `libssl-dev`, `pkg-config`, `libx11-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libxcb1-dev`, `libasound2-dev`; the `smoke` job also installs `xvfb`, `mesa-vulkan-drivers` and `libvulkan1` so the headless renderer finds a software Vulkan adapter. CI does not verify the interactive Linux host.
- The pixel gate renders every scene in `crates/lumen-state/src/scenes.rs` in parallel (`GATE_JOBS`, default 4) with a per-scene timeout (`GATE_SCENE_TIMEOUT`, default 60 s) and compares hashes against the committed baseline. Each scene runs with `LUMEN_FONTS=bundled` and a temporary `HOME`, so the hashes do not depend on the machine's fonts or home folder. CI runs `check-structure` against `tests/pixel-gate-structure-baseline.txt`; pixel hashes in `tests/pixel-gate-baseline.txt` are verified locally on Apple silicon because PNG output varies by a few ±1 channel pixels across GPUs. It needs a GPU adapter, so it runs only on the macOS job; it is not a required branch-protection check until the baseline survives a full round of pull requests.
- The release workflow (`.github/workflows/release.yml`) runs on `v*` tag pushes: macOS universal app zip and DMG, Linux tar.gz and desktop entry, Windows zip, `SHA256SUMS`, and release attachment. Manual dispatches upload the same artifacts without publishing a release.

## Workspace lints

From `[workspace.lints]` in `Cargo.toml`.

| Kind | Rules |
| --- | --- |
| Rust | `unsafe_code = "forbid"`, `unused_lifetimes`, `redundant_lifetimes`, `unit_bindings`, `unused_macro_rules`, `unexpected_cfgs` warn |
| Clippy deny | `unwrap_used`, `expect_used`, `panic` = deny |
| Clippy warn | `dbg_macro`, `todo`, `unimplemented`, `mem_forget`, `empty_drop`, `rc_mutex`, `large_stack_arrays`, `lossy_float_literal`, `pathbuf_init_then_push`, `verbose_file_reads`, `semicolon_inside_block`, `inefficient_to_string`, `flat_map_option`, `unused_async`, `fn_params_excessive_bools` |

Framework crates and several Lumen crates enable additional lints: `unreachable_pub`, `unused_qualifications`, `rust_2018_idioms`, `clippy::print_stdout`, `missing_debug_implementations`, `redundant_imports`, `too_many_lines`, `map_err_ignore`, `allow_attributes_without_reason`, `must_use_candidate`, `return_self_not_must_use`.

- `clippy.toml`: tests may use `unwrap`/`expect`/`panic`/`dbg`; `msrv = "1.100"`.
- `rustfmt.toml`: `edition = "2024"`.
- `lumen-cli` leaves `print_stdout` off because stdout is its output. `apps/lumen` allows it only for `--help` in `main`, with a reason.
- Keep clippy at 0 warnings, `cargo fmt --check` clean, `cargo machete` clean, `cargo deny` passing licenses/bans/sources/advisories, and rustdoc at 0 warnings.

## Dependency policy

`deny.toml`.

| Item | Policy |
| --- | --- |
| Allowed licenses | MIT, MIT-0, Apache-2.0 (with LLVM exception), BSD-2/3, ISC, Zlib, BSL-1.0, Unicode-3.0, CC0-1.0, CDLA-Permissive-2.0. Workspace crates are `publish = false` |
| Bans | Duplicate versions warn (upstream-forced duplicates allowed); `allow-git` for the pinned `glyphon` revision |
| Advisories | `yanked = "deny"` |
| Sources | crates.io only. `glyphon` is pinned to git revision `8c1c2abd` |

- Do not add new dependencies. Shrinking existing dependency features (such as `arboard` default features off) is allowed after measurement.
- Pin `glyphon` to the revision supporting wgpu 31 and return to the registry when the next release ships.
- Current key versions: `wgpu` 31.0.1, `tiny-skia` 0.12.0, `winit` 0.30.12, `ureq` 3.6.0 (native-tls, json, gzip), `arboard` 3.7.0 (text only).

## Release profile

- `[profile.dev]`: `debug = "line-tables-only"`.
- `[profile.dev.package."*"]`: `opt-level = 2`, `debug = false` — speeds dependency runtime while keeping first-party rebuilds fast.
- `[profile.release]`: `lto = "thin"`, `codegen-units = 1`. No `panic = "abort"` (worker jobs rely on unwinding).
- Release profile: about +6% build time, about 23% smaller binary, no runtime change.

## Change rules

- No `unsafe`, no new dependencies.
- Run `cargo check --offline --workspace --all-targets` after code changes.
- Pair behavior changes with tests; prefer a failing test before a bug fix.
- An intentional pixel change requires re-recording `tests/pixel-gate-baseline.txt` with `scripts/regression_gate.sh record tests/pixel-gate-baseline.txt` and `tests/pixel-gate-structure-baseline.txt` with `scripts/regression_gate.sh record-structure tests/pixel-gate-structure-baseline.txt`.
- Do not compare Lumen to other products in docs, comments, or identifiers.
- Module boundaries, job slots, path constants, and status strings follow [style.md](style.md).
