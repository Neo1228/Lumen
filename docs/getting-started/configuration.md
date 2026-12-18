# Configuration and data directories

Lumen uses one data directory and one `.lumen/` directory per workspace. The desktop app, CLI, and companion server share the same path rules.

## Data directory lookup order

| Order | Condition | Path |
| --- | --- | --- |
| 1 | `LUMEN_HOME` is set | `$LUMEN_HOME` |
| 2 | `XDG_DATA_HOME` is set | `$XDG_DATA_HOME/lumen/lumen` |
| 3 | macOS | `~/.lumen/lumen` |
| 4 | Windows (`APPDATA`) | `%APPDATA%\lumen\lumen` |
| 5 | Other (Linux) | `~/.local/share/lumen/lumen` |

For isolated runs, set `LUMEN_HOME` to a temporary directory. Add `LUMEN_SEED_DATA=1` to seed the starter conversation on a fresh data directory.

## Data directory contents

| File or directory | Purpose |
| --- | --- |
| `sessions.json` | Sessions, tabs, layout, and settings snapshot (schema v4) |
| `sessions.log.jsonl` | Append-only snapshot and delta recovery log |
| `sessions.lock` | Session store lock |
| `transcripts/` | Cold transcript storage |
| `draft.json` | Unsent composer draft |
| `preferences.json` | Language, notifications, font sizes, wrapping, terminal preferences |
| `keybindings.json` | User keybinding overrides |
| `mcp.json` | User MCP server definitions |
| `workspace-trust.json` | Workspace hook and MCP trust grants |
| `plugin-state.json` | Plugin trust and enable state |
| `automations.json`, `automations.runs.jsonl` | Automation definitions and run history |
| `projects.json` | Multi-repository projects |
| `onboarding.json` | Onboarding completion marker |
| `updates.json` | Update release URL |
| `companion.json`, `companion-state.json` | Companion pairing and snapshot |
| `cli-queue.json` | CLI requests queued for the desktop app |
| `terminals.json`, `debug-state.json` | Terminal snapshots, breakpoints, and debug state |
| `workspace-nav.json`, `quick-commands.json` | Workspace list preferences and quick commands |
| `crash.json` | Local panic record |
| `browser-screenshots/`, `browser-history.json`, `design-annotations.json` | Browser captures, history, Design Mode annotations |
| `exports/` | `/export` Markdown output |

See [File formats and data layout](../reference/file-formats.md) for fields.

## Per-workspace `.lumen/`

| Path | Purpose |
| --- | --- |
| `.lumen/hooks.json` | Lifecycle hook commands; never run before trust |
| `.lumen/mcp.json` | Workspace MCP servers; never started before trust |
| `.lumen/plugins/<id>/lumen-plugin.json` | Repository plugin manifest |
| `.lumen/notes/*.md` | Markdown notes |
| `.lumen/launch.json`, `.lumen/tasks.json` | Debug launch configurations and tasks (fallback: `.vscode/`) |
| `.worktreeinclude` | Relative paths copied into new worktrees |

`mcp.json` is also read from the workspace root.

## Provider configuration precedence

OpenGateway API keys merge in this order, removing duplicates:

1. Environment variables `OPENGATEWAY_API_KEYS`, `OPENGATEWAY_API_KEY`
2. `opengateway.api_keys` in `LUMEN_PROVIDER_CONFIG`
3. The same variables in `~/.omp/agent/.env`

Base URL order: `LUMEN_OPENGATEWAY_BASE_URL` → provider config `opengateway.base_url` → default URL → `LUMEN_OPENGATEWAY_FALLBACK_URLS`. A non-loopback `http://` URL is ignored unless `LUMEN_ALLOW_INSECURE_HTTP=1`, because API keys would cross the network in clear text.

Model list lookup order:

1. `opengateway.models` in `LUMEN_PROVIDER_CONFIG`
2. `LUMEN_MODELS_FILE`
3. `$XDG_CONFIG_HOME/lumen/models.yml`
4. `~/.config/lumen/models.yml`
5. `~/.omp/agent/models.yml`

Retry backoff base is `LUMEN_PROVIDER_RETRY_BASE_MS` (default 150 ms). Lumen Native round trips per user message are bounded by `LUMEN_NATIVE_MAX_TURNS` (1–200, default 6).

## Where settings persist

- Change UI settings in the **Settings** tab (17 panes). Changes save immediately.
- Session state, layout, approval policy, Vim mode, and format-on-save live in `sessions.json`.
- Language, notification detail, font sizes, terminal shell, scrollback, and wrapping live in `preferences.json`.
- Key overrides live in `keybindings.json` or are recorded from the Shortcuts pane.

## Related pages

- [Environment variables](../reference/environment.md)
- [File formats and data layout](../reference/file-formats.md)
- [Settings keys and panes](../reference/settings.md)
- [Security model](../architecture/security.md)
- [Documentation index](../README.md)
