# File formats and data layout

Lumen keeps application state under the data directory and project-local configuration under `.lumen/` in each workspace. This page lists the formats, fields, and limits used by the implementation.

## Data directory layout

| Path | Format | Role |
| --- | --- | --- |
| `sessions.json` | JSON | Session store, schema v4 |
| `sessions.log.jsonl` | JSON Lines | Incremental journal: header naming the snapshot digest, recovery checkpoint and session deltas |
| `sessions.lock` | Lock file | Cross-process store lock |
| `draft.json` | JSON | Unsent composer draft sidecar |
| `preferences.json` | JSON | Preferences without a slot in the session store |
| `sharing.json` | JSON | Share destination settings and user-supplied credentials (gist token, S3 endpoint/bucket/region/keys), mode 0600; see [Sharing bundles](#sharing-bundles) |
| `shares/index.json` | JSON | Published link records (`id`, `kind`, `name`, `destination`, `url`, `expires_at`, `revoked`, `token`, digest) and `<data dir>/shares/<id>/bundle.lumenshare` copies served by `/s/<id>/<token>` |
| `skills-provenance.json` | JSON | Installed skill provenance (`name`, `install_path`, `source_kind`, `source_url`, `digest`, `installed_at`, `etag`, `last_modified`, `commit`, `trusted`) |
| `workflow.json` | JSON | Tasks defaults, browser search engine and home page, artifact limits (keys in [Settings](settings.md#workflowjson-keys)) |
| `themes/<id>.json` | JSON | Custom colour themes (UI tokens and terminal colours) |
| `keybindings.json` | JSON | Key binding overrides |
| `mcp.json` | JSON | User MCP servers |
| `workspace-trust.json` | JSON, mode 0600 | Workspace hook and MCP trust grants |
| `folder-review.json` | JSON, mode 0600 | File hashes from the last accepted folder review, per folder |
| `plugin-state.json` | JSON | Plugin trust and enable state |
| `plugin-state.lock` | Lock file | Plugin state lock |
| `plugin-consent.json`, `plugin-consent.backup.json` | JSON, mode 0600 | What you allowed your format-2 plugins, in two copies |
| `sandbox-holds/` | Directory, mode 0700 | What Lumen put in the place of missing files while sandboxed commands run (`.json`, with a lock file each); empty when none does |
| `plugin-copies/` | Directory, mode 0700 | The checked copies that running plugins judge from; closed to agent commands |
| `plugin-notices.jsonl` | JSON Lines, mode 0600 | Plugins that were passed over in a process without a window, until the app shows them |
| `automations.json` | JSON | Automation definitions |
| `automations.runs.jsonl` | JSON Lines | Automation run history |
| `automations.cursor.json` | JSON | Per-automation dispatch cursors |
| `automations.leases/` | Directory | Per-automation run leases |
| `orchestration/config.json` | JSON | Orchestration settings (concurrency, retries, timeout, default agent CLIs, explains prompt, gates) |
| `orchestration/runs/<run-id>/events.jsonl` | JSON Lines | Append-only run log: `run_created`, `task_added`, `task_updated`, `message_added`, `messages_read`, `run_updated`, `recovery`; a torn trailing line is ignored on replay |
| `orchestration/api.json` | JSON, mode 0600 | Loopback API `{url, token}` written while `lumen orchestrate serve` runs |
| `orchestration/.lock` | Lock file | Cross-process store write lock (3 s timeout, 30 s stale takeover) |
| `projects.json` | JSON | Multi-repository projects |
| `onboarding.json` | JSON | Onboarding completion marker |
| `new-install` | Empty file | A command used the folder before the desktop app did; gone with the first desktop start |
| `updates.json` | JSON | Update release URL |
| `companion.json` | JSON | Paired companion devices |
| `companion-state.json` | JSON | Companion snapshot for the web app |
| `companion-actions.jsonl` | JSON Lines | Companion action log |
| `companion-tls/` | Directory | Local CA, leaf certificate and metadata for built-in HTTPS (`ca.pem`, `ca-key.pem`, `cert.pem`, `key.pem`, `meta.json`; all `0600` in a `0700` directory) |
| `companion-tailscale/` | Directory | Tailscale certificate and key fetched by `--tailscale-cert` (`0600` in a `0700` directory) |
| `approvals.queue.json` | JSON | Cross-process approval queue |
| `cli-queue.json` | JSON | CLI requests for the desktop app or daemon |
| `serve.lock` | Lock file | Single-daemon guard |
| `desktop.lock` | Lock file | Primary desktop window guard (OS advisory lock; plain later launches forward through `cli-queue.json`) |
| `windows.json` | JSON | Shared window registry: live window entries (id, pid, workspace, title, started), restore workspace list and one-slot focus request; every write is a locked read-modify-write |
| `windows.lock` | Lock file | Lock for `windows.json` read-modify-write (2 s timeout) |
| `window-locks/<id>.lock` | Lock file | Per-window OS advisory lock held for the window's lifetime; a lock that can be taken again marks the entry stale |
| `window-start-<pid>.json` | JSON | One-shot startup requests (`CliRequest` array) for a `--new-window` process, read and removed by its `State` |
| `terminals.json` | JSON | Terminal screen snapshots |
| `debug-state.json` | JSON | Breakpoints, function breakpoints, watch expressions |
| `transcripts/` | Directory | Cold transcript storage |
| `usage.jsonl` | JSON Lines | Bounded per-turn usage ledger (Stats page); compacted at 256 KiB |
| `tokenizers/<encoding>.tiktoken` | `.tiktoken` lines (`base64(bytes) rank`) | Lazy OpenAI-family tokenizer vocabularies (`cl100k_base`, `o200k_base`), downloaded on demand with pinned SHA-256; absent files fall back to the heuristic |
| `token_calibration.json` | JSON | Per-family heuristic correction ratios `{ "entries": { Family: { "factor", "observations" } } }` learned from measured provider input tokens |
| `provider.json` | JSON, mode 0600 | Account profiles and the active provider block when `LUMEN_PROVIDER_CONFIG` is unset |
| `model-catalog.json` | JSON | Models and commands the CLIs and endpoints reported, reported context windows, and typed model ids; no secrets |
| `tool-oauth.json` | JSON, mode 0600 | Sign-in tokens of HTTP MCP servers |
| `tool-oauth-hosts.json` | JSON, mode 0600 | Addresses approved for a sign-in, by MCP server URL |
| `skills-state.json` | JSON | Disabled skill and command paths from the Skills page |
| `content-pins.json` | JSON | Approved contents of skills, commands and instruction files: per item the SHA-256, commit, approval time, earlier approved hashes and file texts for the difference view |
| `exports/` | Directory | Markdown exports and `usage-<timestamp>.csv` |
| `review-notes/<hash>.json` | JSON | Per-repository diff review notes |
| `authorship/<workspace>/<file>.json` | JSON | Who wrote each line: line hashes and author letters, no file contents (up to 500 files per workspace and 32 workspaces; dropped after 180 idle days) |
| `checkpoints/index.json` | JSON | Per-turn changed-file records (bounded to 200 turns) |
| `checkpoints/objects/<sha256>` | Binary | Content-addressed file snapshots (2 MiB each, 64 MiB store cap) |
| `workspace-nav.json` | JSON | Workspace list preferences |
| `quick-commands.json` | JSON | Saved terminal quick commands |
| `agent_catalog.json` | JSON | Per-agent launch settings (`command`, `args`, `env`, `prompt`, `model`), keyed by catalog id; ids from earlier versions are migrated on read |
| `pane_prefs.json` | JSON | Default agent, permission presets and per-agent overrides, disabled agents, folder trust (`trust_folders`), agent hibernation (`hibernate_agents`, `hibernate_idle_minutes`), the chat-or-terminal surface (`agent_default_surface`, `agent_surfaces`) and the daily release check (`check_agent_updates`), terminal, browser and Git pane preferences |
| `<agent config>.lumen-backup` | Copy of a third-party file | Written once, mode 0600, before Lumen first edits an agent's own configuration for folder trust (opt-in) |
| `pet.json` | JSON | Status pet preference |
| `crash.json` | JSON | Local panic record (crash reports live under `crashes/`) |
| `ssh_host_ed25519_key`, `authorized_keys`, `remote_password` | SSH material | Remote REPL identity and login |
| `browser-profiles/<hash>/` | Directory | Per-workspace browser profile |
| `browser-history.json` | JSON | Browser history keyed by workspace |
| `browser-bookmarks.json` | JSON | Saved browser bookmarks (title and URL) |
| `agent-tools.json` | JSON | Agent tool switches: `browser_use`, `computer_use`, `computer_ask_each_action`, `computer_kill_chord` (0600) |
| `browser-agent/<hash>.json` | JSON | Per-workspace browser allow-list of origins (`allowed_origins`, 0600) |
| `computer-kill-switch` | sentinel | While present, computer-use actions are refused |
| `overlay_state.json` | JSON | Dialog state: What's new and update-detail dismissals, workspace-remove confirmation preference |
| `pastes/` | Directory | Saved large-paste text files referenced from the composer |
| `companion-tailscale/` | Directory | Tailscale certificate and key fetched by `--tailscale-cert` (0600 in a 0700 directory) |
| `design-annotations.json` | JSON | Design annotations keyed by workspace |
| `browser-screenshots/` | Directory | Clipboard screenshots with generated names |
| `command-sandbox.json` | JSON | The command sandbox: `level` (`off`, `workspace` or `offline`), `ask` (`leave`) and `hosts` |

`LUMEN_HOME` overrides the data directory. The complete lookup order is in [Configuration and data directories](../getting-started/configuration.md).

Tokenizer vocabulary files are parsed as one `base64(token_bytes) rank` entry per line (the `.tiktoken` encoding format). Downloads are capped at 12 MiB, parsed before installation, written to a temporary file and renamed into place only after the SHA-256 matches the pinned value; a corrupt or mismatched download never replaces a file. `token_calibration.json` stores only per-family factors (0.5–2.0) and observation counts; missing or malformed files load as the identity factor.

## sessions.json

The store is declared once in `crates/lumen-state/src/persist/store.rs` with `PERSIST_VERSION = 4`.

| Field | Type | Notes |
| --- | --- | --- |
| `version` | number | Schema version |
| `sessions` | array | Session objects with transcript, title, ids, parent id, usage, timestamps |
| `active` | number | Active session index |
| `provider`, `model`, `effort`, `mode` | strings | Active agent selection and harness mode |
| `total_tokens`, `total_cost` | number | Cumulative usage totals |
| `cwd` | string | Working directory |
| `counter` | number | Monotonic id counter |
| `keepawake` | string | `off`, `busy`, or `always` |
| `notify` | bool | Desktop notifications master flag |
| `tabs` | object or null | `TabModel` for open tabs |
| `theme_dark` | bool | Theme (default true) |
| `open_tabs` | array of strings | Open tab ids |
| `draft`, `cursor` | string, number | Composer draft and caret |
| `sidebar_open`, `sidebar_width` | bool, number | Sidebar state; default width 280 px |
| `inspector_open`, `inspector_width`, `inspector_wide`, `inspector_tab` | bool, number, bool, string | Inspector state; default width 350 px, default tab `files` |
| `ui_zoom` | number | Default 1.0; omitted while default |
| `dock` | object | `SplitDock` tree |
| `approval` | string | `ask`, `auto`, or `deny` |
| `focus` | string | Focus area |
| `viewer_path`, `viewer_scroll` | string, number | Restored viewer file and scroll offset |
| `open_buffers` | array of objects | Restored editor tabs: `path`, `scroll`, optional `cursor` (byte offset), `editing`, `active`; omitted when empty |
| `viewer_cursor` | number | Caret byte offset of the single foreground buffer; omitted when zero |
| `recent_files`, `recent_workspaces` | arrays | Recent entries |
| `inbox` | array | Inbox entries; maximum 50 |
| `muted_workspaces` | array | Muted workspace paths |
| `workspace_meta` | object | Checkpoint status and comment per workspace |
| `diag_completed` | bool | Diagnostics run marker |
| `vim_mode`, `format_on_save` | bool | Editor toggles |

Newer stores are kept and backed up before overwrite.

Sessions are written incrementally once the snapshot exceeds 512 KiB. Each delta line has `version`, `ts`, and `delta` with `upsert` (whole sessions), `patches` (`id`, unchanged message `prefix`, `meta`, `tail` messages), `order` and `rest` (the settings part of the store). The journal starts with `{"journal":1,"base":<snapshot digest>}` followed by a full checkpoint line; large stores compact after 4 MiB of deltas and keep the previous journal as `sessions.log.jsonl.1`. Small stores compact per save. A store with only `sessions.json` reads unchanged.

The store also includes an internal starter-data seed marker. Recovery files may appear beside the store: `sessions.json.corrupt.<timestamp>` for damaged input, `sessions.log.jsonl.1` for the previous journal, and a torn last journal line is ignored while earlier records remain usable.

## preferences.json

```json
{
  "lang": "system",
  "notify_turn": true,
  "notify_agent": true,
  "notify_approval": true,
  "notify_error": true,
  "notify_job": true,
  "notify_terminal_bell": false,
  "dnd": false,
  "quiet_hours": false,
  "quiet_start": 1320,
  "quiet_end": 420,
  "indent_width": 0,
  "terminal_shell": "",
  "editor_font_size": 13.0,
  "terminal_font_size": 13.0,
  "terminal_font_family": "default",
  "terminal_line_height": 1.36,
  "word_wrap": true,
  "editor_minimap": false,
  "editor_inline_blame": false,
  "terminal_scheme": "",
  "editor_formatters": {},
  "terminal_scrollback": 5000,
  "terminal_copy_on_select": false,
  "terminal_shell_integration": true,
  "terminal_palette": "midnight",
  "suppress_when_focused": true,
  "notify_sound": true,
  "sound_turn": "glass",
  "sound_agent": "hero",
  "reduce_motion": "system",
  "follow_system_theme": true,
  "theme_id": "",
  "menu_bar_mode": "native",
  "window_translucency": false,
  "dictation_engine": "auto",
  "dictation_language": "auto",
  "dictation_endpoint": "",
  "dictation_model": "",
  "dictation_whisper_model": "",
  "dictation_silence_stop": false,
  "tab_order": "most_recent",
  "preview_tabs": true,
  "open_files_in_side_panel": false,
  "auto_save": false,
  "auto_save_delay_ms": 1000,
  "editor_font_family": "default",
  "editor_font_weight": 400,
  "editor_line_height": 0.0,
  "editor_ligatures": "off",
  "editor_end_of_line": "auto",
  "diff_default_view": "inline",
  "diff_wrap_lines": false,
  "diff_collapse_unchanged": false,
  "markdown_default_view": "preview",
  "terminal_follows_app_theme": true,
  "confirm_close_running": true,
  "confirm_close_pinned": true,
  "confirm_delete_automation": true,
  "agent_status_hooks": false,
  "agent_status_hooks_consented": false
}
```

| Key | Values | Default |
| --- | --- | --- |
| `lang` | string | `system` |
| `notify_turn` | bool | true |
| `notify_agent` | bool | true |
| `notify_approval` | bool | true |
| `notify_error` | bool | true |
| `notify_job` | bool | true |
| `notify_terminal_bell` | bool | false |
| `dnd` | bool | false |
| `quiet_hours` | bool | false |
| `quiet_start` | integer | 1320 |
| `quiet_end` | integer | 420 |
| `indent_width` | integer | 0 |
| `terminal_shell` | string | empty |
| `editor_font_size` | number | 13.0 |
| `terminal_font_size` | number | 13.0 |
| `terminal_font_family` | string | `default` |
| `terminal_line_height` | number | 1.36 |
| `word_wrap` | bool | true |
| `editor_minimap` | bool | false |
| `editor_inline_blame` | bool | false |
| `terminal_scheme` | string | empty |
| `editor_formatters` | object | empty object |
| `terminal_scrollback` | integer | 5000 |
| `terminal_copy_on_select` | bool | false |
| `terminal_shell_integration` | bool | true |
| `terminal_palette` | string | `midnight` |
| `suppress_when_focused` | bool | true |
| `notify_sound` | bool | true |
| `sound_turn` | string | `glass` |
| `sound_agent` | string | `hero` |
| `reduce_motion` | string | `system` |
| `follow_system_theme` | bool | true |
| `theme_id` | string | empty |
| `menu_bar_mode` | string | `native` |
| `window_translucency` | bool | false |
| `dictation_engine` | string | `auto` |
| `dictation_language` | string | `auto` |
| `dictation_endpoint` | string | empty |
| `dictation_model` | string | empty |
| `dictation_whisper_model` | string | empty |
| `dictation_silence_stop` | bool | false |
| `tab_order` | string | `most_recent` |
| `preview_tabs` | bool | true |
| `open_files_in_side_panel` | bool | false |
| `auto_save` | bool | false |
| `auto_save_delay_ms` | integer | 1000 |
| `editor_font_family` | string | `default` |
| `editor_font_weight` | integer | 400 |
| `editor_line_height` | number | 0.0 |
| `editor_ligatures` | string | `off` |
| `editor_end_of_line` | string | `auto` |
| `diff_default_view` | string | `inline` |
| `diff_wrap_lines` | bool | false |
| `diff_collapse_unchanged` | bool | false |
| `markdown_default_view` | string | `preview` |
| `terminal_follows_app_theme` | bool | true |
| `confirm_close_running` | bool | true |
| `confirm_close_pinned` | bool | true |
| `confirm_delete_automation` | bool | true |
| `notify_hidden_workspaces` | bool | true |
| `dock_unread` | bool | false |
| `notification_volume` | number | 70 |
| `notification_custom_file` | string | empty |
| `voice_model_location` | number | 0 |
| `voice_vocabulary` | string | empty |
| `perf_disk_notice` | bool | true |
| `perf_tabs_notice` | bool | true |
| `perf_history_notice` | bool | true |
| `confirm_force_push` | bool | true |
| `agent_status_hooks` | bool | false |
| `agent_status_hooks_consented` | bool | false |

A damaged file is kept aside and defaults load.

## themes/

`themes/<id>.json` hold custom colour themes; the directory reloads while Lumen runs. See [Custom colour themes](settings.md#custom-colour-themes) for the file format, the supported token keys and the terminal colour fields. Each file is limited to 64 KiB; invalid files are skipped. Imported terminal colour schemes (iTerm2 `.itermcolors`, Alacritty TOML/YAML, Ghostty, Kitty, Lumen JSON) are written here as `themes/<slug>.json`.

## keybindings.json

```json
{
  "bindings": {
    "tab.close": ["Mod+Shift+W"],
    "palette.quickOpen": ["Mod+P", "Mod+Shift+P"],
    "run.stop": []
  }
}
```

- `bindings` maps action IDs to chord lists.
- An empty list disables the action; an absent ID keeps defaults.
- Fixed actions and unknown IDs produce diagnostics and are ignored.
- Chord text accepts `Mod`, `Cmd`, `Ctrl`, `Alt`, `Shift` modifiers, key names such as `BracketLeft` or `comma`, and single characters. `Mod` is Command on macOS and Control elsewhere.
- The hold-to-dictate action (`chat.dictationHold`) stores press-and-release combinations in the same list; `Ctrl` always names the Control key there (so `Ctrl+Space` stays distinct from `Cmd+Space` on macOS), and the combination needs `Ctrl` or `Mod`.
- Maximum file size is 1 MiB. The file is written atomically and removed when empty.
- Action IDs are listed in the [shortcut reference](shortcuts.md).

## Provider config and models.yml

`LUMEN_PROVIDER_CONFIG` points at JSON:

```json
{
  "opengateway": {
    "base_url": "https://apis.opengateway.ai/v1",
    "api_keys": ["key-one"],
    "models": [
      { "id": "deepseek/deepseek-v4.1-flash-eco", "name": "DeepSeek V4.1 Flash Eco" }
    ]
  },
  "anthropic": {
    "api_key": "sk-ant-...",
    "models": [
      { "id": "claude-sonnet-4-5", "name": "Claude Sonnet 4.5" }
    ]
  },
  "gemini": {
    "api_keys": ["gemini-key"],
    "models": [
      { "id": "gemini-2.5-pro", "name": "Gemini 2.5 Pro" }
    ]
  }
}
```

Missing or malformed fields are ignored. `models` overrides the model list when present. Each section accepts `base_url`, `api_key` or `api_keys`, and `models`.

### Account profiles in the provider config

The same JSON file can hold named profiles under a `profiles` object plus an `active` id. Lumen mirrors the active profile into the `opengateway` block so the provider reads it, and keeps API keys out of `sessions.json`:

```json
{
  "opengateway": { "base_url": "https://apis.opengateway.ai/v1", "api_keys": ["key-one"] },
  "profiles": {
    "work": {
      "id": "work",
      "name": "Work",
      "provider": "opengateway",
      "base_url": "https://apis.opengateway.ai/v1",
      "api_keys": ["key-one"],
      "default_model": "deepseek/deepseek-v4.1-flash-eco",
      "models": [{ "id": "deepseek/deepseek-v4.1-flash-eco", "name": "DeepSeek V4.1 Flash Eco" }]
    }
  },
  "active": "work"
}
```

The file is written atomically with owner-only permissions. When `LUMEN_PROVIDER_CONFIG` is unset the file is `<data dir>/provider.json`.

### usage.jsonl

One JSON object per provider usage event, oldest first:

```json
{"ts":1797681649,"session_id":"s3-1797680000","workspace":"/work/repo","provider":"opengateway","model":"deepseek/deepseek-v4.1-flash-eco","input_tokens":18400,"output_tokens":3100,"cached_tokens":9000,"cost_usd":0.041}
```

The ledger keeps at most 4,000 rows and is compacted to its newest half when an append would pass 256 KiB. Damaged lines are skipped on load.

`models.yml` is read from `LUMEN_MODELS_FILE`, `$XDG_CONFIG_HOME/lumen/models.yml`, `~/.config/lumen/models.yml`, then `~/.omp/agent/models.yml`.

```yaml
opengateway:
  - id: deepseek/deepseek-v4.1-flash-eco
    name: DeepSeek V4.1 Flash Eco
  - id: amazon/ergo-1.0-ultrafast
```

Labels fall back to the id. Two built-in fallback models are always appended.

## mcp.json

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "."],
      "env": { "LOG_LEVEL": "info" }
    },
    "remote": {
      "url": "https://mcp.internal/mcp",
      "headers": { "Authorization": "Bearer token" }
    }
  },
  "disabledMcpServers": {}
}
```

- Discovery order: `.lumen/mcp.json`, workspace `mcp.json`, data-directory `mcp.json`.
- Up to 16 servers, 64 args, 64 environment entries, 128 file entries, 1 MiB file.
- A bare object of server entries without `mcpServers` is accepted as the server map.
- `disabledMcpServers` holds entries disabled from Settings; the loader reads only `mcpServers`.
- Credentials in URLs, header values, environment values, and args are redacted from logs and summaries.
- Servers that advertise `resources` expose `/mcp-resources` and `/mcp-read [server] <uri>`; servers that advertise `prompts` expose `/mcp-prompts` and `/mcp:<server>:<prompt> [arguments]`.

## `.lumen/todos.json`

The `todo` tool writes the workspace plan to `.lumen/todos.json` (at most 50 items, 240 characters each), and the chat panel shows the same list:

```json
{
  "todos": [
    { "content": "Inspect the provider adapters", "status": "completed" },
    { "content": "Add wire tests", "status": "in_progress" },
    { "content": "Document keys", "status": "pending" }
  ]
}
```

Statuses are `pending`, `in_progress`, or `completed`. Missing or malformed files are ignored.

## Hooks and plugin manifests

### `.lumen/hooks.json`

```json
{
  "on_turn_complete": ["notify-send 'turn complete'"],
  "hooks": {
    "on_git_output": ["cat >/dev/null"],
    "on_worktree_created": [
      { "command": "npm ci", "timeoutSeconds": 600 }
    ]
  }
}
```

Flat event-to-list form or `hooks` wrapper. An entry is a command string or an object with `command` and an optional `timeoutSeconds` (1–3600); a gate hook entry may also set `"sandbox": false` to run outside the [command sandbox](../guide/agent-chat.md#command-sandbox). Commands receive JSON on stdin and `LUMEN_EVENT` / `LUMEN_HOOK_EVENT`. Limits: 64 KiB, 16 events, 8 commands per event, 512 characters per command, 4 KiB output per stream. Default timeout is 300 seconds for `on_worktree_created` and `on_stop` commands, 30 seconds for `on_pre_tool_use` and `on_post_tool_use`, and 3 seconds for every other event. The file must be trusted in `workspace-trust.json`; any edit revokes trust.

Entries of the [gate events](../guide/extensions.md#gate-hooks) take two more keys: `tools` (tool names or `prefix*` patterns; absent means every tool) and, for `on_stop`, `retries` (0–10, default 3). `<data dir>/hook-gates.json` records which workspaces have trusted gates.

### `approval-rules.json`

In the data directory: per workspace path, the commands the user chose to always allow. An entry holds `command` and, when there is something to bind, `files` (`path`, `sha256`, `target` for a symlink), `env` (`name`, `sha256` of the value) and `hosts`. A bare string is an entry written by an earlier version; it holds only while the command has nothing to bind.

### `.lumen/repo.json`

Per-repository settings read by the new-workspace dialog, the Repository settings pane and `lumen worktree`:

```json
{
  "defaultBase": "main",
  "setupScript": "npm ci",
  "setupTimeoutSeconds": 300,
  "includeGlobs": [".env*", "config/{local,dev}.toml"],
  "sparsePresets": [{ "name": "web", "paths": ["apps/web", "packages/ui"] }],
  "env": { "STAGE": "local" },
  "runScript": "npm run dev -- --port $LUMEN_PORT",
  "archiveScript": "docker compose down"
}
```

- Limits: 64 KiB, default base 200 characters, each script 4,000 characters, timeout 1–3600 seconds (default 300), 64 include globs of 200 characters, 16 sparse presets of 32 paths each, 64 variables of 4,000 characters.
- `env`, `runScript` and `archiveScript` apply only while the file is trusted. Variable names are shell identifiers and must not start with `LUMEN_`. See [Project variables and ports](../guide/workspaces-worktrees.md#project-variables-and-ports).
- The data folder also holds `project-env.json` (private project variables, owner-only) and `port-blocks.json` (each worktree's first port).
- Sparse paths are relative, must not start with `-`, must not contain whitespace or control characters, and must not contain `..` or `.git`.
- `setupScript` runs only after the file is trusted for its current bytes. Grants live in `<data dir>/repo-trust.json` keyed by the canonical repository root and SHA-256 of the file contents; edits withdraw trust. Manage with **Settings → Repository** or `lumen worktree trust --repo PATH [--untrust]`.
- Include globs copy matching repository files into each new worktree beside `.worktreeinclude` entries; symlinks, `.git`, `target` and `node_modules` are skipped and existing files are kept.

### `.lumen/plugins/<id>/lumen-plugin.json`

```json
{
  "name": "Workspace tools",
  "version": "1.0.0",
  "description": "Local commands and MCP helpers",
  "permissions": ["commands", "hooks", "mcp"],
  "commands": [
    { "alias": "/deploy", "command": "scripts/deploy.sh", "description": "Run deploy" }
  ],
  "hooks": {
    "on_turn_complete": ["scripts/notify.sh"]
  },
  "mcp": [
    { "name": "workspace-db", "command": "scripts/mcp-server", "args": [], "env": {} }
  ]
}
```

- Required: `name`, `version`.
- Permitted metadata: `id`, `author`, `license`, `homepage`, `repository`.
- Permission subset: `commands`, `hooks`, `mcp`, `theme`. Declared features require the matching permission.
- Limits: manifest 128 KiB, 32 commands, 16 hook events, 16 MCP servers.
- Unknown fields fail validation.

`workspace-trust.json` stores grants keyed by `<kind>:<canonical workspace path>` with file hashes. `plugin-state.json` is `{ "version": 2, "plugins": [...] }` with one entry per plugin: `source` (`local`, `dev` or `repo`), `repo` (the canonical path, for a repository plugin), `id`, `trusted`, `enabled` and `manifest_hash`. A file without `version` is an object keyed by id alone; it is read, and its entries count for every plugin of that id until the plugin has an entry of its own.

This is format 1. Format 2 (`"manifestVersion": 2`) is described by `docs/schemas/plugins/lumen-plugin.v2.schema.json`. Its `contributes.hooks` holds up to 8 entries `{ "event", "onError" }`; `onError` is `"pass"` (the default) or `"deny"`, and `"deny"` is accepted only on `on_pre_tool_use` ([meaning](../guide/plugins.md#hooks)). `plugin-consent.json` (mode `0600`) has the same outer form, and stores what you allowed per format-2 plugin: `content_hash`, `fingerprint` of the capabilities, `programs` (a hash of which files are programs), `sandbox` (how far the system confined plugins then: `full`, `partial` or `none`), `granted`, `at`, and for a plugin that may stop tool calls `stops_tool_calls` with its `on_error`. `plugin-consent.backup.json` is a second copy, read when the first cannot be; when neither can, tool calls are refused.

## `agent_sessions.json` and `acp_agents.json`

`agent_sessions.json` (mode `0600`) maps `<chat session id>|<provider>` to `{"id", "history_len", "updated", "cost"}`: the external agent's own session or thread id, the length of the chat history after the turn that produced it, and the cumulative session cost (USD) the agent had reported then (ACP agents count the whole session, so the next turn charges only the difference). The id is reused only while the history length still matches; the file keeps the 512 most recently used entries.

`agent_updates.json` (mode `0600`) holds `{"last_check": <unix seconds>, "latest": {<agent id>: <version>}, "notified": {<agent id>: <version>}}`: the daily release check and the versions a notification was already shown for.

`acp_agents.json` is an optional array of ACP agents to add (or override, by `id`) next to the built-in list: `{"id", "label", "command", "args", "env"}`. `command` is a name looked up on `PATH` or an absolute path; `id` allows lower-case letters, digits, `-` and `_`; at most 32 entries and 256 KiB are read. An entry added from the ACP registry also has `"registry": "<version>"`; Lumen changes and removes only those.

`agent_binaries.json` maps each agent program path Lumen has started to `{"sha256", "version", "resolved"}`. Delete it to record the programs again.

## Secrets and integration accounts

| File | Content |
| --- | --- |
| `integrations.json` | Connected accounts: provider, label, host or API base, email, workspace, project, OAuth client id, auth kind, and the selected account per provider. No tokens. Mode `0600`. |
| `secrets-index.json` | Names of stored secrets and where each lives (`native` or `file`). No values. Mode `0600`. |
| `secrets.json` | Fallback store used when no OS credential store works: a JSON object of account name to value, **not encrypted**, mode `0600`. Empty or absent when the OS store is in use. |

Secret names are `integration:<provider>:<account id>` (Linear OAuth adds `:refresh`) and `provider:<config path>.<index>` for provider keys moved out of `provider.json`. In `provider.json` a moved key reads `secret:<name>`; Lumen resolves it when it loads the key.

## Checkpoints and file rollback

`checkpoints/index.json` stores `{ "version": 1, "next_id": N, "turns": [...] }`. Each turn records `id`, `session_id`, `message_index`, canonical `workspace`, `created`, optional `truncated`, and `files`: `{ path, action, before, after, before_stored, after_stored, added, removed }`. `action` is `Added`, `Modified` or `Deleted`; `before` and `after` are SHA-256 hashes or `null` when the file was absent, and `*_stored` is false when the content exceeded the object cap.

- Objects live at `checkpoints/objects/<sha256>` with owner-only modes; reads verify the hash.
- Paths are workspace-relative with `/` separators; absolute paths, `..`, backslashes and `.git`, `.lumen`, `.gitmodules`, `.git-credentials`, `.worktreeinclude` are rejected and never recorded.
- Limits: 200 turns, 200 files per turn, 2 MiB per object and 64 MiB of objects; pruning drops the oldest turns and unreferenced objects.
- Restoring to a turn computes the desired state for every file touched at or before that turn (using the last `after` hash) plus the `before` hash of files first touched later, verifies hashes, refuses symlink targets, and writes atomically with rollback of earlier files if one write fails.

## Automations

`automations.json` holds an array of definitions:

| Field | Type | Notes |
| --- | --- | --- |
| `id` | string | Identifier used in commands |
| `name` | string | Display name |
| `schedule` | string | Canonical schedule text |
| `workspace` | string | Workspace path |
| `prompt` | string | Prompt sent when due |
| `precheck` | string | Optional shell precheck |
| `enabled` | bool | Disabled right after creation |
| `last_run_unix` | number or null | Last dispatch time |
| `fresh_worktree` | bool (optional) | Create a fresh git worktree for every run |

`automations.runs.jsonl` appends `{ "automation_id", "started_unix", "status", "detail" }` records. `status` is `ready`, `skipped_precheck`, `skipped_sleeping`, `skipped_archived` or `failed` (unknown values are preserved). An automation whose workspace is sleeping or archived records the matching skipped status and leaves the workspace hidden.

## Launch and task configuration

`.lumen/launch.json` (fallback `.vscode/launch.json`) is JSON with comments and trailing commas allowed.

```json
{
  "configurations": [
    {
      "name": "app",
      "type": "lldb-dap",
      "request": "launch",
      "program": "${workspaceFolder}/target/debug/app",
      "args": [],
      "cwd": "${workspaceFolder}",
      "preLaunchTask": "build"
    }
  ],
  "compounds": [
    { "name": "all", "configurations": ["app"] }
  ]
}
```

`.lumen/tasks.json` (fallback `.vscode/tasks.json`) holds `tasks` with `label`, `command`, optional `args`, and `cwd`. Variables in strings: `${workspaceFolder}`, `${workspaceFolderBasename}`, `${cwd}`, `${file}`, `${relativeFile}`, `${fileBasename}`, `${fileBasenameNoExtension}`, `${fileExtname}`, `${env:NAME}`.

## Workspace files

| Path | Format |
| --- | --- |
| `.lumen/notes/*.md` | Markdown notes. Title is the first heading or file stem |
| `.worktreeinclude` | One relative path per line; `#` comments allowed; 200 lines and 500 copied files |
| `.lumen/launch.json`, `.lumen/tasks.json` | Debug configuration described above |

## Browser, companion, and queue files

- `browser-history.json` and `design-annotations.json` are JSON maps keyed by canonical workspace path, each holding a list for that workspace.
- `companion.json` stores paired device records. `companion-actions.jsonl` is append-only. `companion-state.json` is the snapshot the PWA reads.
- `companion-tls/` holds the built-in HTTPS material for network binds: `ca.pem` (10-year local CA, downloaded by phones), `ca-key.pem`, `cert.pem` (397-day leaf, renewed inside 30 days or when the host set changes), `key.pem` and `meta.json` (hosts, leaf and CA fingerprints, validity). Files are written atomically with owner-only permissions; `ca-key.pem` and `key.pem` are never served.
- `cli-queue.json` holds queued requests (`SendPrompt`, open-file, open-workspace requests) with a matching lock `cli-queue.lock`. Plain desktop launches with paths or `lumen://open` URLs use it to forward targets to the running window.
- `windows.json` is shared by every window process. Writers hold `windows.lock` around read-modify-write and replace the file by atomic rename; readers rely on the rename and notice changes by `(mtime, len)` polling every 750 ms. Each window owns at most one canonical workspace path; another window refuses to switch into an owned workspace and focuses the owner instead. `window-start-<pid>.json` keeps a new window's initial open targets out of the global CLI queue.
- `approvals.queue.json` passes approval decisions between processes with `approvals.queue.lock`.
- `quick-commands.json` holds at most 40 `{ "label", "command" }` entries.
- `debug-state.json` stores breakpoints and watch expressions per workspace.

## Related pages

- [Configuration and data directories](../getting-started/configuration.md)
- [Environment variables](environment.md)
- [Settings keys and panes](settings.md)
- [Extensions: plugins, hooks, and MCP](../guide/extensions.md)
- [Automations](../guide/automations.md)


## External agent status files

Under `<data dir>/agent-hooks/`:

| File | Content |
| --- | --- |
| `endpoint.env` | Owner-only (0600) `KEY=VALUE` lines written when the loopback server starts: `LUMEN_AGENT_HOOK_PORT`, `LUMEN_AGENT_HOOK_TOKEN`, `LUMEN_AGENT_HOOK_ENV`, `LUMEN_AGENT_HOOK_VERSION`, `LUMEN_AGENT_HOOK_TRANSPORT=raw-json` and `LUMEN_AGENT_HOOK_ENDPOINT`. Every hook script re-sources it so PTYs that outlived an app restart reach the live server. |
| `scripts/lumen-<agent>-hook.sh` (`.cmd` on Windows) | The fail-open hook script referenced from the CLI's config. Prints `{}` first, posts stdin JSON to `http://127.0.0.1:<port>/hook/<agent>` with the token in a curl config file (never argv), spools to `spool/` when the server is down. |
| `last-status.json` | Versioned snapshot (`{"version":1,"rows":[...]}`), capped at 128 KiB and 64 rows, written atomically at 0600. Restored rows start stale and are swept when no terminal holds their pane. |
| `install-state/<agent>.json` | Installer sidecar: config path, whether the config existed, the original bytes and the text the install wrote; used to restore byte-identically on uninstall. |
| `spool/` | Hook payloads recorded while the server was unreachable. |

## Sharing bundles

A `.lumenshare` file is a gzip-deflated tar archive containing `manifest.json` and regular files only. The manifest is:

```json
{
  "schema_version": 1,
  "kind": "session | artifact | skills | workspace",
  "name": "Alpha Tools",
  "description": "…",
  "created_at": 1700000000,
  "creator": "lumen",
  "entries": [{"path": "skills/alpha/SKILL.md", "size": 7, "sha256": "…", "executable": false}],
  "signature": "sha256 over schema, kind, name, description, created_at, creator and sorted entries"
}
```

Rules: paths are relative `/`-separated, no `..`, `.`, empty segments, backslashes, drive letters, control characters or duplicate/case-colliding paths; `manifest.json` is reserved; only regular files (no symlinks or directories); at most 512 entries, 10 MiB per file, 32 MiB content and 40 MiB archive; unpack re-hashes every file and verifies the signature. Export applies a redaction pass (provider/forge/cloud/chat tokens, private-key blocks, Authorization headers, secret assignments, URL credentials/query tokens, and home paths → `~`).

Destinations: file export (`<data dir>/exports/shares/*.lumenshare`, 0600), companion unlisted link (`/s/<id>/<token>` with 128-bit hex token, expiry, revocation; `/bundle.lumenshare` and `/manifest.json`), GitHub secret gist (`POST /gists` with token, or `gh gist create`), and S3-compatible path-style PUT signed with SigV4 (returns a presigned GET or configured public base). Skill import accepts a bundle file, URL, git repository or folder, shows a preview (files, scripts, executables, secret warnings, freshness), requires an explicit Trust and install decision, stages extraction in a private directory and records provenance.

## Platform services files

| Path under the data directory | Contents | Mode |
| --- | --- | --- |
| `updates.json` | `releases_url`, `channel` (`stable`/`beta`), `mode` (`off`/`notify`/`download`), `delay_days`, `public_key` (ignored when the build embeds a release key), `allow_unsigned` (default false; ignored when the build embeds a release key), `last_check` | atomic |
| `updates/downloads/`, `updates/staging/<version>/` | Resumable `.part` downloads and the unpacked verified version | 0700 dir |
| `updates/backup/`, `updates/backup.json` | The previous install kept for rollback and its version | 0700 dir |
| `updates/pending.json`, `updates/result.txt`, `updates/helper.sh` or `helper.ps1` | Install record, the helper's outcome, the helper script | 0600 / 0700 |
| `telemetry/settings.json` | `choice`, `endpoint`, `install_id`, `asked_at` | 0600 |
| `telemetry/events.jsonl`, `telemetry/outbox.jsonl` | Logged events (newest 500) and events waiting for the endpoint | 0600 |
| `crashes/reports.json`, `crashes/breadcrumbs.json`, `crashes/settings.json` | Up to 5 redacted reports with status, breadcrumbs, and the optional upload endpoint | 0600 |
| `runtime/ipc.json`, `runtime/ipc.sock`, `runtime/token`, `runtime/tokens.json` | Control endpoint metadata, socket, master token, hashed scoped tokens | dir 0700, files 0600 |
