# Settings

Open Settings with `Cmd/Ctrl+,`, `/settings`, or the rail settings button. Settings opens as a closable center tab with a searchable left navigation and 25 panes. Changes save immediately.

![Settings, light theme](../screenshots/lumen-light-settings.png)

## Panes

| Pane | What it controls |
| --- | --- |
| General | Language, keep-awake mode, menu bar placement, working directory |
| Appearance | Theme, colour theme picker, UI zoom, density across lists and Settings, reduce motion, sidebar and inspector visibility, wide inspector |
| Chat & agent | Model, reasoning effort, harness mode, approval policy, account profiles, rate-limit note |
| Voice | Dictation engine, language, transcription endpoint and model, local Whisper model, detected recorders, privacy note |
| MCP servers | User `mcp.json` server list, add/edit/enable/disable/remove, workspace MCP trust |
| Plugins | Discovered plugins, trust/untrust, enable/disable |
| Automations | Scheduled automations, enable, run now, remove, history |
| Editor | Vim keybindings, font size, word wrap, format on save, default indentation |
| Terminal | Shell, font size, terminal palette, colour-scheme import, terminal session actions, scrollback, copy on select |
| Git | Repository facts (root, remote, branch), Git identity, worktree count, background fetch interval, default base branch, branch prefix and location for `/worktree new`, Conventional Commits style and extra instructions for the generated commit message |
| Projects | Multi-repository project list and active project |
| Repository | Repository settings fields (default base branch, setup script, setup timeout, include globs) saved to `.lumen/repo.json`, repository settings trust, workspace hooks trust, workspace MCP trust, mute workspace, `.worktreeinclude`, checkpoint |
| Notifications | Desktop notifications, sounds, per-event toggles (turn, agent, approval, error, background job), per-event sound choices, do not disturb, quiet hours, test notification, delivery status card, muted workspaces |
| Shortcuts | Keymap editor with recording, per-chord remove, Disable/Enable per action, per-action reset, Reset all, find box, All/Modified/Unassigned/Conflicts chips, file diagnostics and chord conflict notes |
| Mobile | Companion server start/stop, loopback or local-network HTTPS mode, connection security, certificate fingerprint and CA address, pairing code, QR code with pinned fingerprint, paired devices and revoke |
| Privacy | Telemetry status (none), data directory and size, clear history/inbox/recents, forget trust |
| Advanced | Workspace diagnostics run, environment doctor for tools |
| About | Version, release notes, update check |
| Skills | Every skill and custom command found for the workspace with an on/off switch, refresh, shortcut to the Skills page |
| Artifacts | Shortcut to the Artifacts page, how many edited files are listed, how much of a file the preview reads |
| Quick commands | Saved terminal commands: run, remove, add (label, command, press Enter after typing) |
| Tasks | Source, type and state the Tasks page starts on, default merge method of the pull request page, shortcut to the page |
| Browser | Address-bar search engine, home page, clear cookies, cache or everything |
| Remote hosts | Saved SSH hosts for `lumen remote` servers: label, address, port; Connect types `ssh -p <port> lumen@<host>` into the terminal, Copy, Remove |
| Experimental | Feature flags: native menu bar, translucent window, multiple windows, product tour; Reset flags |

## Rows and controls

Every pane is a stack of titled cards. A row has a 14px title over a wrapping description on the left and one control on the right; the row grows with its description instead of truncating it, and the control moves under the label when the pane is narrower than about 440px.

| Control | Used for | Keyboard |
| --- | --- | --- |
| Switch | On/off settings | `Tab` to focus, `Space` or `Enter` toggles |
| Segmented control | Two to four short choices (Theme, Density, Reduce motion, Mode) | `Tab` to focus an option, `Enter` selects |
| Select | Longer lists (Language, Colour theme, Reasoning effort, terminal font and palette) | `Enter` or click opens a floating list under the trigger; `Up`/`Down` move, `Home`/`End` jump, typing jumps to a label, `Enter` or `Space` applies, `Esc` or `Tab` closes |
| Outline button | Actions (Reload, Reset all, Send test, Apply) | `Tab`, `Enter` |
| Text field | Paths, names, URLs | click or `Tab`; `Enter` applies |
| Key recorder | Shortcuts | click a chord, press the new keys, `Esc` cancels |

The select list floats above the page, so it is never clipped by the card or the scroll area, and it opens upward when there is no room below the trigger. The Chat & agent **Model** row shows the current model in a select-shaped button that opens the model picker.

The Shortcuts pane has a find box and **All / Modified / Unassigned / Conflicts** chips with counts above the action list; both narrow the list together. Each action row has **Disable** (unbinds every chord and remembers them until restart; the row then offers **Enable**), a **×** next to each chord when an action has several, and **Reset** when it differs from the defaults. A row whose chord another action also uses is flagged and listed under the Conflicts chip.

The working directory and other long paths keep their end and lose the middle; the full path shows on hover.

**Experimental** flags are a registry in `lumen-state`: each reads and writes a real setting (the native menu bar and translucency use `preferences.json`; multiple windows and the product tour are stored in `workflow.json` and gate `File > New Window`, Move Workspace and the tour entry points).

**Default base branch** applies to `/worktree new` and the New workspace dialog when the repository's own `.lumen/repo.json` sets none.

Search results highlight the matched part of a title in bold, show the pane name under the title and mark the active result with a `↵` key cap; `Up`/`Down` move through results and `Enter` opens one.

## Language and localisation

**Settings → General → Language** offers `System`, `English` and `한국어`. `System` reads the process locale from `LC_ALL`, `LC_MESSAGES`, `LANG` or `LANGUAGE` and falls back to English. The choice is stored as `lang` in `preferences.json` (`system`, `en` or `ko`) and applies immediately without a restart.

English is the source language for every message. The catalog lives in `crates/lumen-state/src/i18n/catalog.rs` and keys each message by a stable id, so translations never depend on English wording. Messages support `{name}` arguments and `{count, plural, one {…} other {…}}` plural blocks (`#` is the formatted count). Numbers, dates, clock times and relative times follow the active language without external crates.

The localized surfaces include the shell (rail, header, sidebar, tabs, status bar, panels, popovers), Settings, chat chrome and empty states, pickers and command palette titles, onboarding, dialogs, source control, workspace lists, and status and error messages produced by state. User content, file paths, tool output and model text stay exactly as written.

## Menu bar

**Settings → General → Menu bar** chooses where the File, Edit, View, Go, Window and Help menus live (stored as `menu_bar_mode` in `preferences.json`):

- **Native** (default on macOS) uses the system menu bar and hides the bar inside the window. Edit rows (Undo, Redo, Cut, Copy, Paste, Select All) act on whatever has the keyboard, exactly like their shortcuts. Shortcut rows are disabled while a dialog is open or a shortcut is being recorded, so the key still reaches the window. Settings…, About Lumen and Check for Updates… are in the Lumen application menu, the Window menu lists open windows and Help has the system search field. Rows show the keymap's current chord. Where there is no system menu bar (Windows, Linux, headless runs) this mode draws the in-window bar.
- **In window** (default on Windows and Linux) draws the bar at the top of the window. macOS still shows its minimal application menu (About, Settings, Hide, Quit).
- **Hidden** shows no bar; the command palette and chords keep every command.

Preference files from earlier builds that hid the bar (`"menu_bar": false`) keep it hidden. Every menu row displays its effective shortcut from the keymap table and runs the same action as its chord or command-palette row. Help → About Lumen opens the About dialog; File → Open Recent lists the persisted recent workspaces and files with a clear action. File and Window → New Window (Cmd/Ctrl+Shift+N) opens another window, Window → Move Workspace to New Window hands the current workspace over and closes this window, and Window → Open Windows lists every live window and focuses the chosen one.

## Window translucency

**Settings → Appearance → Window translucency** (off by default, stored as `window_translucency`) blurs the desktop behind the window frame, rail, sidebar and status bar on macOS. Chat, editor, terminal and pages stay opaque, and text colours do not change, so contrast does not depend on the wallpaper (the frame keeps at least the same legibility as the opaque theme against a white or black desktop). It needs the macOS borderless window; on other platforms the setting has no effect and its description says so. Switching it off restores the opaque window immediately.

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
| `workflow.json` | Tasks defaults, merge method, browser search engine and home page, artifact preview size and list length, Git defaults (fetch interval, base branch, branch prefix, worktree location, commit style), feature flag overrides, saved SSH hosts |
| `quick-commands.json` | Saved terminal commands |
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
