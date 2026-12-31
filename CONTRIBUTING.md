# Contributing to Lumen

Thanks for helping improve Lumen. This page takes you from a clone to a merged pull request.

## Ways to help

- **Report a bug** with the [bug report form](https://github.com/Neo1228/Lumen/issues/new?template=bug_report.yml).
- **Propose a change** with the [feature request form](https://github.com/Neo1228/Lumen/issues/new?template=feature_request.yml). Please discuss large changes before writing them.
- **Ask a question** in [Discussions](https://github.com/Neo1228/Lumen/discussions).
- **Report a vulnerability** privately, as described in [SECURITY.md](SECURITY.md). Do not open a public issue.

## Good first issues

A new contribution is easiest from an issue labelled [`good first issue`](https://github.com/Neo1228/Lumen/labels/good%20first%20issue). Comment on it before you start, so two people do not do the same work. [ROADMAP.md](ROADMAP.md) lists larger open areas; agree on the approach in an issue before writing code for one.

An issue gets `good first issue` only when it can be done without knowing the whole codebase: the task and the expected behaviour are written down, the files and tests to change are named, and no design decision is left open.

| Label | Meaning |
| --- | --- |
| `good first issue` | Small, fully described, safe as a first change |
| `help wanted` | Agreed task that the maintainer would welcome a pull request for |
| `triage` | New and not yet looked at |
| `bug` | Something does not work as documented or expected |
| `enhancement` | New feature or improvement |
| `question` | Needs more information, or is better asked in Discussions |
| `area: agent`, `area: docs`, `area: editor`, `area: git`, `area: platform`, `area: terminal`, `area: ui` | Which part of Lumen it touches |
| `accessibility`, `performance`, `security` | Kind of problem; report vulnerabilities privately (below), not as issues |
| `breaking-change` | Changes public behaviour or a file format |
| `duplicate`, `invalid`, `wontfix` | Why an issue is closed |

## What to expect

Lumen has one maintainer, and there is **no guaranteed response time** for issues, discussions or pull requests. A reply may take weeks. If you have heard nothing after two weeks, one short comment on the thread is welcome. Security reports are the exception: [SECURITY.md](SECURITY.md) says an acknowledgement comes within a few days.

A pull request may be declined even when it is well made, if it does not fit the project. Discussing a larger change first avoids that.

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
scripts/ci/arch_check.sh    # crate dependency rules and the crate graph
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
- User-facing text goes through the translation catalog; see [Internationalization](docs/development/i18n.md).
- For user-visible changes, update the docs and add a fragment `changelog.d/<owner>-<slug>.md` (`section: Added|Changed|Fixed`, then bullets).
- UI uses [design tokens](docs/development/design-tokens.md) and shared widgets.
- If a failure repeats, record it in the [retrospective](docs/development/retrospective.md) and add a guard.
- Keep files focused (under about 550 lines) and write docs in plain, concise English.

## Send a pull request

1. Branch from `main` with a name such as `fix/ime-first-key` or `docs/install`.
2. Keep one topic per pull request.
3. Use Conventional Commit subjects: `type(scope): summary`, imperative, at most 72 characters.
4. Fill in the pull request template. Say what you verified and what you did not.
5. The required checks are `fmt`, `clippy`, `deps`, `nextest` and `windows`. Resolve review threads before merging.

Pull requests are merged with a merge commit or a rebase, so keep each commit coherent. You may use AI tools; you are responsible for the change and must understand and test it.

## License

By contributing you agree that your work is dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
