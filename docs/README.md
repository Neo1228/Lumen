# Documentation

Documentation for Lumen, a native GPU coding-agent workspace in Rust. Start with installation and onboarding, then use the task guides and reference tables for day-to-day work.

## Getting started

Requirements, first run, and configuration.

| Page | Contents |
| --- | --- |
| [Install and build](getting-started/install.md) | Requirements, source builds, optional tools, release packaging, and build checks |
| [First run and onboarding](getting-started/first-run.md) | Onboarding steps, provider readiness, approval policy, and first workspace |
| [Configuration and data directories](getting-started/configuration.md) | Data directory precedence, per-workspace files, provider config order, and settings persistence |

## User guide

Task-oriented guides for each area of the app.

| Page | Contents |
| --- | --- |
| [Agent chat](guide/agent-chat.md) | Chat flow, modes, approvals, providers, models, subagents, usage & cost, and skills |
| [Agent CLIs](guide/agent-clis.md) | The 47-agent catalog, detection, prompt delivery, permissions, folder trust, failure cards, and hibernation |
| [Voice dictation](guide/dictation.md) | Microphone capture tools, local Whisper and endpoint transcription, privacy, and permissions |
| [Composer and command history](guide/command-history.md) | Sent-prompt recall, draft undo, session history, and search entry points |
| [Sessions and history](guide/sessions.md) | Session management, history commands, session history, artifacts, persistence, and recovery |
| [Notifications and inbox](guide/notifications.md) | Toasts, inbox filters, native banners, quiet hours, do not disturb, and workspace mute |
| [Editor and Vim](guide/editor-vim.md) | In-place editing, save conflicts, Vim mode, formatting, and editor shortcuts |
| [LSP](guide/lsp.md) | Built-in language servers, LSP commands, diagnostics, and behavior limits |
| [Debugging](guide/debugging.md) | DAP adapters, launch configurations, session controls, and function keys |
| [Terminal](guide/terminal.md) | PTY terminals, tabs, splits, selection, search, scrollback, and quick commands |
| [Git and source control](guide/git-source-control.md) | Source Control panel, commit actions, diff viewer, review notes, and conflicts |
| [Forge integrations](guide/forge.md) | GitHub, GitLab, Linear, Jira, checks, and the Tasks page |
| [Search](guide/search.md) | Workspace search panel, /grep, in-file find, and session search |
| [Files and viewer](guide/files.md) | File tree, viewer, file operations, trash restore, and secret blocking |
| [Browser](guide/browser.md) | CDP browser discovery, navigation, logs, emulation, screenshots, annotations, and agent browser tools |
| [Computer use](guide/computer-use.md) | Desktop screenshots and pointer/keyboard input through platform helpers |
| [Notes](guide/notes.md) | Markdown notes under .lumen/notes with live preview |
| [Workspaces and worktrees](guide/workspaces-worktrees.md) | Workspace switching, board, worktree creation, cleanup, ports, and multi-repo projects |
| [Bots](guide/bots.md) | Persistent agent teammates: home folder, memory, templates, schedules and Telegram, Slack and Discord connectors |
| [Multi-agent orchestration](guide/orchestration.md) | Coordinator task graphs, per-task worktrees and agent CLIs, tests and review gates, retries, mailbox and HTTP/MCP APIs |
| [Settings](guide/settings.md) | The full-window Settings view, its 30 panes, account profiles, and where changes persist |
| [Accessibility and screen readers](guide/accessibility.md) | What VoiceOver, NVDA and AT-SPI readers see, actions from assistive technology, live announcements, and how to check them |
| [Themes and colour schemes](guide/themes.md) | Built-in themes, custom JSON themes, terminal palettes, and colour-scheme import |
| [Shortcuts and keymap](guide/shortcuts.md) | Default shortcuts, keymap rules, the Keyboard shortcuts pane, the shortcut sheet, and keybindings.json |
| [Updates](guide/updates.md) | Release channels, signed updates, automatic modes, install helpers, and rollback |
| [Telemetry and crash reports](guide/telemetry-and-crash-reports.md) | Opt-in consent, the local log, crash dialog, and optional user-configured upload |
| [MCP server and control endpoint](guide/mcp-server.md) | `lumen mcp serve`, capability tokens, the CLI over IPC, and the security model |
| [Plugins, hooks, and MCP](guide/extensions.md) | Plugins, lifecycle hooks, MCP servers, trust, and configuration formats |
| [Plugins (format 2)](guide/plugins.md) | Plugin manifest v2, four execution profiles, 17 contribution points, capabilities, consent, install and authoring |
| [Automations](guide/automations.md) | Scheduled automations, schedule grammar, prechecks, and run history |
| [Remote, serve, and companion](guide/remote-companion.md) | SSH REPL, companion PWA, headless daemon, security, and CLI queue |
| [Deep links and sharing](guide/deep-links-and-sharing.md) | `lumen://` routes, safe handling, and Sharing pane links |

## Reference

Exact tables generated from the command, slash, keymap, and settings tables.

| Page | Contents |
| --- | --- |
| [CLI reference](reference/cli.md) | Commands, flags, aliases, exit codes, JSON output, and headless flags |
| [Slash command reference](reference/slash-commands.md) | Every routed slash command and usage string |
| [Shortcut reference](reference/shortcuts.md) | Every default keyboard action with macOS and other-platform chords |
| [Environment variables](reference/environment.md) | Runtime, provider, integration, hook, and test environment variables |
| [Control endpoint (IPC)](reference/ipc.md) | Local socket protocol, capabilities, methods, tokens, and error codes |
| [Telemetry events](reference/telemetry.md) | The closed list of opt-in events, rules, and the upload format |
| [File formats and data layout](reference/file-formats.md) | Data files, workspace files, JSON and YAML shapes, limits, and schemas |
| [Settings keys and panes](reference/settings.md) | Settings panes plus sessions.json and preferences.json keys |
| [Plugin host API methods](schemas/plugins/host-api-methods.md) | Host API 1.0 to 1.10 methods, capabilities and minimum plugin versions |

## Architecture, development, and diagrams

### Architecture

| Page | Path |
| --- | --- |
| [Architecture](architecture/README.md) | `docs/architecture/README.md` |
| [Accessibility and input](architecture/accessibility-ime.md) | `docs/architecture/accessibility-ime.md` |
| [Agent platform](architecture/agent-platform.md) | `docs/architecture/agent-platform.md` |
| [Companion web app behind TLS](architecture/companion-tls.md) | `docs/architecture/companion-tls.md` |
| [Platform services](architecture/platform-services.md) | `docs/architecture/platform-services.md` |
| [Configuration and reference](architecture/configuration.md) | `docs/architecture/configuration.md` |
| [Crate layout](architecture/crates.md) | `docs/architecture/crates.md` |
| [Data flow](architecture/data-flow.md) | `docs/architecture/data-flow.md` |
| [UI framework architecture](architecture/framework.md) | `docs/architecture/framework.md` |
| [Architecture overview](architecture/overview.md) | `docs/architecture/overview.md` |
| [Performance](architecture/performance.md) | `docs/architecture/performance.md` |
| [Persistence](architecture/persistence.md) | `docs/architecture/persistence.md` |
| [Security model](architecture/security.md) | `docs/architecture/security.md` |
| [Threading and job model](architecture/threading.md) | `docs/architecture/threading.md` |

### Development

| Page | Path |
| --- | --- |
| [Development](development/README.md) | `docs/development/README.md` |
| [Third-party dependencies](development/dependencies.md) | `docs/development/dependencies.md` |
| [Design tokens](development/design-tokens.md) | `docs/development/design-tokens.md` |
| [i18n glossary](development/i18n-glossary.md) | `docs/development/i18n-glossary.md` |
| [Packaging](development/packaging.md) | `docs/development/packaging.md` |
| [Platform support](development/platforms.md) | `docs/development/platforms.md` |
| [Quality gates](development/quality-gates.md) | `docs/development/quality-gates.md` |
| [Retrospective: recurring failures](development/retrospective.md) | `docs/development/retrospective.md` |
| [Roadmap and open items](development/roadmap.md) | `docs/development/roadmap.md` |
| [Parallel work and file ownership](development/parallel-work.md) | `docs/development/parallel-work.md` |
| [Repository workflow](development/repository-workflow.md) | `docs/development/repository-workflow.md` |
| [Code and documentation style](development/style.md) | `docs/development/style.md` |
| [Test strategy](development/testing.md) | `docs/development/testing.md` |

### Diagrams

| Page | Path |
| --- | --- |
| [Diagrams](diagrams/README.md) | `docs/diagrams/README.md` |
| [Concurrency diagrams](diagrams/concurrency.md) | `docs/diagrams/concurrency.md` |
| [Crate dependency diagrams](diagrams/crates.md) | `docs/diagrams/crates.md` |
| [Data flow diagrams](diagrams/data-flow.md) | `docs/diagrams/data-flow.md` |
| [Persistence and security diagrams](diagrams/persistence-security.md) | `docs/diagrams/persistence-security.md` |
| [System diagrams](diagrams/system.md) | `docs/diagrams/system.md` |
| [Testing and gate diagrams](diagrams/testing.md) | `docs/diagrams/testing.md` |

## Project links

- [Project README](../README.md)
- [Install and build](getting-started/install.md)
- [CLI reference](reference/cli.md)
- [Architecture index](architecture/README.md)
- [Development index](development/README.md)
- [Diagrams index](diagrams/README.md)
