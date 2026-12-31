# Settings

Open Settings with `Cmd/Ctrl+,`, `/settings`, or the rail settings button. Settings takes over the whole window below the title bar: the app sidebar, rail, session tabs, inspector, dock and status bar are hidden while it is open. A 256px navigation column (Back to app, Search settings, then the panes in six groups) sits on the left; the breadcrumb `Settings > Pane` and a close button run along the top of the content, which is a centred column of titled cards. **Esc**, **Back to app** and the close button return to the tab you came from. Below 760px the navigation collapses to an icon rail (the magnifier opens the full list with search). The last status message ("Saved", an error) shows as a small pill at the bottom of the window because the status bar is hidden. Changes save immediately.

Navigation groups, in order: **App**, **Agents & models**, **Workspace**, **Editor & terminal**, **Connections** and **Advanced**.

## Panes

Settings that an [administrator policy](administrator-policy.md) limits are labelled as managed at the top of their pane.

| Pane | Group | What it controls |
| --- | --- | --- |
| General | App | Working directory, worktrees from other tools, Open in apps, tab order, preview tabs, confirmations |
| Appearance | App | Language, menu bar, theme, colour theme, UI zoom, reduce motion, window translucency, sidebar, inspector, status bar, title bar, terminal palette matching |
| Notifications | App | Desktop banners, sounds, per-event switches, do not disturb, quiet hours, focus muting, test notification, muted workspaces |
| Keyboard shortcuts | App | Keymap editor with recording, per-action disable and reset, filters, conflict notes |
| Privacy & security | App | Telemetry, provider endpoints, API key storage, permissions, data directory, clear history, forget workspace trust |
| Sharing | App | Shared links, sharing targets and publish gates, skills and commands, artifacts. Lumen has no account service: every destination is a local file, your phone over the companion, your GitHub or your bucket |
| Usage & history | App | Agent session sources, plan limits, a per-chat spending pause, token usage and cost, session history |
| Agents | Agents & models | Model, reasoning effort, harness mode, approval policy, default agent, agent permissions, folder trust, hibernation, status hooks, keep computer awake, automations, orchestration |
| AI Accounts | Agents & models | Claude and Codex logins, provider account profiles, switch on rate limit |
| Bots | Agents & models | Enable bots, create and configure bots ([Bots](bots.md)) |
| Voice | Agents & models | Dictation engine and language, silence stop, filler-word removal, transcription endpoint, local Whisper model |
| Workspaces | Workspace | Multi-repository project list and active project |
| Repository | Workspace | Base branch, setup script, include globs, branch name pattern, repository and workspace trust, status note |
| Git & source control | Workspace | Branch prefix, commit style and message prompt, comparison base, pull request defaults, forge API budgets |
| Task sources | Workspace | Default task source, type, state and merge method |
| Editor | Editor & terminal | Vim bindings, fonts, indentation, wrap, format on save, minimap, inline blame, diff view defaults, Markdown view |
| Terminal | Editor & terminal | Shell, font, scrollback, palette and theme import, bell, saved quick commands |
| Integrations | Connections | GitHub, GitLab, Bitbucket, Azure DevOps, Gitea, Linear and Jira accounts ([Forge](forge.md)) |
| MCP servers | Connections | User and workspace MCP servers |
| Plugins | Connections | Installed plugins, trust, catalogs |
| Browser & computer use | Connections | Search engine, home page, zoom, session data, agent browser tools, computer use |
| SSH hosts | Connections | Saved SSH hosts: add, edit, remove, import from `~/.ssh/config`, connect ([Remote](remote-companion.md)) |
| Mobile | Connections | Companion server, pairing, paired devices, Tailscale, local discovery |
| Advanced | Advanced | Diagnostics, environment doctor, experimental features (pet) |
| About | Advanced | Version and update check |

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

The select list floats above the page, so it is never clipped by the card or the scroll area, and it opens upward when there is no room below the trigger. The **Agents** pane's **Model** row shows the current model in a select-shaped button that opens the model picker.

The Keyboard shortcuts pane has a find box and **All / Modified / Unassigned / Conflicts** chips with counts above the action list; both narrow the list together. Each action row has **Disable** (unbinds every chord and remembers them until restart; the row then offers **Enable**), a **×** next to each chord when an action has several, and **Reset** when it differs from the defaults. A row whose chord another action also uses is flagged and listed under the Conflicts chip.

The working directory and other long paths keep their end and lose the middle; the full path shows on hover.

**Experimental** features are rows at the bottom of the **Advanced** pane; today that is the pet. **App rail**, **Inbox button** and **Multiple windows** are on for a new profile and sit in **Appearance**. Idle-agent sleep is set in **Agents**.

**General → Workspace directory** and **Folder per project** decide where new worktrees go, from the New workspace dialog and from `/worktree new` alike.

**Default base branch** applies to `/worktree new` and the New workspace dialog when the repository's own `.lumen/repo.json` sets none.

Search results highlight the matched part of a title in bold, show the pane name under the title and mark the active result with a `↵` key cap; `Up`/`Down` move through results and `Enter` opens one.

## Language and localisation

**Settings → Appearance → Language** offers `System` and the eleven built-in interface languages, each written in its own script: `English`, `한국어`, `中文（简体）`, `繁體中文（台灣）`, `日本語`, `Español`, `Français`, `Português (Brasil)`, `Русский`, `Türkçe` and `Deutsch`. `System` reads the process locale from `LC_ALL`, `LC_MESSAGES`, `LANG` or `LANGUAGE`, normalises BCP 47 tags (script and region subtags, `@` modifiers, `zh-TW`/`zh-HK`/`zh-MO` → `zh-Hant`) and falls back to English. The choice is stored as `lang` in `preferences.json` (`system`, `en`, `ko`, `zh`, `zh-hant`, `ja`, `es`, `fr`, `pt`, `ru`, `tr` or `de`) and applies immediately without a restart.

English is the source language for every message. The catalog keys each message by a stable id, so translations never depend on English wording; it is the frozen `crates/lumen-i18n/src/catalog.rs` plus the per-area part files in `crates/lumen-i18n/src/parts/`, merged at start-up. Every other language is a sparse overlay in its own file (`crates/lumen-i18n/src/lang_<code>.rs`) plus the part entries, which carry all ten translations; ids missing from an overlay fall back to the English source at runtime, so a locale can grow without breaking the UI. Each language's facts (code, native name, CLDR plural rule, date and number formats, writing direction, whether it is shipped) live in the data-driven language table (`crates/lumen-i18n/src/language.rs`). Messages support `{name}` arguments, `{count, plural, …}` plural blocks (`#` is the formatted count) using CLDR categories (`one`/`other`, French `one` for 0 and 1, Russian `one`/`few`/`many`/`other`, and a single `other` form for Japanese, Chinese and Korean) and `{value, josa, 을, 를}` particles for Korean. Numbers, dates, clock times and relative times follow the active language without external crates.

The localized surfaces include the shell (rail, header, sidebar, tabs, status bar, panels, popovers), Settings, chat chrome and empty states, pickers and command palette titles, onboarding, dialogs, source control, workspace lists, and status and error messages produced by state. User content, file paths, tool output and model text stay exactly as written.

## Menu bar

**Settings → Appearance → Menu bar** chooses where the File, Edit, View, Go, Window and Help menus live (stored as `menu_bar_mode` in `preferences.json`):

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

The Settings search filters the catalogue of every setting row across panes, up to 12 results at once. Select a result to jump to that pane and row. It matches each row's title, pane and description in English and in the interface language.


## Appearance, motion and sounds

**Colour theme** in Appearance selects the built-in palette or a custom JSON theme from `<data dir>/themes/`. The theme folder reloads live: edit, add or remove a file and the picker updates on the next poll. The file format and colour keys are documented in the [themes guide](themes.md) and the [settings reference](../reference/settings.md#custom-colour-themes). Terminal colour schemes in iTerm2, Alacritty, Ghostty and Kitty formats import from **Terminal → Import colour scheme** into the same theme format.

**Density** (`Comfortable` or `Compact`) changes spacing in Settings and across the app: sidebar session, agent and activity rows, file-tree rows, context-menu rows and Settings rows. **Reduce motion** has `System`, `Reduced` and `Full`: `System` reads the host setting off the UI thread — macOS Reduce Motion, Linux GNOME `enable-animations` (off means reduced), or Windows `MinAnimate` (`0` means reduced). When motion is reduced, carets stop blinking, pet animation holds still, hover, press and focus fades land at once, loading placeholders stop pulsing, and spring transitions snap to their targets. On macOS, scrollbars fade out after about a second without scrolling and return when you scroll or point at them.

Notification sounds play through the same worker path that raises the desktop banner. **Settings → Notifications** has two sound pickers: **Agent task sound** for finished agent tasks and **Notification sound** for every other event (Glass, Ping, Pop, Submarine, Tink, Basso, Blow, Bottle, Frog, Funk, Hero, Morse, Purr, Sosumi or None). Muted workspaces stay silent. See [Notifications and inbox](notifications.md) for delivery rules, quiet hours and the inbox.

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

Several windows may share one data directory. A save keeps what the others changed in `preferences.json`, `general.json`, `workflow.json` and `pane_prefs.json`, key by key (the last change to one key wins), and the other windows pick it up. Muted and recent folders, workspace notes and the inbox are shared the same way; tabs and layout belong to each window.

## Related pages

- [Settings key reference](../reference/settings.md)
- [Themes and colour schemes](themes.md)
- [Notifications and inbox](notifications.md)
- [Shortcuts and keymap](shortcuts.md)
- [Extensions: plugins, hooks, and MCP](extensions.md)
- [Configuration and data directories](../getting-started/configuration.md)


**Settings → Agents** includes **Agent status hooks**: enabling it asks for consent once, then installs Lumen's managed hook into each agent CLI config and starts the loopback hook server. Turning it off removes the managed entries and restores untouched configs.

See also: [Deep links and sharing](deep-links-and-sharing.md).
