# Configuration and reference

## Environment variables

### Data and paths

| Variable | Effect |
| --- | --- |
| `LUMEN_HOME` | Override the data directory |
| `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` | Standard base directories on Linux |
| `LUMEN_MODELS_FILE` | Explicit `models.yml` path |
| `LUMEN_PROVIDER_CONFIG` | Provider config JSON path |
| `LUMEN_FONT_CACHE_DIR` | Font scan cache directory |
| `LUMEN_FONT_CACHE=off` | Disable the font scan cache |
| `LUMEN_PLUGIN_DIR` | Override the plugin directory |
| `LUMEN_RELEASES_URL` | Release URL for the About update check |
| `LUMEN_SEED_DATA` | Seed the starter conversation on a fresh data directory (`1`/`true`/`yes`/`on`); `0` forces clean |

### Providers

| Variable | Effect |
| --- | --- |
| `OPENGATEWAY_API_KEY`, `OPENGATEWAY_API_KEYS` | One key or a comma/semicolon/newline-separated pool |
| `LUMEN_OPENGATEWAY_BASE_URL` | Primary OpenGateway endpoint |
| `LUMEN_OPENGATEWAY_FALLBACK_URLS` | Fallback endpoints |
| `LUMEN_PROVIDER_RETRY_BASE_MS` | Retry backoff base (default 150 ms) |
| `LUMEN_NATIVE_MAX_TURNS` | Lumen Native model round trips per message (1–200, default 6) |
| `LUMEN_ALLOW_INSECURE_HTTP` | Allow non-loopback `http://` base URLs |

### Services and tools

| Variable | Effect |
| --- | --- |
| `LUMEN_REMOTE_PASSWORD` | Fixed `lumen remote` password (generated and stored when unset) |
| `LUMEN_NOTIFY_CMD` | Notification command on turn and agent completion (separate from hooks) |
| `LUMEN_EVENT`, `LUMEN_HOOK_EVENT` | Event name passed to hook and notification commands |
| `LUMEN_BROWSER` | Browser executable path (`CHROME_PATH`, `CHROMIUM_PATH` also searched) |
| `LUMEN_RA_BIN`, `LUMEN_RA_ROOT` | rust-analyzer path and root override |
| `LUMEN_DAP_BIN`, `LUMEN_DEBUGPY` | DAP adapter and debugpy test switches |
| `LUMEN_WINDOW_DEBUG` | Window host debug logging |

### Test and gate only

`LUMEN_BIN`, `LUMEN_GOLDEN_DUMP`, `LUMEN_GOLDEN_LIST`, `LUMEN_RECORD_GOLDEN`, `LUMEN_BENCH_STORE`, `LUMEN_VIM_FAIL_DUMP`, `LUMEN_SOAK_REPORT`, `LUMEN_CHROME_E2E`, `LUMEN_CRASH_TEST_DIR`, `LUMEN_PROBE_DIR`, `LUMEN_STUB_GH_DIR`, `LUMEN_STUB_GLAB_DIR`, `LUMEN_STATE_GLAB_DIR`, `LUMEN_DIR`, `LUMEN_EVENT`, `LUMEN_HOOK_EVENT`, `LUMEN_PTY_OK`. `scripts/check.sh` and `scripts/regression_gate.sh` also read `LOCKED`, `OFFLINE`, `CARGO`, `GATE_BASELINE`, and `NEXTEST_PROFILE`.

## File formats

### `sessions.json`

```json
{
  "version": 4,
  "sessions": [ { "id": "s…", "title": "…", "messages": [ … ] } ],
  "active": 0,
  "provider": "opengateway",
  "model": "deepseek/deepseek-v4.1-flash-eco",
  "effort": "high",
  "mode": "build",
  "cwd": "/workspace",
  "theme_dark": true,
  "approval": "ask"
}
```

Declared in `lumen-state/src/persist/store.rs`, pinned by `tests/persist_golden.rs`. Field order is disk order.

### `preferences.json`

`lang` (system, en, ko, zh, zh-hant, ja, es, fr, pt, ru, tr, de; default system), notification/quiet-hours fields, `indent_width` (0 = language default), `terminal_shell`, `density` (comfortable/compact), `editor_font_size` (9-24, default 13), `terminal_font_size` (9-24, default 13), `terminal_font_family`, `terminal_line_height` (1.0-2.4, default 1.36), `word_wrap`, `editor_minimap`, `editor_inline_blame`, `terminal_scheme`, `editor_formatters`, `terminal_scrollback` (offered 5000/10000/25000/50000, default 5000, clamped 1000-50000), `terminal_copy_on_select`, `terminal_palette`, `suppress_when_focused`, `notify_sound`, `sound_turn`, `sound_agent`, `reduce_motion`, `follow_system_theme`, `theme_id`, `menu_bar_mode`, `window_translucency`, dictation fields, `tab_order`, `preview_tabs`, `open_files_in_side_panel`, `auto_save`, `auto_save_delay_ms`, editor font/line/ligature/EOL fields, diff fields, `markdown_default_view`, `terminal_follows_app_theme`, confirmation fields, `telemetry_opted_in` and `agent_status_hooks*`.

### `keybindings.json`

```json
{ "bindings": { "tab.new": ["Mod+Shift+T"] } }
```

Values are arrays of chord strings. An empty array disables the action; an absent entry keeps defaults. Fixed actions cannot be rebound.

### `models.yml`

Under `opengateway:`, a list of `- id:` and `- name:`. Search order: `LUMEN_MODELS_FILE`, `$XDG_CONFIG_HOME/lumen/models.yml`, `~/.config/lumen/models.yml`, `~/.omp/agent/models.yml`.

### Plugin manifest

`.lumen/plugins/<name>/lumen-plugin.json` or `<data dir>/plugins/<name>/lumen-plugin.json`. Declares command aliases, hooks, MCP entries, and permissions. The trust fingerprint includes the manifest, directory contents, and the repository path for repository plugins.

### MCP configuration

`mcpServers` object. Workspace `.lumen/mcp.json` and `mcp.json` are read after trust; `<data dir>/mcp.json` is always read. stdio MCP uses newline-delimited JSON framing; Streamable HTTP is also supported. Tool names are `mcp__<server>__<tool>`.

### Hooks

`.lumen/hooks.json` (flat or a `hooks` object). Events: `on_turn_complete`, `on_agent_complete`, `on_worktree_checkpoint`, `on_git_output`, `on_worktree_created`. Each entry is a command string or `{ "command": "…", "timeoutSeconds": N }` (1–3600); default timeout is 3 s, or 300 s for `on_worktree_created`. 4 KiB output per stream, JSON stdin. Runs after trust.

`.lumen/repo.json` holds per-repository workspace creation settings (`defaultBase`, `setupScript`, `setupTimeoutSeconds`, `includeGlobs`, `sparsePresets`). Its setup script runs only after the file is trusted for its exact bytes; grants live in `<data dir>/repo-trust.json`.

## CLI

| Command | Aliases | Summary |
| --- | --- | --- |
| `status [--json]` | — | Provider, model, and session summary |
| `sessions [--json]` | `ls` | List saved sessions |
| `ask [--workspace DIR] [--new] [--approvals auto\|deny] [--json] <prompt>` | `run`, `send` | Run one prompt headlessly |
| `session send [--workspace DIR] [--json] <prompt>` | — | Queue a prompt for the running desktop app |
| `file open [--workspace DIR] [--json] <path>` | — | Read a workspace file and queue it for the desktop app |
| `worktree list\|create\|remove\|sleep\|archive\|settings\|trust` | — | Manage git worktrees and repository settings |
| `remote [--bind ADDR] [--workspace DIR]` | — | SSH REPL server (default `127.0.0.1:2222`, needs `ssh` feature) |
| `companion [--bind ADDR] [--workspace DIR] [--insecure-http] [--tls-proxy]` | — | Companion PWA server (default `127.0.0.1:7341`; HTTPS with a local CA on network binds) |
| `serve` | — | Headless daemon: agent runs, queues, companion web app |
| `completions` | — | Shell completion script |
| `help` | — | Help text |

One table in `crates/lumen-cli/src/cli/spec.rs` feeds `--help`, completions, and the parser.

## Slash commands

`SLASH_COMMANDS` in `crates/lumen-state/src/slash/table.rs` (79 entries, 95 names including aliases).

| Area | Commands |
| --- | --- |
| Session | `/new`, `/stop`, `/retry`, `/clear`, `/undo`, `/rewind`, `/delete`, `/copy`, `/rename`, `/search`, `/sessions`, `/fork`, `/compact`, `/tree`, `/export` |
| Files and viewer | `/newfile`, `/newdir`, `/mv`, `/undelete`, `/cancel`, `/rm`, `/workspace` (`/cd`), `/files`, `/open`, `/close`, `/find`, `/grep`, `/preview` |
| Editor | `/edit`, `/save` (`/save!`), `/reload` (`/discard`), `/format`, `/format-on-save`, `/vim`, `/lsp`, `/diagnostics` (`/diag`) |
| UI | `/chat`, `/settings`, `/layout`, `/theme`, `/keys`, `/help` |
| Agent and runtime | `/mcp`, `/models`, `/model`, `/provider`, `/effort`, `/mode`, `/run`, `/status`, `/usage`, `/spawn` (`/agent`), `/agents`, `/debug` (`/dbg`), `/dap`, `/approvals` (`/approval`), `/keepawake` (`/awake`), `/notify`, `/terminal` (`/term`), `/inbox` |
| Workspace | `/diff`, `/quick`, `/jump`, `/note`, `/design`, `/tasks`, `/checkpoint`, `/worktree` (`/wt`), `/git`, `/browser` (`/url`), `/forge`, `/automate`, `/project`, `/plugin`, `/hooks`, `/cwd` |

`/help` and `SLASH_COMMANDS` are the single reference; tests verify routing and help consistency.

## Keymap

`crates/lumen-state/src/keymap/table.rs` (58 actions).

| Category | Actions |
| --- | --- |
| Global | Tabs, sessions, palette, settings, sidebar, inspector, stop |
| Tabs | Previous/next tab, close, new |
| Navigation | Quick Open, Jump, page navigation |
| Find | Find, next/previous match |
| Terminal | Terminal tab, split, scroll |
| Editor | Save, find in file, go to definition, format, problems panel, breakpoint |
| Text | Send, newline, Esc, scroll, copy, cut, paste, select all, undo, redo |

Defaults are split into macOS (`mac`) and other platforms (`other`). `Mod` is Command on macOS, Control elsewhere. `bindable` actions accept user overrides; `fixed` actions are owned by text fields, the editor, or the host and listed for reference only. Conflict detection, the Shortcuts settings pane, `/keys`, and palette shortcut labels read this table. `keybindings.json` overrides defaults.

## Settings panes

Seventeen panes: General, Appearance, Agent, MCP, Plugins, Automations, Editor, Terminal, Git, Projects, Repository, Notifications, Shortcuts, Mobile, Privacy, Advanced, About.

- Changes save immediately.
- Shortcuts builds rows from the keymap table and supports recording to rebind.
- Mobile lists companion devices, revoke, and QR pairing code.
- Privacy shows data size and cleanup actions.
- About shows version, update check, and crash-record guidance.
