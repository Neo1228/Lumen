# Code and documentation style

## Rust

| Item | Rule |
| --- | --- |
| Edition and MSRV | Edition 2024, Rust 1.100 |
| Formatting | `rustfmt.toml` (edition 2024); `cargo fmt --all --check` must pass |
| Safety | `unsafe_code = "forbid"` |
| Errors | `unwrap_used`/`expect_used`/`panic` denied (tests excepted). Libraries use typed `thiserror` errors; the CLI prints user-facing messages |
| Modules | Keep files around 550 lines or less; avoid exceeding 700. Large concerns use a directory module with a `mod.rs` facade |
| Public surface | Prefer `pub(crate)`/`pub(super)`; expose only what other crates use |
| Lints | `[workspace.lints]` plus crate-level `#![warn(...)]`; keep 0 warnings |
| Dependencies | Do not add new dependencies. Shrinking an existing dependency's features requires measurement |
| Comments | State responsibility and invariants in module headers; inline comments only where the reason is not obvious |
| Naming | Product, types, constants: `Lumen`/`lumen_*`. Data and certificate domains: `lumen` |

### State and view

- `State` fields are private. The view uses `reads.rs` views, single-fact getters, and intent methods.
- The view never assigns state. Add an intent method for every new mutation.

### Jobs and background work

- Use `State::spawn_task` (max 16) or `lumen_core::jobs::Job` for blocking work.
- Register every new poller or worker field as a slot in `JOBS` (`crates/lumen-state/src/tick/jobs.rs`). The registration test catches omissions.
- Shut down with `Drop`, `join_within`, or process-tree kill; never block the UI thread.
- Behavioral status texts (`Ready`, `Indexing…`, `Working… <label>`) live in `lumen-state/src/status.rs`. Do not compare string literals elsewhere.

### Localisation

- User-facing text lives in the catalog, keyed by a stable id with English as the source and a translation for every locale. The ids that existed before the per-owner layout are in the frozen `crates/lumen-state/src/i18n/catalog.rs`; a new message goes into `crates/lumen-state/src/i18n/parts/<owner>.rs` (see `docs/development/parallel-work.md`). Never add a new raw English sentence to a localized view module.
- View code calls `crate::view::i18n::tr(id)`, `tr_args(id, &[...])` or `tr_count(id, n)`; `view()` sets the frame language once from the state, so modules do not pass it around. State code passes its resolved language (`self.lang()`) to `lumen_state::i18n::text`/`text_args`.
- Use `{name}` arguments and `{count, plural, one {…} other {…}}` blocks; `#` is the formatted count. Never split a sentence around a count or a name with `format!`.
- Formatting helpers in the same module cover numbers, dates, clock times and relative times; do not hand-format those values with English words.
- The catalog test rejects a missing Korean translation, unsorted ids and argument mismatches between source and translation. The view lint test rejects new raw user-facing literals and unknown catalog ids in migrated modules.
- To add a language, extend `Language`, add its column to `Message`, and fill every catalog entry; the tests then require completeness for the new language.
- The Settings page keeps its compact English-to-Korean table in `apps/lumen/src/view/settings/i18n.rs`; new settings rows may also use the catalog.

### Paths and files

- Use `lumen_core::paths` constants and per-store module constants for file names.
- Use `lumen_core::fsutil` (`write_atomic`, `write_private`, `write_private_with`, `ensure_private_dir`, `preserve_corrupt`) for durable user data.
- Bound every read: external input, files, HTTP responses, and child-process output.
- Use `lumen_common::proc` (re-exported as `lumen_core::proc`) for process helpers.
- Use `lumen_core::branch::BranchName` for branch-name validation.

### Performance

- Prefer incremental updates, caches, and virtualization on hot paths. Do not scan the whole buffer on every keystroke.
- Give undo history and every cache step or byte bounds.
- Decide allocation and loop changes from measurement (benchmarks, allocation probe), not intuition.
- Keep dev dependency optimization (`opt-level = 2`) and release `lto = "thin"` with `codegen-units = 1`.

### Security

- Path scope checks must handle `..`, symlinks, case, and blocked paths consistently even when lexical.
- Never execute external config, MCP servers, hooks, or plugins without a content-hash trust grant.
- Never print secrets in `Debug`; mask them.
- Network binds use HTTPS with a local CA by default; plain HTTP on a non-loopback address requires explicit opt-in (`--insecure-http`) and a warning.

## Documentation

- Write in concise imperative English, modelled on mature open-source project docs.
- Use tables and Mermaid for structure; keep one fact per row or bullet.
- Preserve exact numbers, paths, identifiers, and error strings.
- Put Mermaid diagrams in `docs/diagrams` and architecture docs; do not commit binary diagram images.
- Verify every fact against code, scripts, or tests. Delete stale design or process logs instead of keeping them.
- Describe Lumen on its own terms. Do not compare it to other products or imply derivation. Neutral mentions of integrated protocols and tools (LSP, DAP, MCP, git, gh, glab, rust-analyzer, lldb-dap, debugpy, Chrome DevTools Protocol, Vim as the emulated editor) are fine.
- Link with repo-relative paths that resolve to real files.
