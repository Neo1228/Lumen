# CLI reference

The `lumen` binary opens the desktop app when no subcommand is given. Subcommands come from the command table in `crates/lumen-cli/src/cli/spec.rs`; `--help`, shell completions, and argument parsing all read that table.

## Global behavior

```text
lumen

Usage: lumen <command> [options]
```

| Rule | Behavior |
| --- | --- |
| Flags | `--flag value`, `--flag=value`, short forms such as `-w DIR`. `--` ends flag parsing |
| Unknown flag | Usage error `Unknown flag --name for command: <command>` with `validFlags`, `suggestions` and `nextSteps` in `--json` |
| Help | `lumen <command...> --help`, `lumen help <command>`, or `lumen <group> --help` print command or group help and exit 0; `lumen help <unknown>` exits 1 |
| Global flags | `--json` and `-h`/`--help` are accepted by every command and may precede the command name |
| Exit codes | `0` success, `1` failure (including usage errors); `lumen plugin` adds `2` for invalid input and `3` for approval needed; a duplicate `lumen serve` or a data directory already owned by the desktop app exits `3` |
| JSON output | With `--json`, success is `{"id":"local","ok":true,"result":...,"_meta":{"runtimeId":"local"}}` and failure is `{"id":"local","ok":false,"error":{"code":...,"message":...,"data"?:...},"_meta":{"runtimeId":null}}` on stdout; stderr stays quiet. `status --json` uses `id: "local-status"` and `_meta.runtimeId: "none"` offline |
| Error format | Without `--json`: the readable message followed by one `Next step: ...` line per recovery step on stderr |
| Unknown command | `Unknown command: <command>` plus `Next step: Did you mean: lumen ...` (`suggestions` and `nextSteps` in `--json`) and exit 1; `help <unknown>` prints the same block and root help |
| No command | Opens the desktop app (with optional path or `lumen://open` URL targets) |
| Completions | `lumen completions bash`, `zsh`, or `fish` |

## Opening paths and URLs

```text
lumen <path> [<path>...]
lumen --new-window [<path>]
lumen "lumen://open?path=%2Fpath%2Ffile.rs&line=12"
```

- Routed links open a page or select an item, and never install, connect or import by themselves: `lumen://settings[/<pane>]`, `lumen://plugins/<publisher.name>[?catalog=official|community|<https URL>]` (fills the plugin search and source fields), `lumen://bot/<id>[?botItem=<n>]`, `lumen://bot/access-request?t=<token>`, `lumen://<github|linear>/link?t=<token>`, `lumen://skills/share/<id>` and `lumen://bots/share/<id>`. A running window receives them through the `open.link` control method.
- A folder opens as the workspace; a file opens in the nearest ancestor workspace (`.git`, `.lumen`, or `Cargo.toml`, else the file's parent) and reveals `line` when given.
- `path` is percent-decoded. Relative paths resolve from the launch directory, `~` expands to the home directory, and `file://` prefixes inside `path` are accepted. `line` must be 1 or greater.
- Launch targets are parsed before headless flags; `--new-window`, `--scene`, `--snap`, `--script`, `--tree`, `--size`, `--scale`, and `--at` and their values are skipped as framework flags.
- The first desktop window per data directory holds `desktop.lock`. A later plain launch with targets forwards them to the running window through `cli-queue.json` (`cli-queue.lock`) and exits 0; with no targets it exits without opening a second window. A missing path exits 1; a malformed URL exits 2.
- `--new-window [path]` starts a new desktop window as its own process (without taking `desktop.lock`). The path or URL opens in that window; when the target workspace is already owned by another live window, Lumen asks that window to come forward and exits 0. Without a path, the window opens in the launch directory (or the home directory when another window owns the launch directory).

## Commands

| Command | Aliases | Summary |
| --- | --- | --- |
| `status [--json]` | — | Readiness report (`appRunning`, `pid`, `desktopWindowStatus`, `runtimeState`, `runtimeReachable`, `runtimeConnectionState`, `runtimeId`, `graphState`); JSON is `{target, app, runtime, graph}`. The text form exits 1 while the runtime is down |
| `sessions [--json]` | `ls` | List saved sessions |
| `ask [flags] <prompt>` | `run`, `send` | Run one prompt headlessly and print the answer |
| `session send [flags] <prompt>` | — | Queue a prompt for the running desktop app |
| `file open [flags] <path>` | — | Open a workspace file as a tab in the desktop app |
| `worktree list [flags]` | — | List Git worktrees |
| `worktree create [flags]` | — | Create a Git worktree next to the repository |
| `worktree remove [flags]` | — | Remove a linked Git worktree |
| `orchestrate <verb> [flags]` | — | Start, drive and coordinate multi-agent task graphs |
| `remote [flags]` | — | Serve an SSH session REPL |
| `companion [flags]` | — | Serve the companion web app over HTTP |
| `serve [flags]` | — | Run the headless daemon with agent runs, queues, and the companion server |
| `open <path>...` | — | Open files or folders in the running app (control endpoint, queue file when no app runs) |
| `workspaces [--json]` | — | List the workspaces and windows of the running app |
| `approvals [approve\|deny <id>]` | — | List, approve or deny tool requests waiting in the running app |
| `ipc status\|issue\|tokens\|revoke <id>\|rotate` | — | Inspect the control endpoint and manage its capability tokens |
| `mcp serve [--caps LIST]` | — | Serve Lumen to other agents as an MCP server on stdio |
| `update check\|keygen\|sign\|verify` | — | Check for a release; make and use release-signing keys |
| `telemetry [status\|log\|preview\|delete\|endpoint <url>]` | — | Inspect or delete the local telemetry log |
| `crash [list\|show <id>\|delete [id]\|endpoint <url>]` | — | Inspect, delete or configure local crash reports |
| `completions <bash\|zsh\|fish>` | — | Print a shell completion script |
| `version` | `--version`, `-v` | Print the bare version string |
| `help` | `--help`, `-h` | Show help |

## Extended command groups

The table also carries the reference-compatible groups: `bot`, `linear`, `jira`, `slack`, `google`, `gmail`, `calendar`, `drive`, `docs`, `sheets`, `contacts`, `orchestration`, `computer`, `emulator`, `tab`, `terminal`, `agent`, `automations`, `repo`, `worktree`, `environment`, `host`, `vm`, `terminal-daemon`, `mcp`, `plugin`, `account`, `auth`, `pair`, `profile`, `skills`, `artifacts`, `reference`, `webhooks`, `ports`, `diagnostics`, `extension`, `workspace cleanup`, and the browser automation verbs (`click`, `type`, `mouse`, `cookie`, `storage`, `dialog`, `capture`, `snapshot`, ...). Groups act on Lumen's own stores and the running app's control endpoint; commands that need an external account report that they are unavailable until the account is connected in Settings.

## Flags by command

### `status`, `sessions`

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | — | Machine-readable output on stdout |

`sessions --json` returns an array of objects with `index`, `id`, `parent_id`, `title`, `messages`, and `updated`.

### `ask`

```text
lumen ask [--workspace DIR] [--new] [--approvals auto|deny] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `-w`, `--workspace` | `DIR` | Workspace directory. Must exist |
| `--new` | — | Start a new session for this prompt |
| `--approvals` | `auto\|deny` | `deny` (default) refuses mutating tools; `auto` allows every tool call. `ask` is rejected headlessly |
| `--json` | — | Machine-readable output on stdout |

- `lumen ask` runs a headless state with external polling disabled and session-only persistence. It does not inherit the desktop approval policy.
- The prompt is passed to the model as text. `!cmd` and `/cmd` lines are not executed as shell or app commands.
- Wall-clock limit is 300 seconds. Exit code 1 applies when the answer is an error or empty.
- The prompt can begin with `-` after `--`.

### `session send`, `file open`

| Flag | Value | Description |
| --- | --- | --- |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--json` | — | Machine-readable output on stdout |

- `session send <prompt>` writes a request to `cli-queue.json` in the data directory. The running desktop app or `lumen serve` consumes it. With `--json` the output contains `queued`, `file`, `prompt`, and `workspace`.
- `file open <path>` resolves the path inside the workspace (or current directory when `--workspace` is omitted), refuses paths outside the workspace, non-regular files, and files over 512 KiB, and asks the running app to open it as a tab without printing file contents. `--line`, `--column` and `--focus` are forwarded when live; a live error is returned instead of falling back to the queue, which is used only when no app answers.

### `worktree`

| Subcommand | Flags | Description |
| --- | --- | --- |
| `worktree list` | `--repo PATH`, `--json` | List Git worktrees as porcelain entries with sleeping/archived state in JSON and `[sleeping]`/`[archived]` tags in text |
| `worktree create` | `--repo PATH`, `--name NAME`, `--branch B`, `--base REF`, `--fetch`, `--sparse PRESET\|PATHS`, `--link ITEM`, repeatable `--prompt TEXT`, `--setup-script CMD`, `--setup-timeout SECONDS`, `--no-setup`, `--json` | Create a worktree next to the repository |
| `worktree remove` | `--repo PATH`, `--name NAME`, `--path DIR`, `--delete-branch`, `-f`/`--force`, `--json` | Remove a linked worktree. `--force` allows removal with local changes |
| `worktree sleep` | `--repo PATH`, `--name NAME`, `--path DIR`, `--wake`, `--json` | Sleep a linked worktree, or wake it with `--wake` |
| `worktree archive` | `--repo PATH`, `--name NAME`, `--path DIR`, `--restore`, `--json` | Archive a linked worktree, or restore it with `--restore` |
| `worktree settings` | `--repo PATH`, `--base REF`, `--setup-script CMD`, `--setup-timeout SECONDS`, `--include-globs LIST`, `--json` | Read or update `.lumen/repo.json` |
| `worktree trust` | `--repo PATH`, `--hooks`, `--untrust`, `--json` | Trust or untrust `.lumen/repo.json` (or `.lumen/hooks.json` with `--hooks`) |

`--repo` defaults to the current directory. `worktree create` copies `.worktreeinclude` entries and `includeGlobs` from `.lumen/repo.json`, uses `defaultBase` when `--base` is omitted, applies sparse-checkout presets or comma-separated paths, and runs trusted `on_worktree_created` hooks plus the trusted repository setup script (or an explicit `--setup-script`, bounded by `--setup-timeout`); `--no-setup` skips setup. `--fetch` fetches the base ref from the remote first. `--link` reads an issue or pull request (`#42`, a forge URL or `owner/repo#42`) and fills the name, branch, base and prompt; with `--prompt` flags, prompts run headlessly in order after creation, otherwise the linked prompt is printed or returned in JSON. Invalid branch names, existing destinations, and Git failures exit with code 1; bad arguments exit with code 2. `worktree sleep` and `worktree archive` update `workspace-nav.json` in the data directory, so automations skip hidden workspaces.

### `remote`

```text
lumen remote [--bind ADDR] [--workspace DIR] [--show-password]
lumen remote --stdio [--data-dir DIR] [--workspace DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:2222`) |
| `-w`, `--workspace` | `DIR` | Workspace directory. Must exist |
| `--show-password` | — | Print the generated login password once |
| `--stdio` | — | Serve the line-delimited JSON protocol on stdin/stdout for an SSH remote workspace; conflicts with `--bind` and `--show-password` |
| `--data-dir` | `DIR` | Data directory for `--stdio` (default: the Lumen data dir) |

`--stdio` requests are one JSON object per line with `id` and `op`: `hello`, `list_workspaces` (`root`), `open_workspace` (`path`), `list_dir` (`path`), `read_file` (`path`), `prompt` (`text`), `quit`. Replies are `{"id":N,"ok":true,...}` or `{"id":N,"ok":false,"error":"..."}`. Paths escaping the active workspace and the same remote-restricted slash commands as the REPL are refused; prompts run on the remote headless state with tool approvals denied.

Default builds include the `ssh` feature. Without it, `lumen remote` exits 2 with a feature message. See [Remote, serve, and companion](../guide/remote-companion.md).

### `companion`

```text
lumen companion [--bind ADDR] [--workspace DIR] [--insecure-http] [--tls-proxy]
                [--tailscale] [--tailscale-cert] [--no-mdns]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:7341`) |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--insecure-http` | — | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | — | An HTTPS reverse proxy on loopback ends TLS; the device cookie is `Secure` |
| `--tailscale` | — | Run `tailscale serve --bg <port>` and listen on loopback behind it (`--tls-proxy` cookies, MagicDNS URL) |
| `--tailscale-cert` | — | Fetch a certificate with `tailscale cert` into `<data dir>/companion-tailscale/`, bind `0.0.0.0`, and serve it directly |
| `--no-mdns` | — | Do not advertise `_lumen._tcp` with `dns-sd`/`avahi-publish-service` |

A non-loopback bind serves HTTPS with a local CA by default, or with the `tailscale cert` certificate when present (see [companion TLS](../architecture/companion-tls.md)). `--tls-proxy` on a non-loopback bind without `--insecure-http` exits 2. `--tailscale` requires the CLI, a loopback bind and a MagicDNS name; `--tailscale-cert` cannot be combined with `--tailscale`, `--tls-proxy` or `--insecure-http` and refuses a loopback bind.

### `serve`

```text
lumen serve [--bind ADDR] [--workspace DIR] [--approvals ask|auto|deny] [--insecure-http] [--tls-proxy]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:7341`) |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--approvals` | `ask\|auto\|deny` | Tool approvals (default `ask`: a paired device answers) |
| `--insecure-http` | — | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | — | An HTTPS reverse proxy on loopback ends TLS |

A non-loopback bind serves HTTPS with a local CA by default. `--tls-proxy` on a non-loopback bind without `--insecure-http` exits 2. The daemon holds `serve.lock` in the data directory; only one daemon runs per data directory. It is a full writer of the data directory, so run it instead of the desktop app.

### `completions`

```text
lumen completions <bash|zsh|fish>
```

Prints a completion script generated from the command table. Source it from your shell profile or write it to the shell's completion directory. An unknown shell exits 2.

## Desktop and headless flags

When no subcommand is present, the application host adds its own flags.

| Flag | Value | Effect |
| --- | --- | --- |
| `--snap PATH` | file path | Render the runtime scene to an offscreen texture and write PNG |
| `--tree [PATH]` | optional file path | Print or write element tree, layout rects, keys, roles, labels, handlers |
| `--a11y` | — | Print deterministic accessibility tree |
| `--script FILE` | JSON file | Replay `click`, `wait`, `frames`, and `snap` events on a virtual clock |
| `--scene NAME` | scene name | Apply a named state modifier before rendering |
| `--size WxH` | logical size | Set viewport size. Each side is bounded after scaling to 16,384 device pixels |
| `--scale N` | number | Snapshot scale (default 1) |
| `--at SECONDS` | number | Advance animation clock before snapshot (maximum 86,400) |
| `--window` | — | Open a native window (default) |
| `--new-window [PATH]` | optional path or URL | Start another desktop window process; skips the single-window lock and joins the shared window registry |
| `-V`, `--version` | — | Print `lumen <version>` and exit 0 |
| `-h`, `--help` | — | Print subcommands, then framework flags |
| `<path>` / `lumen://open?...` | positional | Launch target opened by the running or new desktop window; see [Opening paths and URLs](#opening-paths-and-urls) |

Headless mode (`--snap`, `--tree`, `--script`, `--a11y`, `--version`, `--help`) needs no display server.

## Related pages

- [Install and build](../getting-started/install.md)
- [Sessions and history](../guide/sessions.md)
- [Workspaces and worktrees](../guide/workspaces-worktrees.md)
- [Remote, serve, and companion](../guide/remote-companion.md)
- [Environment variables](environment.md)


## Agent status hooks

```text
lumen agent hooks on [--json] [--home DIR]
lumen agent hooks off [--json] [--home DIR]
lumen agent hooks status [--json] [--home DIR]
lumen agent status [--json]
```

`hooks on` writes the hook script and adds the managed entry to each of the 23 agent CLI configs under the home directory (explicit user action, the CLI equivalent of the settings consent dialog). `hooks off` removes only Lumen's entries and restores untouched configs byte-for-byte. `hooks status` prints one row per agent (`installed`, `partial`, `not_installed` or `error`) with config path and event counts. `agent status` prints the persisted last-status rows (`pane key`, state, agent type and detail); `--json` emits the same data as JSON.

## Orchestration

`lumen orchestrate` drives multi-agent runs (`lumen-orchestrate` is the same CLI as a standalone binary for agents). Every verb accepts `--data-dir DIR` (default: `LUMEN_HOME`, else the platform data directory) and `--json`.

| Verb | Key flags | Behavior |
| --- | --- | --- |
| `start` | `--goal TEXT` or `--plan FILE`, `--repo PATH`, `--base REF`, `--depth N` | Creates a run. Without `--plan`, the coordinator agent decomposes the goal into a task graph |
| `run` | start flags, `--timeout SECS`, `--poll-ms MS`, `--no-recover` | Starts a run and drives it: recovers stale tasks, dispatches ready tasks into worktrees, evaluates gates, retries and timeouts |
| `add-task` | `--run ID`, `--id ID`, `--title`, `--prompt`, `--deps a,b`, `--agent PROG`, `--gate tests\|review\|none`, `--test-cmd "..."`, `--retries N`, `--timeout SECS` | Adds a node to a run's DAG (cycles, unknown deps and duplicate ids are rejected) |
| `list` / `status` | `--run ID` | Lists runs, or prints the task graph with states, attempts, summaries, errors and messages |
| `tick` | `--run ID`, `--wait`, `--timeout SECS` | One scheduler step, or drive until terminal |
| `send` | `--run ID`, `--from A`, `--to B`, `--subject`, `--body`, `--kind status\|question\|answer\|handoff\|review\|...` | Posts a mailbox message (`to` may be a task id, `coordinator` or `*`) |
| `inbox` | `--run ID`, `--agent ID`, `--peek` | Returns unread messages for an agent and marks them read; `--peek` leaves them unread |
| `done` | `--run ID`, `--task ID`, `--status ok\|failed`, `--summary TEXT` | Reports a task result; starts gates and unblocks dependents |
| `gate` | `--run ID`, `--task ID`, `--approve` / `--reject`, `--note TEXT` | Resolves a task waiting on a review gate |
| `recover` | `--run ID`, `--drive` | Requeues tasks left active by a previous process from the JSONL store |
| `cancel` | `--run ID`, `--task ID` | Cancels a run or one task |
| `wait` | `--run ID`, `--timeout SECS` | Waits for a run to leave `running` |
| `config` | `--concurrency`, `--retries`, `--timeout`, `--coordinator-agent/-args`, `--worker-agent/-args`, `--reviewer-agent/-args`, `--coordinator-prompt`, `--prompt-file`, `--tests-gate on\|off`, `--review-gate on\|off`, `--test-command "..."`, `--max-depth`, `--auto-release` | Reads or updates `<data>/orchestration/config.json` |
| `serve` | `--bind 127.0.0.1`, `--port 47823` | Runs the loopback HTTP API (bearer token in `api.json`, mode 0600) |
| `api` | — | Prints the running loopback endpoint and token |
| `mcp` | — | Runs the orchestration MCP server over stdio (newline-delimited JSON-RPC) |

Agent contract: the runtime sets `LUMEN_ORCHESTRATION_RUN_ID`, `_TASK_ID`, `_ROLE`, `_WORKTREE`, `_DISPATCH_ID`, `_DEPTH`, `_DATA_DIR` and `LUMEN_PROMPT`, runs the configured `program args... <prompt>` in the task's worktree (no shell), and reads the worker result from a JSON line on stdout (`{"status":"ok\|failed","summary":"..."}`) or from a `done` call. Reviewers answer `{"approved":true\|false,"summary":"..."}`.

Loopback API routes (all but `GET /health` need `Authorization: Bearer <token>`): `GET /runs`, `GET /runs/latest`, `GET /runs/<id>`, `GET /runs/<id>/inbox?agent=&peek=1`, `POST /runs/<id>/send`, `POST /runs/<id>/done`, `POST /runs/<id>/gate`, `POST /runs/<id>/cancel`, `POST /runs` (`{goal, repo?, base?, plan?}`).

MCP tools: `orchestrate_start`, `orchestrate_status`, `orchestrate_list`, `orchestrate_add_task`, `orchestrate_send`, `orchestrate_inbox`, `orchestrate_done`, `orchestrate_gate`, `orchestrate_tick`, `orchestrate_recover`, `orchestrate_cancel`, `orchestrate_config`, `orchestrate_inbox_info` (standalone `lumen orchestrate mcp`), and `lumen_orchestration_*` on the app-driving `lumen mcp serve` server.

When the Lumen desktop app is running for the same data directory, the verbs go through its control endpoint (`orchestration.*`; tokens need `orchestrate`, reads need `read`) so its engine and dashboard see the run; without the app they use the store directly.

### Control commands

`workspaces`, `approvals`, `open`, `session send` and `file open` talk to the running app through its private control endpoint (see the [IPC reference](ipc.md)) with the master token in `<data dir>/runtime/token` or `LUMEN_IPC_TOKEN`. `session send`, `file open` and `open` fall back to the queue file when no app answers; the other commands need the app and report `unavailable` otherwise. `mcp serve` is documented in the [MCP guide](../guide/mcp-server.md); `update`, `telemetry` and `crash` in the [updates guide](../guide/updates.md) and the [telemetry and crash guide](../guide/telemetry-and-crash-reports.md).
