<p align="left">
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/lumen-mark-dark.svg"><img src="assets/lumen-mark.svg" width="48" height="48" alt="Lumen mark"></picture>
</p>

# Lumen

**A native GPU coding-agent workspace written in Rust.**

Lumen is a desktop workspace built on its own retained UI framework and renderer. It brings agent chat, parallel sessions, file browsing and editing, terminal panes, Git, LSP and DAP tooling, a workspace browser, forge integrations, plugins, hooks, MCP, and a local companion app into one application. The same state runtime runs headlessly for PNG snapshots, accessibility trees, and input scripts.

[![CI](https://github.com/Neo1228/Lumen/actions/workflows/ci.yml/badge.svg)](https://github.com/Neo1228/Lumen/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg)](#current-scope)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success.svg)](#development)
[![Docs](https://img.shields.io/badge/docs-index-blue.svg)](docs/README.md)

![Lumen workspace](docs/screenshots/home.png)

## Features

- **Agent chat**
  - Streaming replies, thought and tool timelines, Markdown and code blocks, diff approval cards with per-file and per-hunk decisions, changed-file checkpoints with restore, stop and retry
  - Queued prompt cards above the composer (send now, edit, reorder, remove), `@` file mentions with fuzzy ranking, and a full-size image lightbox for staged and sent images
  - Plan, Build, and Full harness modes with `ask`, `auto`, and `deny` tool approval policies
  - Parallel `scout`, `reviewer`, `worker`, and `tester` subagents
  - Providers: OpenGateway, Lumen Native, direct Anthropic and Gemini APIs, Codex CLI, Claude Code CLI, and Ollama
  - Named account profiles with a switcher in Settings and the model picker (`/account`)
  - Image attachments, `web_fetch` with a strict SSRF policy, todo plans, context budgeting with automatic and manual compaction, exact or `o200k_base`/`cl100k_base` token counting, and a composer context indicator
  - Composer prompt history (`↑` / `↓`), chat find, and a File/Edit/View/Go/Window/Help menu bar (native on macOS, in the window elsewhere)
- **Voice dictation**
  - Composer microphone toggle and hold-to-talk (`Ctrl+Space`, rebindable), local Whisper or OpenAI-compatible endpoint transcription, live partial transcripts, silence auto-stop, and a detected-backend status card
- **Dialogs and window shell**
  - Full-window Settings with grouped navigation and search, a keyboard shortcut sheet (`Mod+/`), What's new, update details, workspace-trust review, rename/remove confirmations that start on Cancel, session export, notification setup, large-paste review, and a feature gallery
  - Workspace-first sidebar with icon rail, Onboarding checklist, Agents section and worktree cards; window translucency on macOS, Windows 11 (Mica), KDE Wayland and KWin/X11
- **Sessions, insights, and workspaces**
  - Tab and dock layouts, session fork (`/fork`), rewind (`/rewind`), Markdown export (`/export`), and searchable session history (`/history`)
  - Usage and cost dashboard (`/stats`) with CSV export, artifacts (`/artifacts`), and skills and commands (`/skills`)
  - Git worktree workspaces with a workspace board (`/worktree board`), issue/PR-linked creation, repository settings in `.lumen/repo.json`, sleep/archive, cleanup dialog, and listening-ports panel
  - Multi-repository project groups (`/projects`)
- **Files, editor, and search**
  - Lazy file tree, file viewer, animated PNG/APNG, GIF and WebP previews with ICC colour conversion and EXIF orientation, a toolbar (Fit, 1:1, zoom, rotate, checkerboard, copy, play/pause, frame stepping), binary hex preview, secret-path blocking
  - Multi-buffer editor tabs, split editor, multi-cursor editing, breadcrumbs, Go to Symbol, in-place editing with conflict detection, Vim mode, formatters, and LSP formatting
  - JSON, CSV, and TSV table views and Markdown preview
  - Workspace search panel with regex, include/exclude globs, replace preview, and undo
  - Quick Open (`Cmd/Ctrl+P`), Jump (`Cmd/Ctrl+J`), and command palette (`Cmd/Ctrl+K`)
- **Terminal, Git, and forges**
  - PTY terminals with independent split panes, tabs, scrollback, search, selection copy, OSC 133 prompt marks and exit badges, and six colour schemes
  - Source Control panel with Changes, History (commit lane graph and commit pages), Stashes and Branches views, multi-select bulk actions, undo last commit, rebase and pull-request dialog; diff viewer, merge-conflict resolution, review notes, and branch recovery cards
  - GitHub (`gh`), GitLab (`glab`), Linear, and Jira integrations
- **Language tooling and debugging**
  - Bundled language-server discovery, diagnostics, definition, references, symbols, code actions, signatures, and rename
  - DAP adapters (`lldb-dap`, `codelldb`, `debugpy`, `dlv`, Node), breakpoints, stack, variables, and evaluation
  - `cargo check` diagnostics (`/diagnostics`)
- **Browser, notes, notifications, and extensions**
  - Live Chrome DevTools Protocol browser panel with streaming frames, input forwarding, logs, downloads, and Design Mode annotations
  - Markdown notes under `.lumen/notes` with a side-by-side preview
  - `lumen-plugin.json` plugins, `.lumen/hooks.json` lifecycle hooks, and MCP stdio/HTTP servers with resources and prompts
  - Notifications and inbox: in-app toasts, native banners, per-event sounds, do-not-disturb, quiet hours, and workspace mute
  - Custom JSON colour themes with live reload, terminal colour-scheme import, 11 UI languages (English, Korean, Chinese, Traditional Chinese, Japanese, Spanish, French, Portuguese, Russian, Turkish and German), and Reduce Motion support
  - Scheduled automations with 5-field cron and run history
- **Remote and companion**
  - `lumen remote` SSH REPL and `--stdio` protocol, `lumen companion` PWA, and `lumen serve` headless daemon; Tailscale `serve`/`cert` integration, `_lumen._tcp` mDNS discovery, and SSH remote workspaces in Settings → Remote hosts
  - Scriptable CLI (`status`, `sessions`, `ask`, `worktree`, `session send`, `file open`) with shell completions

## Screens

| Workspace | Chat and subagents |
| --- | --- |
| ![Workspace](docs/screenshots/home.png) | ![Chat and subagents](docs/screenshots/chat.png) |

| Diff approval | Editor tabs |
| --- | --- |
| ![Diff approval](docs/screenshots/approval-diff.png) | ![Editor tabs](docs/screenshots/editor-tabs.png) |

| Terminal | Settings |
| --- | --- |
| ![Terminal](docs/screenshots/terminal.png) | ![Settings](docs/screenshots/settings.png) |

| Usage and cost | Workspace board |
| --- | --- |
| ![Usage and cost](docs/screenshots/stats.png) | ![Workspace board](docs/screenshots/board.png) |

| Live browser | |
| --- | --- |
| ![Live browser](docs/screenshots/browser-live.png) | |

The screenshots are rendered at 2x from deterministic scenes with `scripts/screenshots.sh`.

## Quick start

### Requirements

- Rust `1.100` or newer, edition 2024
- macOS, Linux or Windows desktop (interactive verification target: macOS; CI builds Linux and Windows)
- Optional tools: `git`, `rg` (ripgrep speeds workspace search; a built-in fallback walker is used when absent), `gh` or `glab`, language servers, debug adapters, Chrome or Chromium

### Run

Check out the repository into a local directory, then run:

```sh
cd lumen
cargo run -p lumen
```

On first launch Lumen creates its data directory and opens onboarding: provider check, project folder, and approval policy. See [First run and onboarding](docs/getting-started/first-run.md) for the full flow.

### Provider setup

```sh
export OPENGATEWAY_API_KEY="..."
cargo run -p lumen
```

Alternatively, point `LUMEN_PROVIDER_CONFIG` at a JSON file with `base_url`, `api_keys`, and `models`. See [Environment variables](docs/reference/environment.md) and [Configuration and data directories](docs/getting-started/configuration.md) for precedence and defaults.

### Headless snapshots and CLI

```sh
cargo run -p lumen -- --snap out.png --size 1568x1005 --scale 2
cargo run -p lumen -- --scene home --a11y
cargo run -p lumen -- status --json
cargo run -p lumen -- sessions --json
cargo run -p lumen -- ask --workspace /path/to/repo --new --json "summarize this repository"
```

Running `lumen` without arguments opens the desktop window. Subcommands, exit codes, and JSON output are documented in the [CLI reference](docs/reference/cli.md).

## Architecture summary

The workspace has 27 members with strictly downward dependencies.

| Crate | Responsibility |
| --- | --- |
| `lumen-framework`, `lumen-ui`, `lumen-render`, `lumen-input` | Keyed element tree, layout and springs, wgpu renderer, input and clipboard contracts, window and headless host |
| `lumen-provider` | Multi-provider transport, SSE/JSONL parsing, Lumen Native tools and path sandbox, MCP client |
| `lumen-agent-*` | Secondary agent runtime (policy, approval, sandbox, traces) and console app |
| `lumen-core` | Text, Markdown, tab, dock, and workbench models; filesystem, process, and Git helpers |
| `lumen-terminal`, `lumen-editor`, `lumen-workspace`, `lumen-integrations`, `lumen-companion` | PTY screen, editor/Vim/LSP/DAP, plugins/hooks/automations/search/projects, forge/browser/keep-awake, PWA/CLI queue |
| `lumen-agents` | Agent CLI catalog (47 launch modes), detection, launch planning, folder trust, failure classification, hibernation |
| `lumen-bots` | Bots: records, memory, items board, rooms, PR watch, webhooks, connectors, cleanup, templates |
| `lumen-platform` | Signed updater, opt-in telemetry, crash reports, local control endpoint (IPC), MCP server mode |
| `lumen-orchestration` | Multi-agent task DAG validation, worktree dispatch, gates, retries, event store, mailbox, HTTP API, MCP surface |
| `lumen-share` | Local-first redacted `.lumenshare` bundles, companion links, gists and S3 upload |
| `lumen-agent-history` | Read-only scanners for external agent CLI session history and usage |
| `lumen-computer` | Desktop computer-use helpers: screenshots, pointer/keyboard, coordinate scaling, policy |
| `lumen-state` | `State` hub: sessions, chat turns, slash commands, tabs and dock, persistence, approvals, job polling |
| `lumen-cli` | Headless entry points: `ask`, `status`, `sessions`, `worktree`, `serve`, `companion`, `remote` |
| `apps/lumen` | Desktop app: `main.rs`, views, theme tokens, icons |
| `apps/agent-console` | Agent platform console app: policy, approvals, cost, run observation |

`lumen-state` has no window or GPU dependency. Only the app links `lumen-framework` and wires host hooks in `main.rs`. `unsafe_code` is forbidden across the workspace, and clippy denies `unwrap_used`, `expect_used`, and `panic`. See the [architecture index](docs/architecture/README.md) for the full design.

## Documentation

- [Documentation index](docs/README.md)
- [Install and build](docs/getting-started/install.md)
- [First run and onboarding](docs/getting-started/first-run.md)
- [Configuration and data directories](docs/getting-started/configuration.md)
- [User guide](docs/guide/agent-chat.md)
- [CLI](docs/reference/cli.md) · [Slash commands](docs/reference/slash-commands.md) · [Shortcuts](docs/reference/shortcuts.md) · [Environment variables](docs/reference/environment.md) · [File formats](docs/reference/file-formats.md) · [Settings keys](docs/reference/settings.md)
- [Architecture](docs/architecture/README.md)

## Development

```sh
cargo test --workspace
scripts/check.sh --quick          # fmt + clippy -D warnings
scripts/check.sh                  # fmt, clippy, nextest, doctest, machete, deny
scripts/regression_gate.sh check  # local pixel gate (record your own baseline first; not committed)
scripts/screenshots.sh            # 2x documentation screenshots into docs/screenshots
scripts/capture.sh                # 2x QA captures
scripts/check_docs.sh             # links, forbidden names, crate READMEs
```

- Run `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings` exactly as CI does.
- Compare UI and pixel changes against the `scripts/regression_gate.sh` baseline.
- Add unit or integration tests with new behavior and keep `scripts/check_docs.sh` green.
- When the project-local toolchain (`.local/`) exists, `scripts/check.sh` builds offline by default.

## Security defaults

- New profiles start with the `ask` approval policy. Build-mode mutating tools wait for a per-call decision in an approval card.
- Workspace `.lumen/hooks.json` and `.lumen/mcp.json` do not run until content-hash trust is granted with `/hooks trust` or `/mcp trust`.
- The file viewer, editor, and agent tools block `.env`, `.git`, `.ssh`, key files, and credential files.
- `lumen remote`, `lumen companion`, and `lumen serve` bind to loopback by default. Plain HTTP on a non-loopback address is refused without an explicit flag.
- Telemetry and crash reporting are local-first and opt-in. Nothing is sent until you opt in; if an upload endpoint is configured, opted-in events/reports may be sent to it. Telemetry lives under `telemetry/` (`events.jsonl`, `outbox.jsonl`, `settings.json`), crash reports under `crashes/` (`reports.json`, `breadcrumbs.json`, up to 5 redacted reports) with `crashes/settings.json` for the optional endpoint; `crash.json` is the local panic record.

## Current scope

- The verified interactive target is macOS. CI tests macOS and Linux and compile-checks Windows; the release workflow builds and verifies the Windows archive; interactive Windows support is not yet verified.
- Desktop terminal sessions do not survive app exit. Restored terminal tabs show as `restored-stopped`.
- LSP covers diagnostics, definition, references, symbols, formatting, and rename; DAP covers breakpoints, stack, variables, and evaluation. Advanced debug visualizations and large multi-root editing remain outside scope.
- Cloud sync, hosted review webhooks, and native mobile shells are not implemented.

## Contributing

- See [CONTRIBUTING.md](CONTRIBUTING.md) for contribution steps, [SECURITY.md](SECURITY.md) for vulnerability reports, and [CHANGELOG.md](CHANGELOG.md) for release history.
- Run `scripts/check_docs.sh` and `scripts/check.sh --quick` before opening a pull request.

## License

Lumen is dual-licensed under either of

- [Apache License, Version 2.0](LICENSE-APACHE)
- [MIT license](LICENSE-MIT)

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Lumen by you, as defined in the Apache-2.0 license, is dual-licensed as above, without any additional terms or conditions.

Bundled fonts keep their own licenses under `assets/fonts/` (`Geist-OFL.txt` (covers Regular, Medium, SemiBold, Bold; Medium and SemiBold are static instances of the Geist variable font), `JetBrainsMono-OFL.txt`, `Pretendard-LICENSE.txt`).
