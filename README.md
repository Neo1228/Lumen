<p align="left">
  <picture><source media="(prefers-color-scheme: dark)" srcset="assets/lumen-mark-dark.svg"><img src="assets/lumen-mark.svg" width="48" height="48" alt="Lumen mark"></picture>
</p>

# Lumen

Lumen is a desktop app for working with coding agents. You ask for a change, watch the agent work, and allow or deny its edits and commands.

[![CI](https://github.com/Neo1228/Lumen/actions/workflows/ci.yml/badge.svg)](https://github.com/Neo1228/Lumen/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg)](#project-status)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success.svg)](#contributing)
[![Docs](https://img.shields.io/badge/docs-website-blue.svg)](https://neo1228.github.io/Lumen/)

[Documentation](https://neo1228.github.io/Lumen/) · [Install](docs/getting-started/install.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md)

<!-- picture: approval card, scene approval-diff -->
![A change waiting for approval in a chat](docs/screenshots/approval-diff.png)

**Status:** early development (0.x). There is no release yet, so you build Lumen from source. It is used on macOS. CI checks Linux and Windows, but nobody has checked their windows by hand.

## What you need

- Git.
- Rust through [rustup](https://rustup.rs). The repository pins Rust 1.100.1, and rustup downloads it on the first build.
- macOS: the Xcode Command Line Tools (`xcode-select --install`). Linux: the [development packages](docs/getting-started/install.md#requirements). Windows: the Visual Studio C++ build tools.
- One of these: a signed-in Claude Code or Codex CLI, an API key from a model provider, or a running Ollama server.

## Install

```sh
git clone https://github.com/Neo1228/Lumen.git
cd Lumen
cargo build --release -p lumen
./target/release/lumen
```

On Windows the last line is `.\target\release\lumen.exe`. The first build takes several minutes. [Install and build](docs/getting-started/install.md) covers updates, data folders and packaging.

## First start

Lumen opens a **Welcome to Lumen** card with three steps.

1. **Connect a provider.** Pick what Lumen found on your computer. A row that is not ready has an **Install**, **Sign in** or **Add key** button.
2. **Open a folder.** Type the path of your project, then press **Open folder**.
3. **When should an agent ask you?** Keep **Ask first**, then press **Finish**.

## First task

1. Type a request in the message box and press `Enter`.
2. When a card asks, read the change or command, then press **Allow** or **Deny**.
3. To take back the file changes of the last reply, press **Undo changes** on its card, then **Confirm undo**.

The [ten-minute tutorial](docs/guide/first-agent-task.md) does this in an empty folder, so your own files are not touched.

## What the agent may do

Change the permission with the control beside the message box.

| Permission | What happens |
| --- | --- |
| **Plan only** | Reads and makes a plan. Nothing changes unless you allow it |
| **Ask first** (default) | Asks before edits and commands |
| **Edit freely** | Edits project files without asking. Commands, deletions and secret files still ask |
| **Run without asking** | Edits and commands run without asking |
| **Full access** | The same, also outside the project |

Rules, secrets and leaving the sandbox still ask under every permission. Some external agents (ACP) decide themselves what they ask about. **Custom** means that the two settings behind this control do not match a named permission.

**Settings → Agents → Command sandbox** limits what the shell commands Lumen runs for agents can reach. A new installation has it on (**Workspace**) on macOS and on Linux where `bwrap` works. It does not limit Claude Code or Codex CLI, which run their own commands. See [Command sandbox](docs/guide/agent-chat.md#command-sandbox).

Also by default:

- Hooks and MCP servers from a project's `.lumen/` folder do not run until you trust them.
- Lumen's file viewer, editor and built-in agent tools block `.env`, `.git`, `.ssh`, key files and credential files.
- `lumen remote`, `lumen companion` and `lumen serve` listen on this computer only, unless you say otherwise.

## Your data

Lumen keeps its data on your computer: in `~/.lumen` on macOS, and in [these folders](docs/getting-started/install.md#where-your-data-is-kept) elsewhere. The usage log stays on your computer unless you add a server address yourself. Your prompts and the files an agent reads go to the model provider you chose.

## Where to go next

- [Documentation](https://neo1228.github.io/Lumen/) and [all guides](docs/README.md)
- [Chat with an agent](docs/guide/agent-chat.md), [workspaces and worktrees](docs/guide/workspaces-worktrees.md), [Git](docs/guide/git-source-control.md)
- [The phone page](docs/guide/phone-app.md), [remote computers](docs/guide/remote-companion.md)
- [Keyboard shortcuts](docs/reference/shortcuts.md), [command line](docs/reference/cli.md)
- [Security model](docs/architecture/security.md)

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
