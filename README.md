<p align="left">
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/lumen-mark-dark.svg"><img src="assets/lumen-mark.svg" width="48" height="48" alt="Lumen mark"></picture>
</p>

# Lumen

**A native GPU coding-agent workspace written in Rust.**

Lumen is a desktop workspace built on its own retained UI framework and renderer. It brings agent chat, parallel sessions, file browsing and editing, terminal panes, Git, LSP and DAP tooling, a workspace browser, forge integrations, plugins, hooks, MCP, and a local companion app into one application. The same state runtime runs headlessly for PNG snapshots, accessibility trees, and input scripts.

[![CI](https://github.com/Neo1228/Lumen/actions/workflows/ci.yml/badge.svg)](https://github.com/Neo1228/Lumen/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg)](#project-status)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success.svg)](#contributing)
[![Docs](https://img.shields.io/badge/docs-website-blue.svg)](https://neo1228.github.io/Lumen/)

[Documentation](https://neo1228.github.io/Lumen/) · [Install](docs/getting-started/install.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

![Lumen workspace](docs/screenshots/home.png)

## Features

- **Agent chat.** Streaming replies and tool timelines, per-hunk diff approval, checkpoints, Plan / Build / Full modes and parallel subagents. See [Agent chat](docs/guide/agent-chat.md).
- **Your agents and models.** Claude Code and Codex CLI logins, provider API keys or a local Ollama server, plus a catalog of 47 agent launch modes. No model is preset. See [Agent CLIs](docs/guide/agent-clis.md).
- **Editor and files.** Multi-cursor and split editing, Vim mode, LSP, debugging, workspace search and rich previews. See [Editor](docs/guide/editor-vim.md) and [Files](docs/guide/files.md).
- **Terminal and Git.** PTY panes, source control with history, stashes and branches, a diff viewer with review notes, and worktree workspaces. See [Git](docs/guide/git-source-control.md).
- **Forges and tasks.** GitHub, GitLab, Bitbucket, Azure DevOps, Gitea, Linear and Jira. See [Forge integrations](docs/guide/forge.md).
- **Remote and mobile.** SSH hosts, a headless daemon and a phone web app with Web Push. See [Remote](docs/guide/remote-companion.md).
- **Extensible.** Plugins, hooks, MCP, bots, automations and multi-agent orchestration. See [Plugins](docs/guide/plugins.md).
- **Native UI.** Its own GPU renderer, keyboard-first navigation, accessibility tree, custom themes and 11 interface languages.

## Screenshots

| Workspace | Chat with background tasks |
| --- | --- |
| ![Workspace](docs/screenshots/home.png) | ![Chat with background tasks](docs/screenshots/chat.png) |

| Diff approval | Editor tabs |
| --- | --- |
| ![Diff approval](docs/screenshots/approval-diff.png) | ![Editor tabs](docs/screenshots/editor-tabs.png) |

| Terminal | Settings |
| --- | --- |
| ![Terminal](docs/screenshots/terminal.png) | ![Settings](docs/screenshots/settings.png) |

| Usage and cost | Workspace board |
| --- | --- |
| ![Usage and cost](docs/screenshots/stats.png) | ![Workspace board](docs/screenshots/board.png) |

| Live browser | Chat beside a diff |
| --- | --- |
| ![Live browser](docs/screenshots/browser-live.png) | ![Chat beside a diff](docs/screenshots/split-diff.png) |

| Chat on a remote host | Regex search and replace |
| --- | --- |
| ![Chat on a remote host](docs/screenshots/remote-chat.png) | ![Workspace search with a regular expression and a replacement preview](docs/screenshots/search.png) |

| Parallel subagents | Who wrote each changed line |
| --- | --- |
| ![Three subagents working at the same time](docs/screenshots/subagents.png) | ![Diff with agent, own and unknown line markers](docs/screenshots/diff-authors.png) |

| One task in several repositories | Orchestration |
| --- | --- |
| ![Task dialog for three repositories](docs/screenshots/tasks.png) | ![Orchestration task graph with gates and messages](docs/screenshots/orchestration.png) |

| Settings managed by an administrator | |
| --- | --- |
| ![Mobile settings locked by the administrator](docs/screenshots/managed-settings.png) | |

The screenshots are rendered at 2x from deterministic scenes with `scripts/screenshots.sh`.

## Quick start

Lumen builds from source with Rust 1.100 or newer on macOS, Linux and Windows. macOS is the verified interactive target; see [Project status](#project-status). No prebuilt release exists yet; [Packaging](docs/development/packaging.md#install-a-prebuilt-release) describes the archives a release will hold.

```sh
git clone https://github.com/Neo1228/Lumen.git
cd Lumen
cargo run -p lumen
```

On first launch a three-step setup asks for a provider, a project folder and an approval policy ([First run](docs/getting-started/first-run.md)). Lumen offers the providers it finds: a signed-in Claude Code or Codex CLI, an API key such as `OPENGATEWAY_API_KEY`, or a running Ollama server.

The same binary runs headlessly:

```sh
cargo run -p lumen -- status --json
cargo run -p lumen -- ask --workspace /path/to/repo --new "summarize this repository"
cargo run -p lumen -- --snap out.png --size 1568x1005 --scale 2
```

See the [CLI reference](docs/reference/cli.md).

## Security defaults

- New profiles start with the `ask` approval policy. Build-mode mutating tools wait for a per-call decision in an approval card.
- Workspace `.lumen/hooks.json` and `.lumen/mcp.json` do not run until content-hash trust is granted with `/hooks trust` or `/mcp trust`.
- The file viewer, editor, and agent tools block `.env`, `.git`, `.ssh`, key files, and credential files.
- `lumen remote`, `lumen companion`, and `lumen serve` bind to loopback by default. Plain HTTP on a non-loopback address is refused without an explicit flag.
- Telemetry and crash reporting are local-first and opt-in. Nothing is sent until you opt in; if an upload endpoint is configured, opted-in events/reports may be sent to it. Telemetry lives under `telemetry/` (`events.jsonl`, `outbox.jsonl`, `settings.json`), crash reports under `crashes/` (`reports.json`, `breadcrumbs.json`, up to 5 redacted reports) with `crashes/settings.json` for the optional endpoint; `crash.json` is the local panic record.

## Project status

Lumen is in early development (0.x).

- The verified interactive target is macOS. CI tests macOS, Linux and Windows; the release workflow builds and verifies the Windows archive; interactive Windows support is not yet verified.
- On macOS and Linux a background daemon keeps terminal shells running after the app quits. On Windows they stop by default, and restored tabs show as `restored-stopped`.
- LSP covers diagnostics, definition, references, symbols, formatting, and rename; DAP covers breakpoints, stack, variables, and evaluation. Advanced debug visualizations and large multi-root editing remain outside scope.
- Cloud sync, hosted review webhooks, and native mobile shells are not implemented.

## Contributing

Bug reports, ideas and pull requests are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md). The [architecture overview](docs/architecture/README.md) shows where things live. Ask questions in [Discussions](https://github.com/Neo1228/Lumen/discussions), and report vulnerabilities privately as described in [SECURITY.md](SECURITY.md).

## License

Lumen is dual-licensed under either of

- [Apache License, Version 2.0](LICENSE-APACHE)
- [MIT license](LICENSE-MIT)

at your option. Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Lumen by you, as defined in the Apache-2.0 license, is dual-licensed as above, without any additional terms or conditions.

Bundled assets keep their own licenses, and every package ships the notices:

- Fonts (SIL Open Font License 1.1) under `assets/fonts/`: Geist, JetBrains Mono, Pretendard and a Noto Sans SC Han subset.
- Lucide icons (ISC, with MIT portions from Feather) under `assets/icons/`.
- Provider brand marks (MIT, from LobeHub icons) under `assets/brand-icons/`. The marks are trademarks of their owners.
