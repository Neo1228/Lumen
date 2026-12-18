# Settings keys and panes

Lumen exposes settings through the **Settings** tab (17 panes with search) and stores them across `sessions.json`, `preferences.json`, and dedicated files. This page lists keys and where each pane writes.

## Settings panes

| Pane | Searchable rows and controls |
| --- | --- |
| General | Language, Keep computer awake, Working directory |
| Appearance | Theme, UI zoom, Density, Sidebar, Inspector, Wide inspector |
| Chat & agent | Model, Reasoning effort, Mode, Approval policy |
| MCP servers | MCP servers list, Add MCP server, Workspace MCP servers trust |
| Plugins | Plugins list with trust and enable controls |
| Automations | Automations list with enable, run, remove, history |
| Editor | Editor keybindings (Vim), Editor font size, Word wrap, Format on save, Default indentation |
| Terminal | Shell, Terminal font size, Terminal session actions, Scrollback |
| Git | Repository facts, Git identity, Worktrees |
| Projects | Projects list and active project |
| Repository | Workspace hooks trust, Workspace MCP trust, Mute this workspace, Worktree include file, Checkpoint |
| Notifications | Desktop notifications, Notification sounds, Turn complete, Agent complete, Send a test notification, Muted workspaces |
| Shortcuts | Keyboard shortcuts editor |
| Mobile | Mobile companion start/stop, Pairing code, Pairing QR code, Paired devices |
| Privacy | Telemetry (not collected), Data directory and size, Clear session history, Clear notifications, Clear recent files, Forget workspace trust |
| Advanced | Diagnostics run, Environment doctor |
| About | Version, release notes, update check |

Settings search matches titles and keywords across all panes and shows up to 12 hits. Selecting a hit opens its pane and scrolls to the row anchor.

## sessions.json settings keys

| Key | Type | Default | Pane or contract |
| --- | --- | --- | --- |
| `theme_dark` | bool | true | Appearance → Theme; `/theme` |
| `ui_zoom` | number 0.5–3.0 | 1.0 | Appearance → UI zoom; `Mod+=` / `Mod+-` / `Mod+0` step 0.1. Omitted while 1.0 |
| `sidebar_open` | bool | true | Appearance → Sidebar; `Mod+B` |
| `sidebar_width` | number | 280.0 | Sidebar drag seam; 220–500 px |
| `inspector_open` | bool | true | Appearance → Inspector; `Mod+I` |
| `inspector_width` | number | 350.0 | Inspector drag seam |
| `inspector_wide` | bool | false | Appearance → Wide inspector |
| `inspector_tab` | string | `files` | `files`, `source-control`, `search`, `notes`. Omitted while default |
| `approval` | string | `ask` | Chat & agent → Approval policy; `/approvals` |
| `mode` | string | `build` | Chat & agent → Mode; `/mode` |
| `provider`, `model` | strings | discovered default | Chat & agent → Model; `/provider`, `/model` |
| `effort` | string | provider default | Chat & agent → Reasoning effort; `/effort` |
| `keepawake` | string | `busy` | General → Keep computer awake; `/keepawake` |
| `notify` | bool | true | Notifications → Desktop notifications; `/notify on\|off` |
| `muted_workspaces` | array of strings | empty | Repository → Mute this workspace; `/notify mute\|unmute` |
| `vim_mode` | bool | false | Editor → Editor keybindings; `/vim` |
| `format_on_save` | bool | false | Editor → Format on save; `/format-on-save` |
| `split_terminal` | bool | false | Terminal split; `/split` |
| `split_ratio` | number | 0.5 | Split terminal drag ratio |
| `tabs`, `open_tabs`, `dock` | object, array, object | runtime layout | Tab and dock restoration |
| `cwd` | string | process directory | General → Working directory; `/workspace`, `/cwd` |
| `draft`, `cursor` | string, number | empty, 0 | Composer draft sidecar and caret |
| `viewer_path`, `viewer_scroll` | string, number | empty, 0 | Viewer restore |
| `recent_files`, `recent_workspaces` | arrays | empty | Recent lists |
| `workspace_meta` | object | empty | Repository → Checkpoint (`status`, `comment`) |
| `inbox` | array | empty | Inbox entries, maximum 50 |

The complete field list lives in [sessions.json](file-formats.md#sessionsjson).

## preferences.json keys

These preferences have no slot in the session store and live in `preferences.json`.

| Key | Type | Default | Pane |
| --- | --- | --- | --- |
| `lang` | `en` or `ko` | `en` | General → Language |
| `density` | `comfortable` or `compact` | `comfortable` | Appearance → Density |
| `editor_font_size` | number 9–24 px | 13.0 | Editor → Editor font size |
| `word_wrap` | bool | true | Editor → Word wrap |
| `indent_width` | 0, 2, 4, 8 | 0 | Editor → Default indentation. 0 keeps language default |
| `terminal_shell` | string | empty | Terminal → Shell. Empty uses account shell |
| `terminal_font_size` | number 9–24 px | 12.5 | Terminal → Terminal font size |
| `terminal_scrollback` | number 100–200000 | 10000 | Terminal → Scrollback. Settings offers 2000, 10000, 50000 |
| `terminal_copy_on_select` | bool | false | Terminal selection behavior |
| `notify_turn`, `notify_agent` | bool | true | Notifications → Turn complete / Agent complete |
| `notify_sound` | bool | true | Notifications → Notification sounds (macOS) |

Font sizes round to 0.5 px steps when changed from the UI. Out-of-range values are clamped on read.

## Keys in other files

| File | Keys | Pane or command |
| --- | --- | --- |
| `keybindings.json` | `bindings` map of action ID to chord array | Shortcuts; see [shortcut reference](shortcuts.md) |
| `mcp.json` | `mcpServers`, `disabledMcpServers` | MCP servers; `/mcp` |
| `workspace-trust.json` | `hooks:<canonical workspace>`, `mcp:<canonical workspace>` grants with file hashes | Repository trust rows; `/hooks`, `/mcp` |
| `plugin-state.json` | per-id `trusted`, `enabled`, `manifest_hash` | Plugins; `/plugins` |
| `automations.json` | automation definitions | Automations; `/automate` |
| `projects.json` | project list and active project | Projects; `/projects` |
| `onboarding.json` | `seen` bool | Shown on first run; command palette **Show onboarding** |
| `updates.json` | `releases_url` string | About → update check; overridden by `LUMEN_RELEASES_URL` |

## Related pages

- [Settings](../guide/settings.md)
- [File formats and data layout](file-formats.md)
- [Environment variables](environment.md)
- [Shortcuts and keymap](../guide/shortcuts.md)
