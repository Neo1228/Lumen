# Contributing to Lumen

Thanks for helping improve Lumen. This guide covers setup, the local loop, quality gates, and pull request expectations.

## Prerequisites

- Rust 1.100.1 (edition 2024), pinned in `rust-toolchain.toml` and `.local/toolchain` in sandboxed checkouts.
- `cargo-nextest` 0.9.131+ for the test suite.
- Optional: `cargo-machete`, `cargo-deny`, `rustfmt`, `clippy`, and `rustdoc`.
- macOS is the verified platform. Linux and Windows are type-checked only; see [Platform support](docs/development/platforms.md).

When using the bundled toolchain:

```sh
export CARGO_HOME="$PWD/.local/cargo"
export PATH="$PWD/.local/cargo/bin:$PWD/.local/toolchain/bin:$PATH"
```

## Build and run

```sh
cargo check --offline --workspace --all-targets
cargo run --offline -p lumen
cargo run --offline -p lumen -- --help
```

Headless tooling:

```sh
cargo run --offline -p lumen -- --snap out.png --scene home --size 1568x1005 --scale 2
cargo run --offline -p lumen -- --tree tree.txt --scene settings
cargo run --offline -p lumen -- --a11y --scene home
```

The `ssh` feature is on by default. For a faster cold inner loop:

```sh
cargo build --offline -p lumen --no-default-features
```

This disables `lumen remote`; release and CI builds keep the default.

## Tests and gates

```sh
# Fast: format and clippy
scripts/check.sh --quick

# Full gate: format, clippy, nextest, doctests, machete, deny
scripts/check.sh

# Include the full pixel gate (renders every scene against tests/pixel-gate-baseline.txt)
scripts/check.sh --gate

# Deny rustdoc warnings
scripts/check.sh --doc

# Flake hunt
scripts/check.sh --flaky 20
```

Individual suites:

```sh
cargo nextest run --offline --workspace
cargo nextest run --offline -p lumen-state
cargo test --offline -p lumen-editor --lib vim
cargo test --offline --workspace --doc
```

Opt-in real-tool tests (rust-analyzer, lldb-dap, debugpy, Chrome, vim/less/top):

```sh
scripts/real-tools.sh
```

CI runs four required checks on every pull request: `fmt`, `clippy` (also rustdoc with warnings denied and `scripts/check_docs.sh`), `deps` (`cargo machete` and `cargo deny`), and `nextest` on Linux. Documentation-only changes skip the Rust jobs. macOS tests and release budgets run on pushes to `main`, and the flaky hunt and the opt-in real-tool suite run on manual dispatch, in `.github/workflows/extended.yml`; the pixel gate (`scripts/regression_gate.sh`) and runtime end-to-end checks (`scripts/e2e/`) are local.

See [Testing](docs/development/testing.md) for the test strategy and [Quality gates](docs/development/quality-gates.md) for CI details.

## Change rules

- **No `unsafe`.** `unsafe_code = "forbid"` is enforced workspace-wide.
- **No new dependencies.** Shrinking features of an existing dependency is fine after measurement.
- **No warnings.** `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo machete`, and `cargo deny` must pass.
- **Behavior changes need tests.** Prefer a failing test before a bug fix.
- **Pixel changes are intentional.** Confirm the diff, then re-record with `scripts/regression_gate.sh record tests/pixel-gate-baseline.txt`. The pixel gate is local and its baseline is not committed; record it on a clean `main` before your change.
- **Jobs register in one place.** Add a `JobSlot` in `crates/lumen-state/src/tick/jobs.rs`; the registration test will tell you if a worker field or poller is missing.
- **Keep the state boundary.** The view reads through borrowed views, getters, and intent methods; it never mutates fields.
- **Keep files focused.** Prefer under 550 lines; split large concerns into directory modules with a `mod.rs` facade.

## Branches and pull requests

Work happens on short-lived branches named `type/short-topic` (`feat/search-panel`, `fix/ime-first-key`, `docs/install`). `main` only changes through pull requests. See [Repository workflow](docs/development/repository-workflow.md).

1. Keep each PR scoped to one change. Separate refactors from behavior changes where possible.
2. Describe what changed and why. Link the issue when there is one.
3. Run `scripts/check.sh` (and `--gate` for view changes) before requesting review. PR CI requires `fmt`, `clippy`, `deps`, and `nextest`.
4. Add or update docs under `docs/` when behavior, configuration, formats, or architecture changes.
5. Do not mention other products as a model or imply derivation. Describe Lumen on its own terms.

Commit subjects follow the conventional form `type(scope): summary` (imperative, under 72 characters).

Keep commits small: one logical step per commit (one module, one test file, one doc page). A pull request of 20 small commits reads better than one of 3 large ones. PRs are merged with a merge commit or a rebase so the individual commits stay in `main`; GitHub cannot rebase-merge a pull request with more than about 100 commits, so large pull requests use a merge commit.

## Code and documentation style

Read [Development style](docs/development/style.md). Highlights:

- Typed errors in libraries; no `unwrap`, `expect`, or `panic` outside tests.
- Bound every file, HTTP, and process read; use `lumen_core::fsutil` for durable writes.
- Use shared constants for paths, status texts, and layout geometry.
- Mermaid diagrams live in Markdown under `docs/diagrams`; do not commit binary diagrams.
- English, concise, imperative documentation with verified facts.

## Architecture

Start with [Architecture](docs/architecture/README.md) and [Crate layout](docs/architecture/crates.md). Diagrams are in [docs/diagrams](docs/diagrams/README.md).

## Security

Do not open a public issue for a vulnerability. Follow [SECURITY.md](SECURITY.md).

## License

By contributing, you agree your contributions are licensed under the same terms as the repository. Lumen is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option.
