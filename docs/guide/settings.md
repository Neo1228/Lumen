# Settings

Open Settings with `Cmd/Ctrl+,`, `/settings`, or the rail settings button. Settings takes over the whole window below the title bar: the app sidebar, rail, session tabs, inspector, dock and status bar are hidden while it is open. A 256px navigation column (Back to app, Search settings, then the panes in five groups) sits on the left; the breadcrumb `Settings > Pane` and a close button run along the top of the content, which is a centred column of titled cards. **Esc**, **Back to app** and the close button return to the tab you came from. Below 760px the navigation collapses to an icon rail (the magnifier opens the full list with search). The last status message ("Saved", an error) shows as a small pill at the bottom of the window because the status bar is hidden. Changes save immediately.

Navigation groups, in order: General and Plugins (General, Plugins); **Agents** (Chat & agent, Bots, Voice, MCP servers, Share skills, Automations, Artifacts, Usage & sessions); **Connections** (Remote hosts, Orchestration, Mobile, Sharing, Integrations); **Workspace** (Workspaces & input, Editor, Terminal, Quick commands, Git, Repository, Task sources, Browser & computer use); **App** (Appearance, Notifications, Keyboard shortcuts, Privacy & security, Advanced, Experimental, About).


## Panes

| Pane | What it controls |
| --- | --- |
| General | Workspaces (working directory, opens the Workspaces pane), Tabs (tab order: most recent or position, used by the tab-cycling shortcuts), Editor (auto save after a 1.2s pause in typing; link to the Editor pane), Confirmations (closing a running chat or terminal, deleting a workspace, deleting an automation: each asks first unless switched off; the automation Remove button then arms for a second press), Preferences (language, keep-awake mode, menu bar placement, product tour) |
| Appearance | Theme, colour theme picker, UI zoom, density across lists and Settings, reduce motion, sidebar and inspector visibility, wide inspector |
| Chat & agent | Model, reasoning effort, harness mode, approval policy, account profiles, rate-limit note |
| Voice | Dictation engine, language, stop after silence, transcription endpoint and model, local Whisper model, detected recorders, privacy note |
| MCP servers | User `mcp.json` server list, add/edit/enable/disable/remove, workspace MCP trust |
| Plugins | Discovered plugins, trust/untrust, enable/disable |
| Automations | Scheduled automations, enable, run now, remove, history |
| Editor | Vim keybindings, font size, word wrap, format on save, default indentation |
| Terminal | Shell (program, session actions), Appearance (font size, line height, font family, palette, colour-scheme import), Behaviour (bell notifications, scrollback, copy on select) |
| Git | Repository facts (root, remote, branch), Git identity, worktree count, background fetch interval, default base branch, branch prefix and location for `/worktree new`, Conventional Commits style and extra instructions for the generated commit message |
| Workspaces & input | Multi-repository project list and active project |
| Repository | Repository settings fields (default base branch, setup script, setup timeout, include globs) saved to `.lumen/repo.json`, repository settings trust, workspace hooks trust, workspace MCP trust, mute workspace, `.worktreeinclude`, checkpoint |
| Notifications | Desktop notifications, sounds, per-event toggles (turn, agent, approval, error, background job), per-event sound choices, do not disturb, quiet hours, test notification, delivery status card, muted workspaces |
| Keyboard shortcuts | Keymap editor with recording, per-chord remove, Disable/Enable per action, per-action reset, Reset all, find box, All/Modified/Unassigned/Conflicts chips, file diagnostics and chord conflict notes |
| Mobile | Companion server start/stop, loopback or local-network HTTPS mode, connection security, certificate fingerprint and CA address, pairing code, QR code with pinned fingerprint, paired devices and revoke; Tailscale detection with Serve on tailnet / Stop serving and Get certificate / Remove certificate plus the copyable MagicDNS address and QR code; Local discovery mDNS state for `_lumen._tcp` |
| Privacy & security | Telemetry switch and status, local event log, telemetry endpoint, crash report upload endpoint, data directory and size, secret storage status and names, clear history/inbox/recents, forget trust |
| Advanced | Workspace diagnostics run, environment doctor for tools |
| About | Version, release notes, update check |
| Bots | Bots on or off, agent-switch and follow-up behaviour, cleanup sweep, the bot list and one page per bot: home chat session, agent, soul, memory with model tidy, items board, look around, connectors, group rooms, tools and MCP servers, pull request watch, webhooks and schedules ([Bots](bots.md)) |
| Artifacts | Shortcut to the Artifacts page, how many edited files are listed, how much of a file the preview reads |
| Sharing | Artifact link gate, Show artifacts button, share destination (file export, this computer, GitHub secret gist, S3-compatible bucket), how-to steps, shared links registry with Copy and Revoke |
| Share skills | Every skill and custom command found for the workspace with an on/off switch, refresh and a shortcut to the Skills page; publish gate, Show Skills button, destination picker, import from a link or bundle with preview/trust, installed-skill provenance |
| Quick commands | Saved terminal commands: run, remove, add (label, command, press Enter after typing) |
| Integrations | Review providers (GitHub, GitLab, Bitbucket, Azure DevOps, Gitea) and task providers (Linear, Jira): status chip, setup form, connection test with scopes and rate limit, several accounts per provider; see [Connecting providers](forge.md#connecting-providers-settings--integrations) |
| Task sources | Source, type and state the Tasks page starts on, default merge method of the pull request page, shortcut to the page |
| Usage & sessions | External agent session sources (Claude, Codex, OpenCode, Gemini, Copilot, Cursor) with opt-in switches, local-only note, rescan and Claude/Codex rate-limit polling; stored in `agent-history.json` |
| Orchestration | Concurrency limit, retries, timeout and worker depth; coordinator, worker and reviewer agent CLIs; tests and review gates; coordinator prompt; open runs and recovery |
| Browser | Address-bar search engine, home page, clear cookies, cache or everything |
| Remote hosts | Saved SSH hosts for `lumen remote` servers: label, address, port, identity file, jump host, Edit and Remove; Connect opens a real SSH session (stdio JSON channel to `lumen remote --stdio`) sharing one ControlMaster socket, with session status, Disconnect, Reconnect, Terminal (`ssh -tt` in the selected workspace), remote workspaces with Open, expandable remote file tree with Reload, a Prompt row that runs on the remote headless state, and an SSH forward (`-L` to the remote companion) with Copy and Stop |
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

The Keyboard shortcuts pane has a find box and **All / Modified / Unassigned / Conflicts** chips with counts above the action list; both narrow the list together. Each action row has **Disable** (unbinds every chord and remembers them until restart; the row then offers **Enable**), a **×** next to each chord when an action has several, and **Reset** when it differs from the defaults. A row whose chord another action also uses is flagged and listed under the Conflicts chip.

The working directory and other long paths keep their end and lose the middle; the full path shows on hover.

**Experimental** flags are a registry in `lumen-state`: each reads and writes a real setting (the native menu bar and translucency use `preferences.json`; multiple windows and the product tour are stored in `workflow.json` and gate `File > New Window`, Move Workspace and the tour entry points).

**Default base branch** applies to `/worktree new` and the New workspace dialog when the repository's own `.lumen/repo.json` sets none.

Search results highlight the matched part of a title in bold, show the pane name under the title and mark the active result with a `↵` key cap; `Up`/`Down` move through results and `Enter` opens one.

## Language and localisation

**Settings → General → Language** offers `System` and the eleven built-in interface languages, each written in its own script: `English`, `한국어`, `中文（简体）`, `繁體中文（台灣）`, `日本語`, `Español`, `Français`, `Português (Brasil)`, `Русский`, `Türkçe` and `Deutsch`. `System` reads the process locale from `LC_ALL`, `LC_MESSAGES`, `LANG` or `LANGUAGE`, normalises BCP 47 tags (script and region subtags, `@` modifiers, `zh-TW`/`zh-HK`/`zh-MO` → `zh-Hant`) and falls back to English. The choice is stored as `lang` in `preferences.json` (`system`, `en`, `ko`, `zh`, `zh-hant`, `ja`, `es`, `fr`, `pt`, `ru`, `tr` or `de`) and applies immediately without a restart.

English is the source language for every message. The catalog keys each message by a stable id, so translations never depend on English wording; it is the frozen `crates/lumen-state/src/i18n/catalog.rs` plus the per-owner part files in `crates/lumen-state/src/i18n/parts/`, merged at start-up. Every other language is a sparse overlay in its own file (`crates/lumen-state/src/i18n/lang_<code>.rs`) plus the part entries, which carry all ten translations; ids missing from an overlay fall back to the English source at runtime, so a locale can grow without breaking the UI. Each language's facts (code, native name, CLDR plural rule, date and number formats, writing direction, whether it is shipped) live in the data-driven language table (`i18n/language.rs`). Messages support `{name}` arguments, `{count, plural, …}` plural blocks (`#` is the formatted count) using CLDR categories (`one`/`other`, French `one` for 0 and 1, Russian `one`/`few`/`many`/`other`, and a single `other` form for Japanese, Chinese and Korean) and `{value, josa, 을, 를}` particles for Korean. Numbers, dates, clock times and relative times follow the active language without external crates. The `i18n::` tests print coverage percentages for every locale and fail when a shipped locale drops below the coverage floor; terminology, register, direction and font-fallback rules live in the [localisation guide](../development/i18n-glossary.md).

The localized surfaces include the shell (rail, header, sidebar, tabs, status bar, panels, popovers), Settings, chat chrome and empty states, pickers and command palette titles, onboarding, dialogs, source control, workspace lists, and status and error messages produced by state. User content, file paths, tool output and model text stay exactly as written.

## Menu bar

**Settings → General → Menu bar** chooses where the File, Edit, View, Go, Window and Help menus live (stored as `menu_bar_mode` in `preferences.json`):

- **Native** (default on macOS) uses the system menu bar and hides the bar inside the window. Edit rows (Undo, Redo, Cut, Copy, Paste, Select All) act on whatever has the keyboard, exactly like their shortcuts. Shortcut rows are disabled while a dialog is open or a shortcut is being recorded, so the key still reaches the window. Settings…, About Lumen and Check for Updates… are in the Lumen application menu, the Window menu lists open windows and Help has the system search field. Rows show the keymap's current chord. Where there is no system menu bar (Windows, Linux, headless runs) this mode draws the in-window bar.
- **In window** (default on Windows and Linux) draws the bar at the top of the window. macOS still shows its minimal application menu (About, Settings, Hide, Quit).
- **Hidden** shows no bar; the command palette and chords keep every command.

Preference files from earlier builds that hid the bar (`"menu_bar": false`) keep it hidden. Every menu row displays its effective shortcut from the keymap table and runs the same action as its chord or command-palette row. Help → About Lumen opens the About dialog; File → Open Recent lists the persisted recent workspaces and files with a clear action. File and Window → New Window (Cmd/Ctrl+Shift+N) opens another window, Window → Move Workspace to New Window hands the current workspace over and closes this window, and Window → Open Windows lists every live window and focuses the chosen one.

## Window translucency

**Settings → Appearance → Window translucency** (off by default, stored as `window_translucency`) blurs the desktop behind the window frame, rail, sidebar and status bar. Chat, editor, terminal and pages stay opaque, and text colours do not change, so contrast does not depend on the wallpaper (the frame keeps at least the same legibility as the opaque theme against a white or black desktop). The row's description tells you the truth about your system:

| System | What the row says |
|---|---|
| macOS | Blurs behind the window; switches on and off at once. |
| Windows 11 22H2 or newer | Shows the Mica backdrop. Windows older than 22H2 (build 22621) report that they need it. |
| KDE Plasma, Wayland | Blurs through the KDE blur protocol. Compositors that only offer the newer standard protocol (KWin 6.7 and newer, GNOME 51, niri) report that this build cannot use it yet. |
| KDE Plasma (KWin), X11 | Blurs through the KWin blur hint. Other X11 window managers report that they do not offer it. |

Anywhere the blur cannot work, the window stays opaque and the row explains why (no transparent surface from the graphics driver, no blur protocol, build too old). On Windows and Linux the window is created with a transparent surface only when the setting is on at launch, so turning it on later shows "Takes effect after you restart Lumen"; turning it off is immediate. Switching it off restores the opaque window.

## Search settings

The Settings search filters the catalogue of every setting row across panes, up to 12 results at once. Select a result to jump to that pane and row. Keywords include both English and Korean labels.


## Appearance, motion and sounds

**Colour theme** in Appearance selects the built-in palette or a custom JSON theme from `<data dir>/themes/`. The theme folder reloads live: edit, add or remove a file and the picker updates on the next poll. The file format and colour keys are documented in the [themes guide](themes.md) and the [settings reference](../reference/settings.md#custom-colour-themes). Terminal colour schemes in iTerm2, Alacritty, Ghostty and Kitty formats import from **Terminal → Import colour scheme** into the same theme format.

**Density** (`Comfortable` or `Compact`) changes spacing in Settings and across the app: sidebar session, agent and activity rows, file-tree rows, context-menu rows and Settings rows. **Reduce motion** has `System`, `Reduced` and `Full`: `System` reads the host setting off the UI thread — macOS Reduce Motion, Linux GNOME `enable-animations` (off means reduced), or Windows `MinAnimate` (`0` means reduced). When motion is reduced, carets stop blinking, pet animation holds still, hover, press and focus fades land at once, loading placeholders stop pulsing, and spring transitions snap to their targets. On macOS, scrollbars fade out after about a second without scrolling and return when you scroll or point at them.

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


Settings → Agents → **Status** includes **Agent status hooks**: enabling it asks for consent once, then installs Lumen's managed hook into each agent CLI config and starts the loopback hook server. Turning it off removes the managed entries and restores untouched configs.

See also: [Deep links and sharing](deep-links-and-sharing.md).
