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

## Design-token and accessibility guards

`scripts/ci/token_guard.sh` (run by `scripts/ci/ui_guards.sh --static`) fails when a raw colour,
number literal or raw button count rises above `apps/lumen/src/view/tests/token_ratchet.txt`.
`view/tests/a11y_tree.rs` walks rendered scenes and fails on an unnamed control or a focusable
node without a role. See [design-tokens.md](design-tokens.md).

## CI

Three workflows. Pull request CI is Linux-only and targets under 12 minutes wall time.

### Pull request gate (`.github/workflows/ci.yml`)

Triggers: `pull_request`, push to `main` (seeds the build caches), `merge_group`, `workflow_dispatch`. Concurrency cancels superseded runs on the same pull request.

| Job | Runner | Timeout | Contents |
| --- | --- | --- | --- |
| `changes` | Ubuntu | 3 min | `scripts/ci/changed-paths.sh` classifies the diff as code or documentation-only |
| `fmt` | Ubuntu | 5 min | `cargo fmt --all --check` |
| `clippy` | Ubuntu | 25 min | `scripts/check_docs.sh`; Linux system packages; `cargo clippy --locked --workspace --all-targets -- -D warnings`; `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps`. One job so the build cache is shared |
| `deps` | Ubuntu | 10 min | `cargo machete` and `cargo deny check` installed with `taiki-e/install-action`. No compilation |
| `nextest` | Ubuntu | 30 min | Linux system packages; `cargo nextest run --locked --workspace --profile ci --no-fail-fast` without the `fit_*` sweeps (report-only outside macOS); `cargo test --locked --workspace --doc`; JUnit artifact (7-day retention) |
| `check-windows` | Windows | 30 min | `cargo check --locked --workspace --all-targets`; not a required check |

- **Required checks** for the `main` ruleset: `fmt`, `clippy`, `deps`, `nextest`. These four names are the job ids; keep them stable. The old checks `doc`, `docs-links`, `machete`, `deny`, `nextest (macos-latest)` and `nextest (ubuntu-latest)` are replaced.
- **Path filter:** documentation-only changes (files under `docs/`, `*.md`, `LICENSE*`, `.github/ISSUE_TEMPLATE/*`) run only `fmt` and the link-check step of `clippy`; the Rust compile steps, `deps` and `nextest` are skipped. Job-level conditions are used instead of workflow-level `paths` filters so required checks still report on documentation-only PRs.
- **Toolchain:** pinned to Rust 1.100.1 in `rust-toolchain.toml`; workflows use `dtolnay/rust-toolchain@1.100.1`.
- **Cache:** `Swatinem/rust-cache@v2` with a shared key per job kind. Only runs on `main` save (pull requests restore from `main`), which keeps the repository under the 10 GB cache limit. Every Cargo command uses `--locked`; `scripts/real-tools.sh` runs under `LOCKED=1` in the extended workflow.
- **Global env:** `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, `RUSTFLAGS=-D warnings`.
- **Linux system packages:** `libssl-dev`, `pkg-config`, `libx11-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libxcb1-dev`, `libasound2-dev`.
- sccache and alternate linkers (mold/lld) are not used: on `ubuntu-latest` the shared Cargo cache and ~1-minute check build make them unnecessary complexity.
- **Measured** on `ci/slim-dry-run` (2026-12-19, `workflow_dispatch`, Linux): cold cache 9m10s wall (`nextest` 8m50s), warm cache 3m41s wall (`nextest` 3m05s, `clippy` 57s, `deps` 21s, `fmt` 19s).

### Extended checks (`.github/workflows/extended.yml`)

| Trigger | Jobs |
| --- | --- |
| Push to `main` (not documentation-only), manual dispatch | `nextest-macos` (macOS nextest, 3 `slice` shards); `perf-macos` (release build, `scripts/ci/perf_budget.py`) |
| Manual dispatch with `flaky_hunt=true` | `flaky-hunt` |
| Manual dispatch with `real_tools=true` | `real-tools` on macOS: `scripts/real-tools.sh` with rust-analyzer and LLVM tools |

### Release (`.github/workflows/release.yml`)

Runs only on `v*` tag pushes and manual dispatch; it never runs on pull requests. Manual dispatch defaults to `dry_run=true` and uploads artifacts and `SHA256SUMS` without publishing a release. A tag push builds macOS universal zip/DMG, Linux tar.gz/deb/AppImage and Windows zip, checksums them, and creates or updates the GitHub release. Build jobs have read-only permissions; the release job has `contents: write`. Artifact retention is 7 days.

### Removed CI jobs

| Removed | Reason |
| --- | --- |
| Separate `doc`, `docs-links`, `machete`, `deny` jobs | Folded into `clippy` and `deps` to share the build and reduce runner startups |
| `nextest (macos-latest)`, `smoke (macos-latest)`, `smoke (windows-latest)` in PR CI | Platform coverage moved to `extended.yml`; macOS nextest took 7-9 minutes and failed on hosted-runner timing flakes |
| `smoke` (Ubuntu, macOS, Windows) | `nextest` and `perf-macos` launch the binary; `check-windows` covers Windows compile errors; `release.yml` launches each packaged build |
| `perf-budgets` (Linux debug build) | Duplicated `perf-macos`, which enforces the budgets on a release build |
| Nightly `flaky-hunt` schedule | 60 runner-minutes a night; run it by manual dispatch |
| macOS doctests | Same doctests run in `nextest` on Ubuntu |
| `pixel-gate` (macOS structure gate) | Hosted macOS renders were not deterministic (`settings-git`, `settings-repository` matched only on retry); baselines are recorded locally on Apple silicon. `scripts/regression_gate.sh` remains the pixel check |
| `linux scenes (xvfb + lavapipe)` | Needed a manually re-recorded Linux baseline for documentation scenes and duplicated `pixel-gate`; removed in favour of local `scripts/regression_gate.sh` |
| `e2e` matrix (Linux/macOS/Windows) | Flaky on hosted runners (window/accessibility/TCC failures), 10+ minutes per host, never required. `scripts/e2e/` remains for local runs |
| `flaky-hunt`, `real-tools` in the PR workflow | Manual dispatch in `extended.yml` |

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
| Allowed licenses | MIT, MIT-0, Apache-2.0 (with LLVM exception), BSD-2/3, ISC, Zlib, BSL-1.0, Unicode-3.0, CC0-1.0, CDLA-Permissive-2.0. Workspace crates are `publish = false` and inherit `license = "MIT OR Apache-2.0"` from `[workspace.package]` |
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
