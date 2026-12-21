# Settings keys and panes

Lumen exposes settings through the **Settings** view: it takes over the whole window below the title bar, with a searchable navigation column grouped into General and Plugins, Agents, Connections, Workspace and App (30 panes). Settings are stored across `sessions.json`, `preferences.json`, `overlay_state.json`, and dedicated files. This page lists keys and where each pane writes.

## Settings panes

Sidebar order, with the five groups: General and Plugins (no heading; General, Plugins), Agents, Connections, Workspace and App.

| Pane | Group | Searchable rows and controls |
| --- | --- | --- |
| General | General and Plugins | Workspaces (working directory link), Tabs (tab order), Editor (auto save, link to Editor), Confirmations (close running chat or terminal, delete workspace, delete automation), Preferences (Language, Keep computer awake, Menu bar, Show tour again) |
| Plugins | General and Plugins | Plugins list with trust and enable controls |
| Chat & agent | Agents | Model, Reasoning effort, Mode, Approval policy, Provider accounts (profiles), account profile form, profile file, rate limit & quota |
| Bots | Agents | Enable bots, Ask before switching a bot's agent, Queue follow-ups, Delete finished bot workspaces, New bot (templates or blank), one page per bot (identity, home chat session, agent, scope, soul, memory and model tidy, items board, look around and reports, connectors, group rooms, tools and MCP servers, pull request watch, webhooks, schedules, activity); stored in `bots/prefs.json`, `bots/bots.json`, `bots/rooms.json`, `bots/secrets.json` (`0600`) and per-bot `items.json`, `mcp.json`, `reports/` |
| Voice | Agents | Dictation engine, Dictation language, Stop after silence, Dictation endpoint, Dictation model, Local Whisper model, Detected backends, privacy note |
| MCP servers | Agents | MCP servers list, Add MCP server, Workspace MCP servers trust |
| Share skills | Agents | Skills and commands list with enable/disable, Refresh, Open skills; publish gate, Show Skills button, destination picker, import from link/bundle, provenances in `<data dir>/skills-provenance.json` |
| Automations | Agents | Automations list with enable, run, remove, history |
| Artifacts | Agents | Open artifacts, Artifacts listed (100/250/500/1000), Preview size (16 KiB to 1 MiB) |
| Usage & sessions | Agents | External agent session source switches (Claude Code, Codex, OpenCode, Gemini CLI, GitHub Copilot CLI, Cursor Agent), local-only note, Rescan, Claude/Codex rate-limit polling; stored in `agent-history.json` (`0600`), caches in `usage-cache/` and `agent-index/`; see the Usage & sessions section |
| Remote hosts | Connections | Saved hosts, Add host (label, address, port), Session status, Remote terminal, SSH forward, Remote workspaces, Remote workspace file tree, Remote agent prompt |
| Orchestration | Connections | Concurrency limit, retries, timeout and worker depth; coordinator, worker and reviewer agent CLIs; tests and review gates; coordinator prompt; open runs and recovery; stored in `<data dir>/orchestration/config.json` |
| Mobile | Connections | Mobile companion start/stop, Pairing code, Pairing QR code, Paired devices, Tailscale, Local discovery |
| Sharing | Connections | Artifact link switch, Show artifacts button, Share destination, Shared links (Copy, Revoke). Saved in `pane_prefs.json` and `<data dir>/shares/index.json` |
| Integrations | Connections | Provider accounts (see the forge guide); no preference keys, accounts live in `integrations.json` and tokens in the secret store |
| Workspaces & input | Workspace | Projects list and active project |
| Editor | Workspace | Editor keybindings (Vim), Editor font size, Word wrap, Format on save, Default indentation |
| Terminal | Workspace | Shell, Terminal font size, Terminal line height, Terminal font family, Terminal bell notifications, Terminal session actions, Terminal palette, Import colour scheme, Scrollback, Copy on select |
| Quick commands | Workspace | Saved commands list, Add quick command (label, command, Enter) |
| Git | Workspace | Repository facts, Git identity, Worktrees, Background fetch, Default base branch, Branch prefix, Worktree location, Conventional commits, Commit message instructions |
| Repository | Workspace | Default base branch, Setup script, Setup timeout, Include globs (saved to `.lumen/repo.json`), Repository settings trust, Workspace hooks trust, Workspace MCP trust, Mute this workspace, Worktree include file, Checkpoint |
| Task sources | Workspace | Default task source, type and state, Merge method |
| Browser & computer use | Workspace | Agent browser use, browser defaults and routing, Computer use switch, Ask before each action, permission onboarding links, helper status, kill switch, screenshot warning, search engine, Home page, Clear cookies, Clear cache, Clear everything |
| Appearance | App | Theme, Colour theme, UI zoom, Density, Reduce motion, Window translucency, Sidebar, Inspector, Wide inspector |
| Notifications | App | Desktop notifications, Notification sounds, Turn complete, Turn complete sound, Agent complete, Agent complete sound, Approval needed, Error, Background job done, Do not disturb, Quiet hours (start/end), Send a test notification, delivery status card, Muted workspaces |
| Keyboard shortcuts | App | Keyboard shortcuts editor with recording, per-chord remove, Disable/Enable, reset, find box and filter chips |
| Privacy & security | App | Telemetry switch and status, local event log (View log, Delete data), Telemetry endpoint, Crash report upload endpoint, Data directory and size, secret storage status and names, Clear session history, Clear notifications, Clear recent files, Forget workspace trust, provider endpoints, key storage |
| Advanced | App | Diagnostics run, Environment doctor |
| Experimental | App | Feature flags (native menu bar, translucent window, multiple windows, product tour), Reset flags |
| About | App | Version, release notes, update check |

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
| `muted_workspaces` | array of strings | empty | Repository → Mute this workspace; `/notify mute\|unmute [path]` |
| `vim_mode` | bool | false | Editor → Editor keybindings; `/vim` |
| `format_on_save` | bool | false | Editor → Format on save; `/format-on-save` |
| `split_terminal` | bool | false | Terminal split; `/split` |
| `split_ratio` | number | 0.5 | Legacy root split ratio; the dock tree in `dock` stores each split seam's ratio independently |
| `tabs`, `open_tabs`, `dock` | object, array, object | runtime layout | Tab and dock restoration |
| `cwd` | string | process directory | General → Working directory; `/workspace`, `/cwd` |
| `draft`, `cursor` | string, number | empty, 0 | Composer draft sidecar and caret |
| `viewer_path`, `viewer_scroll` | string, number | empty, 0 | Viewer restore |
| `recent_files`, `recent_workspaces` | arrays | empty | Recent lists; also drive File → Open Recent |
| `workspace_meta` | object | empty | Repository → Checkpoint (`status`, `comment`) |
| `inbox` | array | empty | Inbox entries, maximum 50 |

The complete field list lives in [sessions.json](file-formats.md#sessionsjson).

## Account profile storage

Provider account profiles (name, base URL, API keys, default model, optional `id=Name` models) are not stored in `sessions.json`. They live in the provider config JSON at `LUMEN_PROVIDER_CONFIG`, or `<data dir>/provider.json` when that variable is unset, mode 0600. The active profile is mirrored into the file's `opengateway` block so the provider reads it, and the Accounts section only shows the key count. Disabled skills and commands from the Skills page live in `<data dir>/skills-state.json`.

## preferences.json keys

These preferences have no slot in the session store and live in `preferences.json`.

| Key | Type | Default | Pane |
| --- | --- | --- | --- |
| `lang` | string | `system` | General -> Language. `system` follows `LC_ALL`, `LC_MESSAGES`, `LANG` or `LANGUAGE`; values: system, en, ko, zh, zh-hant, ja, es, fr, pt, ru, tr, de |
| `notify_turn` | bool | true | Notifications -> Turn complete |
| `notify_agent` | bool | true | Notifications -> Agent complete |
| `notify_approval` | bool | true | Notifications -> Approval needed |
| `notify_error` | bool | true | Notifications -> Error |
| `notify_job` | bool | true | Notifications -> Background job done |
| `notify_terminal_bell` | bool | false | Terminal -> Terminal bell notifications |
| `dnd` | bool | false | Notifications -> Do not disturb |
| `quiet_hours` | bool | false | Notifications -> Quiet hours |
| `quiet_start` | integer | 1320 | Notifications -> Quiet hours start (minutes since midnight) |
| `quiet_end` | integer | 420 | Notifications -> Quiet hours end (minutes since midnight) |
| `indent_width` | integer | 0 | Editor -> Default indentation; 0 keeps the language default |
| `terminal_shell` | string | empty | Terminal -> Shell; empty uses the account shell |
| `density` | string | `comfortable` | Appearance -> Density |
| `editor_font_size` | number | 13.0 | Editor -> Editor font size (9-24 px) |
| `terminal_font_size` | number | 14.0 | Terminal -> Terminal font size (9-24 px) |
| `terminal_font_family` | string | `default` | Terminal -> Terminal font family |
| `terminal_line_height` | number | 1.36 | Terminal -> Terminal line height (1.0-2.4x font size) |
| `word_wrap` | bool | true | Editor -> Word wrap |
| `editor_minimap` | bool | false | Editor -> Code minimap |
| `editor_inline_blame` | bool | false | Editor -> Inline git blame |
| `terminal_scheme` | string | empty | Terminal -> Bundled colour scheme id; empty uses the named palette |
| `editor_formatters` | object | empty object | Editor -> External formatter command per language/extension |
| `terminal_scrollback` | integer | 5000 | Terminal -> Scrollback (offered 5000, 10000, 25000, 50000; clamped 1000-50000) |
| `terminal_copy_on_select` | bool | false | Terminal -> Copy selection on release |
| `terminal_palette` | string | `midnight` | Terminal -> Named colour scheme (midnight, paper, tundra, ember, slate, orchid) |
| `suppress_when_focused` | bool | true | Notifications -> Suppress banners while the window is focused |
| `notify_sound` | bool | true | Notifications -> Notification sounds |
| `sound_turn` | string | `glass` | Notifications -> Turn complete sound |
| `sound_agent` | string | `hero` | Notifications -> Agent complete sound |
| `reduce_motion` | string | `system` | Appearance -> Reduce motion |
| `follow_system_theme` | bool | false | Appearance -> Follow system light/dark theme |
| `theme_id` | string | empty | Appearance -> Active custom colour theme id; empty uses built-in theme |
| `menu_bar_mode` | string | `native` | General -> Menu bar (`native`, `in-window`, `hidden`) |
| `window_translucency` | bool | false | Appearance -> Window translucency |
| `dictation_engine` | string | `auto` | Voice -> Dictation engine (`auto`, `local`, `endpoint`) |
| `dictation_language` | string | `auto` | Voice -> Dictation language |
| `dictation_endpoint` | string | empty | Voice -> Dictation endpoint |
| `dictation_model` | string | empty | Voice -> Dictation model |
| `dictation_whisper_model` | string | empty | Voice -> Local Whisper model path |
| `dictation_silence_stop` | bool | false | Voice -> Stop after silence |
| `tour_seen` | bool | false | General -> Product tour seen |
| `tab_order` | string | `most_recent` | General -> Tabs (`most_recent`, `position`) |
| `preview_tabs` | bool | true | General -> Open files in reusable preview tabs |
| `open_files_in_side_panel` | bool | false | Editor -> Keep files, previews and diffs in the side panel |
| `auto_save` | bool | false | General -> Auto save |
| `auto_save_delay_ms` | integer | 1000 | General -> Auto save delay in milliseconds |
| `editor_font_family` | string | `default` | Editor -> Code editor font family |
| `editor_font_weight` | integer | 400 | Editor -> Code editor font weight |
| `editor_line_height` | number | 0.0 | Editor -> Code editor line height (0 auto, 1-3 multiplier, or px) |
| `editor_ligatures` | string | `off` | Editor -> Code ligatures (`off`, `auto`, `on`) |
| `editor_end_of_line` | string | `auto` | Editor -> Saved line endings (`auto`, `lf`, `crlf`) |
| `diff_default_view` | string | `inline` | Editor -> Diff layout (`inline`, `side_by_side`) |
| `diff_wrap_lines` | bool | false | Editor -> Wrap diff lines |
| `diff_collapse_unchanged` | bool | false | Editor -> Fold unchanged diff regions |
| `markdown_default_view` | string | `preview` | Editor -> Markdown default view (`preview`, `source`) |
| `terminal_follows_app_theme` | bool | true | Terminal -> Palette follows app light/dark theme |
| `confirm_close_running` | bool | true | General -> Confirm closing a running chat/terminal |
| `confirm_close_pinned` | bool | true | General -> Confirm closing a pinned tab |
| `confirm_delete_automation` | bool | true | General -> Confirm deleting an automation |
| `telemetry_opted_in` | bool | false | Privacy -> Opt-in anonymous telemetry (local until an endpoint is configured) |
| `agent_status_hooks` | bool | false | Agent status -> Managed hooks enabled |
| `agent_status_hooks_consented` | bool | false | Agent status -> Hooks consent accepted |

Font sizes round to 0.5 px steps when changed from the UI. Out-of-range values are clamped on read.

## Keys in other files

| File | Keys | Pane or command |
| --- | --- | --- |
| `keybindings.json` | `bindings` map of action ID to chord array | Shortcuts; see [shortcut reference](shortcuts.md) |
| `mcp.json` | `mcpServers`, `disabledMcpServers` | MCP servers; `/mcp` |
| `workspace-trust.json` | `hooks:<canonical workspace>`, `mcp:<canonical workspace>` grants with file hashes | Repository trust rows; `/hooks`, `/mcp` |
| `repo-trust.json` | canonical repository root → SHA-256 of `.lumen/repo.json` | Repository settings trust row; `lumen worktree trust` |
| `plugin-state.json` | per-id `trusted`, `enabled`, `manifest_hash` | Plugins; `/plugins` |
| `automations.json` | automation definitions | Automations; `/automate` |
| `projects.json` | project list and active project | Projects; `/projects` |
| `onboarding.json` | `seen` bool | Shown on first run; command palette **Show onboarding** |
| `overlay_state.json` | `whats_new_seen` version string, `update_dismissed` version string, `feature_wall_seen` bool, `skip_remove_workspace` bool | What's new and update-detail dismissals, feature gallery completion, and General → Confirmations (remove workspace) |
| `updates.json` | `releases_url` string | About → update check; overridden by `LUMEN_RELEASES_URL` |


## Custom colour themes

Themes live as JSON files in `<data dir>/themes/<id>.json`. The directory is watched while the app runs: adding, editing or removing a file reloads the theme list and updates the active theme when its file changes. The **Colour theme** row in Appearance steps through the built-in theme (Dark or Light, selected by `theme_dark`) and every loaded theme; `theme_id` stores the chosen file stem. A file over 64 KiB is ignored; invalid JSON or an invalid colour is skipped.

```json
{
  "name": "Moss",
  "dark": true,
  "colors": {
    "background": "#102010",
    "foreground": "#e6f0e6",
    "card": "#182818",
    "accent": "#2f6f4f",
    "border": "#ffffff16",
    "muted_foreground": "#9eb89e"
  },
  "terminal": {
    "background": "#102010",
    "foreground": "#e6f0e6",
    "ansi": [
      "#000000", "#cc6666", "#b5bd68", "#f0c674",
      "#81a2be", "#b294bb", "#8abeb7", "#c5c8c6",
      "#666666", "#ff3334", "#b9ca4a", "#e7c547",
      "#7aa6da", "#c397d8", "#70c0b1", "#eaeaea"
    ]
  }
}
```

`name` is required. `dark` selects the built-in dark or light palette as the base (default `true`). Every key in `colors` is optional and overrides one token of that base; unsupported keys are ignored and missing keys keep the base value. Colours accept `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (the leading `#` is optional).

Supported `colors` keys: `background`, `foreground`, `card`, `popover`, `popover_foreground`, `panel_surface`, `panel_border`, `menu_border`, `primary`, `primary_foreground`, `secondary`, `secondary_foreground`, `muted_foreground`, `accent`, `accent_foreground`, `border`, `input`, `ring`, `destructive`, `success`, `warning_text`, `sidebar`, `sidebar_border`, `callout_note`, `worktree_sidebar`, `worktree_sidebar_foreground`, `worktree_sidebar_accent`, `worktree_sidebar_border`, `worktree_sidebar_section_divider`, `shell_frame`, `split_divider`, `split_divider_hover`, `tab_hover`, `tab_inactive_foreground`, `tab_active_foreground`, `explorer_selected`, `explorer_hover`, `chat_canvas`, `chat_foreground`, `chat_foreground_strong`, `chat_foreground_faint`, `chat_user_surface`, `chat_user_border`, `chat_code_surface`, `chat_code_foreground`, `chat_code_border`, `chat_inline_code_surface`, `chat_inline_code_border`, `chat_composer_surface`, `chat_composer_border`, `chat_focus_ring`, `chat_unread`, `diff_added_background`, `diff_removed_background`, `code_keyword`, `code_string`, `code_number`, `code_comment`, `code_function`, `terminal_background`, `terminal_foreground`.

The optional `terminal` object sets the terminal background, foreground and sixteen ANSI colours. When present it overrides `terminal_palette` for new output and OSC colour replies; when absent the chosen built-in palette (Midnight, Paper, Tundra, Ember, Slate, Orchid) applies.

### Importing terminal colour schemes

**Settings → Terminal → Import colour scheme** accepts a file path and converts it into a theme file under `themes/`, then selects it. The parser detects the format from the file extension and contents:

- iTerm2 `.itermcolors` XML plist (`Ansi 0 Color` through `Ansi 15 Color`, `Foreground Color`, `Background Color`).
- Alacritty TOML (`[colors.primary]`, `[colors.normal]`, `[colors.bright]`).
- Alacritty YAML (`colors.primary`, `colors.normal`, `colors.bright`).
- Ghostty configuration (`background =`, `foreground =`, `palette = N=#rrggbb`).
- Kitty configuration (`background`, `foreground`, `color0` through `color15`).
- Lumen theme JSON, validated and copied into `themes/`.

The imported theme derives UI tokens from the scheme (background, foreground, surfaces, accent, diagnostic and syntax colours) and stores the full terminal colours so the terminal grid and OSC replies use the imported scheme. The theme name comes from the file stem; an existing theme with the same name is replaced.

## Related pages

- [Settings](../guide/settings.md)
- [File formats and data layout](file-formats.md)
- [Environment variables](environment.md)
- [Shortcuts and keymap](../guide/shortcuts.md)

## workflow.json keys

| Key | Type | Default | Pane |
| --- | --- | --- | --- |
| `tasks_source` | `all`, `github`, `gitlab`, `linear`, `jira` | `all` | Tasks → Default task source |
| `tasks_kind` | `all`, `issues`, `prs` | `all` | Tasks → Default task type |
| `tasks_state` | `open`, `all` | `open` | Tasks → Default task state |
| `merge_method` | `merge`, `squash`, `rebase` | `merge` | Tasks → Merge method |
| `search_engine` | `google`, `duckduckgo`, `bing`, `brave` | `google` | Browser → Search engine |
| `browser_home` | string (http/https URL) | empty | Browser → Home page |
| `fetch_minutes` | number (0, 5, 15, 30, 60) | 0 (off) | Git → Background fetch |
| `branch_prefix` | string | `wt/` | Git → Branch prefix |
| `worktree_location` | `sibling`, `data` | `sibling` | Git → Worktree location |
| `commit_style` | `plain`, `conventional` | `plain` | Git → Conventional commits |
| `commit_hint` | string (300 chars) | empty | Git → Commit message instructions |
| `artifact_preview_kib` | number | 64 | Artifacts → Preview size |
| `artifact_limit` | number | 500 | Artifacts → Artifacts listed |

A damaged file is kept aside and the defaults apply.

## Usage & sessions (`agent-history.json`)

Pane: Settings → **Usage & sessions** (slug `usage`). Storage: `<data dir>/agent-history.json`, mode 0600; caches live under `<data dir>/usage-cache/` and `<data dir>/agent-index/`.

| Key | Default | Effect |
| --- | --- | --- |
| `enabled` | `[]` | Opted-in external sources (`claude`, `codex`, `opencode`, `gemini`, `copilot`, `cursor`). Only enabled stores are opened |
| `local_only` | `true` | Informational; readers never upload titles, prompts or transcripts |
| `rate_limit_polling` | `false` | Poll Claude and Codex usage endpoints with the CLIs' own credentials read-only |

Stats page: the **External agents** card shows totals, estimated cost, active days, cache share, best day, per-provider tokens/cost/events, unpriced models and cached rate-limit readings. Status bar: the usage segment and popover append each provider's windows, percentage bars and reset countdowns, plus a warning when the worst window reaches 80% used.
