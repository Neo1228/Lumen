# Environment variables

Runtime configuration read by Lumen processes and variables Lumen sets for child processes. Precedence between environment values and config files is documented in [Configuration and data directories](../getting-started/configuration.md).

## Data and runtime paths

| Variable | Purpose | Default when unset |
| --- | --- | --- |
| `LUMEN_HOME` | Override the data directory | Platform data directory (`$XDG_DATA_HOME/lumen/lumen`, `~/.lumen` on macOS, or the legacy data directory when only that one exists, `%APPDATA%\lumen\lumen`, `~/.local/share/lumen/lumen`) |
| `LUMEN_SEED_DATA` | Set `1`, `true`, `yes`, or `on` to seed the starter conversation on a fresh data directory. `0` forces clean | Clean |
| `LUMEN_RELEASES_URL` | Release feed URL for **Check for updates** | `updates.json` `releases_url`, otherwise the project GitHub releases |
| `LUMEN_PLUGIN_DIR` | Directory of the active plugin, set by Lumen for MCP servers declared by a plugin | Unset |
| `LUMEN_WINDOW_DEBUG` | Any value enables window-host debug logging | Unset |
| `LUMEN_FONTS` | `bundled` skips the system font scan and uses only the bundled fonts (and JetBrains Mono as the monospace face), so text measures identically on every machine. Used by `scripts/regression_gate.sh`, `scripts/screenshots.sh`, `scripts/capture.sh` and the headless tools. Bundled Geist + Pretendard cover Latin, Korean and symbols; a bundled NotoSansSC Han subset covers common Han glyphs and full Han coverage falls back to system fonts | System fonts plus bundled fonts |
| `LUMEN_PSEUDO_LOCALE` | `1` renders every message pseudo-localized (accented, bracketed, about 40% longer) to find hard-coded strings and truncation | Unset |
| `LUMEN_FONT_CACHE` | `off` or `0` disables the font scan cache | Cache enabled |
| `LUMEN_FONT_CACHE_DIR` | Directory for the font scan cache file | Platform cache directory (`~/Library/Caches/lumen` on macOS, `$XDG_CACHE_HOME/lumen` or `~/.cache/lumen` on Linux, `%LOCALAPPDATA%\lumen` on Windows) |

## Provider configuration

| Variable | Purpose |
| --- | --- |
| `OPENGATEWAY_API_KEY` | Single OpenGateway API key |
| `OPENGATEWAY_API_KEYS` | Comma, semicolon, or newline separated OpenGateway key rotation pool |
| `LUMEN_OPENGATEWAY_BASE_URL` | Primary OpenGateway base URL |
| `LUMEN_OPENGATEWAY_FALLBACK_URLS` | Comma, semicolon, or newline separated fallback base URLs |
| `LUMEN_PROVIDER_CONFIG` | Path to provider JSON (`opengateway`, `anthropic` and `gemini` sections: `base_url`, `api_key`, `api_keys`, `models`) |
| `ANTHROPIC_API_KEY`, `ANTHROPIC_API_KEYS` | Anthropic Messages API key or comma/semicolon/newline-separated pool |
| `LUMEN_ANTHROPIC_BASE_URL` | Anthropic Messages API base URL override |
| `GEMINI_API_KEY`, `GEMINI_API_KEYS` | Gemini generateContent API key or comma/semicolon/newline-separated pool |
| `LUMEN_GEMINI_BASE_URL` | Gemini generateContent API base URL override |
| `OPENAI_API_KEY`, `OPENAI_API_KEYS` | OpenAI-compatible chat (and dictation) keys; not sent to a base URL set in the provider file, which uses the file's keys |
| `LUMEN_OPENAI_BASE_URL`, `OPENAI_BASE_URL` | OpenAI-compatible base URL (default `https://api.openai.com/v1`) |
| `OLLAMA_HOST` | Ollama server, in the forms the Ollama CLI takes (`host`, `host:port` or a URL) |
| `LUMEN_MODELS_FILE` | Explicit `models.yml` path |
| `LUMEN_PROVIDER_RETRY_BASE_MS` | Retry backoff base in milliseconds (default 150) |
| `LUMEN_NATIVE_MAX_TURNS` | Lumen Native model round trips per user message (1–200, default 50) |
| `OPENAI_API_KEY` | Checked by onboarding readiness detection when OpenGateway variables are absent |
| `XDG_CONFIG_HOME` | Base for `$XDG_CONFIG_HOME/lumen/models.yml` |

`~/.omp/agent/.env` is read as a legacy key source for the OpenGateway, Anthropic and Gemini key variables. `~/.omp/agent/models.yml` is the last model-list fallback.

## Network and integration security

| Variable | Purpose |
| --- | --- |
| `LUMEN_ALLOW_INSECURE_HTTP` | Set `1` to allow non-loopback plain HTTP for OpenGateway base URLs and Jira base URLs |
| `LUMEN_SSH` | SSH client used for remote hosts (default `ssh` on `PATH`) |
| `LUMEN_TAILSCALE` | Path of the `tailscale` CLI |
| `LUMEN_COMPUTER_KILL_SWITCH` | `1`, `true` or `on` blocks all computer-use actions |
| `LUMEN_BROWSER`, `CHROME_PATH`, `CHROMIUM_PATH` | Explicit browser executable path |
| `LUMEN_WINDOWS_TERMINAL_DAEMON` | Set `1` on Windows to keep terminal shells running in the background daemon after the app quits. Off by default |
| `LINEAR_API_KEY` | Linear GraphQL API key |
| `JIRA_BASE_URL` | Jira Cloud base URL (HTTPS required unless insecure HTTP is explicitly allowed) |
| `JIRA_EMAIL` | Jira account email |
| `JIRA_API_TOKEN`, `JIRA_TOKEN` | Jira API token |

Non-loopback `http://` endpoints are ignored for credentialed providers unless `LUMEN_ALLOW_INSECURE_HTTP=1`. `gh` and `glab` use their own CLI credential stores.

## Secret storage

| Variable | Effect |
| --- | --- |
| `LUMEN_SECRET_BACKEND` | `file` skips the OS credential store and keeps secrets in the owner-only file (headless machines, CI, tests). |
| `LUMEN_BITBUCKET_API_BASE_URL` | Bitbucket API base for tests and proxies. |
| `BITBUCKET_ACCESS_TOKEN`, or `BITBUCKET_EMAIL` plus `BITBUCKET_API_TOKEN` | Bitbucket credentials when no account is saved. |
| `LUMEN_GITEA_URL`, `LUMEN_GITEA_TOKEN` | Gitea or Forgejo host and token when no account is saved. |
| `AZURE_DEVOPS_TOKEN`, `AZURE_DEVOPS_PAT`, `AZURE_DEVOPS_ACCESS_TOKEN`, `AZURE_DEVOPS_USERNAME` | Azure DevOps credentials when no account is saved. |

## Remote and companion

| Variable | Purpose |
| --- | --- |
| `LUMEN_REMOTE_PASSWORD` | Fixed login password for `lumen remote`. Generated and stored in `remote_password` when unset |



### Agent status hook variables

Every terminal pane receives these when managed agent status hooks are enabled (re-read from `endpoint.env` by the hook script on each call):

| Variable | Meaning |
| --- | --- |
| `LUMEN_AGENT_HOOK_PORT` | Loopback hook server port (`127.0.0.1`) |
| `LUMEN_AGENT_HOOK_TOKEN` | Per-launch token checked by the server (`X-Lumen-Agent-Hook-Token`) |
| `LUMEN_AGENT_HOOK_ENV` | `prod` or `dev` |
| `LUMEN_AGENT_HOOK_VERSION` | Protocol version (1) |
| `LUMEN_AGENT_HOOK_TRANSPORT` | `raw-json` |
| `LUMEN_AGENT_HOOK_ENDPOINT` | Absolute path of `endpoint.env` |
| `LUMEN_PANE_KEY` | Stable pane key (`pane:<dock group>`) used to attribute hook events |


## Runtime and child-process variables

| Variable | Purpose |
| --- | --- |
| `LUMEN_ORCHESTRATION_RUN_ID`, `LUMEN_ORCHESTRATION_TASK_ID`, `LUMEN_ORCHESTRATION_ROLE`, `LUMEN_ORCHESTRATION_WORKTREE`, `LUMEN_ORCHESTRATION_DISPATCH_ID`, `LUMEN_ORCHESTRATION_DEPTH`, `LUMEN_ORCHESTRATION_DATA_DIR` | Set for orchestration child agents (run/task identity, role, worktree, dispatch and data directory) |
| `LUMEN_PORT`, `LUMEN_WORKTREE`, `LUMEN_WORKSPACE_NAME`, `LUMEN_ROOT` | Workspace port, worktree path, workspace name and repository root, set for worktree scripts |
| `LUMEN_PROMPT` | Initial task prompt passed to an orchestration worker |
| `LUMEN_NOTEBOOK_PYTHON` | Python interpreter that runs notebook cells |
| `LUMEN_WHISPER_BIN`, `LUMEN_DICTATION_RECORDER` | Local dictation binary overrides (`whisper-cli`, recorder) |
| `LUMEN_MDNS_BIN`, `LUMEN_MDNS_TOOL` | mDNS advertiser binary/tool override for companion discovery |
| `LUMEN_PLUGIN_ID`, `LUMEN_PLUGIN_DATA`, `LUMEN_HOST_API` | Plugin identity, data directory and host API version for plugin processes |
| `LUMEN_COMPUTER_*` | Computer-use helper process variables |
| `LUMEN_SCENE_*` | Headless scene QA overrides |
| `LUMEN_LOGIN_ENVIRONMENT` | Set in children of a window that has the login shell's environment, so a Lumen started by Lumen does not ask the shell again |
| `MallocLargeCache`, `LUMEN_MALLOC_TUNED` | macOS: a desktop start runs with `MallocLargeCache=0` (set by the app bundle, or by one restart of the binary) so freed large blocks go back to the system; `LUMEN_MALLOC_TUNED=1` marks that Lumen set it, and neither is passed to children. A `MallocLargeCache` value you set yourself is kept and passed on |

## Hook and event variables

Set by Lumen when it runs hook or event commands.

| Variable | Purpose |
| --- | --- |
| `LUMEN_NOTIFY_CMD` | Command that receives the turn/agent completion payload in addition to workspace hooks |
| `LUMEN_EVENT` | Hook event name passed to hook commands |
| `LUMEN_HOOK_EVENT` | Alternate hook event name variable |

Hook commands receive a JSON payload on stdin. Secret-looking variables from Lumen's own environment are removed from hook processes.

## Shell and network environment

| Variable | Read by |
| --- | --- |
| `HOME`, `USERPROFILE` | Data, cache, and home paths |
| `XDG_DATA_HOME`, `XDG_CACHE_HOME`, `XDG_CONFIG_HOME` | Platform paths |
| `APPDATA`, `LOCALAPPDATA` | Windows paths |
| `PATH` | Tool, language-server, debug-adapter, and browser discovery |
| `SHELL`, `COMSPEC` | Default terminal shell |
| `USER`, `LOGNAME` | Terminal and environment fallback |
| `TZDIR` | Time-zone database override for automation schedules |
| `TMPDIR` | Temporary directory for jobs and test fixtures |

MCP stdio servers inherit only `HOME`, `LOGNAME`, `PATH`, `SHELL`, `TERM`, `USER`, `LANG`, `LC_ALL`, `TMPDIR`, `TZ`, and `LC_*`, plus the `env` block configured per server.

## Test and diagnostic variables

These are used by opt-in test suites, headless QA, and diagnostics rather than normal use.

| Variable | Purpose |
| --- | --- |
| `LUMEN_CHROME_E2E` | Enable the ignored real-browser CDP tests (including the live stream/input test) when set to `1` |
| `LUMEN_BENCH_STORE` | Headless persistence benchmark switch |
| `LUMEN_RECORD_GOLDEN` | Re-record the session store golden files |
| `LUMEN_VIM_FAIL_DUMP` | Vim test failure dump path |
| `LUMEN_CRASH_TEST_DIR` | Child-process crash recovery test data directory |
| `LUMEN_FIT_WIDTHS`, `LUMEN_STRICT_FIT` | Widths of the fit sweeps; enforce them outside macOS |
| `UPDATE_TOKEN_RATCHET`, `TOKEN_RATCHET_STRICT` | Rewrite, or strictly check, the design-token ratchet |
| `LUMEN_LOG_SLOW_TICKS` | Any value logs slow state ticks |

## Related pages

- [Configuration and data directories](../getting-started/configuration.md)
- [File formats and data layout](file-formats.md)
- [Security model](../architecture/security.md)
- [Documentation index](../README.md)

## Platform services

| Variable | Effect |
| --- | --- |
| `LUMEN_IPC_TOKEN` | Capability token the CLI and `lumen mcp serve` present to the app instead of the master token file |
| `LUMEN_NO_IPC` | Set to any value to keep the desktop app from opening its control endpoint |
| `LUMEN_TELEMETRY_DISABLED` | `1` forces telemetry off whatever the setting says |
| `DO_NOT_TRACK` | `1` forces telemetry off |
| `CI`, `GITHUB_ACTIONS`, `GITLAB_CI`, `BUILDKITE`, `TF_BUILD`, `JENKINS_URL` | Any of them forces telemetry off |
| `LUMEN_UPDATE_PUBKEY` | Build time: release public key compiled into the app; it overrides any key in `updates.json` |
| `LUMEN_UPDATE_KEY` | Path of the signing key used by `scripts/release_checksums.sh`; in the release workflow the secret holds the private key seed and signs `SHA256SUMS` |
