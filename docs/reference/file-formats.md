# File formats and data layout

Lumen keeps application state under the data directory and project-local configuration under `.lumen/` in each workspace. This page lists the formats, fields, and limits used by the implementation.

## Data directory layout

| Path | Format | Role |
| --- | --- | --- |
| `sessions.json` | JSON | Session store, schema v4 |
| `sessions.log.jsonl` | JSON Lines | Append-only checkpoints and session deltas for crash recovery |
| `sessions.lock` | Lock file | Cross-process store lock |
| `draft.json` | JSON | Unsent composer draft sidecar |
| `preferences.json` | JSON | Preferences without a slot in the session store |
| `keybindings.json` | JSON | Key binding overrides |
| `mcp.json` | JSON | User MCP servers |
| `workspace-trust.json` | JSON, mode 0600 | Workspace hook and MCP trust grants |
| `plugin-state.json` | JSON | Plugin trust and enable state |
| `plugin-state.lock` | Lock file | Plugin state lock |
| `automations.json` | JSON | Automation definitions |
| `automations.runs.jsonl` | JSON Lines | Automation run history |
| `automations.cursor.json` | JSON | Per-automation dispatch cursors |
| `automations.leases/` | Directory | Per-automation run leases |
| `projects.json` | JSON | Multi-repository projects |
| `onboarding.json` | JSON | Onboarding completion marker |
| `updates.json` | JSON | Update release URL |
| `companion.json` | JSON | Paired companion devices |
| `companion-state.json` | JSON | Companion snapshot for the web app |
| `companion-actions.jsonl` | JSON Lines | Companion action log |
| `approvals.queue.json` | JSON | Cross-process approval queue |
| `cli-queue.json` | JSON | CLI requests for the desktop app or daemon |
| `serve.lock` | Lock file | Single-daemon guard |
| `terminals.json` | JSON | Terminal screen snapshots |
| `debug-state.json` | JSON | Breakpoints, function breakpoints, watch expressions |
| `transcripts/` | Directory | Cold transcript storage |
| `exports/` | Directory | Markdown exports |
| `review-notes/<hash>.json` | JSON | Per-repository diff review notes |
| `workspace-nav.json` | JSON | Workspace list preferences |
| `quick-commands.json` | JSON | Saved terminal quick commands |
| `agent_catalog.json` | JSON | Per-agent launch settings |
| `pet.json` | JSON | Status pet preference |
| `crash.json` | JSON | Local panic record |
| `ssh_host_ed25519_key`, `authorized_keys`, `remote_password` | SSH material | Remote REPL identity and login |
| `browser-profiles/<hash>/` | Directory | Per-workspace browser profile |
| `browser-history.json` | JSON | Browser history keyed by workspace |
| `design-annotations.json` | JSON | Design annotations keyed by workspace |
| `browser-screenshots/` | Directory | Clipboard screenshots with generated names |

`LUMEN_HOME` overrides the data directory. The complete lookup order is in [Configuration and data directories](../getting-started/configuration.md).

## sessions.json

The store is declared once in `crates/lumen-state/src/persist/store.rs` with `PERSIST_VERSION = 4`.

| Field | Type | Notes |
| --- | --- | --- |
| `version` | number | Schema version; migrated on load when older |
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
| `split_terminal`, `split_ratio` | bool, number | Split terminal state; default ratio 0.5 |
| `dock` | object | `SplitDock` tree |
| `approval` | string | `ask`, `auto`, or `deny` |
| `focus` | string | Focus area |
| `viewer_path`, `viewer_scroll` | string, number | Restored viewer file and scroll offset |
| `recent_files`, `recent_workspaces` | arrays | Recent entries |
| `inbox` | array | Inbox entries; maximum 50 |
| `muted_workspaces` | array | Muted workspace paths |
| `workspace_meta` | object | Checkpoint status and comment per workspace |
| `diag_completed` | bool | Diagnostics run marker |
| `vim_mode`, `format_on_save` | bool | Editor toggles |

Migration from versions below 4 changes a stored `approval: "auto"` default to `ask` and shows a notice. Newer stores are kept and backed up before overwrite.

The store also includes an internal starter-data seed marker. Recovery files may appear beside the store: `sessions.json.corrupt.<timestamp>` for damaged input, and `sessions.log.jsonl` rotated at 4 MiB.

## preferences.json

```json
{
  "lang": "en",
  "notify_turn": true,
  "notify_agent": true,
  "indent_width": 0,
  "terminal_shell": "",
  "density": "comfortable",
  "editor_font_size": 13.0,
  "terminal_font_size": 12.5,
  "word_wrap": true,
  "terminal_scrollback": 10000,
  "terminal_copy_on_select": false,
  "notify_sound": true
}
```

| Key | Values | Default |
| --- | --- | --- |
| `lang` | `en`, `ko` | `en` |
| `notify_turn`, `notify_agent` | bool | true |
| `indent_width` | 0, 2, 4, 8 | 0 (language default) |
| `terminal_shell` | string | empty (account shell) |
| `density` | `comfortable`, `compact` | `comfortable` |
| `editor_font_size` | number 9–24 | 13.0 |
| `terminal_font_size` | number 9–24 | 12.5 |
| `word_wrap` | bool | true |
| `terminal_scrollback` | number 100–200000 | 10000 |
| `terminal_copy_on_select` | bool | false |
| `notify_sound` | bool | true |

A damaged file is kept aside and defaults load.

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
  }
}
```

Missing or malformed fields are ignored. `models` overrides the model list when present.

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

## Hooks and plugin manifests

### `.lumen/hooks.json`

```json
{
  "on_turn_complete": ["notify-send 'turn complete'"],
  "hooks": {
    "on_git_output": ["cat >/dev/null"]
  }
}
```

Flat event-to-list form or `hooks` wrapper. Commands receive JSON on stdin and `LUMEN_EVENT` / `LUMEN_HOOK_EVENT`. Limits: 64 KiB, 16 events, 8 commands per event, 512 characters per command, 3-second timeout, 4 KiB output per stream. The file must be trusted in `workspace-trust.json`; any edit revokes trust.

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

`workspace-trust.json` stores grants keyed by `<kind>:<canonical workspace path>` with file hashes. `plugin-state.json` stores per-plugin `{ "trusted", "enabled", "manifest_hash" }`.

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

`automations.runs.jsonl` appends `{ "automation_id", "started_unix", "status", "detail" }` records. `status` is `ready` or `skipped_precheck` (unknown values are preserved).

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
- `cli-queue.json` holds queued requests (`SendPrompt`, open-file requests) with a matching lock `cli-queue.lock`.
- `approvals.queue.json` passes approval decisions between processes with `approvals.queue.lock`.
- `quick-commands.json` holds at most 40 `{ "label", "command" }` entries.
- `debug-state.json` stores breakpoints and watch expressions per workspace.

## Related pages

- [Configuration and data directories](../getting-started/configuration.md)
- [Environment variables](environment.md)
- [Settings keys and panes](settings.md)
- [Extensions: plugins, hooks, and MCP](../guide/extensions.md)
- [Automations](../guide/automations.md)
