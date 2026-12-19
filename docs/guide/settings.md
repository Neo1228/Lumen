# Settings

Open Settings with `Cmd/Ctrl+,`, `/settings`, or the rail settings button. Settings opens as a closable center tab with a searchable left navigation and 17 panes. Changes save immediately.

![Settings, light theme](../screenshots/lumen-light-settings.png)

## Panes

| Pane | What it controls |
| --- | --- |
| General | Language, keep-awake mode, menu bar visibility, working directory |
| Appearance | Theme, colour theme picker, UI zoom, density across lists and Settings, reduce motion, sidebar and inspector visibility, wide inspector |
| Chat & agent | Model, reasoning effort, harness mode, approval policy, account profiles, rate-limit note |
| MCP servers | User `mcp.json` server list, add/edit/enable/disable/remove, workspace MCP trust |
| Plugins | Discovered plugins, trust/untrust, enable/disable |
| Automations | Scheduled automations, enable, run now, remove, history |
| Editor | Vim keybindings, font size, word wrap, format on save, default indentation |
| Terminal | Shell, font size, terminal palette, colour-scheme import, terminal session actions, scrollback, copy on select |
| Git | Repository facts (root, remote, branch), Git identity, worktree count |
| Projects | Multi-repository project list and active project |
| Repository | Repository settings fields (default base branch, setup script, setup timeout, include globs) saved to `.lumen/repo.json`, repository settings trust, workspace hooks trust, workspace MCP trust, mute workspace, `.worktreeinclude`, checkpoint |
| Notifications | Desktop notifications, sounds, per-event toggles (turn, agent, approval, error, background job), per-event sound choices, do not disturb, quiet hours, test notification, delivery status card, muted workspaces |
| Shortcuts | Keymap editor with recording, reset, conflict and diagnostic display |
| Mobile | Companion server start/stop, pairing code, QR code, paired devices and revoke |
| Privacy | Telemetry status (none), data directory and size, clear history/inbox/recents, forget trust |
| Advanced | Workspace diagnostics run, environment doctor for tools |
| About | Version, release notes, update check |

## Language and localisation

**Settings → General → Language** offers `System`, `English` and `한국어`. `System` reads the process locale from `LC_ALL`, `LC_MESSAGES`, `LANG` or `LANGUAGE` and falls back to English. The choice is stored as `lang` in `preferences.json` (`system`, `en` or `ko`) and applies immediately without a restart.

English is the source language for every message. The catalog lives in `crates/lumen-state/src/i18n/catalog.rs` and keys each message by a stable id, so translations never depend on English wording. Messages support `{name}` arguments and `{count, plural, one {…} other {…}}` plural blocks (`#` is the formatted count). Numbers, dates, clock times and relative times follow the active language without external crates.

The localized surfaces include the shell (rail, header, sidebar, tabs, status bar, panels, popovers), Settings, chat chrome and empty states, pickers and command palette titles, onboarding, dialogs, source control, workspace lists, and status and error messages produced by state. User content, file paths, tool output and model text stay exactly as written.

## Menu bar

**Settings → General → Menu bar** shows or hides the in-window File, Edit, View, Go, Window and Help menus (shown by default, stored as `menu_bar` in `preferences.json`). Every menu row displays its effective shortcut from the keymap table and runs the same action as its chord or command-palette row. Help → About Lumen opens the About dialog; File → Open Recent lists the persisted recent workspaces and files with a clear action.

## Search settings

The Settings search filters the catalogue of every setting row across panes, up to 12 results at once. Select a result to jump to that pane and row. Keywords include both English and Korean labels.


## Appearance, motion and sounds

**Colour theme** in Appearance selects the built-in palette or a custom JSON theme from `<data dir>/themes/`. The theme folder reloads live: edit, add or remove a file and the picker updates on the next poll. The file format and colour keys are documented in the [themes guide](themes.md) and the [settings reference](../reference/settings.md#custom-colour-themes). Terminal colour schemes in iTerm2, Alacritty, Ghostty and Kitty formats import from **Terminal → Import colour scheme** into the same theme format.

**Density** (`Comfortable` or `Compact`) changes spacing in Settings and across the app: sidebar session, agent and activity rows, file-tree rows, context-menu rows and Settings rows. **Reduce motion** has `System`, `Reduced` and `Full`: `System` reads the host setting off the UI thread — macOS Reduce Motion, Linux GNOME `enable-animations` (off means reduced), or Windows `MinAnimate` (`0` means reduced). When motion is reduced, carets stop blinking, pet animation holds still, and spring transitions snap to their targets.

**Notification sounds** play when a turn or agent finishes, through the same worker path that raises the desktop banner. Each event has its own sound choice (Glass, Ping, Pop, Submarine, Tink, Basso, Blow, Bottle, Frog, Funk, Hero, Morse, Purr, Sosumi or None); `Notification sounds` is the master switch, and muted workspaces stay silent. See [Notifications and inbox](notifications.md) for delivery rules, quiet hours and the inbox.

## Persistence split

| Store | Settings |
| --- | --- |
| `sessions.json` | Built-in theme dark/light flag, approval policy, keep-awake, notifications master flag, Vim mode, format on save, zoom, sidebar/inspector geometry, workspace checkpoint metadata, muted workspaces |
| `preferences.json` | Language, notification per-event toggles, sound switch and per-event sound choices, do not disturb, quiet hours, density, reduce motion, custom theme id, editor and terminal font sizes, terminal palette, indentation, word wrap, terminal shell, terminal scrollback, copy on select, menu bar visibility |
| `themes/<id>.json` | Custom colour themes (UI tokens and terminal colours) |
| `provider.json` or `LUMEN_PROVIDER_CONFIG` | Account profiles and the active `opengateway` mirror (mode 0600) |
| `skills-state.json` | Disabled skill and command paths |
| `keybindings.json` | Keybinding overrides |
| `mcp.json` | MCP servers (disabled entries move to `disabledMcpServers`) |
| `workspace-trust.json` | Workspace hook and MCP trust grants |
| `repo-trust.json` | Per-repository settings trust grants (canonical repository path and file hash) |

## Related pages

- [Settings key reference](../reference/settings.md)
- [Themes and colour schemes](themes.md)
- [Notifications and inbox](notifications.md)
- [Shortcuts and keymap](shortcuts.md)
- [Extensions: plugins, hooks, and MCP](extensions.md)
- [Configuration and data directories](../getting-started/configuration.md)
