# Contributing to Lumen

Thanks for helping improve Lumen. This page takes you from a clone to a merged pull request.

## Ways to help

- **Report a bug** with the [bug report form](https://github.com/Neo1228/Lumen/issues/new?template=bug_report.yml).
- **Propose a change** with the [feature request form](https://github.com/Neo1228/Lumen/issues/new?template=feature_request.yml). Please discuss large changes before writing them.
- **Ask a question** in [Discussions](https://github.com/Neo1228/Lumen/discussions).
- **Report a vulnerability** privately, as described in [SECURITY.md](SECURITY.md). Do not open a public issue.

## Set up

You need Rust 1.100.1 (pinned in `rust-toolchain.toml`). `cargo-nextest` 0.9.131 or newer runs the tests; `cargo-machete` and `cargo-deny` are used by CI. On Linux, install the [system packages](docs/getting-started/install.md#requirements) first.

```sh
git clone https://github.com/Neo1228/Lumen.git
cd Lumen
cargo run -p lumen
```

Lumen is developed on macOS. CI tests Linux and macOS and compile-checks Windows ([platform support](docs/development/platforms.md)). For a faster cold build, `cargo build -p lumen --no-default-features` leaves out `lumen remote`.

## Find your way

Read the [architecture overview](docs/architecture/README.md), then the [crate layout](docs/architecture/crates.md). Each crate has its own `README.md`.

## Test

```sh
scripts/check.sh --quick    # format and clippy
scripts/check.sh            # format, clippy, tests, doctests, unused dependencies, licenses
scripts/check.sh --doc      # rustdoc with warnings denied
scripts/check_docs.sh       # links, docs index, crate READMEs, ownership table
cargo nextest run -p lumen-state   # one crate
```

For UI changes, record a pixel baseline on a clean `main` with `scripts/regression_gate.sh record tests/pixel-gate-baseline.txt`, then run `scripts/check.sh --gate` on your branch. The baseline depends on your machine and is not committed. More in [Testing](docs/development/testing.md).

## Change rules

- `unsafe_code` is forbidden. Clippy denies `unwrap`, `expect` and `panic` outside tests.
- Do not add dependencies.
- Behaviour changes need tests. Prefer a failing test before a bug fix.
- Pixel changes must be intentional. Include before and after screenshots.
- The view reads state and calls intent methods; it never mutates fields.
- Register background jobs in the job registry; never block the UI thread.
- User-facing text goes through the translation catalog.
- For user-visible changes, update the docs and add a line under **Unreleased** in [CHANGELOG.md](CHANGELOG.md).
- UI uses [design tokens](docs/development/design-tokens.md) and shared widgets.
- If a failure repeats, record it in the [retrospective](docs/development/retrospective.md) and add a guard.
- Keep files focused (under about 550 lines) and write docs in plain, concise English.

## Send a pull request

1. Branch from `main` with a name such as `fix/ime-first-key` or `docs/install`.
2. Keep one topic per pull request.
3. Use Conventional Commit subjects: `type(scope): summary`, imperative, at most 72 characters.
4. Fill in the pull request template. Say what you verified and what you did not.
5. The required checks are `fmt`, `clippy`, `deps` and `nextest`. Resolve review threads before merging.

Pull requests are merged with a merge commit or a rebase, so keep each commit coherent. You may use AI tools; you are responsible for the change and must understand and test it.

## License

By contributing you agree that your work is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
