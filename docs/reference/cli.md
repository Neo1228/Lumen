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

| Command | Aliases | Flags | Summary |
| --- | --- | --- | --- |
| `status` | — | --json | Show provider, model and session summary |
| `policy` | — | --json | Show the [administrator policy](../guide/administrator-policy.md) in force |
| `sessions` | ls | --json | List saved sessions |
| `agent` | — | --json --home DIR hooks <on\|off\|status> \| status | Manage agent status hooks and show last agent status |
| `sessions show` | — | --limit N --json <id> | Read one session's messages from the running app |
| `ask` | run, send | --workspace DIR --new --permission refuse\|plan\|edit\|auto\|full --approvals auto\|deny --json <prompt> | Run one prompt headlessly and print the answer |
| `session send` | — | --workspace DIR --json <prompt> | Queue a prompt for the running desktop app |
| `file open` | — | --workspace DIR --line N --column N --worktree REF --focus --json <path> | Open a workspace file as a tab in the desktop app |
| `worktree list` | — | --repo PATH --json | List git worktrees |
| `worktree create` | — | --repo PATH --name NAME --branch B --base REF --fetch --sparse PRESET\|PATHS --link ITEM --prompt TEXT --setup-script CMD --setup-timeout SECONDS --no-setup --json | Create a git worktree next to the repository |
| `worktree remove` | — | --repo PATH --name NAME --path DIR --delete-branch --force --json | Remove a linked git worktree |
| `worktree set` | — | --repo PATH --name NAME --path DIR --comment TEXT --status TOKEN --json | Set the comment and status a workspace shows |
| `worktree sleep` | — | --repo PATH --name NAME --path DIR --wake --json | Sleep a worktree or wake it |
| `worktree archive` | — | --repo PATH --name NAME --path DIR --restore --json | Archive a worktree or restore it |
| `worktree group create` | — | --name NAME --repo PATH --base REF --branch-prefix P --fetch --no-setup --json | Create one worktree branch across several repositories |
| `worktree group list` | — | --json | List tasks that span several repositories |
| `worktree group status` | — | --name NAME --json | Show each repository of a task |
| `worktree group resume` | — | --name NAME --no-setup --json | Create the worktrees a task still misses |
| `worktree group remove` | — | --name NAME --force --json | Remove the worktrees of a task, or roll back a partial one |
| `worktree settings` | — | --repo PATH --base REF --branch-prefix P --setup-script CMD --setup-timeout SECONDS --include-globs GLOBS --json | Read or change repository settings in .lumen/repo.json |
| `worktree trust` | — | --repo PATH --hooks --untrust --json | Trust or untrust repository setup settings |
| `remote` | — | --bind ADDR --workspace DIR --show-password | Serve an SSH session REPL for mobile and server use |
| `companion` | — | --bind ADDR --workspace DIR --insecure-http --tls-proxy | Serve the companion web app over HTTP or HTTPS |
| `serve` | — | --bind ADDR --workspace DIR --permission ask\|plan\|edit\|auto\|full\|refuse --approvals ask\|auto\|deny --insecure-http --tls-proxy --port PORT --no-pairing --tailscale --json | Run the headless daemon: agent runs, queues and the companion web app |
| `orchestrate` | — | --json --run ID --goal TEXT --repo PATH --plan FILE --agent ID --to ID --from ID --task ID --status ok\|failed --summary TEXT --subject TEXT --body TEXT --approve --reject --peek --wait --timeout SECONDS <start\|run\|status\|send\|inbox\|done\|...> | Run and coordinate multi-agent task graphs |
| `plugin new` | — | --profile data\|declarative\|mcp\|command --dir DIR --json <id> | Create a plugin folder from a template |
| `plugin validate` | — | --json [folder] | Check a plugin's manifest and every file it names |
| `plugin pack` | — | --out DIR --json [folder] | Pack a plugin into a deterministic .lumenplugin archive |
| `plugin install` | — | --catalog NAME --ref REF --approve FINGERPRINT --json <git URL\|folder\|zip\|catalog id> | Install a plugin from a git URL, a folder or an archive |
| `plugin list` | — | --json | List plugins and their state |
| `plugin inspect` | — | --json <id> | Show a plugin's permissions, contributions and origin |
| `plugin trust` | — | --yes <id> | Review and grant a plugin's permissions |
| `plugin untrust` | — | <id> | Withdraw consent from a plugin |
| `plugin enable` | — | --approve FINGERPRINT <id> | Enable a plugin |
| `plugin disable` | — | <id> | Disable a plugin |
| `plugin update` | — | --check --approve FINGERPRINT --json [id] | Update installed plugins from where they came from |
| `plugin uninstall` | — | --keep-data <id> | Remove an installed plugin |
| `plugin audit` | — | --limit N --json [id] | Show the plugin capability audit log |
| `plugin logs` | — | <id> | Show a plugin's log |
| `plugin catalog` | — | --key HEX --catalog NAME --seed HEX --out FILE --json <list\|add\|remove\|search\|install\|sign> [args] | Browse, search and install from plugin catalogs; sign an index |
| `plugin schema` | — | — | Print the manifest JSON Schema |
| `plugin api` | — | — | Print the host API methods, capabilities and versions |
| `ipc status` | — | --json | Show whether the app's control endpoint is running |
| `ipc issue` | — | --label NAME --caps LIST --ttl SECONDS --json | Issue a scoped control token (secret shown once) |
| `ipc tokens` | — | --json | List scoped control tokens |
| `ipc revoke` | — | --json <token-id> | Revoke a scoped control token |
| `ipc watch` | — | --topics LIST --once --json | Stream push events from the running app |
| `ipc rotate` | — | — | Replace the master control token |
| `workspaces` | — | --json | List workspaces of the running app |
| `approvals` | — | --json | List tool requests waiting for approval |
| `approvals approve` | — | --json --without-viewing <id> | Approve one pending tool request |
| `approvals deny` | — | --json <id> | Deny one pending tool request |
| `open` | — | --json <path>... | Open files or folders in the running app |
| `window list` | — | --json | List open Lumen windows |
| `window focus` | — | --json <window> | Focus an open window by id, workspace path or title |
| `project list` | — | --json | List durable projects and their member repos |
| `notes list` | — | --json | List the current workspace's notes |
| `notes add` | — | --json <text> | Append a note to the current workspace |
| `runs` | — | --json | Show running agents, queued prompts and busy state |
| `browser tabs` | — | --json | List tabs of the in-app browser |
| `browser navigate` | — | --json <url> | Navigate the in-app browser to an http(s) URL |
| `open-url` | — | --url URL --json <url> | Open an http(s) URL in the running app's browser |
| `quit` | — | --json | Ask the running app to quit |
| `mcp serve` | — | --caps LIST | Serve Lumen to other agents as an MCP server on stdio |
| `mcp proxy` | — | --server NAME, --root DIR, --agent ID, --gates host\|deny\|pre, --extra-root DIR | Serve one configured MCP server to an agent, under Lumen's rules |
| `hook gate` | — | --agent ID --data-dir DIR | Apply the workspace's gate hooks to an agent CLI's tool call |
| `hook everywhere` | — | --data-dir DIR <on\|off> | Apply the gate hooks to agent CLIs outside Lumen's terminals too |
| `update check` | — | --channel stable\|beta --url URL --json | Check for a newer Lumen release |
| `update keygen` | — | --out DIR | Create a release-signing key pair |
| `update sign` | — | --key FILE --comment TEXT <file> | Sign a release file (writes <file>.minisig) |
| `update verify` | — | --pub FILE --sig FILE <file> | Verify a release file's signature |
| `telemetry` | — | --json [status\|log\|preview\|delete\|endpoint <url>] | Inspect or delete the local telemetry log |
| `crash` | — | --json [list\|show <id>\|delete [id]\|endpoint <url>] | Inspect, delete or configure local crash reports |
| `completions` | — | <bash\|zsh\|fish> | Print a shell completion script |
| `version` | --version, -V | — | Show the version |
| `help` | --help, -h | — | Show this help |
| `account list` | — | --agent claude\|codex | List managed Claude and Codex sign-ins |
| `account add` | — | --agent claude\|codex | Sign in to a new Claude or Codex account in this terminal |
| `account select` | — | --agent claude\|codex --account ID | Choose the account new launches use (default returns to the CLI login) |
| `account rm` | — | --agent claude\|codex --account ID | Remove a managed account and its sign-in folder |
| `pair new` | — | — | Issue a one-time pairing code for the running companion server |
| `pair devices` | — | — | List paired devices |
| `pair revoke` | — | --device ID <device-id> | Revoke a paired device |
| `workspace cleanup preview` | — | --repo PATH | List linked worktrees and why each is kept or removable |
| `workspace cleanup run` | — | --repo PATH | Remove merged, clean and fully pushed worktrees and their branches |
| `linear status` | — | — | Check that Linear is connected |
| `linear list` | — | --limit N | List Linear issues |
| `linear search` | — | --limit N <query> | Search Linear issues |
| `linear issue` | — | <key> | Read one issue with its comments and statuses |
| `linear create` | — | --title TEXT --description TEXT --team KEY | Create a Linear issue |
| `linear comment add` | — | --body TEXT <key> | Comment on an issue |
| `linear status set` | — | --state NAME <key> | Move an issue to another status |
| `jira status` | — | — | Check that Jira is connected |
| `jira list` | — | --limit N | List Jira issues |
| `jira search` | — | --limit N <query> | Search Jira issues |
| `jira issue` | — | <key> | Read one issue with its comments and statuses |
| `jira create` | — | --title TEXT --description TEXT --project KEY --type NAME | Create a Jira issue |
| `jira comment add` | — | --body TEXT <key> | Comment on an issue |
| `jira status set` | — | --state NAME <key> | Move an issue to another status |
| `goto` | — | --workspace DIR <url> | Open a URL in the workspace browser |
| `snapshot` | — | --workspace DIR | Print the page as numbered elements |
| `click` | — | --workspace DIR --index N --selector CSS --x N --y N --button left\|right\|middle | Click an element or a point in the workspace browser |
| `type` | — | --workspace DIR --index N --selector CSS <text> | Type text into a field of the workspace browser |
| `screenshot` | — | --workspace DIR --out FILE | Save the browser page as PNG |
| `eval` | — | --workspace DIR <expression> | Run JavaScript in the page and print the result |
| `wait` | — | --workspace DIR --selector CSS --text TEXT --url PART --ms N --timeout-ms N | Wait for a selector, text, URL or time |
| `network` | — | --workspace DIR --limit N | Show recent network requests of the workspace browser |
| `back` | — | — | Go back in the desktop app browser tab |
| `forward` | — | — | Go forward in the desktop app browser tab |
| `reload` | — | — | Reload the desktop app browser tab |
| `tab list` | — | --workspace DIR | List workspace browser tabs |
| `tab create` | — | --workspace DIR --url URL | Open a browser tab |
| `tab switch` | — | --workspace DIR --id ID | Activate a browser tab |
| `tab close` | — | --workspace DIR --id ID | Close a browser tab |
| `computer capabilities` | — | — | List the computer-use actions the settings allow |
| `computer stop` | — | — | Stop computer use in every agent until it is released in Settings |
| `computer screenshot` | — | --out FILE | Save a desktop screenshot as PNG |
| `computer activate` | — | --app NAME | Bring an application to the front |
| `computer move` | — | --app NAME --x N --y N | Move the pointer |
| `computer click` | — | --app NAME --x N --y N --button left\|right\|middle --count N | Click at a point |
| `computer drag` | — | --app NAME --from-x N --from-y N --to-x N --to-y N | Drag between two points |
| `computer type-text` | — | --app NAME --text TEXT | Type text into an application |
| `computer press-key` | — | --app NAME --key CHORD | Press a key or chord such as cmd+c |
| `computer scroll` | — | --app NAME --x N --y N --delta-x N --delta-y N | Scroll at a point |
| `agent list` | — | — | Show running agents and queued prompts |
| `agent show` | — | --id ID <id> | Show where a session is |
| `agent read` | — | --id ID --limit N <id> | Read a session |
| `agent send` | — | --id ID --text TEXT <id> | Send a prompt to a session |
| `agent hooks status` | — | — | Show agent status hooks |
| `agent hooks off` | — | — | Remove agent status hooks |
| `agent hooks on` | — | — | Install agent status hooks |
| `agent installed` | — | — | Show which agent CLIs are on PATH |
| `agent models` | — | — | Show the selected provider and model |
| `artifacts list` | — | — | List artifacts |
| `artifacts share` | — | --file <file> | Put an HTML or Markdown file online at your sharing target |
| `artifacts update` | — | --file <file> | Send a new version of a file you shared |
| `artifacts unshare` | — | --file <file> | Take a shared file offline, by its path |
| `artifacts delete` | — | --id ID <id> | Take a shared file offline, by its id |
| `automations list` | — | — | List automations |
| `automations show` | — | --id ID <id> | Show one automation |
| `automations create` | — | --name NAME --prompt TEXT --schedule CRON --workspace DIR | Create a scheduled automation |
| `automations edit` | — | --id ID --name NAME --prompt TEXT --schedule CRON --workspace DIR <id> | Change an automation |
| `automations remove` | — | --id ID <id> | Remove an automation |
| `automations run` | — | --id ID <id> | Run an automation now in the desktop app |
| `automations runs` | — | --limit N | Show automation run history |
| `bot list` | — | — | List bots |
| `clipboard read` | — | — | Print the clipboard |
| `clipboard write` | — | --text TEXT | Copy text to the clipboard |
| `worktree show` | — | --worktree PATH | Resolve a worktree |
| `worktree activate` | — | --worktree PATH | Open a worktree in the desktop app |
| `worktree current` | — | — | Print the current worktree |
| `worktree ps` | — | --repo PATH | List worktrees of a repository |
| `terminal list` | — | — | List terminal tabs of the desktop app |
| `terminal read` | — | --cursor N --limit N | Read terminal output |
| `terminal send` | — | --text TEXT --enter | Send input to the active terminal |
| `terminal create` | — | — | Open a terminal tab |
| `terminal close` | — | — | Close the active terminal tab |
| `terminal switch` | — | --index N | Switch terminal tab |
| `terminal rename` | — | --title TITLE | Rename the active terminal tab |
| `diagnostics memory` | — | — | Show memory use of this process |
| `host list` | — | — | List saved SSH hosts |
| `host rm` | — | --host NAME | Remove a saved SSH host |
| `file diff` | — | --path PATH <path> | Open a file diff in the desktop app |
| `file open-changed` | — | — | Open every changed file in the desktop app |
| `mcp list` | — | — | List configured MCP servers |
| `ports` | — | — | List listening ports that belong to the current folder |
| `project setups` | — | --project ID | List project folders |
| `project setup-existing-folder` | — | --project ID --path DIR --display-name NAME --base-ref REF | Add a folder to a project |
| `project setup-update` | — | --setup NAME --display-name NAME --path DIR --base-ref REF | Change a project folder |
| `project setup-delete` | — | --setup NAME | Remove a folder from its project |
| `repo list` | — | — | List registered repositories |
| `repo add` | — | --path DIR | Register a repository |
| `repo show` | — | --repo ID | Show a repository |
| `repo set-base-ref` | — | --repo ID --ref REF | Set the default base ref |
| `repo search-refs` | — | --repo ID --query TEXT | Search branches and tags |
| `search` | — | <query> | Search saved session titles |
| `skills installed` | — | — | List installed skills |
| `skills list` | — | — | List skills |
| `skills remove` | — | --skill SKILL | Move a user or workspace skill to the Trash |
| `skills share` | — | --skill SKILL | Put the skills you name behind one link |
| `skills get` | — | --topic NAME <topic> | Print a skill |
| `skills install` | — | --skill SKILL --all --agent AGENT --local --force --dry-run | Give your agents the skills that come with Lumen |
| `skills update` | — | --skill SKILL --all --agent AGENT --local --force --dry-run | Bring the installed Lumen skills up to this build |
| `terminal-daemon status` | — | — | Report whether the terminal daemon is running and which sessions it holds |
| `terminal-daemon restart` | — | --yes | Stop the terminal daemon and its shells; the next terminal starts a new one |
| `terminal-daemon run` | — | — | Run the terminal daemon in the foreground (the app starts it by itself) |
| `emulator list` | — | --worktree WORKTREE | Show which emulators are attached to the worktree |
| `emulator devices` | — | --worktree WORKTREE | List every iOS simulator and Android device, running or not |
| `emulator attach` | — | --worktree WORKTREE --focus --device DEVICE [device] | Start a device if needed and attach it to the worktree |
| `emulator tap` | — | --device DEVICE --emulator ID --worktree WORKTREE --x X --y Y <x> <y> | Tap a point; 0 0 is the top left corner, 1 1 the bottom right (Android) |
| `emulator type` | — | --text TEXT --device DEVICE --emulator ID --worktree WORKTREE <text> | Type one line of plain ASCII text (Android) |
| `emulator gesture` | — | --points JSON --device DEVICE --emulator ID --worktree WORKTREE | Swipe from the first to the last of the points (Android) |
| `emulator button` | — | --device DEVICE --emulator ID --worktree WORKTREE --name NAME <name> | Press a device button such as home (Android) |
| `emulator rotate` | — | --device DEVICE --emulator ID --worktree WORKTREE --orientation ORIENTATION <orientation> | Rotate device |
| `emulator exec` | — | --command COMMAND --device DEVICE --emulator ID --worktree WORKTREE | Run a command on the device: adb shell on Android, a simctl verb on iOS |
| `emulator kill` | — | --device DEVICE --emulator ID --worktree WORKTREE | Detach the emulator; the device keeps running |
| `emulator shutdown` | — | --device DEVICE --emulator ID --worktree WORKTREE | Detach the emulator and switch the device off |
| `emulator install` | — | --device DEVICE --emulator ID --worktree WORKTREE --path PATH --reinstall <apkPath> | Install an app: an APK, or a simulator .app on iOS |
| `emulator launch` | — | --device DEVICE --emulator ID --worktree WORKTREE --package PACKAGE --activity ACTIVITY <package> | Open an app by its package or bundle id |
| `emulator permissions` | — | --device DEVICE --emulator ID --worktree WORKTREE --op OP --package PACKAGE --permission PERMISSION <grant\|revoke\|reset> [package] [permission] | Give or take an app permission, or reset them all |
| `emulator ax` | — | --device DEVICE --emulator ID --worktree WORKTREE | Print what is on screen as an accessibility tree (Android) |
| `emulator logcat` | — | --device DEVICE --emulator ID --worktree WORKTREE --lines LINES | Print the latest log lines of the device (Android) |
| `plugin catalog list` | — | — | List the plugin catalogs |
| `plugin catalog add` | — | --ref REF --approve APPROVE --key HEX <ownerrepo\|git-url> | Add a plugin catalog, once you confirm it with --approve |
| `plugin catalog rm` | — | <id\|name\|url> | Remove a plugin catalog |
| `plugin create` | — | --dir DIR --template TEMPLATE --id IDENTIFIER --name NAME <dir> | Start a plugin project from a template |

## Extended command groups

Every listed command does its work or exits non-zero.

- `account` manages the Claude and Codex sign-ins of the Accounts pane. `account add` runs the CLI's own login in the current terminal and keeps the account only when it signed in. `account select --account default` returns to the CLI's own login.
- `pair devices` and `pair revoke` edit the companion's device list; a running server honours a revoke on its next request. `pair new` issues a one-time code to a running server.
- `workspace cleanup preview|run` covers the linked worktrees of `--repo`. `run` removes only worktrees that are merged, clean, fully pushed, unlocked and not the current directory, with their branches.
- `linear` and `jira` use the accounts of Settings > Integrations (or `LINEAR_API_KEY` / `JIRA_*`).
- `goto`, `snapshot`, `click`, `type`, `screenshot`, `eval`, `wait`, `network` and `tab` drive the open workspace browser through the agent browser tools, under the same switch and origin allow-list. `back`, `forward` and `reload` act on the desktop app's tab.
- `computer` uses the computer-use tools and needs that switch turned on; `computer stop` works either way. Input commands take `--app`; coordinates are pixels of a `computer screenshot`.
- `terminal` commands act on the running desktop app.

`lumen doctor` prints the certificate store HTTPS uses (on Linux and BSD, `SSL_CERT_FILE` or `SSL_CERT_DIR` and its path when one replaces the system's) and the proxy in force, without credentials.

## Flags by command

### `status`, `sessions`

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | — | Machine-readable output on stdout |

`sessions --json` returns an array of objects with `index`, `id`, `parent_id`, `title`, `messages`, and `updated`.

### `ask`

```text
lumen ask [--workspace DIR] [--new] [--permission refuse|plan|edit|auto|full] [--approvals auto|deny] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `-w`, `--workspace` | `DIR` | Workspace directory. Must exist |
| `--new` | — | Start a new session for this prompt |
| `--permission` | `refuse\|plan\|edit\|auto\|full` | What the agent may do; nobody is asked, so what would ask is refused (default: ask, or the stored permission when that is stricter). `ask` is rejected headlessly |
| `--approvals` | `auto\|deny` | Replaced by `--permission`; works for one more release |
| `--json` | — | Machine-readable output on stdout |

- `lumen ask` runs a headless state with external polling disabled and session-only persistence. The permission stored by the desktop app never lets it do more, and the run stores none of its own.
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
| `worktree group create` | `--name NAME`, repeatable `--repo PATH`, `--base REF`, `--branch-prefix P`, `--fetch`, `--no-setup`, `--json` | Create the same branch in several repositories as one task. A partial failure exits with an error and says how to retry or remove |
| `worktree group list` | `--json` | List tasks across repositories |
| `worktree group status` | `--name NAME`, `--json` | Show each repository's state, changed files and commits |
| `worktree group resume` | `--name NAME`, `--no-setup`, `--json` | Create the worktrees still missing |
| `worktree group remove` | `--name NAME`, `-f`/`--force`, `--json` | Remove the task's worktrees. Refuses to delete uncommitted or ignored files without `--force` |
| `worktree settings` | `--repo PATH`, `--base REF`, `--branch-prefix P`, `--setup-script CMD`, `--setup-timeout SECONDS`, `--include-globs LIST`, `--json` | Read or update `.lumen/repo.json` |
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
                [--tailscale] [--tailscale-cert] [--no-mdns] [--any-tailnet-user]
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
| `--any-tailnet-user` | — | With `--tailscale`, answer every tailnet account, not only this computer's owner |

A non-loopback bind serves HTTPS with a local CA by default, or with the `tailscale cert` certificate when present (see [companion TLS](../architecture/companion-tls.md)). `--tls-proxy` on a non-loopback bind without `--insecure-http` exits 2. `--tailscale` requires the CLI, a loopback bind and a MagicDNS name; `--tailscale-cert` cannot be combined with `--tailscale`, `--tls-proxy` or `--insecure-http` and refuses a loopback bind.

### `serve`

```text
lumen serve [--bind ADDR] [--workspace DIR] [--permission ask|plan|edit|auto|full|refuse] [--approvals ask|auto|deny] [--insecure-http] [--tls-proxy] [--tailscale] [--any-tailnet-user] [--port PORT] [--no-pairing] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b`, `--bind` | `ADDR` | Listen address (default `127.0.0.1:7341`) |
| `-w`, `--workspace` | `DIR` | Workspace directory |
| `--permission` | `ask\|plan\|edit\|auto\|full\|refuse` | What the agent may do without asking (default: ask, or the stored permission when that is stricter; a paired device answers) |
| `--approvals` | `ask\|auto\|deny` | Replaced by `--permission`; works for one more release |
| `--insecure-http` | — | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | — | An HTTPS reverse proxy on loopback ends TLS |
| `--tailscale` | — | Publish the loopback listener on your tailnet with `tailscale serve` |
| `--any-tailnet-user` | — | With `--tailscale`, answer every tailnet account, not only this computer's owner |
| `--port` | `PORT` | Listen on `127.0.0.1:PORT` |
| `--no-pairing` | — | Do not print a pairing code |

When a phone can reach the address (tailnet or non-loopback bind), the banner shows a QR code of the pair page. `lumen pair new` issues another pairing code while the server runs.

A non-loopback bind serves HTTPS with a local CA by default. `--tls-proxy` on a non-loopback bind without `--insecure-http` exits 2. The daemon holds `serve.lock` in the data directory; only one daemon runs per data directory. It is a full writer of the data directory, so run it instead of the desktop app.

### `completions`

```text
lumen completions <bash|zsh|fish>
```

Prints a completion script generated from the command table. Source it from your shell profile or write it to the shell's completion directory. An unknown shell exits 2.

## Flags by command (generated)

### `policy`

```text
lumen policy [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `doctor`

```text
lumen doctor [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `status`

```text
lumen status [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `sessions`

```text
lumen sessions [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `agent`

```text
lumen agent [--json] [--home DIR] hooks <on|off|status> | status
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |
| `--home` | `DIR` | Home directory holding agent configs |

### `sessions show`

```text
lumen sessions show [--limit N] [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most recent messages to read |
| `--json` | `-` | Machine-readable output on stdout |

### `ask`

```text
lumen ask [--workspace DIR] [--new] [--permission refuse|plan|edit|auto|full] [--approvals auto|deny] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace directory |
| `--new` | `-` | Start a new session for this prompt |
| `--permission` | `refuse\|plan\|edit\|auto\|full` | What the agent may do; nobody is asked, so what would ask is refused (default: ask, or the stored permission when that is stricter) |
| `--approvals` | `auto\|deny` | Replaced by --permission; works for one more release |
| `--json` | `-` | Machine-readable output on stdout |

### `session send`

```text
lumen session send [--workspace DIR] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace directory |
| `--json` | `-` | Machine-readable output on stdout |

### `file open`

```text
lumen file open [--workspace DIR] [--line N] [--column N] [--worktree REF] [--focus] [--json] <path>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace directory |
| `--line` | `N` | Line to reveal |
| `--column` | `N` | Column to reveal |
| `--worktree` | `REF` | Worktree selector |
| `--focus` | `-` | Focus the opened tab |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree list`

```text
lumen worktree list [--repo PATH] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree create`

```text
lumen worktree create [--repo PATH] [--name NAME] [--branch B] [--base REF] [--fetch] [--sparse PRESET|PATHS] [--link ITEM] [--prompt TEXT] [--setup-script CMD] [--setup-timeout SECONDS] [--no-setup] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--branch` | `B` | Branch to create (default: the name) |
| `--base` | `REF` | Start point |
| `--fetch` | `-` | Fetch the base ref from the remote first |
| `--sparse` | `PRESET\|PATHS` | Sparse-checkout preset name or comma-separated paths |
| `--link` | `ITEM` | Link an issue or PR (#42 or URL) |
| `--prompt` | `TEXT` | Prompt to run after creation in order (repeatable) |
| `--setup-script` | `CMD` | Setup script to run |
| `--setup-timeout` | `SECONDS` | Setup timeout |
| `--no-setup` | `-` | Skip hooks and the setup script |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree remove`

```text
lumen worktree remove [--repo PATH] [--name NAME] [--path DIR] [--delete-branch] [--force] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--path` | `DIR` | Worktree directory |
| `--delete-branch` | `-` | Also delete its branch |
| `--force` | `-` | Remove even with local changes |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree set`

```text
lumen worktree set [--repo PATH] [--name NAME] [--path DIR] [--comment TEXT] [--status TOKEN] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name (with --repo) |
| `--path` | `DIR` | Worktree directory (default: here) |
| `--comment` | `TEXT` | One line about the current work |
| `--status` | `TOKEN` | todo, in-progress, in-review, completed |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree sleep`

```text
lumen worktree sleep [--repo PATH] [--name NAME] [--path DIR] [--wake] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--path` | `DIR` | Worktree directory |
| `--wake` | `-` | Wake a sleeping worktree |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree archive`

```text
lumen worktree archive [--repo PATH] [--name NAME] [--path DIR] [--restore] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--path` | `DIR` | Worktree directory |
| `--restore` | `-` | Restore an archived worktree |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree group create`

```text
lumen worktree group create [--name NAME] [--repo PATH] [--base REF] [--branch-prefix P] [--fetch] [--no-setup] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Task name (branch and folder stem) |
| `--repo` | `PATH` | A repository of the task (repeat) |
| `--base` | `REF` | Start point in every repository |
| `--branch-prefix` | `P` | Branch prefix where a repository sets none |
| `--fetch` | `-` | Fetch each base ref from its remote first |
| `--no-setup` | `-` | Skip hooks and setup scripts |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree group list`

```text
lumen worktree group list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree group status`

```text
lumen worktree group status [--name NAME] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Task name |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree group resume`

```text
lumen worktree group resume [--name NAME] [--no-setup] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Task name |
| `--no-setup` | `-` | Skip hooks and setup scripts |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree group remove`

```text
lumen worktree group remove [--name NAME] [--force] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Task name |
| `--force` | `-` | Delete uncommitted and ignored files too |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree settings`

```text
lumen worktree settings [--repo PATH] [--base REF] [--branch-prefix P] [--setup-script CMD] [--setup-timeout SECONDS] [--include-globs GLOBS] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--base` | `REF` | Default base branch |
| `--branch-prefix` | `P` | Branch prefix for tasks across repositories |
| `--setup-script` | `CMD` | Repository setup script |
| `--setup-timeout` | `SECONDS` | Setup script timeout |
| `--include-globs` | `GLOBS` | Comma-separated include globs |
| `--json` | `-` | Machine-readable output on stdout |

### `worktree trust`

```text
lumen worktree trust [--repo PATH] [--hooks] [--untrust] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--hooks` | `-` | Trust .lumen/hooks.json instead |
| `--untrust` | `-` | Withdraw the trust grant |
| `--json` | `-` | Machine-readable output on stdout |

### `remote`

```text
lumen remote [--bind ADDR] [--workspace DIR] [--show-password]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bind` | `ADDR` | Listen address (default 127.0.0.1:2222) |
| `--workspace` | `DIR` | Workspace directory |
| `--show-password` | `-` | Print the generated login password |

### `companion`

```text
lumen companion [--bind ADDR] [--workspace DIR] [--insecure-http] [--tls-proxy]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bind` | `ADDR` | Listen address (default 127.0.0.1:7341) |
| `--workspace` | `DIR` | Workspace directory |
| `--insecure-http` | `-` | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | `-` | An HTTPS reverse proxy on loopback ends TLS; the device cookie is Secure |

### `serve`

```text
lumen serve [--bind ADDR] [--workspace DIR] [--permission ask|plan|edit|auto|full|refuse] [--approvals ask|auto|deny] [--insecure-http] [--tls-proxy] [--port PORT] [--no-pairing] [--tailscale] [--any-tailnet-user] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bind` | `ADDR` | Listen address (default 127.0.0.1:7341) |
| `--workspace` | `DIR` | Workspace directory |
| `--permission` | `ask\|plan\|edit\|auto\|full\|refuse` | What the agent may do without asking (default: ask, or the stored permission when that is stricter; a paired device answers) |
| `--approvals` | `ask\|auto\|deny` | Replaced by --permission; works for one more release |
| `--insecure-http` | `-` | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | `-` | An HTTPS reverse proxy on loopback ends TLS; the device cookie is Secure |
| `--port` | `PORT` | Listen port (shorthand for --bind 127.0.0.1:PORT) |
| `--no-pairing` | `-` | Do not print a pairing code |
| `--tailscale` | `-` | Publish on your tailnet with `tailscale serve` (HTTPS, loopback listener) |
| `--any-tailnet-user` | `-` | With --tailscale, answer every tailnet account, not only this computer's owner |
| `--json` | `-` | Machine-readable output on stdout |

### `orchestrate`

```text
lumen orchestrate [--json] [--run ID] [--goal TEXT] [--repo PATH] [--plan FILE] [--agent ID] [--to ID] [--from ID] [--task ID] [--status ok|failed] [--summary TEXT] [--subject TEXT] [--body TEXT] [--approve] [--reject] [--peek] [--wait] [--timeout SECONDS] <start|run|status|send|inbox|done|...>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |
| `--run` | `ID` | Run id (default: latest) |
| `--goal` | `TEXT` | Goal to decompose into a task graph |
| `--repo` | `PATH` | Repository for per-task worktrees |
| `--plan` | `FILE` | Task-graph JSON file |
| `--agent` | `ID` | Agent for inbox or task override |
| `--to` | `ID` | Message recipient task id, coordinator or * |
| `--from` | `ID` | Message sender |
| `--task` | `ID` | Task id |
| `--status` | `ok\|failed` | Task result status |
| `--summary` | `TEXT` | Task result summary |
| `--subject` | `TEXT` | Message subject |
| `--body` | `TEXT` | Message or task body |
| `--approve` | `-` | Approve a review gate |
| `--reject` | `-` | Reject a review gate |
| `--peek` | `-` | Read inbox without marking messages read |
| `--wait` | `-` | Drive until the run finishes |
| `--timeout` | `SECONDS` | Wait timeout |

### `plugin new`

```text
lumen plugin new [--profile data|declarative|mcp|command] [--dir DIR] [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `data\|declarative\|mcp\|command` | Execution profile (default declarative) |
| `--dir` | `DIR` | Parent folder (default the current folder) |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin validate`

```text
lumen plugin validate [--json] [folder]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin pack`

```text
lumen plugin pack [--out DIR] [--json] [folder]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--out` | `DIR` | Output folder (default <folder>/dist) |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin install`

```text
lumen plugin install [--catalog NAME] [--ref REF] [--approve FINGERPRINT] [--json] <git URL|folder|zip|catalog id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--catalog` | `NAME` | Install from this catalog only |
| `--ref` | `REF` | Git ref or commit to install |
| `--approve` | `FINGERPRINT` | Approve the installed code fingerprint |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin list`

```text
lumen plugin list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin inspect`

```text
lumen plugin inspect [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin trust`

```text
lumen plugin trust [--yes] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `-` | Consent to everything the plugin asks for |

### `plugin untrust`

```text
lumen plugin untrust <id>
```

No command-specific flags.

### `plugin enable`

```text
lumen plugin enable [--approve FINGERPRINT] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--approve` | `FINGERPRINT` | Approve the plugin code fingerprint |

### `plugin disable`

```text
lumen plugin disable <id>
```

No command-specific flags.

### `plugin update`

```text
lumen plugin update [--check] [--approve FINGERPRINT] [--json] [id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--check` | `-` | Only report whether an update exists |
| `--approve` | `FINGERPRINT` | Approve the updated code fingerprint |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin uninstall`

```text
lumen plugin uninstall [--keep-data] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--keep-data` | `-` | Keep the plugin's stored data and secrets |

### `plugin audit`

```text
lumen plugin audit [--limit N] [--json] [id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Entries to show (default 50) |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin logs`

```text
lumen plugin logs <id>
```

No command-specific flags.

### `plugin catalog`

```text
lumen plugin catalog [--key HEX] [--catalog NAME] [--seed HEX] [--out FILE] [--json] <list|add|remove|search|install|sign> [args]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `HEX` | Ed25519 public key the catalog must be signed with |
| `--catalog` | `NAME` | Use one catalog only |
| `--seed` | `HEX` | Signing seed (sign): 64 hex characters |
| `--out` | `FILE` | Output file (sign; default replaces the index) |
| `--json` | `-` | Machine-readable output on stdout |

### `plugin schema`

```text
lumen plugin schema
```

No command-specific flags.

### `plugin api`

```text
lumen plugin api
```

No command-specific flags.

### `ipc status`

```text
lumen ipc status [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `ipc issue`

```text
lumen ipc issue [--label NAME] [--caps LIST] [--ttl SECONDS] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--label` | `NAME` | What the token is for |
| `--caps` | `LIST` | Comma-separated capabilities: read, open, prompt, approve, workspaces, notes, browser, orchestrate, admin |
| `--ttl` | `SECONDS` | Expire the token after this long |
| `--json` | `-` | Machine-readable output on stdout |

### `ipc tokens`

```text
lumen ipc tokens [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `ipc revoke`

```text
lumen ipc revoke [--json] <token-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `ipc watch`

```text
lumen ipc watch [--topics LIST] [--once] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--topics` | `LIST` | Comma-separated event topics (default: all) |
| `--once` | `-` | Exit after the first event |
| `--json` | `-` | Machine-readable output on stdout |

### `ipc rotate`

```text
lumen ipc rotate
```

No command-specific flags.

### `workspaces`

```text
lumen workspaces [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `approvals`

```text
lumen approvals [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `approvals approve`

```text
lumen approvals approve [--json] [--without-viewing] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |
| `--without-viewing` | `-` | Also allow the files listed as not shown (binary or too large) |

A request is approved only after `lumen approvals` printed it. A file whose content cannot be shown (binary, or over 8 MiB) is listed with its type, size and SHA-256, and approving it takes `--without-viewing`.

### `approvals deny`

```text
lumen approvals deny [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `open`

```text
lumen open [--json] <path>...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `window list`

```text
lumen window list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `window focus`

```text
lumen window focus [--json] <window>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `project list`

```text
lumen project list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `notes list`

```text
lumen notes list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `notes add`

```text
lumen notes add [--json] <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `runs`

```text
lumen runs [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `browser tabs`

```text
lumen browser tabs [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `browser navigate`

```text
lumen browser navigate [--json] <url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `open-url`

```text
lumen open-url [--url URL] [--json] <url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--url` | `URL` | http(s) URL to open in the in-app browser |
| `--json` | `-` | Machine-readable output on stdout |

### `quit`

```text
lumen quit [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `mcp serve`

```text
lumen mcp serve [--caps LIST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--caps` | `LIST` | Capabilities to expose as tools (default: read) |

### `mcp proxy`

```text
lumen mcp proxy --server NAME --root DIR [--agent ID] [--gates host|deny|pre] [--extra-root DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--server` | `NAME` | Configured MCP server to serve |
| `--root` | `DIR` | Workspace of the chat |
| `--agent` | `ID` | Agent the gate hooks are told |
| `--gates` | `host\|deny\|pre` | Gates the chat runs itself |
| `--extra-root` | `DIR` | Further folder of the chat |

Lumen's Claude Code, Codex and ACP chats start this command; you do not need to run it yourself. See [MCP servers for Claude Code, Codex and ACP agents](../guide/extensions.md#mcp-servers-for-claude-code-codex-and-acp-agents).

### `hook gate`

```text
lumen hook gate --agent ID [--data-dir DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `ID` | Agent CLI whose hook payload is on stdin |
| `--data-dir` | `DIR` | Lumen data directory |

### `hook everywhere`

```text
lumen hook everywhere <on|off> [--data-dir DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--data-dir` | `DIR` | Lumen data directory |

### `update check`

```text
lumen update check [--channel stable|beta] [--url URL] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--channel` | `stable\|beta` | Release channel to check |
| `--url` | `URL` | Release feed to check |
| `--json` | `-` | Machine-readable output on stdout |

### `update keygen`

```text
lumen update keygen [--out DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--out` | `DIR` | Directory for the new signing key |

### `update sign`

```text
lumen update sign [--key FILE] [--comment TEXT] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `FILE` | Signing key file |
| `--comment` | `TEXT` | Trusted comment |

### `update verify`

```text
lumen update verify [--pub FILE] [--sig FILE] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--pub` | `FILE` | Public key file |
| `--sig` | `FILE` | Signature file |

### `telemetry`

```text
lumen telemetry [--json] [status|log|preview|delete|endpoint <url>]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `crash`

```text
lumen crash [--json] [list|show <id>|delete [id]|endpoint <url>]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `-` | Machine-readable output on stdout |

### `uninstall`

```text
lumen uninstall [--yes] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `-` | Remove what the list shows (default: dry run) |
| `--json` | `-` | Machine-readable output on stdout |

### `completions`

```text
lumen completions <bash|zsh|fish>
```

No command-specific flags.

### `version`

```text
lumen version
```

No command-specific flags.

### `help`

```text
lumen help
```

No command-specific flags.

### `account list`

```text
lumen account list [--agent claude|codex]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `claude\|codex` | Agent CLI |

### `account add`

```text
lumen account add [--agent claude|codex]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `claude\|codex` | Agent CLI |

### `account select`

```text
lumen account select [--agent claude|codex] [--account ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `claude\|codex` | Agent CLI |
| `--account` | `ID` | Account id from account list |

### `account rm`

```text
lumen account rm [--agent claude|codex] [--account ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `claude\|codex` | Agent CLI |
| `--account` | `ID` | Account id from account list |

### `pair new`

```text
lumen pair new
```

No command-specific flags.

### `pair devices`

```text
lumen pair devices
```

No command-specific flags.

### `pair revoke`

```text
lumen pair revoke [--device ID] <device-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `ID` | Device id |

### `workspace cleanup preview`

```text
lumen workspace cleanup preview [--repo PATH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository (default: current directory) |

### `workspace cleanup run`

```text
lumen workspace cleanup run [--repo PATH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository (default: current directory) |

### `linear status`

```text
lumen linear status
```

No command-specific flags.

### `linear list`

```text
lumen linear list [--limit N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most issues to list |

### `linear search`

```text
lumen linear search [--limit N] <query>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most issues to list |

### `linear issue`

```text
lumen linear issue <key>
```

No command-specific flags.

### `linear create`

```text
lumen linear create [--title TEXT] [--description TEXT] [--team KEY]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TEXT` | Title |
| `--description` | `TEXT` | Description |
| `--team` | `KEY` | Team key |

### `linear comment add`

```text
lumen linear comment add [--body TEXT] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--body` | `TEXT` | Comment text |

### `linear status set`

```text
lumen linear status set [--state NAME] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--state` | `NAME` | Status name |

### `jira status`

```text
lumen jira status
```

No command-specific flags.

### `jira list`

```text
lumen jira list [--limit N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most issues to list |

### `jira search`

```text
lumen jira search [--limit N] <query>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most issues to list |

### `jira issue`

```text
lumen jira issue <key>
```

No command-specific flags.

### `jira create`

```text
lumen jira create [--title TEXT] [--description TEXT] [--project KEY] [--type NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TEXT` | Title |
| `--description` | `TEXT` | Description |
| `--project` | `KEY` | Project key |
| `--type` | `NAME` | Issue type (default Task) |

### `jira comment add`

```text
lumen jira comment add [--body TEXT] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--body` | `TEXT` | Comment text |

### `jira status set`

```text
lumen jira status set [--state NAME] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--state` | `NAME` | Status name |

### `goto`

```text
lumen goto [--workspace DIR] <url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |

### `snapshot`

```text
lumen snapshot [--workspace DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |

### `click`

```text
lumen click [--workspace DIR] [--index N] [--selector CSS] [--x N] [--y N] [--button left|right|middle]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--index` | `N` | Element number from snapshot |
| `--selector` | `CSS` | CSS selector |
| `--x` | `N` | Page X |
| `--y` | `N` | Page Y |
| `--button` | `left\|right\|middle` | Mouse button |

### `type`

```text
lumen type [--workspace DIR] [--index N] [--selector CSS] <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--index` | `N` | Element number from snapshot |
| `--selector` | `CSS` | CSS selector |

### `screenshot`

```text
lumen screenshot [--workspace DIR] [--out FILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--out` | `FILE` | PNG file to write |

### `eval`

```text
lumen eval [--workspace DIR] <expression>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |

### `wait`

```text
lumen wait [--workspace DIR] [--selector CSS] [--text TEXT] [--url PART] [--ms N] [--timeout-ms N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--selector` | `CSS` | CSS selector |
| `--text` | `TEXT` | Page text |
| `--url` | `PART` | URL fragment |
| `--ms` | `N` | Fixed wait in milliseconds |
| `--timeout-ms` | `N` | Give up after |

### `network`

```text
lumen network [--workspace DIR] [--limit N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--limit` | `N` | Most entries |

### `back`

```text
lumen back
```

No command-specific flags.

### `forward`

```text
lumen forward
```

No command-specific flags.

### `reload`

```text
lumen reload
```

No command-specific flags.

### `tab list`

```text
lumen tab list [--workspace DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |

### `tab create`

```text
lumen tab create [--workspace DIR] [--url URL]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--url` | `URL` | Page to open |

### `tab switch`

```text
lumen tab switch [--workspace DIR] [--id ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--id` | `ID` | Tab id from tab list |

### `tab close`

```text
lumen tab close [--workspace DIR] [--id ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `DIR` | Workspace whose browser to drive (default: current directory) |
| `--id` | `ID` | Tab id from tab list |

### `computer capabilities`

```text
lumen computer capabilities
```

No command-specific flags.

### `computer stop`

```text
lumen computer stop
```

No command-specific flags.

### `computer screenshot`

```text
lumen computer screenshot [--out FILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--out` | `FILE` | PNG file to write |

### `computer activate`

```text
lumen computer activate [--app NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |

### `computer move`

```text
lumen computer move [--app NAME] [--x N] [--y N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |
| `--x` | `N` | X in screenshot pixels |
| `--y` | `N` | Y in screenshot pixels |

### `computer click`

```text
lumen computer click [--app NAME] [--x N] [--y N] [--button left|right|middle] [--count N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |
| `--x` | `N` | X in screenshot pixels |
| `--y` | `N` | Y in screenshot pixels |
| `--button` | `left\|right\|middle` | Mouse button |
| `--count` | `N` | Click count 1-3 |

### `computer drag`

```text
lumen computer drag [--app NAME] [--from-x N] [--from-y N] [--to-x N] [--to-y N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |
| `--from-x` | `N` | from X |
| `--from-y` | `N` | from Y |
| `--to-x` | `N` | to X |
| `--to-y` | `N` | to Y |

### `computer type-text`

```text
lumen computer type-text [--app NAME] [--text TEXT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |
| `--text` | `TEXT` | Text to type |

### `computer press-key`

```text
lumen computer press-key [--app NAME] [--key CHORD]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |
| `--key` | `CHORD` | Key or chord |

### `computer scroll`

```text
lumen computer scroll [--app NAME] [--x N] [--y N] [--delta-x N] [--delta-y N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `NAME` | Application that receives the input |
| `--x` | `N` | X in screenshot pixels |
| `--y` | `N` | Y in screenshot pixels |
| `--delta-x` | `N` | Horizontal notches |
| `--delta-y` | `N` | Vertical notches, positive down |

### `agent list`

```text
lumen agent list
```

No command-specific flags.

### `agent show`

```text
lumen agent show [--id ID] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |

### `agent read`

```text
lumen agent read [--id ID] [--limit N] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |
| `--limit` | `N` | Most messages |

### `agent send`

```text
lumen agent send [--id ID] [--text TEXT] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |
| `--text` | `TEXT` | Prompt |

### `agent hooks status`

```text
lumen agent hooks status
```

No command-specific flags.

### `agent hooks off`

```text
lumen agent hooks off
```

No command-specific flags.

### `agent hooks on`

```text
lumen agent hooks on
```

No command-specific flags.

### `agent installed`

```text
lumen agent installed
```

No command-specific flags.

### `agent models`

```text
lumen agent models
```

No command-specific flags.

### `artifacts list`

```text
lumen artifacts list
```

No command-specific flags.

### `artifacts share`

```text
lumen artifacts share [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `-` | File path |

### `artifacts update`

```text
lumen artifacts update [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `-` | File path |

### `artifacts unshare`

```text
lumen artifacts unshare [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `-` | File path |

### `artifacts delete`

```text
lumen artifacts delete [--id ID] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |

### `automations list`

```text
lumen automations list
```

No command-specific flags.

### `automations show`

```text
lumen automations show [--id ID] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |

### `automations create`

```text
lumen automations create [--name NAME] [--prompt TEXT] [--schedule CRON] [--workspace DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |
| `--prompt` | `TEXT` | Prompt |
| `--schedule` | `CRON` | Cron schedule (default 0 9 * * *) |
| `--workspace` | `DIR` | Workspace (default: current directory) |

### `automations edit`

```text
lumen automations edit [--id ID] [--name NAME] [--prompt TEXT] [--schedule CRON] [--workspace DIR] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |
| `--name` | `NAME` | Name |
| `--prompt` | `TEXT` | Prompt |
| `--schedule` | `CRON` | Cron schedule |
| `--workspace` | `DIR` | Workspace |

### `automations remove`

```text
lumen automations remove [--id ID] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |

### `automations run`

```text
lumen automations run [--id ID] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Id |

### `automations runs`

```text
lumen automations runs [--limit N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most runs |

### `bot list`

```text
lumen bot list
```

No command-specific flags.

### `clipboard read`

```text
lumen clipboard read
```

No command-specific flags.

### `clipboard write`

```text
lumen clipboard write [--text TEXT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |

### `worktree show`

```text
lumen worktree show [--worktree PATH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `PATH` | Worktree path |

### `worktree activate`

```text
lumen worktree activate [--worktree PATH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `PATH` | Worktree path |

### `worktree current`

```text
lumen worktree current
```

No command-specific flags.

### `worktree ps`

```text
lumen worktree ps [--repo PATH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository (default: current directory) |

### `terminal list`

```text
lumen terminal list
```

No command-specific flags.

### `terminal read`

```text
lumen terminal read [--cursor N] [--limit N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--cursor` | `N` | Resume position |
| `--limit` | `N` | Most lines |

### `terminal send`

```text
lumen terminal send [--text TEXT] [--enter]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Input |
| `--enter` | `-` | Press Enter after the text |

### `terminal create`

```text
lumen terminal create
```

No command-specific flags.

### `terminal close`

```text
lumen terminal close
```

No command-specific flags.

### `terminal switch`

```text
lumen terminal switch [--index N]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--index` | `N` | Tab index from terminal list |

### `terminal rename`

```text
lumen terminal rename [--title TITLE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TITLE` | Title |

### `diagnostics memory`

```text
lumen diagnostics memory
```

No command-specific flags.

### `host list`

```text
lumen host list
```

No command-specific flags.

### `host rm`

```text
lumen host rm [--host NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--host` | `NAME` | Label or host name |

### `file diff`

```text
lumen file diff [--path PATH] <path>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `PATH` | File |

### `file open-changed`

```text
lumen file open-changed
```

No command-specific flags.

### `mcp list`

```text
lumen mcp list
```

No command-specific flags.

### `ports`

```text
lumen ports
```

No command-specific flags.

### `project setups`

```text
lumen project setups [--project ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `ID` | Project id or name |

### `project setup-existing-folder`

```text
lumen project setup-existing-folder [--project ID] [--path DIR] [--display-name NAME] [--base-ref REF]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `ID` | Project id or name |
| `--path` | `DIR` | Folder |
| `--display-name` | `NAME` | Name |
| `--base-ref` | `REF` | Base ref |

### `project setup-update`

```text
lumen project setup-update [--setup NAME] [--display-name NAME] [--path DIR] [--base-ref REF]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--setup` | `NAME` | Folder name or path |
| `--display-name` | `NAME` | Name |
| `--path` | `DIR` | Folder |
| `--base-ref` | `REF` | Base ref |

### `project setup-delete`

```text
lumen project setup-delete [--setup NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--setup` | `NAME` | Folder name or path |

### `repo list`

```text
lumen repo list
```

No command-specific flags.

### `repo add`

```text
lumen repo add [--path DIR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `DIR` | Folder |

### `repo show`

```text
lumen repo show [--repo ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `ID` | Id, name or path |

### `repo set-base-ref`

```text
lumen repo set-base-ref [--repo ID] [--ref REF]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `ID` | Id, name or path |
| `--ref` | `REF` | Base ref |

### `repo search-refs`

```text
lumen repo search-refs [--repo ID] [--query TEXT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `ID` | Id, name or path |
| `--query` | `TEXT` | Filter |

### `search`

```text
lumen search <query>
```

No command-specific flags.

### `skills installed`

```text
lumen skills installed
```

No command-specific flags.

### `skills list`

```text
lumen skills list
```

No command-specific flags.

### `skills remove`

```text
lumen skills remove [--skill SKILL]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Skill name or file path |

### `skills share`

```text
lumen skills share [--skill SKILL]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Value for --skill |

### `skills get`

```text
lumen skills get [--topic NAME] <topic>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--topic` | `NAME` | Skill name |

### `skills install`

```text
lumen skills install [--skill SKILL] [--all] [--agent AGENT] [--local] [--force] [--dry-run]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Value for --skill |
| `--all` | `-` | Include all |
| `--agent` | `AGENT` | Agent id |
| `--local` | `-` | Toggle Local |
| `--force` | `-` | Force the action |
| `--dry-run` | `-` | Toggle Dry Run |

### `skills update`

```text
lumen skills update [--skill SKILL] [--all] [--agent AGENT] [--local] [--force] [--dry-run]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Value for --skill |
| `--all` | `-` | Include all |
| `--agent` | `AGENT` | Agent id |
| `--local` | `-` | Toggle Local |
| `--force` | `-` | Force the action |
| `--dry-run` | `-` | Toggle Dry Run |

### `terminal-daemon status`

```text
lumen terminal-daemon status
```

No command-specific flags.

### `terminal-daemon restart`

```text
lumen terminal-daemon restart [--yes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `-` | Confirm without prompting |

### `terminal-daemon run`

```text
lumen terminal-daemon run
```

No command-specific flags.

### `emulator list`

```text
lumen emulator list [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator devices`

```text
lumen emulator devices [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator attach`

```text
lumen emulator attach [--worktree WORKTREE] [--focus] [--device DEVICE] [device]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--focus` | `-` | Focus the result |
| `--device` | `DEVICE` | Device id |

### `emulator tap`

```text
lumen emulator tap [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--x X] [--y Y] <x> <y>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--x` | `X` | Normalized x, 0..1 |
| `--y` | `Y` | Normalized y, 0..1 |

### `emulator type`

```text
lumen emulator type [--text TEXT] [--device DEVICE] [--emulator ID] [--worktree WORKTREE] <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text to type |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator gesture`

```text
lumen emulator gesture [--points JSON] [--device DEVICE] [--emulator ID] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--points` | `JSON` | Touch points as JSON |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator button`

```text
lumen emulator button [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--name NAME] <name>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--name` | `NAME` | Button name |

### `emulator rotate`

```text
lumen emulator rotate [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--orientation ORIENTATION] <orientation>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--orientation` | `ORIENTATION` | Orientation |

### `emulator exec`

```text
lumen emulator exec [--command COMMAND] [--device DEVICE] [--emulator ID] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--command` | `COMMAND` | Command |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator kill`

```text
lumen emulator kill [--device DEVICE] [--emulator ID] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator shutdown`

```text
lumen emulator shutdown [--device DEVICE] [--emulator ID] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator install`

```text
lumen emulator install [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--path PATH] [--reinstall] <apkPath>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--path` | `PATH` | APK path or simulator .app |
| `--reinstall` | `-` | Toggle Reinstall |

### `emulator launch`

```text
lumen emulator launch [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--package PACKAGE] [--activity ACTIVITY] <package>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--package` | `PACKAGE` | Package or bundle id |
| `--activity` | `ACTIVITY` | Value for --activity |

### `emulator permissions`

```text
lumen emulator permissions [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--op OP] [--package PACKAGE] [--permission PERMISSION] <grant|revoke|reset> [package] [permission]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--op` | `OP` | grant, revoke or reset |
| `--package` | `PACKAGE` | Package or bundle id |
| `--permission` | `PERMISSION` | Permission or privacy service |

### `emulator ax`

```text
lumen emulator ax [--device DEVICE] [--emulator ID] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator logcat`

```text
lumen emulator logcat [--device DEVICE] [--emulator ID] [--worktree WORKTREE] [--lines LINES]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `ID` | Emulator id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--lines` | `LINES` | Value for --lines |

### `plugin catalog list`

```text
lumen plugin catalog list
```

No command-specific flags.

### `plugin catalog add`

```text
lumen plugin catalog add [--ref REF] [--approve APPROVE] [--key HEX] <ownerrepo|git-url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `REF` | Value for --ref |
| `--approve` | `APPROVE` | Value for --approve |
| `--key` | `HEX` | Ed25519 public key the catalog must be signed with |

### `plugin catalog rm`

```text
lumen plugin catalog rm <id|name|url>
```

No command-specific flags.

### `plugin create`

```text
lumen plugin create [--dir DIR] [--template TEMPLATE] [--id IDENTIFIER] [--name NAME] <dir>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `DIR` | Directory |
| `--template` | `TEMPLATE` | Template |
| `--id` | `IDENTIFIER` | Identifier |
| `--name` | `NAME` | Name |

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
| `--safe-mode` | — | Start with plugins, MCP servers, workspace hooks, automations and bots off |
| `--new-window [PATH]` | optional path or URL | Start another desktop window process; skips the single-window lock and joins the shared window registry |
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

## Agent CLI gate hooks

```text
lumen hook gate --agent <claude|gemini|droid|qwen-code|kimi|copilot> [--data-dir DIR]
lumen hook everywhere <on|off> [--data-dir DIR]
```

`hook gate` is what an agent CLI's pre-tool hook runs. It reads the CLI's hook payload from stdin (at most 8 MiB), applies the workspace's trusted `.lumen/hooks.json` gates and the administrator's tool rules, and prints the verdict in that CLI's own format. It reads from disk, so the app need not run. Only the six agents above have a hook that can block a call; any other id is an error. A payload that cannot be read is refused when gates or rules apply. `gemini` and `kimi` cannot ask a person from a hook, so a gate that asks refuses the call and says why. When a Lumen chat already gates the CLI, the hook still denies but leaves asking to the chat, so a call is not asked about twice.

Gates apply in Lumen's terminal panes. `hook everywhere on` also applies them to these CLIs started anywhere else; `off` removes that.

## Orchestration

`lumen orchestrate` drives multi-agent runs (`lumen-orchestrate` is the same CLI as a standalone binary for agents). Every verb accepts `--data-dir DIR` (default: `LUMEN_HOME`, else the platform data directory) and `--json`.

| Verb | Key flags | Behavior |
| --- | --- | --- |
| `start` | `--goal TEXT` or `--plan FILE`, `--repo PATH`, `--base REF`, `--depth N` | Creates a run. Without `--plan`, the coordinator agent decomposes the goal into a task graph |
| `run` | start flags, `--timeout SECS`, `--poll-ms MS`, `--no-recover` | Starts a run and drives it: recovers stale tasks, dispatches ready tasks into worktrees, evaluates gates, retries and timeouts |
| `add-task` | `--run ID`, `--id ID`, `--title`, `--prompt`, `--deps a,b`, `--agent PROG`, `--gate tests\|review\|none`, `--test-cmd "..."`, `--acceptance FILE`, `--retries N`, `--timeout SECS` | Adds a node to a run's DAG (cycles, unknown deps and duplicate ids are rejected) |
| `list` / `status` | `--run ID` | Lists runs, or prints the task graph with states, attempts, summaries, errors and messages |
| `tick` | `--run ID`, `--wait`, `--timeout SECS` | One scheduler step, or drive until terminal |
| `send` | `--run ID`, `--from A`, `--to B`, `--subject`, `--body`, `--kind status\|question\|answer\|handoff\|review\|...` | Posts a mailbox message (`to` may be a task id, `coordinator` or `*`) |
| `inbox` | `--run ID`, `--agent ID`, `--peek` | Returns unread messages for an agent and marks them read; `--peek` leaves them unread |
| `done` | `--run ID`, `--task ID`, `--status ok\|failed`, `--summary TEXT` | Reports a task result; starts gates and unblocks dependents |
| `gate` | `--run ID`, `--task ID`, `--approve` / `--reject`, `--note TEXT` | Resolves a task waiting on a review gate, or on approval of acceptance criteria. A worker or reviewer of the run cannot approve |
| `retry` | `--task ID`, `--run ID` | Puts a failed or cancelled task, and the tasks cancelled because of it, back into the run with a fresh retry budget. The running app dispatches it; otherwise continue with `tick --wait` |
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
