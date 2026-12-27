# Configuration and data directories

Lumen uses one data directory and one `.lumen/` directory per workspace. The desktop app, CLI, and companion server share the same path rules.

## Data directory lookup order

| Order | Condition | Path |
| --- | --- | --- |
| 1 | `LUMEN_HOME` is set | `$LUMEN_HOME` |
| 2 | `XDG_DATA_HOME` is set | `$XDG_DATA_HOME/lumen/lumen` |
| 3 | macOS | `~/.lumen` |
| 4 | Windows (`APPDATA`) | `%APPDATA%\lumen\lumen` |
| 5 | Other (Linux) | `~/.local/share/lumen/lumen` |

When the directory from this table does not exist but one left by an earlier release does, Lumen keeps using the earlier one in place (see `LUMEN_HOME` in [Environment variables](../reference/environment.md)).

For isolated runs, set `LUMEN_HOME` to a temporary directory. Add `LUMEN_SEED_DATA=1` to seed the starter conversation on a fresh data directory.

## Data directory contents

| File or directory | Purpose |
| --- | --- |
| `sessions.json` | Sessions, tabs, layout, and settings snapshot (schema v4) |
| `sessions.log.jsonl` | Incremental session journal: header, recovery checkpoint and deltas |
| `sessions.lock` | Session store lock |
| `transcripts/` | Cold transcript storage |
| `draft.json` | Unsent composer draft |
| `preferences.json` | Language, notifications, font sizes, wrapping, terminal preferences |
| `keybindings.json` | User keybinding overrides |
| `mcp.json` | User MCP server definitions |
| `workspace-trust.json` | Workspace hook and MCP trust grants |
| `mcp-tools.json` | Approved MCP tool definitions |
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
| `usage.jsonl` | Bounded per-turn usage ledger for the Stats page |
| `provider.json` | Account profiles and active provider block when `LUMEN_PROVIDER_CONFIG` is unset (0600) |
| `model-catalog.json`, `tool-oauth.json` | Reported models and commands; MCP sign-in tokens (0600) |
| `skills-state.json` | Disabled skills and commands from the Skills page |
| `content-pins.json` | Approved contents of skills, commands and project instruction files |
| `exports/` | `/export` Markdown output and usage CSV exports |

See [File formats and data layout](../reference/file-formats.md) for fields.

## Per-workspace `.lumen/`

| Path | Purpose |
| --- | --- |
| `.lumen/hooks.json` | Lifecycle hook commands; never run before trust |
| `.lumen/mcp.json` | Workspace MCP servers; never started before trust |
| `.lumen/plugins/<id>/lumen-plugin.json` | Repository plugin manifest |
| `.lumen/notes/*.md` | Markdown notes |
| `.lumen/todos.json` | Workspace todo list written by the `todo` tool and shown in the chat panel |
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

Retry backoff base is `LUMEN_PROVIDER_RETRY_BASE_MS` (default 150 ms). Lumen Native round trips per user message are bounded by `LUMEN_NATIVE_MAX_TURNS` (1–200, default 50).

Direct API providers read keys and endpoints in the same way:

| Provider | Environment | Provider config section | Default base URL |
| --- | --- | --- | --- |
| `anthropic` | `ANTHROPIC_API_KEYS`, `ANTHROPIC_API_KEY`, `LUMEN_ANTHROPIC_BASE_URL` | `anthropic.api_keys` / `api_key`, `base_url`, `models` | `https://api.anthropic.com` |
| `gemini` | `GEMINI_API_KEYS`, `GEMINI_API_KEY`, `LUMEN_GEMINI_BASE_URL` | `gemini.api_keys` / `api_key`, `base_url`, `models` | `https://generativelanguage.googleapis.com` |

Keys merge in the order environment, provider config section, then `~/.omp/agent/.env`. A non-loopback `http://` base URL is ignored unless `LUMEN_ALLOW_INSECURE_HTTP=1`. When no `models` list is configured, Anthropic offers Claude Sonnet 4.5, Claude Haiku 4.5 and Claude Opus 4.1; Gemini offers Gemini 2.5 Pro and Gemini 2.5 Flash.

## Where settings persist

- Change UI settings in the **Settings** view (24 panes in six groups, opened with `Cmd/Ctrl+,`); it takes over the whole window and returns to the previous tab when closed. Changes save immediately.
- Session state, layout, approval policy, Vim mode, and format-on-save live in `sessions.json` and its `sessions.log.jsonl` journal.
- Language, notification detail, font sizes, terminal shell, scrollback, and wrapping live in `preferences.json`.
- Key overrides live in `keybindings.json` or are recorded from the Keyboard shortcuts pane.

## Related pages

- [Environment variables](../reference/environment.md)
- [File formats and data layout](../reference/file-formats.md)
- [Settings keys and panes](../reference/settings.md)
- [Security model](../architecture/security.md)
- [Documentation index](../README.md)
