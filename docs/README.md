# Documentation

Documentation for Lumen, a native GPU coding-agent workspace in Rust. Start with installation and onboarding, then use the task guides and reference tables for day-to-day work.

## Getting started

Requirements, first run, and configuration.

| Page | Contents |
| --- | --- |
| [Install and build](getting-started/install.md) | Requirements, source builds, optional tools, release packaging, and build checks |
| [First run and onboarding](getting-started/first-run.md) | Onboarding steps, provider readiness, permission, and first workspace |
| [Tutorial: your first agent task](guide/first-agent-task.md) | From first launch to approving a change and undoing it |
| [Configuration and data directories](getting-started/configuration.md) | Data directory precedence, per-workspace files, provider config order, and settings persistence |

## User guide

Task-oriented guides for each area of the app.

| Page | Contents |
| --- | --- |
| [Agent chat](guide/agent-chat.md) | Chat flow, modes, approvals, providers, models, subagents, usage & cost, and skills |
| [Agent CLIs](guide/agent-clis.md) | The 47-agent catalog, detection, prompt delivery, permissions, folder trust, failure cards, and hibernation |
| [Voice dictation](guide/dictation.md) | Microphone capture tools, local Whisper and endpoint transcription, privacy, and permissions |
| [Composer and command history](guide/command-history.md) | Sent-prompt recall, draft undo, session history, and search entry points |
| [Backup, recovery and removal](guide/backup-and-recovery.md) | Safe mode, settings export and import, VS Code import, uninstall |
| [Sessions and history](guide/sessions.md) | Session management, history commands, session history, artifacts, persistence, and recovery |
| [Evidence, cheaper models and cost per task](guide/evidence-and-costs.md) | The per-chat record, claim checks, model routing and the cost benchmark |
| [Notifications and inbox](guide/notifications.md) | Toasts, inbox filters, native banners, quiet hours, do not disturb, and workspace mute |
| [Editor and Vim](guide/editor-vim.md) | In-place editing, save conflicts, Vim mode, formatting, and editor shortcuts |
| [LSP](guide/lsp.md) | Built-in language servers, LSP commands, diagnostics, and behavior limits |
| [Debugging](guide/debugging.md) | DAP adapters, launch configurations, session controls, and function keys |
| [Terminal](guide/terminal.md) | PTY terminals, tabs, splits, selection, search, scrollback, and quick commands |
| [Git and source control](guide/git-source-control.md) | Source Control panel, commit actions, diff viewer, review notes, and conflicts |
| [Forge integrations](guide/forge.md) | GitHub, GitLab, Linear, Jira, checks, and the Tasks page |
| [Search](guide/search.md) | Workspace search panel, /grep, in-file find, and session search |
| [Files and viewer](guide/files.md) | File tree, viewer, file operations, trash restore, and secret blocking |
| [Notebooks and the emulator pane](guide/notebooks-and-emulator.md) | Running Jupyter notebook cells and using the device emulator pane |
| [Browser](guide/browser.md) | CDP browser discovery, navigation, logs, emulation, screenshots, annotations, and agent browser tools |
| [Computer use](guide/computer-use.md) | Desktop screenshots and pointer/keyboard input through platform helpers |
| [Notes](guide/notes.md) | Markdown notes under .lumen/notes with live preview |
| [Workspaces and worktrees](guide/workspaces-worktrees.md) | Workspace switching, board, worktree creation, cleanup, ports, and multi-repo projects |
| [Bots](guide/bots.md) | Persistent agent teammates: home folder, memory, templates, schedules and Telegram, Slack and Discord connectors |
| [Multi-agent orchestration](guide/orchestration.md) | Coordinator task graphs, per-task worktrees and agent CLIs, tests and review gates, retries, mailbox and HTTP/MCP APIs |
| [Settings](guide/settings.md) | The full-window Settings view, its six groups of panes, account profiles, and where changes persist |
| [Accessibility and screen readers](guide/accessibility.md) | What VoiceOver, NVDA and AT-SPI readers see, actions from assistive technology, live announcements, and how to check them |
| [Themes and colour schemes](guide/themes.md) | Built-in themes, custom JSON themes, terminal palettes, and colour-scheme import |
| [Shortcuts and keymap](guide/shortcuts.md) | Default shortcuts, keymap rules, the Keyboard shortcuts pane, the shortcut sheet, and keybindings.json |
| [Updates](guide/updates.md) | Release channels, signed updates, automatic modes, install helpers, and rollback |
| [Administrator policy](guide/administrator-policy.md) | Machine-wide limits users cannot change: modes, tools, providers, MCP, phone, remote hosts and update channel |
| [Telemetry and crash reports](guide/telemetry-and-crash-reports.md) | Opt-in consent, the local log, crash dialog, and optional user-configured upload |
| [MCP server and control endpoint](guide/mcp-server.md) | `lumen mcp serve`, capability tokens, the CLI over IPC, and the security model |
| [Plugins, hooks, and MCP](guide/extensions.md) | Plugins, lifecycle hooks, MCP servers, trust, and configuration formats |
| [Plugins (format 2)](guide/plugins.md) | Plugin manifest v2, four execution profiles, 17 contribution points, capabilities, consent, install and authoring |
| [Automations](guide/automations.md) | Scheduled automations, schedule grammar, prechecks, and run history |
| [Phone app](guide/phone-app.md) | Install the companion on an iPhone over Tailscale, who can see what, and the other ways to connect |
| [Tailscale](guide/tailscale.md) | Setup checks and their fixes, the account check, tailnet policy, adding computers and Tailscale SSH |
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

## Contributing and internals

Start with [CONTRIBUTING.md](../CONTRIBUTING.md) and the [architecture overview](architecture/README.md).

### Architecture

| Page | Contents |
| --- | --- |
| [Overview](architecture/README.md) | Layers, rules and reading order |
| [Crate layout](architecture/crates.md) | Every crate, dependency graph, features |
| [Data flow](architecture/data-flow.md) | Input to pixels, chat turns, approvals |
| [State layout](architecture/state.md) | How `State` is split into groups, and why |
| [UI framework](architecture/framework.md) | Elements, layout, renderer, text input |
| [Threading and jobs](architecture/threading.md) | Workers, job registry, processes |
| [Persistence](architecture/persistence.md) | Session store, settings files, recovery |
| [Security model](architecture/security.md) | Trust gates, approvals, open risks |
| [Extending Lumen](architecture/extending.md) | Adding a provider, agent CLI, bot connector, forge or MCP transport |
| [Tool-call policy](architecture/policy.md) | Which code decides whether a tool call runs |
| [Companion TLS](architecture/companion-tls.md) | Phone web app over HTTPS |

### Development

| Page | Contents |
| --- | --- |
| [MCP client metadata](development/mcp-client-metadata.md) | The client ID document to publish for MCP sign-in |
| [Testing](development/testing.md) | Test layers and how to run them |
| [Fast loop](development/fast-loop.md) | The local loop for the touched crates, scene pictures, reading CI failures |
| [Benchmarks](development/benchmarks.md) | Hot-path benches, binary size budget |
| [Text weight](development/text-weight.md) | The contrast constants of the glyph shader and where they come from |
| [Frame timing](development/performance.md) | Per-stage frame times of the real window, measured settings |
| [Platform support](development/platforms.md) | Support matrix |
| [Packaging](development/packaging.md) | Release archives |
| [Design tokens](development/design-tokens.md) | Colour, type, spacing and motion |
| [Size scale](design/scale.md) | Text, spacing, radius, icon and control sizes, their sources and the guard |
| [Page and dialog frames](design/frames.md) | Widths, header, footer, focus and keys of pages and dialogs, their sources and exceptions |
| [Colour](design/colour.md) | How the palette is derived, and every contrast pair |
| [Retrospective](development/retrospective.md) | Recurring failures and their guards |
| [Internationalization](development/i18n.md) | Adding messages, pseudo-localization and right-to-left status |
| [Translation coverage](development/i18n-coverage.md) | Translated messages per language |
