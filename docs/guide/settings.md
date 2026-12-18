# Settings

Open Settings with `Cmd/Ctrl+,`, `/settings`, or the rail settings button. Settings opens as a closable center tab with a searchable left navigation and 17 panes. Changes save immediately.

![Settings, light theme](../screenshots/lumen-light-settings.png)

## Panes

| Pane | What it controls |
| --- | --- |
| General | Language (English/Korean), keep-awake mode, working directory |
| Appearance | Theme, UI zoom, density, sidebar and inspector visibility, wide inspector |
| Chat & agent | Model, reasoning effort, harness mode, approval policy |
| MCP servers | User `mcp.json` server list, add/edit/enable/disable/remove, workspace MCP trust |
| Plugins | Discovered plugins, trust/untrust, enable/disable |
| Automations | Scheduled automations, enable, run now, remove, history |
| Editor | Vim keybindings, font size, word wrap, format on save, default indentation |
| Terminal | Shell, font size, terminal session actions, scrollback |
| Git | Repository facts (root, remote, branch), Git identity, worktree count |
| Projects | Multi-repository project list and active project |
| Repository | Workspace hooks trust, workspace MCP trust, mute workspace, `.worktreeinclude`, checkpoint |
| Notifications | Desktop notifications, sound, turn and agent toggles, test notification, muted workspaces |
| Shortcuts | Keymap editor with recording, reset, conflict and diagnostic display |
| Mobile | Companion server start/stop, pairing code, QR code, paired devices and revoke |
| Privacy | Telemetry status (none), data directory and size, clear history/inbox/recents, forget trust |
| Advanced | Workspace diagnostics run, environment doctor for tools |
| About | Version, release notes, update check |

## Search settings

The Settings search filters the catalogue of every setting row across panes, up to 12 results at once. Select a result to jump to that pane and row. Keywords include both English and Korean labels.

## Persistence split

| Store | Settings |
| --- | --- |
| `sessions.json` | Theme, approval policy, keep-awake, notifications master flag, Vim mode, format on save, zoom, sidebar/inspector geometry, workspace checkpoint metadata, muted workspaces |
| `preferences.json` | Language, notification per-event toggles and sound, density, editor and terminal font sizes, indentation, word wrap, terminal shell, terminal scrollback, copy on select |
| `keybindings.json` | Keybinding overrides |
| `mcp.json` | MCP servers (disabled entries move to `disabledMcpServers`) |
| `workspace-trust.json` | Workspace hook and MCP trust grants |

## Related pages

- [Settings key reference](../reference/settings.md)
- [Shortcuts and keymap](shortcuts.md)
- [Extensions: plugins, hooks, and MCP](extensions.md)
- [Configuration and data directories](../getting-started/configuration.md)
