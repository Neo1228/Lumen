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
| `sessions` | ls | --json | List saved sessions |
| `agent` | — | --json --home DIR hooks <on\|off\|status> \| status | Manage agent status hooks and show last agent status |
| `sessions show` | — | --limit N --json <id> | Read one session's messages from the running app |
| `ask` | run, send | --workspace DIR --new --approvals auto\|deny --json <prompt> | Run one prompt headlessly and print the answer |
| `session send` | — | --workspace DIR --json <prompt> | Queue a prompt for the running desktop app |
| `file open` | — | --workspace DIR --line N --column N --worktree REF --focus --json <path> | Open a workspace file as a tab in the desktop app |
| `worktree list` | — | --repo PATH --json | List git worktrees |
| `worktree create` | — | --repo PATH --name NAME --branch B --base REF --fetch --sparse PRESET\|PATHS --link ITEM --prompt TEXT --setup-script CMD --setup-timeout SECONDS --no-setup --json | Create a git worktree next to the repository |
| `worktree remove` | — | --repo PATH --name NAME --path DIR --delete-branch --force --json | Remove a linked git worktree |
| `worktree sleep` | — | --repo PATH --name NAME --path DIR --wake --json | Sleep a worktree or wake it |
| `worktree archive` | — | --repo PATH --name NAME --path DIR --restore --json | Archive a worktree or restore it |
| `worktree settings` | — | --repo PATH --base REF --setup-script CMD --setup-timeout SECONDS --include-globs GLOBS --json | Read or change repository settings in .lumen/repo.json |
| `worktree trust` | — | --repo PATH --hooks --untrust --json | Trust or untrust repository setup settings |
| `remote` | — | --bind ADDR --workspace DIR --show-password | Serve an SSH session REPL for mobile and server use |
| `companion` | — | --bind ADDR --workspace DIR --insecure-http --tls-proxy | Serve the companion web app over HTTP or HTTPS |
| `serve` | — | --bind ADDR --workspace DIR --approvals ask\|auto\|deny --insecure-http --tls-proxy --port PORT --pairing-address HOST --allow-public --refuse-public --mobile-pairing --no-pairing --grant-desktop-control --project-root DIR --recipe-json JSON --supervise --force --reclaim-stale-lock --json | Run the headless daemon: agent runs, queues and the companion web app |
| `orchestrate` | — | --json --run ID --goal TEXT --repo PATH --plan FILE --agent ID --to ID --from ID --task ID --status ok\|failed --summary TEXT --subject TEXT --body TEXT --approve --reject --peek --wait --timeout SECONDS <start\|run\|status\|send\|inbox\|done\|...> | Run and coordinate multi-agent task graphs |
| `plugin new` | — | --profile data\|declarative\|mcp\|command --dir DIR --json <id> | Create a plugin folder from a template |
| `plugin validate` | — | --json [folder] | Check a plugin's manifest and every file it names |
| `plugin pack` | — | --out DIR --json [folder] | Pack a plugin into a deterministic .lumenplugin archive |
| `plugin install` | — | --json <git URL\|folder\|zip> | Install a plugin from a git URL, a folder or an archive |
| `plugin list` | — | --json | List plugins and their state |
| `plugin inspect` | — | --json <id> | Show a plugin's permissions, contributions and origin |
| `plugin trust` | — | --yes <id> | Review and grant a plugin's permissions |
| `plugin untrust` | — | <id> | Withdraw consent from a plugin |
| `plugin enable` | — | <id> | Enable a plugin |
| `plugin disable` | — | <id> | Disable a plugin |
| `plugin update` | — | --check --json [id] | Update installed plugins from where they came from |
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
| `approvals approve` | — | --json <id> | Approve one pending tool request |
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
| `update check` | — | --channel stable\|beta --url URL --json | Check for a newer Lumen release |
| `update keygen` | — | --out DIR | Create a release-signing key pair |
| `update sign` | — | --key FILE --comment TEXT <file> | Sign a release file (writes <file>.minisig) |
| `update verify` | — | --pub FILE --sig FILE <file> | Verify a release file's signature |
| `telemetry` | — | --json [status\|log\|preview\|delete\|endpoint <url>] | Inspect or delete the local telemetry log |
| `crash` | — | --json [list\|show <id>\|delete [id]\|endpoint <url>] | Inspect, delete or configure local crash reports |
| `completions` | — | <bash\|zsh\|fish> | Print a shell completion script |
| `version` | --version, -V | — | Show the version |
| `help` | --help, -h | — | Show this help |
| `account add` | — | --agent AGENT --label LABEL --integration INTEGRATION --method METHOD --answer ANSWER | Add a managed agent account by signing in on this Lumen host |
| `account list` | — | --agent AGENT | List managed agent accounts on this Lumen host |
| `account select` | — | --agent AGENT --account ACCOUNT | Select the account new agent launches use on this Lumen host |
| `account rm` | — | --agent AGENT --account ACCOUNT | Remove a managed agent account and its private data |
| `agent list` | — | --worktree WORKTREE --state STATE | List agents, chats and terminals, with their Lumen session IDs |
| `agent show` | — | --id <id> | Show where an agent is, by its Lumen session ID |
| `agent read` | — | --id --limit LIMIT <id> | Read what an agent said, by its Lumen session ID |
| `agent send` | — | --id --text --now --retry-request RETRY_REQUEST <id> | Send a message to a chat agent, by its Lumen session ID |
| `agent wait` | — | --request-id --timeout TIMEOUT <request-id> | Wait for the turn that took an `agent send` message to end |
| `agent hooks prepare-codex` | — | — | Prepare a WSL pane's Lumen-managed Codex home before a shell launch |
| `agent hooks status` | — | — | Show whether Lumen-managed agent status hooks are enabled locally and on SSH hosts |
| `agent hooks off` | — | — | Disable Lumen-managed agent status hooks and remove local hook entries |
| `agent hooks on` | — | — | Enable Lumen-managed agent status hooks |
| `agent launch` | — | --agent AGENT --worktree WORKTREE --prompt PROMPT --model MODEL --effort EFFORT --surface SURFACE --focus --retry-launch RETRY_LAUNCH | Start an agent in an existing workspace, as a chat or a terminal |
| `agent installed` | — | --worktree WORKTREE | List the agent CLIs installed on this host, with the IDs --agent takes |
| `agent models` | — | --agent AGENT --worktree WORKTREE | List the provider model IDs an agent can use at launch |
| `artifacts share` | — | --file <file> | Share an HTML or Markdown file with your Lumen account |
| `artifacts update` | — | --file <file> | Update a file previously shared from this Lumen profile |
| `artifacts unshare` | — | --file <file> | Delete the artifact associated with a previously shared file |
| `artifacts list` | — | --cursor CURSOR | List artifacts owned by the signed-in Lumen account |
| `artifacts delete` | — | --id <id> | Delete an artifact owned by the signed-in Lumen account |
| `auth login` | — | --org ORG --switch | Sign this host's Lumen in to your Lumen account |
| `auth status` | — | — | Show which Lumen account this host's Lumen is signed in to |
| `auth logout` | — | — | Sign this host's Lumen out of its Lumen account |
| `automations list` | — | — | List scheduled Lumen automations |
| `automations show` | — | --id <id> | Show one Lumen automation |
| `automations create` | — | --item ITEM --name NAME --prompt PROMPT --provider PROVIDER --extra-agent-args --bot BOT --agent AGENT --model MODEL --effort EFFORT --runs-in RUNS_IN --results-to RESULTS_TO --on --once --by BY --trigger | Create a scheduled Lumen automation |
| `automations watch-pr` | — | --pr --by BY --for FOR --prompt PROMPT --name NAME --bot BOT --agent AGENT --model MODEL --effort EFFORT --runs-in RUNS_IN --results-to RESULTS_TO <ownerrepon> | Wait on a pull request until its next step is due |
| `automations edit` | — | --id --name NAME --prompt --provider --extra-agent-args --on --agent AGENT --model MODEL --effort EFFORT --runs-in RUNS_IN --results-to RESULTS_TO --once --by BY <id> | Edit an Lumen automation |
| `automations trigger-options` | — | --source SOURCE --bot BOT | List the events a bot automation can start on |
| `automations remove` | — | --id <id> | Remove an Lumen automation and its run history |
| `automations run` | — | --id <id> | Run an Lumen automation now |
| `automations cancel-run` | — | --id --run RUN <automation-id> | Cancel an automation run Lumen still shows as running |
| `automations runs` | — | --id ID --limit LIMIT --cursor CURSOR | List automation run history |
| `bot composio setup` | — | --app APP --name NAME | Put the next Composio setup card in this bot's chat: the owner's key, then the app's sign-in |
| `bot composio events` | — | --hook HOOK --trigger TRIGGER_SLUG --config CONFIG | Put the card in this bot's chat that sends a Composio trigger's events to one of its webhooks |
| `bot google-setup show` | — | — | Show this bot's Google setup: path, each step and who did it, and the owner's answers |
| `bot google-setup start` | — | --mode MODE --page PAGE --new-app | Start Google setup for this bot, or pick up the one already running |
| `bot google-setup step` | — | --step --status STATUS --note NOTE <account\|project\|apis\|branding\|links\|publish\|client\|connect> | Mark a setup step active, done, skipped or failed |
| `bot google-setup need-user` | — | --step --note NOTE <step> | Hand a step to the person, with what they need to do |
| `bot google-setup set` | — | --account ACCOUNT --accounts ACCOUNTS --kind KIND --project PROJECT --services --page PAGE | Record the account, work or personal, the project id, the services, or the page |
| `bot google-setup answer` | — | --card --values VALUES <path\|account\|kind\|services\|step> | Record what the person typed as their answer to a setup card, so the card locks to it |
| `bot google-setup done` | — | — | Finish Google setup once the owner has signed in with the new app |
| `bot google-setup fail` | — | --error ERROR | End Google setup when it can't go on, with why |
| `bot item add` | — | --title TITLE --description DESCRIPTION --description-file --done-means DONE_MEANS --done-means-file --status STATUS --link LINK --for --chat CHAT | Track a deliverable or a decision for your owner as an item |
| `bot item set` | — | --id --expected-version EXPECTED_VERSION --title TITLE --description DESCRIPTION --description-file --done-means DONE_MEANS --done-means-file --status STATUS --note NOTE --note-file --reason REASON --reason-file --force --comment COMMENT --comment-file --ask ASK --option OPTION --recommended RECOMMENDED --multi --file FILE <id> | Change an item's title, description, done-means or status |
| `bot item comment` | — | --id --text TEXT --text-file --file FILE <id> | Add what your owner would want to read later to an item |
| `bot item done` | — | --id --note NOTE --note-file --force --reason REASON --reason-file <id> | Close an item whose done-means is met |
| `bot item cancel` | — | --id --reason REASON --reason-file --force <id> | Close an item that was dropped, with the reason |
| `bot item link` | — | --id --ref <id> | Link workers, PRs, URLs or files to an item |
| `bot item reassign` | — | --id --to TO --chat CHAT --note NOTE --note-file --expected-version EXPECTED_VERSION <id> | Reassign an open item to another bot or to your owner |
| `bot item list` | — | --bot BOT --status STATUS --all --chat CHAT --here --link LINK --everyone --limit LIMIT --cursor CURSOR | List a bot's items, newest change first |
| `bot item show` | — | --id --after AFTER <id> | Show one item and its activity |
| `bot create` | — | --name NAME --offer --on ON --purpose PURPOSE --template TEMPLATE --agent AGENT --model MODEL --effort EFFORT --watches WATCHES --does DOES --reports REPORTS --worktree WORKTREE | Propose a new bot to your owner as a card in your chat; it is created only when they accept |
| `bot list` | — | — | List the bots you can reach, what each is for, and the address that reaches it |
| `bot set` | — | --bot BOT --model MODEL --effort EFFORT | Set the model or reasoning effort an existing bot uses |
| `bot chats` | — | --bot BOT --all | List a bot's chats: each one's id, title, last activity, and what it was last asked and said |
| `bot asks` | — | — | List your newest asks: pending, answered-delivered, answered, answered-not-delivered or cancelled:<cause> |
| `bot chats open` | — | --bot BOT --chat --focus <chat-id> | Open one of a bot's chats in its tab bar, by the id `lumen bot chats` prints |
| `bot new-chat` | — | --bot BOT | Start a new Home Chat: the bot forgets this conversation but keeps its soul and memory |
| `bot memory forget` | — | --fact FACT --bot BOT | Take a fact out of MEMORY.md |
| `bot suggest` | — | --title TITLE --why WHY --ask ASK --link LINK | From a look-around run: add one next step to the owner’s Suggestions |
| `bot reply` | — | --text TEXT --text-file TEXT_FILE --note NOTE --file FILE --choice CHOICE --card-file CARD_FILE --react REACT --leave-thread | Answer, as this bot, in the issue, pull request or thread that woke this run |
| `bot connectors` | — | --offer OFFER --workspace WORKSPACE | Show, per service, which tool to use, who it acts as, whether it is signed in, and where this bot is |
| `bot import sources` | — | — | List the bots OpenClaw, Hermes and OpenBot keep on this computer, and their folders |
| `bot import read` | — | --path <file\|folder\|-> | Read another app's file for an import, with anything that looks like a secret left out |
| `bot import plan` | — | --file FILE | Show your owner your plan for bringing a bot over from another app, as a card in your chat |
| `bot import done` | — | --file FILE | Show your owner what an import brought over, as a summary card in your chat |
| `bot tools` | — | --bot BOT | List a bot's own tools (MCP servers) and the ones it gets from your Claude Code or Codex |
| `bot tools add` | — | --source --name NAME --bot BOT <url\|command> | Give a bot a tool of its own: an MCP server by its URL or the command that starts it |
| `bot tools rm` | — | --name --bot BOT <name> | Remove one of a bot's own tools |
| `bot tools connect` | — | --name --bot BOT --finish FINISH <name> | Sign one of a bot's own tools in, in the browser |
| `bot work list` | — | --bot BOT | List the work a bot started: each worker, its state, PR link, age and source |
| `bot work forget` | — | — | Forget this conversation's work, so its next request starts a new worker |
| `bot look-around set` | — | --bot BOT --on --off --every EVERY --weekdays-only --every-day --focus FOCUS | Change what a bot looks for, how often, or turn Look around on or off |
| `extension list` | — | --profile PROFILE | List installed browser extensions and their enabled state |
| `extension reload` | — | --extension-id --path PATH <extension-id> | Reload an installed unpacked browser extension |
| `cookie get` | — | --url URL --worktree WORKTREE | Get cookies for the active tab (optionally filter by URL) |
| `cookie set` | — | --name NAME --value VALUE --domain DOMAIN --path PATH --secure --httpOnly --sameSite s --expires EXPIRES --worktree WORKTREE | Set a cookie |
| `cookie delete` | — | --name NAME --domain DOMAIN --url URL --worktree WORKTREE | Delete a cookie by name |
| `viewport` | — | --width WIDTH --height HEIGHT --scale SCALE --mobile --reset --worktree WORKTREE --width | Set browser viewport size; it holds across loads and pane resizes until --reset |
| `geolocation` | — | --latitude LATITUDE --longitude LONGITUDE --accuracy ACCURACY --worktree WORKTREE | Override browser geolocation |
| `intercept enable` | — | --patterns PATTERNS --worktree WORKTREE | Enable request interception (pause matching requests) |
| `intercept disable` | — | --worktree WORKTREE | Disable request interception |
| `intercept list` | — | --worktree WORKTREE | List paused (intercepted) requests |
| `capture start` | — | --worktree WORKTREE | Start capturing console and network events |
| `capture stop` | — | --worktree WORKTREE | Stop capturing console and network events |
| `console` | — | --limit LIMIT --worktree WORKTREE | Show captured console log entries |
| `network` | — | --limit LIMIT --worktree WORKTREE | Show captured network requests |
| `dblclick` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Double-click element by ref or CSS/XPath selector |
| `forward` | — | --worktree WORKTREE | Navigate forward in browser history |
| `scrollintoview` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Scroll element into view |
| `get` | — | --what WHAT --element ELEMENT --selector SELECTOR --worktree WORKTREE | Get element property (text, html, value, url, title, count, box) |
| `is` | — | --what WHAT --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Check element state (visible, enabled, checked) |
| `inserttext` | — | --text TEXT --worktree WORKTREE | Insert text without key events |
| `find` | — | --locator LOCATOR --value VALUE --action ACTION --text TEXT --worktree WORKTREE | Find element by semantic locator and perform action |
| `set device` | — | --name NAME --worktree WORKTREE | Emulate a device |
| `set offline` | — | --state STATE --worktree WORKTREE | Toggle offline mode |
| `set headers` | — | --headers HEADERS --worktree WORKTREE | Set extra HTTP headers |
| `set credentials` | — | --user USER --pass PASS --worktree WORKTREE | Set HTTP auth credentials |
| `set media` | — | --color-scheme COLOR_SCHEME --reduced-motion REDUCED_MOTION --worktree WORKTREE | Set color scheme and reduced motion preferences (omitted ones reset to no preference) |
| `clipboard read` | — | --worktree WORKTREE | Read clipboard contents |
| `clipboard write` | — | --text TEXT --worktree WORKTREE | Write text to clipboard |
| `dialog accept` | — | --text TEXT --worktree WORKTREE | Accept a browser dialog |
| `dialog dismiss` | — | --worktree WORKTREE | Dismiss a browser dialog |
| `storage local get` | — | --key KEY --worktree WORKTREE | Get a localStorage value by key |
| `storage local set` | — | --key KEY --value VALUE --worktree WORKTREE | Set a localStorage value |
| `storage local clear` | — | --worktree WORKTREE | Clear all localStorage |
| `storage session get` | — | --key KEY --worktree WORKTREE | Get a sessionStorage value by key |
| `storage session set` | — | --key KEY --value VALUE --worktree WORKTREE | Set a sessionStorage value |
| `storage session clear` | — | --worktree WORKTREE | Clear all sessionStorage |
| `download` | — | --selector SELECTOR --path PATH --worktree WORKTREE | Download a file by clicking a selector |
| `highlight` | — | --selector SELECTOR --worktree WORKTREE | Highlight an element by selector |
| `browser identity get` | — | — | Show the browser identity configured on this Lumen host |
| `browser identity set` | — | --mode MODE --reset | Choose the browser identity for pages this Lumen host renders |
| `snapshot` | — | --interactive --compact --depth DEPTH --selector SELECTOR --urls --delta --full --worktree WORKTREE | Capture an accessibility snapshot of the active browser tab |
| `screenshot` | — | --format FORMAT --if-changed --annotate --worktree WORKTREE | Save a viewport screenshot of the active browser tab and print its path |
| `click` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Click a browser element by ref or CSS/XPath selector |
| `fill` | — | --element ELEMENT --selector SELECTOR --value VALUE --value-stdin --worktree WORKTREE --element | Clear and fill a browser input by ref or CSS/XPath selector |
| `type` | — | --input INPUT --worktree WORKTREE | Type text at the current browser focus |
| `select` | — | --element ELEMENT --selector SELECTOR --value VALUE --worktree WORKTREE --element | Select a dropdown option by ref or CSS/XPath selector |
| `scroll` | — | --direction DIRECTION --amount AMOUNT --worktree WORKTREE | Scroll the browser viewport |
| `goto` | — | --url URL --worktree WORKTREE | Navigate the active browser tab to a URL |
| `back` | — | --worktree WORKTREE | Navigate back in browser history |
| `reload` | — | --worktree WORKTREE | Reload the active browser tab |
| `eval` | — | --expression EXPRESSION --worktree WORKTREE | Evaluate JavaScript in the browser page context |
| `wait` | — | --selector SELECTOR --timeout TIMEOUT --text TEXT --url URL --load LOAD --fn FN --state STATE --worktree WORKTREE | Wait for element, text, URL, load state, JS condition, or timeout |
| `check` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Check a checkbox/radio by ref or CSS/XPath selector |
| `uncheck` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Uncheck a checkbox/radio by ref or CSS/XPath selector |
| `focus` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Focus a browser element by ref or CSS/XPath selector |
| `clear` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Clear an input element by ref or CSS/XPath selector |
| `select-all` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Select all text in an input by ref or CSS/XPath selector |
| `keypress` | — | --key KEY --worktree WORKTREE | Press a key (Enter, Tab, Escape, ArrowDown, etc.) |
| `pdf` | — | --worktree WORKTREE | Save the active browser tab as a PDF and print its path |
| `full-screenshot` | — | --format FORMAT --worktree WORKTREE | Save a full-page screenshot (beyond viewport) and print its path |
| `hover` | — | --element ELEMENT --selector SELECTOR --worktree WORKTREE --element | Hover over a browser element by ref or CSS/XPath selector |
| `drag` | — | --from FROM --to TO --worktree WORKTREE | Drag from one element to another |
| `upload` | — | --element ELEMENT --selector SELECTOR --files FILES --worktree WORKTREE --element | Upload files to a file input, or to the one a picker button opens |
| `tab list` | — | --worktree WORKTREE --show-profile | List open browser tabs |
| `tab show` | — | --page PAGE --worktree WORKTREE | Show one browser tab by page id |
| `tab annotations` | — | --page PAGE --worktree WORKTREE | Show the notes the user left on a browser tab and hasn't sent yet |
| `tab current` | — | --worktree WORKTREE | Show the current browser tab |
| `tab switch` | — | --index INDEX --page PAGE --worktree WORKTREE --focus --index | Switch the active browser tab |
| `tab create` | — | --url URL --worktree WORKTREE --profile PROFILE --split SPLIT --headless --focus | Create a new browser tab in the current worktree |
| `tab close` | — | --index INDEX --worktree WORKTREE | Close a browser tab |
| `exec` | — | --command --worktree WORKTREE | Run any agent-browser command against the active browser tab |
| `cookie sources` | — | — | List installed browsers and profiles available for cookie import |
| `cookie import` | — | --from FROM --browser-profile BROWSER_PROFILE --domain DOMAIN --profile PROFILE --worktree WORKTREE | Import site cookies from another browser into an Lumen profile |
| `cookie refresh` | — | --profile PROFILE --include-changed --worktree WORKTREE | Refresh previously imported site cookies from their source browser |
| `mouse click` | — | --x X --y Y --button BUTTON --worktree WORKTREE | Click at viewport CSS pixel coordinates |
| `mouse move` | — | --x X --y Y --worktree WORKTREE | Move mouse to viewport CSS pixel x,y coordinates |
| `mouse down` | — | --x X --y Y --button BUTTON --worktree WORKTREE | Press mouse button (optionally at viewport CSS pixel x,y coordinates) |
| `mouse up` | — | --x X --y Y --button BUTTON --worktree WORKTREE | Release mouse button (optionally at viewport CSS pixel x,y coordinates) |
| `mouse wheel` | — | --dy DY --dx DX --worktree WORKTREE | Scroll wheel |
| `tab profile list` | — | — | List browser session profiles available to browser tabs |
| `tab profile create` | — | --label LABEL --scope SCOPE | Create a browser session profile for browser tabs |
| `tab profile delete` | — | --profile PROFILE | Delete a browser session profile used by browser tabs |
| `tab profile set` | — | --profile PROFILE --page PAGE --worktree WORKTREE --page | Switch a browser tab to a different browser profile |
| `tab profile show` | — | --page PAGE --worktree WORKTREE | Show the browser profile bound to a tab |
| `tab profile use-default` | — | --page PAGE --worktree WORKTREE | Switch a browser tab back to the default browser profile |
| `tab profile clone` | — | --profile PROFILE --page PAGE --worktree WORKTREE | Clone a browser tab into a different browser profile |
| `chat rename` | — | --session SESSION --name NAME | Rename a chat tab |
| `computer capabilities` | — | — | Show computer-use provider capabilities |
| `computer list-apps` | — | — | List running apps available to computer-use |
| `computer permissions` | — | --id ID | Open computer-use permission setup |
| `computer launch-app` | — | --app --activate <name\|bundle\|path> | Start a closed app without taking the foreground |
| `computer list-windows` | — | --app APP | List windows for an app available to computer-use |
| `computer get-app-state` | — | --element-index ELEMENT_INDEX --query QUERY --max-elements MAX_ELEMENTS | Capture a compact accessibility snapshot of an app |
| `computer wait` | — | --text TEXT --enabled ENABLED --window-title WINDOW_TITLE --timeout TIMEOUT --text | Wait until an app shows text, enables a control, or opens a window |
| `computer click` | — | --element-index ELEMENT_INDEX --x X --y Y --click-count CLICK_COUNT --mouse-button MOUSE_BUTTON --modifiers MODIFIERS --element-index | Click an app element or window coordinate, optionally with modifiers |
| `computer perform-secondary-action` | — | --element-index ELEMENT_INDEX --action ACTION | Perform an advertised secondary accessibility action |
| `computer scroll` | — | --element-index ELEMENT_INDEX --x X --y Y --direction DIRECTION --pages PAGES --element-index | Scroll an app element or window coordinate |
| `computer drag` | — | --from-element-index FROM_ELEMENT_INDEX --to-element-index TO_ELEMENT_INDEX --from-x FROM_X --from-y FROM_Y --to-x TO_X --to-y TO_Y --from-element-index | Drag between app elements or window coordinates |
| `computer type-text` | — | --element-index ELEMENT_INDEX --text TEXT --text-stdin --text | Type literal text at the current app focus or into an element |
| `computer press-key` | — | --key KEY --allow-system-shortcut | Press a single key such as Return or Escape |
| `computer hotkey` | — | --key KEY --allow-system-shortcut | Press a platform-aware key combination |
| `computer paste-text` | — | --text TEXT --text-stdin --text | Paste exact text at the current app focus |
| `computer set-value` | — | --element-index ELEMENT_INDEX --value VALUE --value-stdin --value | Set the value of a settable app element |
| `claude-teams` | — | — | Start Claude Code Agent Teams in the current Lumen terminal |
| `worktree show` | — | --worktree WORKTREE | Show one worktree |
| `worktree activate` | — | --worktree WORKTREE | Ask its host to open a worktree, waking a sleeping recipe VM behind it |
| `worktree current` | — | — | Show the Lumen-managed worktree for the current directory |
| `worktree rm` | — | --worktree WORKTREE --force --delete-branch --run-hooks --allow-failed-archive-hook | Remove a Git worktree or a folder workspace entry from Lumen |
| `worktree ps` | — | --since SINCE --limit LIMIT --agent-wait | Show a compact orchestration summary across worktrees |
| `terminal list` | — | --worktree WORKTREE --limit LIMIT --include-visual-layouts | List live Lumen-managed terminals |
| `terminal show` | — | --terminal TERMINAL | Show terminal metadata and preview |
| `terminal read` | — | --terminal TERMINAL --cursor CURSOR --limit LIMIT --screen | Read bounded terminal output |
| `terminal wait` | — | --terminal TERMINAL --for FOR --timeout-ms TIMEOUT_MS | Wait for a terminal condition |
| `terminal create` | — | --worktree WORKTREE --command COMMAND --shell SHELL --title TITLE --focus --keep-open | Create a terminal session in the current worktree |
| `terminal switch` | — | --terminal TERMINAL | Ask Lumen to show a terminal tab |
| `terminal rename` | — | --terminal TERMINAL --title TITLE | Set or clear the title of a terminal tab |
| `terminal split` | — | --terminal TERMINAL --direction DIRECTION --command COMMAND --retry-split RETRY_SPLIT --keep-open | Split an existing terminal pane |
| `diagnostics memory` | — | — | Collect a memory snapshot for Lumen and managed terminals |
| `emulator list` | — | --worktree WORKTREE | List the worktree's attached emulator sessions (iOS and Android) |
| `emulator devices` | — | --worktree WORKTREE | List all emulator devices/AVDs across iOS and Android |
| `emulator attach` | — | --worktree WORKTREE --focus --device | Attach/start helper for a device and make it active for the worktree |
| `emulator tap` | — | --device DEVICE --emulator --worktree WORKTREE --x --y <x> | Tap at normalized 0..1 coords (preferred for single taps) |
| `emulator type` | — | --text --device DEVICE --emulator --worktree WORKTREE <text> | Type any text (Android without a stream: US ASCII) |
| `emulator gesture` | — | --points --device DEVICE --emulator --worktree WORKTREE | Send a multi-point gesture sequence |
| `emulator button` | — | --device DEVICE --emulator --worktree WORKTREE --name <name> | Hardware button (home, side_button, etc.) |
| `emulator rotate` | — | --device DEVICE --emulator --worktree WORKTREE --orientation <orientation> | Rotate device |
| `emulator exec` | — | --command COMMAND --device DEVICE --emulator --worktree WORKTREE | Raw passthrough (e.g. lumen emulator exec --command "tap 0.5 0.7" or "ca-debug blended on") |
| `emulator kill` | — | --device DEVICE --emulator --worktree WORKTREE | Stop helper for device |
| `emulator shutdown` | — | --device DEVICE --emulator EMULATOR --worktree WORKTREE | Stop helper and shut down the simulator device |
| `emulator install` | — | --device DEVICE --emulator --worktree --path --reinstall <apkPath> | Install an APK onto the target Android device |
| `emulator launch` | — | --device DEVICE --emulator --worktree --package --activity ACTIVITY <package> | Launch an Android app by package (and optional activity) |
| `emulator permissions` | — | --device DEVICE --emulator --worktree --op --package --permission <grant\|revoke> | Grant/revoke an Android runtime permission, or reset all runtime grants |
| `emulator ax` | — | --device DEVICE --emulator --worktree WORKTREE | Dump the accessibility tree (Android uiautomator; iOS serve-sim AX, frames 0..1) |
| `emulator logcat` | — | --device DEVICE --emulator --worktree WORKTREE --lines LINES | Capture a one-shot logcat dump from the Android device |
| `host name` | — | --name NAME | Show or set the name this Lumen runtime reports to connected clients |
| `host list` | — | --include-wsl | List every machine this Lumen host can target, and how to name each one |
| `host rm` | — | --host | Remove one saved SSH target from this Lumen host |
| `environment add` | — | --name NAME | Save a remote Lumen runtime environment from a pairing code |
| `environment list` | — | — | List saved Lumen runtime environments |
| `environment show` | — | — | Show one saved Lumen runtime environment |
| `environment rm` | — | — | Remove one saved Lumen runtime environment |
| `file diff` | — | --path --staged --worktree WORKTREE --focus <path> | Open a file diff as a tab in its worktree without changing your view; --focus brings you to it |
| `file open-changed` | — | --mode MODE --worktree WORKTREE --focus | Open all git-changed files as tabs without changing your view; --focus brings you to them |
| `drive search` | — | — | Find Drive files by words in their name or text, or the newest ones |
| `drive list` | — | <folder> | List what is in a Drive folder |
| `drive read` | — | <file> | Read any Drive file as text, or download it |
| `drive upload` | — | <path> | Upload a file to Drive, optionally converting it to a Doc or Sheet |
| `drive mkdir` | — | <name> | Make a Drive folder |
| `drive move` | — | <file> | Move a Drive file into a folder |
| `drive share` | — | <file> | Share a Drive file with people |
| `docs read` | — | <doc> | Read a Google Doc: its text, open comments and pending suggestions |
| `docs create` | — | <title> | Make a new Google Doc from Markdown |
| `docs append` | — | <doc> | Add Markdown to the end of a Google Doc |
| `docs replace` | — | <doc> | Replace exact text in a Google Doc, directly or as suggestions |
| `docs comment` | — | <doc> | Comment on a Google Doc, on quoted text or on the whole doc |
| `sheets create` | — | <title> | Make a new Google Sheet |
| `sheets read` | — | <sheet> | Read cells from a Google Sheet as a table |
| `sheets write` | — | <sheet> | Overwrite cells in a Google Sheet |
| `sheets append` | — | <sheet> | Add rows after the last row of a Google Sheet tab |
| `sheets upsert` | — | <sheet> | Update the row whose key matches, else add it |
| `gmail search` | — | --query --limit LIMIT --page PAGE --account ACCOUNT <query> | Find mail threads with Gmail search |
| `gmail read` | — | --ref --offset OFFSET --download DOWNLOAD --out OUT --account ACCOUNT <gmailthread\|gmailmsg\|Gmail | Read a mail thread or message as text, or save an attachment |
| `calendar list` | — | --from FROM --to TO --calendar CALENDAR --calendars --page PAGE --account ACCOUNT | List calendar events (today and tomorrow by default), or your calendars |
| `calendar get` | — | --ref --calendar CALENDAR --account ACCOUNT <calendarevent> | Show one calendar event in full: people and replies, description, Meet link |
| `contacts find` | — | --query --account ACCOUNT <name> | Look a person’s email up by name |
| `gmail draft` | — | --to TO --cc CC --bcc BCC --subject SUBJECT --body BODY --body-file BODY_FILE --reply-to REPLY_TO --reply-all --forward FORWARD --draft DRAFT --attach ATTACH --account ACCOUNT | Save a mail draft: new, a reply, a forward, or a revision of one |
| `gmail send` | — | --ref --account ACCOUNT <gmaildraft> | Send a saved draft |
| `gmail archive` | — | --ref --account ACCOUNT <gmailthread\|gmailmsg\|Gmail | Archive mail (take it out of the inbox) |
| `gmail label` | — | --ref --add ADD --remove REMOVE --account ACCOUNT <gmailthread\|gmailmsg\|Gmail | Add or take off Gmail labels by name |
| `gmail mark-read` | — | --ref --account ACCOUNT <gmailthread\|gmailmsg\|Gmail | Mark mail as read |
| `calendar create` | — | --title TITLE --start START --end END --duration DURATION --all-day --tz TZ --with WITH --where WHERE --body BODY --body-file BODY_FILE --repeat RRULE --meet --no-notify --calendar CALENDAR --account ACCOUNT | Create a calendar event, optionally with guests and a Meet link |
| `calendar update` | — | --ref --title TITLE --start START --end END --duration DURATION --all-day --tz TZ --where WHERE --body BODY --body-file BODY_FILE --with WITH --without WITHOUT --meet --series --no-notify --calendar --account ACCOUNT <calendarevent> | Change a calendar event: time, title, place, guests, Meet link |
| `calendar delete` | — | --ref --series --no-notify --calendar --account ACCOUNT <calendarevent> | Cancel a calendar event, or take it off this calendar |
| `calendar respond` | — | --ref --answer --series --calendar --account ACCOUNT <calendarevent> | Answer an invitation: accept, decline or maybe |
| `calendar suggest-time` | — | --with WITH --duration DURATION --hours --from FROM --to TO --account ACCOUNT | Find free times for you and other people |
| `google status` | — | --check | Show the Google client and accounts on this computer, which services work, and which bots may use them |
| `google client import` | — | --file <file> | Add your team's Google client (a Desktop app client file) to this computer |
| `google client export` | — | --out OUT | Save this computer's Google client as a file to hand to teammates |
| `google connect` | — | --account ACCOUNT --services | Sign a Google account in on this computer |
| `google disconnect` | — | --account ACCOUNT --revoke | Remove a Google account from this computer, and optionally revoke it at Google |
| `google default` | — | --account | Show or set the Google account used when a command or automation names none |
| `google bot` | — | --bot --on --off --accounts ACCOUNTS <bot> | Turn a bot's use of Google on or off, or choose its accounts |
| `agent-context` | — | — | Print the machine-readable command schema for agents |
| `jira connection` | — | — | List saved Jira site connections |
| `jira issue` | — | --key <key> | Read a Jira issue |
| `jira list` | — | --filter FILTER --limit LIMIT | List Jira issues for task triage |
| `jira search` | — | --limit LIMIT --jql <jql> | Search Jira issues with JQL |
| `jira create` | — | --project PROJECT --type TYPE --title TITLE --body BODY --body-file BODY_FILE --fields-json FIELDS_JSON --user-field USER_FIELD | Create a Jira issue |
| `jira project list` | — | — | List Jira projects |
| `jira project types` | — | --project PROJECT | List Jira issue types for a project |
| `jira project fields` | — | --project PROJECT --type TYPE | List create fields for a Jira project and issue type |
| `jira comment list` | — | --key <key> | List comments on a Jira issue |
| `jira comment add` | — | --key --body BODY --body-file BODY_FILE <key> --body | Comment on a Jira issue |
| `jira status list` | — | --key <key> | List available transitions for a Jira issue |
| `jira status set` | — | --key --to TO --to-id TO_ID <key> --to | Transition a Jira issue |
| `jira assignee list` | — | --key --query QUERY <key> | List assignable users for a Jira issue |
| `jira assignee set` | — | --key --to-id TO_ID <key> | Assign a Jira issue |
| `jira assignee clear` | — | --key <key> | Clear a Jira issue assignee |
| `jira priority list` | — | — | List Jira priorities |
| `jira priority set` | — | --key --to-id TO_ID <key> | Set a Jira issue priority |
| `jira priority clear` | — | --key <key> | Clear a Jira issue priority |
| `jira label set` | — | --key --label LABEL <key> | Replace the labels on a Jira issue |
| `jira label verb` | — | --key --label | Command |
| `linear save-issue` | — | --current --team TEAM --title TITLE --description DESCRIPTION --body --body-file BODY_FILE --state STATE --assignee --priority PRIORITY --estimate ESTIMATE --due-date DUE_DATE --label LABEL --project PROJECT --parent-id PARENT_ID --write-id WRITE_ID --workspace WORKSPACE --id | Create or update a Linear issue |
| `linear list-issues` | — | --team TEAM --cycle CYCLE --label LABEL --limit LIMIT --query QUERY --state STATE --cursor CURSOR --order-by --project PROJECT --release RELEASE --assignee ASSIGNEE --delegate DELEGATE --parent-id PARENT_ID --priority PRIORITY --created-at CREATED_AT --updated-at UPDATED_AT --include-archived --workspace WORKSPACE | List Linear issues with MCP-compatible filters |
| `linear relation add` | — | --current --related RELATED --type TYPE --workspace WORKSPACE --id | Add a Linear issue relation |
| `linear relation remove` | — | --current --related RELATED --type TYPE --workspace WORKSPACE --id | Remove a Linear issue relation |
| `linear view list` | — | --model MODEL --limit LIMIT --workspace WORKSPACE | List Linear custom views |
| `linear view show` | — | --model MODEL --workspace WORKSPACE --id <id\|url> | Show details for a Linear custom view |
| `linear view issues` | — | --limit LIMIT --workspace WORKSPACE --id <id\|url> | List issues in a Linear custom view |
| `linear view projects` | — | --limit LIMIT --workspace WORKSPACE --id <id\|url> | List projects in a Linear custom view |
| `linear connect` | — | — | Connect Linear on this Lumen host with an API key read from stdin |
| `linear issue` | — | --current --comments --children --depth DEPTH --attachments --relations --activity --full --workspace WORKSPACE --id | Read Linear issue context for agents |
| `linear search` | — | --limit LIMIT --workspace WORKSPACE --query <query> | Search connected Linear workspaces |
| `linear team list` | — | --workspace WORKSPACE | List connected Linear teams |
| `linear team members` | — | --team TEAM --workspace WORKSPACE | List Linear team members |
| `linear team states` | — | --team TEAM --workspace WORKSPACE | List Linear team workflow states |
| `linear team labels` | — | --team TEAM --workspace WORKSPACE | List Linear team labels |
| `linear project list` | — | --query QUERY --limit LIMIT --workspace WORKSPACE | List connected Linear projects |
| `linear list` | — | --filter FILTER --team TEAM --limit LIMIT --workspace WORKSPACE | List Linear issues for task triage |
| `linear status set` | — | --current --to TO --workspace WORKSPACE --id | Set a Linear issue status |
| `linear assignee set` | — | --current --me --to-id TO_ID --workspace WORKSPACE --id | Assign a Linear issue |
| `linear assignee clear` | — | --current --workspace WORKSPACE --id | Clear a Linear issue assignee |
| `linear priority set` | — | --current --to TO --workspace WORKSPACE --id | Set a Linear issue priority |
| `linear priority clear` | — | --current --workspace WORKSPACE --id | Clear a Linear issue priority |
| `linear estimate set` | — | --current --to TO --workspace WORKSPACE --id | Set a Linear issue estimate |
| `linear estimate clear` | — | --current --workspace WORKSPACE --id | Clear a Linear issue estimate |
| `linear due-date set` | — | --current --to TO --workspace WORKSPACE --id | Set a Linear issue due date |
| `linear due-date clear` | — | --current --workspace WORKSPACE --id | Clear a Linear issue due date |
| `linear label verb` | — | --current --label --workspace --id | Command |
| `linear comment add` | — | --current --body BODY --body-file BODY_FILE --reply-to REPLY_TO --write-id WRITE_ID --workspace WORKSPACE --id | Add a comment to a Linear issue |
| `linear comment edit` | — | --body BODY --body-file BODY_FILE --workspace WORKSPACE --id <commentId> --body | Replace the body of a Linear comment |
| `linear comment delete` | — | --workspace WORKSPACE --id <commentId> | Delete a Linear comment |
| `linear attach` | — | --current --url URL --title TITLE --write-id WRITE_ID --workspace WORKSPACE --id | Attach a link to a Linear issue |
| `linear create` | — | --title TITLE --body BODY --body-file BODY_FILE --team TEAM --project PROJECT --state STATE --assignee --priority PRIORITY --estimate ESTIMATE --due-date DUE_DATE --label LABEL --parent PARENT --parent-current --write-id WRITE_ID --workspace WORKSPACE | Create a Linear issue |
| `environment status` | — | — | Show a managed Lumen server’s active version, terminals and pending work |
| `environment update` | — | --force --yes | Update a managed Lumen server to this build’s version |
| `environment rollback` | — | — | Roll a managed Lumen server back to its previous version |
| `environment recover` | — | --accept-changed-state --yes | Finish or undo a managed Lumen server’s interrupted update, rollback or stop |
| `environment stop` | — | --yes | Stop a managed Lumen server and unlink it from this machine (decommission) |
| `environment forget` | — | --yes | Unlink a managed Lumen server (SSH or WSL host) without stopping it |
| `environment cancel-stop` | — | — | Withdraw a managed Lumen server stop that lumend has not acted on yet |
| `mcp list` | — | — | List the MCP servers configured in Lumen on the selected host |
| `mcp connect` | — | --id --agent AGENT --workspace WORKSPACE --outside-workspace <id> | Run one of this host's MCP servers over stdio for an agent's own MCP config |
| `mcp exec` | — | --id --agent AGENT --workspace WORKSPACE --outside-workspace <id> | Start one of this host's command MCP servers with its saved environment |
| `mcp env` | — | --id --agent AGENT --workspace WORKSPACE --outside-workspace <id> | Print a command MCP server's saved environment for a WSL terminal's wrapper |
| `orchestration gate-create` | — | --task TASK --question QUESTION --options OPTIONS --from FROM --retry-request RETRY_REQUEST | Create a decision gate blocking a task |
| `orchestration gate-resolve` | — | --id ID --resolution RESOLUTION --from FROM --retry-request RETRY_REQUEST | Resolve a pending decision gate |
| `orchestration gate-list` | — | --task TASK --status STATUS --run RUN --from FROM | List decision gates |
| `orchestration send` | — | — | Send an inter-agent message |
| `orchestration worker-start` | — | --task TASK --spec SPEC --spec-file SPEC_FILE --keep-open --task-title TASK_TITLE --deps DEPS --parent PARENT --on ON --worktree WORKTREE --name NAME --repo REPO --base-branch BASE_BRANCH --display-name DISPLAY_NAME --comment COMMENT --setup SETUP --agent AGENT --model MODEL --effort EFFORT --terminal TERMINAL --retry-of RETRY_OF --timeout-ms TIMEOUT_MS --run RUN --from FROM --retry-request RETRY_REQUEST --item ITEM --for FOR --task | Start one supervised worker on the Run home or a connected Lumen server |
| `orchestration worker-show` | — | --dispatch DISPATCH | Inspect one supervised worker Dispatch |
| `orchestration worker-read` | — | --dispatch DISPATCH --source SOURCE --cursor CURSOR --limit LIMIT | Read bounded output from one supervised worker |
| `orchestration worker-stop` | — | --dispatch DISPATCH --retry-request RETRY_REQUEST | Fence one Dispatch and stop its supervised agent terminal and its helpers |
| `orchestration approve` | — | --dispatch DISPATCH --prompt PROMPT --reason REASON --from FROM --retry-request RETRY_REQUEST | Allow a worker's permission prompt with a reason, when the user lets coordinators approve |
| `orchestration deny` | — | --dispatch DISPATCH --prompt PROMPT --reason REASON --from FROM --retry-request RETRY_REQUEST | Deny a worker's permission prompt with a reason; the worker carries on |
| `orchestration worker-abandon` | — | --dispatch DISPATCH --retry-request RETRY_REQUEST | Fence a worker without claiming its process stopped |
| `orchestration worker-release` | — | --dispatch DISPATCH --retry-request RETRY_REQUEST | Release the terminal of one settled supervised worker |
| `orchestration worker-keep-open` | — | --dispatch DISPATCH --retry-request RETRY_REQUEST | Keep a worker open after it finishes |
| `orchestration worker-retain` | — | --dispatch DISPATCH --retry-request RETRY_REQUEST | Keep a worker open after it finishes (old name of worker-keep-open) |
| `orchestration worker-list` | — | --run RUN --terminal-state TERMINAL_STATE --include-remote --on ON --cursor CURSOR --limit LIMIT | List supervised worker terminal resource accounting |
| `orchestration run-create` | — | --objective OBJECTIVE --from FROM --retry-request RETRY_REQUEST | Create and bind a lightweight orchestration Run |
| `orchestration run-use` | — | --id ID --from FROM --takeover-legacy --retry-request RETRY_REQUEST | Resume coordinating a Run |
| `orchestration run-current` | — | --from FROM | Show the Run bound to this coordinator |
| `orchestration run-list` | — | --limit LIMIT --cursor CURSOR | List lightweight orchestration Runs |
| `orchestration run-show` | — | --id ID --removed --cursor CURSOR | Show one lightweight orchestration Run |
| `orchestration check` | — | --terminal TERMINAL --run RUN --ack ACK --unread --peek --all --types TYPES --format --wait --timeout-ms TIMEOUT_MS --retry-request RETRY_REQUEST | Check this agent's messages |
| `orchestration reply` | — | --body | Reply to a message |
| `orchestration inbox` | — | --limit LIMIT --terminal TERMINAL --run RUN --full | Show messages across (or for) recipients |
| `orchestration task-create` | — | --spec SPEC --spec-file SPEC_FILE --task-title TASK_TITLE --display-name DISPLAY_NAME --deps DEPS --parent PARENT --run RUN --from FROM --retry-request RETRY_REQUEST --spec | Create an orchestration task |
| `orchestration task-list` | — | --status STATUS --ready --brief --run RUN --from FROM | List orchestration tasks |
| `orchestration task-update` | — | --id ID --status STATUS --result RESULT --note NOTE --note-file NOTE_FILE --run RUN --from FROM --dispatch-capability DISPATCH_CAPABILITY --retry-request RETRY_REQUEST | Update a task status or passive worker note |
| `orchestration dispatch` | — | --task TASK --to TO --from FROM --run RUN --inject --dry-run --return-preamble --retry-request RETRY_REQUEST | Dispatch a task to a terminal |
| `orchestration request-show` | — | --request REQUEST --on ON | Ask whether one orchestration mutation request already took effect |
| `orchestration dispatch-show` | — | --task TASK --preamble --from FROM | Show dispatch context for a task |
| `orchestration brief` | — | --dispatch DISPATCH | Print the full dispatch brief (preamble and task) for a Dispatch |
| `orchestration ask` | — | --to TO --run RUN --question QUESTION --resume RESUME --dispatch-capability --options OPTIONS --wait --timeout-ms TIMEOUT_MS --from FROM --retry-request RETRY_REQUEST --question | Ask the coordinator a question; Lumen wakes you with the answer |
| `orchestration reset` | — | --all --tasks --messages --retry-request RETRY_REQUEST --all | Reset one explicit orchestration state scope |
| `pair` | — | --mobile --relay --address ADDRESS --grant-desktop-control --rotate | Pair a phone or another Lumen with the Lumen already running here, without restarting it |
| `pair mobile` | — | --target-host | Open Settings → Mobile in Lumen desktop to show a phone pairing QR code on screen |
| `pair devices` | — | — | List paired devices and access links on this Lumen server |
| `pair revoke` | — | --device-id <id> | Revoke access for a device or access link by ID |
| `plugin dev hook` | — | --target --event --data DATA <dir\|plugin-key> | Run a hook through a development plugin's worker and print what the chain decided |
| `plugin dev request` | — | --target --name --data DATA --panel PANEL --timeout-ms TIMEOUT_MS <dir\|plugin-key> | Call a development plugin's worker handler the way a panel's plugin.request does |
| `plugin catalog list` | — | — | List the plugin catalogs on the Lumen host |
| `plugin catalog add` | — | --source --ref REF --approve APPROVE <ownerrepo\|git-url> | Add a plugin catalog; needs --approve |
| `plugin catalog rm` | — | --catalog <id\|name\|url> | Remove a plugin catalog |
| `plugin open` | — | --plugin --panel PANEL --editor EDITOR <plugin-key> | Show a plugin's panel in Lumen's right sidebar, or open a file in its editor |
| `plugin shot` | — | --plugin --panel PANEL --editor EDITOR --theme THEME --width WIDTH --height HEIGHT --act --in-place --out OUT --scenario SCENARIO --status-bar --window <plugin-key\|dir> | Save a PNG of a plugin panel exactly as Lumen draws it, to look at what you built |
| `plugin create` | — | --dir --template --publisher --id --name | Scaffold a new Lumen plugin from a template |
| `plugin types` | — | --dir <dir> | Write the TypeScript typings for Lumen plugins into a plugin folder |
| `plugin test` | — | --dir | Run a plugin's own tests on this machine, unsandboxed: only for code you trust |
| `plugin check` | — | --dir | Validate a plugin, render each components panel once on this machine (unsandboxed: only for code you trust)... |
| `plugin release-entry` | — | --path <dir> | Print the catalog release entry for a plugin folder's committed HEAD |
| `plugin system on` | — | — | Turn plugins on for the Lumen host |
| `plugin system off` | — | — | Turn plugins off for the Lumen host |
| `plugin restart` | — | --plugin <plugin-key> | Stop a plugin's worker so its next command or event starts it fresh |
| `plugin dev watch` | — | --dir --approve APPROVE --check --shot SHOT --shot-panel SHOT_PANEL <dir> | Load a plugin folder, then stream its logs and reloads until Ctrl-C |
| `plugin dev load` | — | --dir --approve APPROVE <dir> | Load a plugin folder into Lumen as a development plugin |
| `plugin dev reload` | — | --dir --approve APPROVE | Reload development plugins now, or one folder and re-check its approval |
| `plugin dev inspect` | — | --plugin <plugin-key> | Open DevTools for a plugin's open panels and editors |
| `plugin dev emit` | — | --target --event --data DATA <dir\|plugin-key> | Fire a test event at a development plugin's worker and open panels |
| `plugin dev unload` | — | --target <dir\|plugin-key> | Remove a development folder from Lumen |
| `ports` | — | --worktree WORKTREE --all | List the listening ports Lumen detected for a workspace |
| `profile state exports` | — | --profile-id PROFILE_ID | List retained SQLite backups and JSON exports for profile-state recovery |
| `profile state rollback` | — | --repair --revision REVISION --backup BACKUP --current-json --current-sqlite --latest-json --profile-id PROFILE_ID --repair | Repair damaged sections, restore a SQLite backup or retained JSON export, or keep the current JSON or SQLit... |
| `project setups` | — | --project PROJECT --host HOST | List project host setups |
| `project setup-existing-folder` | — | --project PROJECT --host HOST --path PATH --kind KIND --display-name DISPLAY_NAME | Make a project available on a host by importing an existing folder |
| `project setup-clone` | — | --project PROJECT --host HOST --url URL --destination DESTINATION --folder-name FOLDER_NAME --display-name DISPLAY_NAME | Make a project available on a host by cloning a repository |
| `project setup-create` | — | --project PROJECT --host HOST --setup-id SETUP_ID --path PATH --kind KIND --display-name DISPLAY_NAME --worktree-base-path WORKTREE_BASE_PATH --git-username GIT_USERNAME --state STATE --method METHOD | Create independent project host setup metadata |
| `project setup-update` | — | --setup SETUP --host HOST --display-name DISPLAY_NAME --path PATH --worktree-base-path WORKTREE_BASE_PATH --git-username GIT_USERNAME --kind KIND --state STATE --method METHOD | Update project host setup metadata |
| `project setup-delete` | — | --setup SETUP --host HOST --force | Remove a project host setup |
| `reference list` | — | --worktree WORKTREE | List the reviews and issues attached to a workspace |
| `reference add` | — | --worktree WORKTREE --url --reference-site REFERENCE_SITE <url-or-jira-key>... | Attach reviews or issues to a workspace |
| `reference remove` | — | --worktree WORKTREE --url --key KEY | Detach reviews or issues from a workspace |
| `reference find` | — | --query --worktree WORKTREE --repo REPO --include-archived --limit LIMIT <url-or-issue-key> | Find workspaces and agents associated with a review or issue |
| `repo list` | — | — | List repos registered in Lumen |
| `repo add` | — | --path PATH --kind KIND | Add a project to Lumen by filesystem path |
| `repo show` | — | --repo REPO | Show one registered repo |
| `repo set` | — | --repo REPO --external-worktree-visibility EXTERNAL_WORKTREE_VISIBILITY --browser-profile BROWSER_PROFILE | Set a repo's non-Lumen worktree visibility or browser profile |
| `repo hide` | — | --repo REPO --host HOST | Hide a project from Lumen's sidebar |
| `repo unhide` | — | --repo REPO --host HOST | Show a hidden project in Lumen's sidebar again |
| `repo set-base-ref` | — | --repo REPO --ref REF | Set the repo's default base ref for future worktrees |
| `repo search-refs` | — | --repo REPO --query QUERY --limit LIMIT | Search branch/tag refs within a repo |
| `search` | — | --query --scope SCOPE --fresh --limit LIMIT --cursor CURSOR --agent AGENT --path PATH --since SINCE --sort SORT --debug --index-status <query> | Search the full text of agent sessions indexed on the selected Lumen host |
| `serve restore resume` | — | — | Resume automatic terminal restores that this host paused |
| `serve reset-identity` | — | --yes | Give this machine's Lumen server a new pairing identity |
| `serve service install` | — | --port PORT --bind BIND --pairing-address PAIRING_ADDRESS --allow-public --refuse-public --command COMMAND --dry-run | Run lumen serve as a per-user background service that restarts itself |
| `serve service status` | — | — | Show whether this profile's lumen serve service is running |
| `serve service uninstall` | — | — | Stop and remove this profile's lumen serve service |
| `skills installed` | — | — | List installed skill selectors |
| `skills share` | — | --skill SKILL --bundle-name BUNDLE_NAME --release-notes | Publish explicitly selected installed skills behind one unlisted link |
| `skills list` | — | — | List version-matched skill guides bundled with this Lumen CLI |
| `skills get` | — | --topic --full --reference REFERENCE --references <topic> | Print a version-matched skill guide as Markdown |
| `skills install` | — | --skill SKILL --all --agent AGENT --local --force --dry-run | Install bundled Lumen skills on this machine |
| `skills update` | — | --skill SKILL --all --agent AGENT --local --force --dry-run | Update Lumen skills to the version this Lumen build ships |
| `slack find` | — | --query --workspace WORKSPACE --search --limit LIMIT <name\|link\|person> | List Slack channels matching a name or link, best first, look a person up, or search Slack as the person as... |
| `slack check` | — | --ref --join <place> | Say whether this bot is in a Slack channel, and how it gets in |
| `slack read` | — | --ref --limit LIMIT --before BEFORE --download DOWNLOAD --out OUT <place> | Read recent messages in a Slack channel or thread, oldest first |
| `slack post` | — | --ref --text --text-file TEXT_FILE --card-file CARD_FILE --at AT <place\|person> <text> | Post a message in a Slack channel, thread or DM as this bot |
| `slack attach` | — | --ref --file FILE --text TEXT --text-file TEXT_FILE <place\|person> | Attach a file in a Slack channel, thread or DM as this bot, with an optional comment |
| `slack react` | — | --ref --emoji --remove <message> | Add or remove an emoji reaction on a Slack message as this bot |
| `slack pin` | — | --ref --remove <message> | Pin a Slack message to its channel, or unpin it, as this bot |
| `slack canvas` | — | --ref --title TITLE --text --text-file TEXT_FILE <place> <markdown> | Make a canvas in a Slack channel from Markdown, as this bot |
| `slack list` | — | --ref --title TITLE --item ITEM <place> | Make a Slack list of tasks and share it with a channel, as this bot |
| `slack scheduled` | — | --ref --cancel CANCEL <place> | See the posts this bot scheduled in a Slack channel, or cancel one |
| `slack edit` | — | --ref --text --text-file TEXT_FILE <message> <text> | Replace the text of one of this bot's own Slack messages |
| `slack delete` | — | --ref <message> | Delete one of this bot's own Slack messages |
| `speech openai-key status` | — | — | Show whether this host has an OpenAI key for cloud voice dictation |
| `speech openai-key set` | — | — | Save the OpenAI key cloud voice dictation uses on this host, read from stdin |
| `speech openai-key clear` | — | — | Remove the OpenAI key cloud voice dictation uses on this host |
| `terminal close` | — | --terminal TERMINAL --tab --worktree WORKTREE --all --terminal | Close one terminal, its whole tab, or every terminal in a workspace |
| `terminal-daemon status` | — | — | Report whether the terminal daemon is running and which sessions it holds |
| `terminal-daemon restart` | — | --yes | Stop the terminal daemon and its shells; the next terminal starts a new one |
| `terminal-daemon run` | — | — | Run the terminal daemon in the foreground (the app starts it by itself) |
| `terminal send` | — | --terminal TERMINAL --text TEXT --enter --interrupt --wait-submit WAIT_SUBMIT --retry-request RETRY_REQUEST | Send input to a live terminal |
| `terminal set-pane-title` | — | --terminal TERMINAL --title TITLE | Set or clear the title of one terminal pane |
| `vm env doctor` | — | --path PATH --run-setup | Check that this environment can run agents on the workspace |
| `vm recipe doctor` | — | --recipe-id --repo-path REPO_PATH --provision --connect <recipe-id> | Validate a per-workspace environment recipe without provisioning by default |
| `webhooks list` | — | --bot BOT | List a bot's webhooks |
| `webhooks show` | — | --hook HOOK | Show a webhook: its automation, state and last call |
| `webhooks calls` | — | --hook HOOK --call CALL | List a webhook's recent calls, or show one |
| `webhooks check` | — | --hook HOOK --on | Count how many recent calls a webhook's filters match |
| `tab move` | — | --tab TAB --new-window --window WINDOW --back --focus <id> --new-window | Move a workspace tab to a window of its own, another window of its workspace, or back |
| `workspace cleanup preview` | — | — | Show what the cleanup rules would remove now, and why the rest stay |
| `workspace cleanup run` | — | — | Run the cleanup rules now and print what was removed, kept and failed |
| `workspace cleanup report` | — | — | Show the last cleanup runs and when the next one is due |
| `worktree set` | — | --worktree WORKTREE --display-name DISPLAY_NAME --issue ISSUE --pr PR --linear-issue LINEAR_ISSUE --gitlab-issue GITLAB_ISSUE --gitlab-mr GITLAB_MR --comment COMMENT --workspace-status WORKSPACE_STATUS --unread --read --parent-worktree PARENT_WORKTREE --parent-environment PARENT_ENVIRONMENT --no-parent | Update Lumen metadata for a worktree |

## Extended command groups

The table above also carries the reference-compatible groups: `bot`, `linear`, `jira`, `slack`, `google`, `gmail`, `calendar`, `drive`, `docs`, `sheets`, `contacts`, `orchestration`, `computer`, `emulator`, `tab`, `terminal`, `agent`, `automations`, `repo`, `worktree`, `environment`, `host`, `vm`, `terminal-daemon`, `mcp`, `plugin`, `account`, `auth`, `pair`, `profile`, `skills`, `artifacts`, `reference`, `webhooks`, `ports`, `diagnostics`, `extension`, `workspace cleanup`, and the browser automation verbs (`click`, `type`, `mouse`, `cookie`, `storage`, `dialog`, `capture`, `snapshot`, ...). Groups act on Lumen's own stores and the running app's control endpoint; commands that need an external account report that they are unavailable until the account is connected in Settings.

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

## Flags by command (generated)

### `status`

```text
lumen status [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `sessions`

```text
lumen sessions [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `agent`

```text
lumen agent [--json] [--home DIR] hooks <on|off|status> | status
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |
| `--home` | `DIR` | Home directory holding agent configs |

### `sessions show`

```text
lumen sessions show [--limit N] [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Most recent messages to read |
| `--json` | `—` | Machine-readable output on stdout |

### `ask`

```text
lumen ask [--workspace DIR] [--new] [--approvals auto|deny] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `-w, --workspace` | `DIR` | Workspace directory |
| `--new` | `—` | Start a new session for this prompt |
| `--approvals` | `auto|deny` | Tool approvals: deny (default; nothing is asked headlessly) or auto (allow every tool call) |
| `--json` | `—` | Machine-readable output on stdout |

### `session send`

```text
lumen session send [--workspace DIR] [--json] <prompt>
```

| Flag | Value | Description |
| --- | --- | --- |
| `-w, --workspace` | `DIR` | Workspace directory |
| `--json` | `—` | Machine-readable output on stdout |

### `file open`

```text
lumen file open [--workspace DIR] [--line N] [--column N] [--worktree REF] [--focus] [--json] <path>
```

| Flag | Value | Description |
| --- | --- | --- |
| `-w, --workspace` | `DIR` | Workspace directory |
| `--line` | `N` | Line to reveal |
| `--column` | `N` | Column to reveal |
| `--worktree` | `REF` | Worktree selector |
| `--focus` | `—` | Focus the opened tab |
| `--json` | `—` | Machine-readable output on stdout |

### `worktree list`

```text
lumen worktree list [--repo PATH] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--json` | `—` | Machine-readable output on stdout |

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
| `--fetch` | `—` | Fetch the base ref from the remote first |
| `--sparse` | `PRESET|PATHS` | Sparse-checkout preset name or comma-separated paths |
| `--link` | `ITEM` | Link an issue or PR (#42 or URL) |
| `--prompt` | `TEXT` | Prompt to run after creation in order (repeatable) |
| `--setup-script` | `CMD` | Setup script to run |
| `--setup-timeout` | `SECONDS` | Setup timeout |
| `--no-setup` | `—` | Skip hooks and the setup script |
| `--json` | `—` | Machine-readable output on stdout |

### `worktree remove`

```text
lumen worktree remove [--repo PATH] [--name NAME] [--path DIR] [--delete-branch] [--force] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--path` | `DIR` | Worktree directory |
| `--delete-branch` | `—` | Also delete its branch |
| `-f, --force` | `—` | Remove even with local changes |
| `--json` | `—` | Machine-readable output on stdout |

### `worktree sleep`

```text
lumen worktree sleep [--repo PATH] [--name NAME] [--path DIR] [--wake] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--path` | `DIR` | Worktree directory |
| `--wake` | `—` | Wake a sleeping worktree |
| `--json` | `—` | Machine-readable output on stdout |

### `worktree archive`

```text
lumen worktree archive [--repo PATH] [--name NAME] [--path DIR] [--restore] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--name` | `NAME` | Worktree name |
| `--path` | `DIR` | Worktree directory |
| `--restore` | `—` | Restore an archived worktree |
| `--json` | `—` | Machine-readable output on stdout |

### `worktree settings`

```text
lumen worktree settings [--repo PATH] [--base REF] [--setup-script CMD] [--setup-timeout SECONDS] [--include-globs GLOBS] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--base` | `REF` | Default base branch |
| `--setup-script` | `CMD` | Repository setup script |
| `--setup-timeout` | `SECONDS` | Setup script timeout |
| `--include-globs` | `GLOBS` | Comma-separated include globs |
| `--json` | `—` | Machine-readable output on stdout |

### `worktree trust`

```text
lumen worktree trust [--repo PATH] [--hooks] [--untrust] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `PATH` | Repository root |
| `--hooks` | `—` | Trust .lumen/hooks.json instead |
| `--untrust` | `—` | Withdraw the trust grant |
| `--json` | `—` | Machine-readable output on stdout |

### `remote`

```text
lumen remote [--bind ADDR] [--workspace DIR] [--show-password]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b, --bind` | `ADDR` | Listen address (default 127.0.0.1:2222) |
| `-w, --workspace` | `DIR` | Workspace directory |
| `--show-password` | `—` | Print the generated login password |

### `companion`

```text
lumen companion [--bind ADDR] [--workspace DIR] [--insecure-http] [--tls-proxy]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b, --bind` | `ADDR` | Listen address (default 127.0.0.1:7341) |
| `-w, --workspace` | `DIR` | Workspace directory |
| `--insecure-http` | `—` | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | `—` | An HTTPS reverse proxy on loopback ends TLS; the device cookie is Secure |

### `serve`

```text
lumen serve [--bind ADDR] [--workspace DIR] [--approvals ask|auto|deny] [--insecure-http] [--tls-proxy] [--port PORT] [--pairing-address HOST] [--allow-public] [--refuse-public] [--mobile-pairing] [--no-pairing] [--grant-desktop-control] [--project-root DIR] [--recipe-json JSON] [--supervise] [--force] [--reclaim-stale-lock] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `-b, --bind` | `ADDR` | Listen address (default 127.0.0.1:7341) |
| `-w, --workspace` | `DIR` | Workspace directory |
| `--approvals` | `ask|auto|deny` | Tool approvals (default ask: a paired device answers) |
| `--insecure-http` | `—` | Force plain HTTP on a non-loopback address (unencrypted; prints a warning) |
| `--tls-proxy` | `—` | An HTTPS reverse proxy on loopback ends TLS; the device cookie is Secure |
| `--port` | `PORT` | Listen port (shorthand for --bind 127.0.0.1:PORT) |
| `--pairing-address` | `HOST` | Address printed in the pair URL |
| `--allow-public` | `—` | Allow a public listen address |
| `--refuse-public` | `—` | Refuse a public listen address |
| `--mobile-pairing` | `—` | Enable mobile pairing |
| `--no-pairing` | `—` | Do not print a pairing code |
| `--grant-desktop-control` | `—` | Allow paired devices to control the desktop |
| `--project-root` | `DIR` | Project root directory |
| `--recipe-json` | `JSON` | Serve recipe JSON |
| `--supervise` | `—` | Restart the daemon with backoff after failures |
| `--force` | `—` | Force a service action |
| `--reclaim-stale-lock` | `—` | Reclaim a stale serve lock |
| `--json` | `—` | Machine-readable output on stdout |

### `orchestrate`

```text
lumen orchestrate [--json] [--run ID] [--goal TEXT] [--repo PATH] [--plan FILE] [--agent ID] [--to ID] [--from ID] [--task ID] [--status ok|failed] [--summary TEXT] [--subject TEXT] [--body TEXT] [--approve] [--reject] [--peek] [--wait] [--timeout SECONDS] <start|run|status|send|inbox|done|...>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |
| `--run` | `ID` | Run id (default: latest) |
| `--goal` | `TEXT` | Goal to decompose into a task graph |
| `--repo` | `PATH` | Repository for per-task worktrees |
| `--plan` | `FILE` | Task-graph JSON file |
| `--agent` | `ID` | Agent for inbox or task override |
| `--to` | `ID` | Message recipient task id, coordinator or * |
| `--from` | `ID` | Message sender |
| `--task` | `ID` | Task id |
| `--status` | `ok|failed` | Task result status |
| `--summary` | `TEXT` | Task result summary |
| `--subject` | `TEXT` | Message subject |
| `--body` | `TEXT` | Message or task body |
| `--approve` | `—` | Approve a review gate |
| `--reject` | `—` | Reject a review gate |
| `--peek` | `—` | Read inbox without marking messages read |
| `--wait` | `—` | Drive until the run finishes |
| `--timeout` | `SECONDS` | Wait timeout |

### `plugin new`

```text
lumen plugin new [--profile data|declarative|mcp|command] [--dir DIR] [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `data|declarative|mcp|command` | Execution profile (default declarative) |
| `--dir` | `DIR` | Parent folder (default the current folder) |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin validate`

```text
lumen plugin validate [--json] [folder]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin pack`

```text
lumen plugin pack [--out DIR] [--json] [folder]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--out` | `DIR` | Output folder (default <folder>/dist) |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin install`

```text
lumen plugin install [--json] <git URL|folder|zip>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin list`

```text
lumen plugin list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin inspect`

```text
lumen plugin inspect [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin trust`

```text
lumen plugin trust [--yes] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `—` | Consent to everything the plugin asks for |

### `plugin untrust`

```text
lumen plugin untrust <id>
```

No command-specific flags.

### `plugin enable`

```text
lumen plugin enable <id>
```

No command-specific flags.

### `plugin disable`

```text
lumen plugin disable <id>
```

No command-specific flags.

### `plugin update`

```text
lumen plugin update [--check] [--json] [id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--check` | `—` | Only report whether an update exists |
| `--json` | `—` | Machine-readable output on stdout |

### `plugin uninstall`

```text
lumen plugin uninstall [--keep-data] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--keep-data` | `—` | Keep the plugin's stored data and secrets |

### `plugin audit`

```text
lumen plugin audit [--limit N] [--json] [id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `N` | Entries to show (default 50) |
| `--json` | `—` | Machine-readable output on stdout |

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
| `--json` | `—` | Machine-readable output on stdout |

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
| `--json` | `—` | Machine-readable output on stdout |

### `ipc issue`

```text
lumen ipc issue [--label NAME] [--caps LIST] [--ttl SECONDS] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--label` | `NAME` | What the token is for |
| `--caps` | `LIST` | Comma-separated capabilities: read, open, prompt, approve, workspaces, notes, browser, orchestrate, admin |
| `--ttl` | `SECONDS` | Expire the token after this long |
| `--json` | `—` | Machine-readable output on stdout |

### `ipc tokens`

```text
lumen ipc tokens [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `ipc revoke`

```text
lumen ipc revoke [--json] <token-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `ipc watch`

```text
lumen ipc watch [--topics LIST] [--once] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--topics` | `LIST` | Comma-separated event topics (default: all) |
| `--once` | `—` | Exit after the first event |
| `--json` | `—` | Machine-readable output on stdout |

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
| `--json` | `—` | Machine-readable output on stdout |

### `approvals`

```text
lumen approvals [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `approvals approve`

```text
lumen approvals approve [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `approvals deny`

```text
lumen approvals deny [--json] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `open`

```text
lumen open [--json] <path>...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `window list`

```text
lumen window list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `window focus`

```text
lumen window focus [--json] <window>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `project list`

```text
lumen project list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `notes list`

```text
lumen notes list [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `notes add`

```text
lumen notes add [--json] <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `runs`

```text
lumen runs [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `browser tabs`

```text
lumen browser tabs [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `browser navigate`

```text
lumen browser navigate [--json] <url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `open-url`

```text
lumen open-url [--url URL] [--json] <url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--url` | `URL` | http(s) URL to open in the in-app browser |
| `--json` | `—` | Machine-readable output on stdout |

### `quit`

```text
lumen quit [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

### `mcp serve`

```text
lumen mcp serve [--caps LIST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--caps` | `LIST` | Capabilities to expose as tools (default: read) |

### `update check`

```text
lumen update check [--channel stable|beta] [--url URL] [--json]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--channel` | `stable|beta` | Release channel to check |
| `--url` | `URL` | Release feed to check |
| `--json` | `—` | Machine-readable output on stdout |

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
| `--json` | `—` | Machine-readable output on stdout |

### `crash`

```text
lumen crash [--json] [list|show <id>|delete [id]|endpoint <url>]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--json` | `—` | Machine-readable output on stdout |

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

### `account add`

```text
lumen account add [--agent AGENT] [--label LABEL] [--integration INTEGRATION] [--method METHOD] [--answer ANSWER]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `AGENT` | Agent id |
| `--label` | `LABEL` | Label |
| `--integration` | `INTEGRATION` | Value for --integration |
| `--method` | `METHOD` | Value for --method |
| `--answer` | `ANSWER` | Value for --answer |

### `account list`

```text
lumen account list [--agent AGENT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `AGENT` | Agent id |

### `account select`

```text
lumen account select [--agent AGENT] [--account ACCOUNT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `AGENT` | Agent id |
| `--account` | `ACCOUNT` | Value for --account |

### `account rm`

```text
lumen account rm [--agent AGENT] [--account ACCOUNT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `AGENT` | Agent id |
| `--account` | `ACCOUNT` | Value for --account |

### `agent list`

```text
lumen agent list [--worktree WORKTREE] [--state STATE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--state` | `STATE` | State |

### `agent show`

```text
lumen agent show [--id] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |

### `agent read`

```text
lumen agent read [--id] [--limit LIMIT] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--limit` | `LIMIT` | Maximum rows |

### `agent send`

```text
lumen agent send [--id] [--text] [--now] [--retry-request RETRY_REQUEST] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--text` | `—` | Text |
| `--now` | `—` | Toggle Now |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `agent wait`

```text
lumen agent wait [--request-id] [--timeout TIMEOUT] <request-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--request-id` | `—` | Toggle Request id |
| `--timeout` | `TIMEOUT` | Value for --timeout |

### `agent hooks prepare-codex`

```text
lumen agent hooks prepare-codex
```

No command-specific flags.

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

### `agent launch`

```text
lumen agent launch [--agent AGENT] [--worktree WORKTREE] [--prompt PROMPT] [--model MODEL] [--effort EFFORT] [--surface SURFACE] [--focus] [--retry-launch RETRY_LAUNCH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `AGENT` | Agent id |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--prompt` | `PROMPT` | Prompt text |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |
| `--surface` | `SURFACE` | Value for --surface |
| `--focus` | `—` | Focus the result |
| `--retry-launch` | `RETRY_LAUNCH` | Value for --retry-launch |

### `agent installed`

```text
lumen agent installed [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `agent models`

```text
lumen agent models [--agent AGENT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--agent` | `AGENT` | Agent id |
| `--worktree` | `WORKTREE` | Workspace selector |

### `artifacts share`

```text
lumen artifacts share [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `—` | File path |

### `artifacts update`

```text
lumen artifacts update [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `—` | File path |

### `artifacts unshare`

```text
lumen artifacts unshare [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `—` | File path |

### `artifacts list`

```text
lumen artifacts list [--cursor CURSOR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--cursor` | `CURSOR` | Value for --cursor |

### `artifacts delete`

```text
lumen artifacts delete [--id] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |

### `auth login`

```text
lumen auth login [--org ORG] [--switch]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--org` | `ORG` | Value for --org |
| `--switch` | `—` | Toggle Switch |

### `auth status`

```text
lumen auth status
```

No command-specific flags.

### `auth logout`

```text
lumen auth logout
```

No command-specific flags.

### `automations list`

```text
lumen automations list
```

No command-specific flags.

### `automations show`

```text
lumen automations show [--id] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |

### `automations create`

```text
lumen automations create [--item ITEM] [--name NAME] [--prompt PROMPT] [--provider PROVIDER] [--extra-agent-args] [--bot BOT] [--agent AGENT] [--model MODEL] [--effort EFFORT] [--runs-in RUNS_IN] [--results-to RESULTS_TO] [--on] [--once] [--by BY] --trigger
```

| Flag | Value | Description |
| --- | --- | --- |
| `--item` | `ITEM` | Value for --item |
| `--name` | `NAME` | Name |
| `--prompt` | `PROMPT` | Prompt text |
| `--provider` | `PROVIDER` | Value for --provider |
| `--extra-agent-args` | `—` | Toggle Extra Agent Args |
| `--bot` | `BOT` | Value for --bot |
| `--agent` | `AGENT` | Agent id |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |
| `--runs-in` | `RUNS_IN` | Value for --runs-in |
| `--results-to` | `RESULTS_TO` | Value for --results-to |
| `--on` | `—` | Toggle On |
| `--once` | `—` | Toggle Once |
| `--by` | `BY` | Value for --by |

### `automations watch-pr`

```text
lumen automations watch-pr [--pr] [--by BY] [--for FOR] [--prompt PROMPT] [--name NAME] [--bot BOT] [--agent AGENT] [--model MODEL] [--effort EFFORT] [--runs-in RUNS_IN] [--results-to RESULTS_TO] <ownerrepon>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--pr` | `—` | Toggle PR |
| `--by` | `BY` | Value for --by |
| `--for` | `FOR` | Value for --for |
| `--prompt` | `PROMPT` | Prompt text |
| `--name` | `NAME` | Name |
| `--bot` | `BOT` | Value for --bot |
| `--agent` | `AGENT` | Agent id |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |
| `--runs-in` | `RUNS_IN` | Value for --runs-in |
| `--results-to` | `RESULTS_TO` | Value for --results-to |

### `automations edit`

```text
lumen automations edit [--id] [--name NAME] [--prompt] [--provider] [--extra-agent-args] [--on] [--agent AGENT] [--model MODEL] [--effort EFFORT] [--runs-in RUNS_IN] [--results-to RESULTS_TO] [--once] [--by BY] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--name` | `NAME` | Name |
| `--prompt` | `—` | Prompt text |
| `--provider` | `—` | Toggle Provider |
| `--extra-agent-args` | `—` | Toggle Extra Agent Args |
| `--on` | `—` | Toggle On |
| `--agent` | `AGENT` | Agent id |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |
| `--runs-in` | `RUNS_IN` | Value for --runs-in |
| `--results-to` | `RESULTS_TO` | Value for --results-to |
| `--once` | `—` | Toggle Once |
| `--by` | `BY` | Value for --by |

### `automations trigger-options`

```text
lumen automations trigger-options [--source SOURCE] [--bot BOT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--source` | `SOURCE` | Value for --source |
| `--bot` | `BOT` | Value for --bot |

### `automations remove`

```text
lumen automations remove [--id] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |

### `automations run`

```text
lumen automations run [--id] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |

### `automations cancel-run`

```text
lumen automations cancel-run [--id] [--run RUN] <automation-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--run` | `RUN` | Run id |

### `automations runs`

```text
lumen automations runs [--id ID] [--limit LIMIT] [--cursor CURSOR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |
| `--limit` | `LIMIT` | Maximum rows |
| `--cursor` | `CURSOR` | Value for --cursor |

### `bot composio setup`

```text
lumen bot composio setup [--app APP] [--name NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `APP` | Value for --app |
| `--name` | `NAME` | Name |

### `bot composio events`

```text
lumen bot composio events [--hook HOOK] [--trigger TRIGGER_SLUG] [--config CONFIG]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--hook` | `HOOK` | Value for --hook |
| `--trigger` | `TRIGGER_SLUG` | Value for --trigger |
| `--config` | `CONFIG` | Value for --config |

### `bot google-setup show`

```text
lumen bot google-setup show
```

No command-specific flags.

### `bot google-setup start`

```text
lumen bot google-setup start [--mode MODE] [--page PAGE] [--new-app]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--mode` | `MODE` | Value for --mode |
| `--page` | `PAGE` | Value for --page |
| `--new-app` | `—` | Toggle New App |

### `bot google-setup step`

```text
lumen bot google-setup step [--step] [--status STATUS] [--note NOTE] <account|project|apis|branding|links|publish|client|connect>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--step` | `—` | Toggle Step |
| `--status` | `STATUS` | Status |
| `--note` | `NOTE` | Value for --note |

### `bot google-setup need-user`

```text
lumen bot google-setup need-user [--step] [--note NOTE] <step>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--step` | `—` | Toggle Step |
| `--note` | `NOTE` | Value for --note |

### `bot google-setup set`

```text
lumen bot google-setup set [--account ACCOUNT] [--accounts ACCOUNTS] [--kind KIND] [--project PROJECT] [--services] [--page PAGE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--account` | `ACCOUNT` | Value for --account |
| `--accounts` | `ACCOUNTS` | Value for --accounts |
| `--kind` | `KIND` | Value for --kind |
| `--project` | `PROJECT` | Project |
| `--services` | `—` | Toggle Services |
| `--page` | `PAGE` | Value for --page |

### `bot google-setup answer`

```text
lumen bot google-setup answer [--card] [--values VALUES] <path|account|kind|services|step>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--card` | `—` | Toggle Card |
| `--values` | `VALUES` | Value for --values |

### `bot google-setup done`

```text
lumen bot google-setup done
```

No command-specific flags.

### `bot google-setup fail`

```text
lumen bot google-setup fail [--error ERROR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--error` | `ERROR` | Value for --error |

### `bot item add`

```text
lumen bot item add [--title TITLE] [--description DESCRIPTION] [--description-file] [--done-means DONE_MEANS] [--done-means-file] [--status STATUS] [--link LINK] [--for] [--chat CHAT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TITLE` | Title |
| `--description` | `DESCRIPTION` | Description |
| `--description-file` | `—` | Toggle Description File |
| `--done-means` | `DONE_MEANS` | Value for --done-means |
| `--done-means-file` | `—` | Toggle Done Means File |
| `--status` | `STATUS` | Status |
| `--link` | `LINK` | Value for --link |
| `--for` | `—` | Toggle For |
| `--chat` | `CHAT` | Value for --chat |

### `bot item set`

```text
lumen bot item set [--id] [--expected-version EXPECTED_VERSION] [--title TITLE] [--description DESCRIPTION] [--description-file] [--done-means DONE_MEANS] [--done-means-file] [--status STATUS] [--note NOTE] [--note-file] [--reason REASON] [--reason-file] [--force] [--comment COMMENT] [--comment-file] [--ask ASK] [--option OPTION] [--recommended RECOMMENDED] [--multi] [--file FILE] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--expected-version` | `EXPECTED_VERSION` | Value for --expected-version |
| `--title` | `TITLE` | Title |
| `--description` | `DESCRIPTION` | Description |
| `--description-file` | `—` | Toggle Description File |
| `--done-means` | `DONE_MEANS` | Value for --done-means |
| `--done-means-file` | `—` | Toggle Done Means File |
| `--status` | `STATUS` | Status |
| `--note` | `NOTE` | Value for --note |
| `--note-file` | `—` | Toggle Note File |
| `--reason` | `REASON` | Value for --reason |
| `--reason-file` | `—` | Toggle Reason File |
| `--force` | `—` | Force the action |
| `--comment` | `COMMENT` | Value for --comment |
| `--comment-file` | `—` | Toggle Comment File |
| `--ask` | `ASK` | Value for --ask |
| `--option` | `OPTION` | Value for --option |
| `--recommended` | `RECOMMENDED` | Value for --recommended |
| `--multi` | `—` | Toggle Multi |
| `--file` | `FILE` | File path |

### `bot item comment`

```text
lumen bot item comment [--id] [--text TEXT] [--text-file] [--file FILE] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--text` | `TEXT` | Text |
| `--text-file` | `—` | Toggle Text File |
| `--file` | `FILE` | File path |

### `bot item done`

```text
lumen bot item done [--id] [--note NOTE] [--note-file] [--force] [--reason REASON] [--reason-file] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--note` | `NOTE` | Value for --note |
| `--note-file` | `—` | Toggle Note File |
| `--force` | `—` | Force the action |
| `--reason` | `REASON` | Value for --reason |
| `--reason-file` | `—` | Toggle Reason File |

### `bot item cancel`

```text
lumen bot item cancel [--id] [--reason REASON] [--reason-file] [--force] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--reason` | `REASON` | Value for --reason |
| `--reason-file` | `—` | Toggle Reason File |
| `--force` | `—` | Force the action |

### `bot item link`

```text
lumen bot item link [--id] [--ref] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--ref` | `—` | Toggle Ref |

### `bot item reassign`

```text
lumen bot item reassign [--id] [--to TO] [--chat CHAT] [--note NOTE] [--note-file] [--expected-version EXPECTED_VERSION] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--to` | `TO` | Recipient |
| `--chat` | `CHAT` | Value for --chat |
| `--note` | `NOTE` | Value for --note |
| `--note-file` | `—` | Toggle Note File |
| `--expected-version` | `EXPECTED_VERSION` | Value for --expected-version |

### `bot item list`

```text
lumen bot item list [--bot BOT] [--status STATUS] [--all] [--chat CHAT] [--here] [--link LINK] [--everyone] [--limit LIMIT] [--cursor CURSOR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |
| `--status` | `STATUS` | Status |
| `--all` | `—` | Include all |
| `--chat` | `CHAT` | Value for --chat |
| `--here` | `—` | Toggle Here |
| `--link` | `LINK` | Value for --link |
| `--everyone` | `—` | Toggle Everyone |
| `--limit` | `LIMIT` | Maximum rows |
| `--cursor` | `CURSOR` | Value for --cursor |

### `bot item show`

```text
lumen bot item show [--id] [--after AFTER] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--after` | `AFTER` | Value for --after |

### `bot create`

```text
lumen bot create [--name NAME] [--offer] [--on ON] [--purpose PURPOSE] [--template TEMPLATE] [--agent AGENT] [--model MODEL] [--effort EFFORT] [--watches WATCHES] [--does DOES] [--reports REPORTS] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |
| `--offer` | `—` | Toggle Offer |
| `--on` | `ON` | Value for --on |
| `--purpose` | `PURPOSE` | Value for --purpose |
| `--template` | `TEMPLATE` | Value for --template |
| `--agent` | `AGENT` | Agent id |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |
| `--watches` | `WATCHES` | Value for --watches |
| `--does` | `DOES` | Value for --does |
| `--reports` | `REPORTS` | Value for --reports |
| `--worktree` | `WORKTREE` | Workspace selector |

### `bot list`

```text
lumen bot list
```

No command-specific flags.

### `bot set`

```text
lumen bot set [--bot BOT] [--model MODEL] [--effort EFFORT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |

### `bot chats`

```text
lumen bot chats [--bot BOT] [--all]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |
| `--all` | `—` | Include all |

### `bot asks`

```text
lumen bot asks
```

No command-specific flags.

### `bot chats open`

```text
lumen bot chats open [--bot BOT] [--chat] [--focus] <chat-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |
| `--chat` | `—` | Toggle Chat |
| `--focus` | `—` | Focus the result |

### `bot new-chat`

```text
lumen bot new-chat [--bot BOT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |

### `bot memory forget`

```text
lumen bot memory forget [--fact FACT] [--bot BOT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--fact` | `FACT` | Value for --fact |
| `--bot` | `BOT` | Value for --bot |

### `bot suggest`

```text
lumen bot suggest [--title TITLE] [--why WHY] [--ask ASK] [--link LINK]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TITLE` | Title |
| `--why` | `WHY` | Value for --why |
| `--ask` | `ASK` | Value for --ask |
| `--link` | `LINK` | Value for --link |

### `bot reply`

```text
lumen bot reply [--text TEXT] [--text-file TEXT_FILE] [--note NOTE] [--file FILE] [--choice CHOICE] [--card-file CARD_FILE] [--react REACT] [--leave-thread]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |
| `--text-file` | `TEXT_FILE` | Value for --text-file |
| `--note` | `NOTE` | Value for --note |
| `--file` | `FILE` | File path |
| `--choice` | `CHOICE` | Value for --choice |
| `--card-file` | `CARD_FILE` | Value for --card-file |
| `--react` | `REACT` | Value for --react |
| `--leave-thread` | `—` | Toggle Leave Thread |

### `bot connectors`

```text
lumen bot connectors [--offer OFFER] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--offer` | `OFFER` | Value for --offer |
| `--workspace` | `WORKSPACE` | Workspace path |

### `bot import sources`

```text
lumen bot import sources
```

No command-specific flags.

### `bot import read`

```text
lumen bot import read [--path] <file|folder|->
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `—` | Path |

### `bot import plan`

```text
lumen bot import plan [--file FILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `FILE` | File path |

### `bot import done`

```text
lumen bot import done [--file FILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `FILE` | File path |

### `bot tools`

```text
lumen bot tools [--bot BOT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |

### `bot tools add`

```text
lumen bot tools add [--source] [--name NAME] [--bot BOT] <url|command>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--source` | `—` | Toggle Source |
| `--name` | `NAME` | Name |
| `--bot` | `BOT` | Value for --bot |

### `bot tools rm`

```text
lumen bot tools rm [--name] [--bot BOT] <name>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `—` | Name |
| `--bot` | `BOT` | Value for --bot |

### `bot tools connect`

```text
lumen bot tools connect [--name] [--bot BOT] [--finish FINISH] <name>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `—` | Name |
| `--bot` | `BOT` | Value for --bot |
| `--finish` | `FINISH` | Value for --finish |

### `bot work list`

```text
lumen bot work list [--bot BOT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |

### `bot work forget`

```text
lumen bot work forget
```

No command-specific flags.

### `bot look-around set`

```text
lumen bot look-around set [--bot BOT] [--on] [--off] [--every EVERY] [--weekdays-only] [--every-day] [--focus FOCUS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |
| `--on` | `—` | Toggle On |
| `--off` | `—` | Toggle Off |
| `--every` | `EVERY` | Value for --every |
| `--weekdays-only` | `—` | Toggle Weekdays Only |
| `--every-day` | `—` | Toggle Every Day |
| `--focus` | `FOCUS` | Focus the result |

### `extension list`

```text
lumen extension list [--profile PROFILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `PROFILE` | Profile |

### `extension reload`

```text
lumen extension reload [--extension-id] [--path PATH] <extension-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--extension-id` | `—` | Toggle Extension id |
| `--path` | `PATH` | Path |

### `cookie get`

```text
lumen cookie get [--url URL] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--url` | `URL` | URL |
| `--worktree` | `WORKTREE` | Workspace selector |

### `cookie set`

```text
lumen cookie set [--name NAME] [--value VALUE] [--domain DOMAIN] [--path PATH] [--secure] [--httpOnly] [--sameSite s] [--expires EXPIRES] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |
| `--value` | `VALUE` | Value for --value |
| `--domain` | `DOMAIN` | Value for --domain |
| `--path` | `PATH` | Path |
| `--secure` | `—` | Toggle Secure |
| `--httpOnly` | `—` | Toggle Httponly |
| `--sameSite` | `s` | Value for --sameSite |
| `--expires` | `EXPIRES` | Value for --expires |
| `--worktree` | `WORKTREE` | Workspace selector |

### `cookie delete`

```text
lumen cookie delete [--name NAME] [--domain DOMAIN] [--url URL] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |
| `--domain` | `DOMAIN` | Value for --domain |
| `--url` | `URL` | URL |
| `--worktree` | `WORKTREE` | Workspace selector |

### `viewport`

```text
lumen viewport [--width WIDTH] [--height HEIGHT] [--scale SCALE] [--mobile] [--reset] [--worktree WORKTREE] --width
```

| Flag | Value | Description |
| --- | --- | --- |
| `--width` | `WIDTH` | Value for --width |
| `--height` | `HEIGHT` | Value for --height |
| `--scale` | `SCALE` | Value for --scale |
| `--mobile` | `—` | Toggle Mobile |
| `--reset` | `—` | Toggle Reset |
| `--worktree` | `WORKTREE` | Workspace selector |

### `geolocation`

```text
lumen geolocation [--latitude LATITUDE] [--longitude LONGITUDE] [--accuracy ACCURACY] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--latitude` | `LATITUDE` | Value for --latitude |
| `--longitude` | `LONGITUDE` | Value for --longitude |
| `--accuracy` | `ACCURACY` | Value for --accuracy |
| `--worktree` | `WORKTREE` | Workspace selector |

### `intercept enable`

```text
lumen intercept enable [--patterns PATTERNS] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--patterns` | `PATTERNS` | Value for --patterns |
| `--worktree` | `WORKTREE` | Workspace selector |

### `intercept disable`

```text
lumen intercept disable [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `intercept list`

```text
lumen intercept list [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `capture start`

```text
lumen capture start [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `capture stop`

```text
lumen capture stop [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `console`

```text
lumen console [--limit LIMIT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--worktree` | `WORKTREE` | Workspace selector |

### `network`

```text
lumen network [--limit LIMIT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--worktree` | `WORKTREE` | Workspace selector |

### `dblclick`

```text
lumen dblclick [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `forward`

```text
lumen forward [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `scrollintoview`

```text
lumen scrollintoview [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `get`

```text
lumen get [--what WHAT] [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--what` | `WHAT` | Value for --what |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `is`

```text
lumen is [--what WHAT] [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--what` | `WHAT` | Value for --what |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `inserttext`

```text
lumen inserttext [--text TEXT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |
| `--worktree` | `WORKTREE` | Workspace selector |

### `find`

```text
lumen find [--locator LOCATOR] [--value VALUE] [--action ACTION] [--text TEXT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--locator` | `LOCATOR` | Value for --locator |
| `--value` | `VALUE` | Value for --value |
| `--action` | `ACTION` | Value for --action |
| `--text` | `TEXT` | Text |
| `--worktree` | `WORKTREE` | Workspace selector |

### `set device`

```text
lumen set device [--name NAME] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |
| `--worktree` | `WORKTREE` | Workspace selector |

### `set offline`

```text
lumen set offline [--state STATE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--state` | `STATE` | State |
| `--worktree` | `WORKTREE` | Workspace selector |

### `set headers`

```text
lumen set headers [--headers HEADERS] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--headers` | `HEADERS` | Value for --headers |
| `--worktree` | `WORKTREE` | Workspace selector |

### `set credentials`

```text
lumen set credentials [--user USER] [--pass PASS] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--user` | `USER` | Value for --user |
| `--pass` | `PASS` | Value for --pass |
| `--worktree` | `WORKTREE` | Workspace selector |

### `set media`

```text
lumen set media [--color-scheme COLOR_SCHEME] [--reduced-motion REDUCED_MOTION] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--color-scheme` | `COLOR_SCHEME` | Value for --color-scheme |
| `--reduced-motion` | `REDUCED_MOTION` | Value for --reduced-motion |
| `--worktree` | `WORKTREE` | Workspace selector |

### `clipboard read`

```text
lumen clipboard read [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `clipboard write`

```text
lumen clipboard write [--text TEXT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |
| `--worktree` | `WORKTREE` | Workspace selector |

### `dialog accept`

```text
lumen dialog accept [--text TEXT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |
| `--worktree` | `WORKTREE` | Workspace selector |

### `dialog dismiss`

```text
lumen dialog dismiss [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `storage local get`

```text
lumen storage local get [--key KEY] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--worktree` | `WORKTREE` | Workspace selector |

### `storage local set`

```text
lumen storage local set [--key KEY] [--value VALUE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--value` | `VALUE` | Value for --value |
| `--worktree` | `WORKTREE` | Workspace selector |

### `storage local clear`

```text
lumen storage local clear [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `storage session get`

```text
lumen storage session get [--key KEY] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--worktree` | `WORKTREE` | Workspace selector |

### `storage session set`

```text
lumen storage session set [--key KEY] [--value VALUE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--value` | `VALUE` | Value for --value |
| `--worktree` | `WORKTREE` | Workspace selector |

### `storage session clear`

```text
lumen storage session clear [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `download`

```text
lumen download [--selector SELECTOR] [--path PATH] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--selector` | `SELECTOR` | Value for --selector |
| `--path` | `PATH` | Path |
| `--worktree` | `WORKTREE` | Workspace selector |

### `highlight`

```text
lumen highlight [--selector SELECTOR] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `browser identity get`

```text
lumen browser identity get
```

No command-specific flags.

### `browser identity set`

```text
lumen browser identity set [--mode MODE] [--reset]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--mode` | `MODE` | Value for --mode |
| `--reset` | `—` | Toggle Reset |

### `snapshot`

```text
lumen snapshot [--interactive] [--compact] [--depth DEPTH] [--selector SELECTOR] [--urls] [--delta] [--full] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--interactive` | `—` | Toggle Interactive |
| `--compact` | `—` | Toggle Compact |
| `--depth` | `DEPTH` | Value for --depth |
| `--selector` | `SELECTOR` | Value for --selector |
| `--urls` | `—` | Toggle Urls |
| `--delta` | `—` | Toggle Delta |
| `--full` | `—` | Toggle Full |
| `--worktree` | `WORKTREE` | Workspace selector |

### `screenshot`

```text
lumen screenshot [--format FORMAT] [--if-changed] [--annotate] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--format` | `FORMAT` | Output format |
| `--if-changed` | `—` | Toggle If Changed |
| `--annotate` | `—` | Toggle Annotate |
| `--worktree` | `WORKTREE` | Workspace selector |

### `click`

```text
lumen click [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `fill`

```text
lumen fill [--element ELEMENT] [--selector SELECTOR] [--value VALUE] [--value-stdin] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--value` | `VALUE` | Value for --value |
| `--value-stdin` | `—` | Toggle Value Stdin |
| `--worktree` | `WORKTREE` | Workspace selector |

### `type`

```text
lumen type [--input INPUT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--input` | `INPUT` | Value for --input |
| `--worktree` | `WORKTREE` | Workspace selector |

### `select`

```text
lumen select [--element ELEMENT] [--selector SELECTOR] [--value VALUE] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--value` | `VALUE` | Value for --value |
| `--worktree` | `WORKTREE` | Workspace selector |

### `scroll`

```text
lumen scroll [--direction DIRECTION] [--amount AMOUNT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--direction` | `DIRECTION` | Value for --direction |
| `--amount` | `AMOUNT` | Value for --amount |
| `--worktree` | `WORKTREE` | Workspace selector |

### `goto`

```text
lumen goto [--url URL] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--url` | `URL` | URL |
| `--worktree` | `WORKTREE` | Workspace selector |

### `back`

```text
lumen back [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `reload`

```text
lumen reload [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `eval`

```text
lumen eval [--expression EXPRESSION] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--expression` | `EXPRESSION` | Value for --expression |
| `--worktree` | `WORKTREE` | Workspace selector |

### `wait`

```text
lumen wait [--selector SELECTOR] [--timeout TIMEOUT] [--text TEXT] [--url URL] [--load LOAD] [--fn FN] [--state STATE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--selector` | `SELECTOR` | Value for --selector |
| `--timeout` | `TIMEOUT` | Value for --timeout |
| `--text` | `TEXT` | Text |
| `--url` | `URL` | URL |
| `--load` | `LOAD` | Value for --load |
| `--fn` | `FN` | Value for --fn |
| `--state` | `STATE` | State |
| `--worktree` | `WORKTREE` | Workspace selector |

### `check`

```text
lumen check [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `uncheck`

```text
lumen uncheck [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `focus`

```text
lumen focus [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `clear`

```text
lumen clear [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `select-all`

```text
lumen select-all [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `keypress`

```text
lumen keypress [--key KEY] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--worktree` | `WORKTREE` | Workspace selector |

### `pdf`

```text
lumen pdf [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `full-screenshot`

```text
lumen full-screenshot [--format FORMAT] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--format` | `FORMAT` | Output format |
| `--worktree` | `WORKTREE` | Workspace selector |

### `hover`

```text
lumen hover [--element ELEMENT] [--selector SELECTOR] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--worktree` | `WORKTREE` | Workspace selector |

### `drag`

```text
lumen drag [--from FROM] [--to TO] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--from` | `FROM` | Sender |
| `--to` | `TO` | Recipient |
| `--worktree` | `WORKTREE` | Workspace selector |

### `upload`

```text
lumen upload [--element ELEMENT] [--selector SELECTOR] [--files FILES] [--worktree WORKTREE] --element
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element` | `ELEMENT` | Value for --element |
| `--selector` | `SELECTOR` | Value for --selector |
| `--files` | `FILES` | Value for --files |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab list`

```text
lumen tab list [--worktree WORKTREE] [--show-profile]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--show-profile` | `—` | Toggle Show Profile |

### `tab show`

```text
lumen tab show [--page PAGE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab annotations`

```text
lumen tab annotations [--page PAGE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab current`

```text
lumen tab current [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab switch`

```text
lumen tab switch [--index INDEX] [--page PAGE] [--worktree WORKTREE] [--focus] --index
```

| Flag | Value | Description |
| --- | --- | --- |
| `--index` | `INDEX` | Value for --index |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--focus` | `—` | Focus the result |

### `tab create`

```text
lumen tab create [--url URL] [--worktree WORKTREE] [--profile PROFILE] [--split SPLIT] [--headless] [--focus]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--url` | `URL` | URL |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--profile` | `PROFILE` | Profile |
| `--split` | `SPLIT` | Value for --split |
| `--headless` | `—` | Toggle Headless |
| `--focus` | `—` | Focus the result |

### `tab close`

```text
lumen tab close [--index INDEX] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--index` | `INDEX` | Value for --index |
| `--worktree` | `WORKTREE` | Workspace selector |

### `exec`

```text
lumen exec [--command] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--command` | `—` | Command |
| `--worktree` | `WORKTREE` | Workspace selector |

### `cookie sources`

```text
lumen cookie sources
```

No command-specific flags.

### `cookie import`

```text
lumen cookie import [--from FROM] [--browser-profile BROWSER_PROFILE] [--domain DOMAIN] [--profile PROFILE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--from` | `FROM` | Sender |
| `--browser-profile` | `BROWSER_PROFILE` | Value for --browser-profile |
| `--domain` | `DOMAIN` | Value for --domain |
| `--profile` | `PROFILE` | Profile |
| `--worktree` | `WORKTREE` | Workspace selector |

### `cookie refresh`

```text
lumen cookie refresh [--profile PROFILE] [--include-changed] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `PROFILE` | Profile |
| `--include-changed` | `—` | Toggle Include Changed |
| `--worktree` | `WORKTREE` | Workspace selector |

### `mouse click`

```text
lumen mouse click [--x X] [--y Y] [--button BUTTON] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--x` | `X` | Value for --x |
| `--y` | `Y` | Value for --y |
| `--button` | `BUTTON` | Value for --button |
| `--worktree` | `WORKTREE` | Workspace selector |

### `mouse move`

```text
lumen mouse move [--x X] [--y Y] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--x` | `X` | Value for --x |
| `--y` | `Y` | Value for --y |
| `--worktree` | `WORKTREE` | Workspace selector |

### `mouse down`

```text
lumen mouse down [--x X] [--y Y] [--button BUTTON] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--x` | `X` | Value for --x |
| `--y` | `Y` | Value for --y |
| `--button` | `BUTTON` | Value for --button |
| `--worktree` | `WORKTREE` | Workspace selector |

### `mouse up`

```text
lumen mouse up [--x X] [--y Y] [--button BUTTON] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--x` | `X` | Value for --x |
| `--y` | `Y` | Value for --y |
| `--button` | `BUTTON` | Value for --button |
| `--worktree` | `WORKTREE` | Workspace selector |

### `mouse wheel`

```text
lumen mouse wheel [--dy DY] [--dx DX] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dy` | `DY` | Value for --dy |
| `--dx` | `DX` | Value for --dx |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab profile list`

```text
lumen tab profile list
```

No command-specific flags.

### `tab profile create`

```text
lumen tab profile create [--label LABEL] [--scope SCOPE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--label` | `LABEL` | Label |
| `--scope` | `SCOPE` | Value for --scope |

### `tab profile delete`

```text
lumen tab profile delete [--profile PROFILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `PROFILE` | Profile |

### `tab profile set`

```text
lumen tab profile set [--profile PROFILE] [--page PAGE] [--worktree WORKTREE] --page
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `PROFILE` | Profile |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab profile show`

```text
lumen tab profile show [--page PAGE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab profile use-default`

```text
lumen tab profile use-default [--page PAGE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |

### `tab profile clone`

```text
lumen tab profile clone [--profile PROFILE] [--page PAGE] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile` | `PROFILE` | Profile |
| `--page` | `PAGE` | Value for --page |
| `--worktree` | `WORKTREE` | Workspace selector |

### `chat rename`

```text
lumen chat rename [--session SESSION] [--name NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--session` | `SESSION` | Value for --session |
| `--name` | `NAME` | Name |

### `computer capabilities`

```text
lumen computer capabilities
```

No command-specific flags.

### `computer list-apps`

```text
lumen computer list-apps
```

No command-specific flags.

### `computer permissions`

```text
lumen computer permissions [--id ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |

### `computer launch-app`

```text
lumen computer launch-app [--app] [--activate] <name|bundle|path>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `—` | Toggle App |
| `--activate` | `—` | Toggle Activate |

### `computer list-windows`

```text
lumen computer list-windows [--app APP]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--app` | `APP` | Value for --app |

### `computer get-app-state`

```text
lumen computer get-app-state [--element-index ELEMENT_INDEX] [--query QUERY] [--max-elements MAX_ELEMENTS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element-index` | `ELEMENT_INDEX` | Value for --element-index |
| `--query` | `QUERY` | Search query |
| `--max-elements` | `MAX_ELEMENTS` | Value for --max-elements |

### `computer wait`

```text
lumen computer wait [--text TEXT] [--enabled ENABLED] [--window-title WINDOW_TITLE] [--timeout TIMEOUT] --text
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |
| `--enabled` | `ENABLED` | Value for --enabled |
| `--window-title` | `WINDOW_TITLE` | Value for --window-title |
| `--timeout` | `TIMEOUT` | Value for --timeout |

### `computer click`

```text
lumen computer click [--element-index ELEMENT_INDEX] [--x X] [--y Y] [--click-count CLICK_COUNT] [--mouse-button MOUSE_BUTTON] [--modifiers MODIFIERS] --element-index
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element-index` | `ELEMENT_INDEX` | Value for --element-index |
| `--x` | `X` | Value for --x |
| `--y` | `Y` | Value for --y |
| `--click-count` | `CLICK_COUNT` | Value for --click-count |
| `--mouse-button` | `MOUSE_BUTTON` | Value for --mouse-button |
| `--modifiers` | `MODIFIERS` | Value for --modifiers |

### `computer perform-secondary-action`

```text
lumen computer perform-secondary-action [--element-index ELEMENT_INDEX] [--action ACTION]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element-index` | `ELEMENT_INDEX` | Value for --element-index |
| `--action` | `ACTION` | Value for --action |

### `computer scroll`

```text
lumen computer scroll [--element-index ELEMENT_INDEX] [--x X] [--y Y] [--direction DIRECTION] [--pages PAGES] --element-index
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element-index` | `ELEMENT_INDEX` | Value for --element-index |
| `--x` | `X` | Value for --x |
| `--y` | `Y` | Value for --y |
| `--direction` | `DIRECTION` | Value for --direction |
| `--pages` | `PAGES` | Value for --pages |

### `computer drag`

```text
lumen computer drag [--from-element-index FROM_ELEMENT_INDEX] [--to-element-index TO_ELEMENT_INDEX] [--from-x FROM_X] [--from-y FROM_Y] [--to-x TO_X] [--to-y TO_Y] --from-element-index
```

| Flag | Value | Description |
| --- | --- | --- |
| `--from-element-index` | `FROM_ELEMENT_INDEX` | Value for --from-element-index |
| `--to-element-index` | `TO_ELEMENT_INDEX` | Value for --to-element-index |
| `--from-x` | `FROM_X` | Value for --from-x |
| `--from-y` | `FROM_Y` | Value for --from-y |
| `--to-x` | `TO_X` | Value for --to-x |
| `--to-y` | `TO_Y` | Value for --to-y |

### `computer type-text`

```text
lumen computer type-text [--element-index ELEMENT_INDEX] [--text TEXT] [--text-stdin] --text
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element-index` | `ELEMENT_INDEX` | Value for --element-index |
| `--text` | `TEXT` | Text |
| `--text-stdin` | `—` | Toggle Text Stdin |

### `computer press-key`

```text
lumen computer press-key [--key KEY] [--allow-system-shortcut]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--allow-system-shortcut` | `—` | Value for --key |

### `computer hotkey`

```text
lumen computer hotkey [--key KEY] [--allow-system-shortcut]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `KEY` | Issue key |
| `--allow-system-shortcut` | `—` | Value for --key |

### `computer paste-text`

```text
lumen computer paste-text [--text TEXT] [--text-stdin] --text
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `TEXT` | Text |
| `--text-stdin` | `—` | Toggle Text Stdin |

### `computer set-value`

```text
lumen computer set-value [--element-index ELEMENT_INDEX] [--value VALUE] [--value-stdin] --value
```

| Flag | Value | Description |
| --- | --- | --- |
| `--element-index` | `ELEMENT_INDEX` | Value for --element-index |
| `--value` | `VALUE` | Value for --value |
| `--value-stdin` | `—` | Toggle Value Stdin |

### `claude-teams`

```text
lumen claude-teams
```

No command-specific flags.

### `worktree show`

```text
lumen worktree show [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `worktree activate`

```text
lumen worktree activate [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `worktree current`

```text
lumen worktree current
```

No command-specific flags.

### `worktree rm`

```text
lumen worktree rm [--worktree WORKTREE] [--force] [--delete-branch] [--run-hooks] [--allow-failed-archive-hook]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--force` | `—` | Force the action |
| `--delete-branch` | `—` | Toggle Delete Branch |
| `--run-hooks` | `—` | Toggle Run Hooks |
| `--allow-failed-archive-hook` | `—` | Toggle Run Hooks |

### `worktree ps`

```text
lumen worktree ps [--since SINCE] [--limit LIMIT] [--agent-wait]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--since` | `SINCE` | Value for --since |
| `--limit` | `LIMIT` | Maximum rows |
| `--agent-wait` | `—` | Toggle Agent Wait |

### `terminal list`

```text
lumen terminal list [--worktree WORKTREE] [--limit LIMIT] [--include-visual-layouts]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--limit` | `LIMIT` | Maximum rows |
| `--include-visual-layouts` | `—` | Value for --limit |

### `terminal show`

```text
lumen terminal show [--terminal TERMINAL]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |

### `terminal read`

```text
lumen terminal read [--terminal TERMINAL] [--cursor CURSOR] [--limit LIMIT] [--screen]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--cursor` | `CURSOR` | Value for --cursor |
| `--limit` | `LIMIT` | Maximum rows |
| `--screen` | `—` | Toggle Screen |

### `terminal wait`

```text
lumen terminal wait [--terminal TERMINAL] [--for FOR] [--timeout-ms TIMEOUT_MS]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--for` | `FOR` | Value for --for |
| `--timeout-ms` | `TIMEOUT_MS` | Value for --timeout-ms |

### `terminal create`

```text
lumen terminal create [--worktree WORKTREE] [--command COMMAND] [--shell SHELL] [--title TITLE] [--focus] [--keep-open]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--command` | `COMMAND` | Command |
| `--shell` | `SHELL` | Value for --shell |
| `--title` | `TITLE` | Title |
| `--focus` | `—` | Focus the result |
| `--keep-open` | `—` | Toggle Keep Open |

### `terminal switch`

```text
lumen terminal switch [--terminal TERMINAL]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |

### `terminal rename`

```text
lumen terminal rename [--terminal TERMINAL] [--title TITLE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--title` | `TITLE` | Title |

### `terminal split`

```text
lumen terminal split [--terminal TERMINAL] [--direction DIRECTION] [--command COMMAND] [--retry-split RETRY_SPLIT] [--keep-open]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--direction` | `DIRECTION` | Value for --direction |
| `--command` | `COMMAND` | Command |
| `--retry-split` | `RETRY_SPLIT` | Value for --retry-split |
| `--keep-open` | `—` | Toggle Keep Open |

### `diagnostics memory`

```text
lumen diagnostics memory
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
lumen emulator attach [--worktree WORKTREE] [--focus] [--device]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--focus` | `—` | Focus the result |
| `--device` | `—` | Device id |

### `emulator tap`

```text
lumen emulator tap [--device DEVICE] [--emulator] [--worktree WORKTREE] [--x] [--y] <x>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--x` | `—` | Toggle X |
| `--y` | `—` | Toggle Y |

### `emulator type`

```text
lumen emulator type [--text] [--device DEVICE] [--emulator] [--worktree WORKTREE] <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--text` | `—` | Text |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator gesture`

```text
lumen emulator gesture [--points] [--device DEVICE] [--emulator] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--points` | `—` | Toggle Points |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator button`

```text
lumen emulator button [--device DEVICE] [--emulator] [--worktree WORKTREE] [--name] <name>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--name` | `—` | Name |

### `emulator rotate`

```text
lumen emulator rotate [--device DEVICE] [--emulator] [--worktree WORKTREE] [--orientation] <orientation>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--orientation` | `—` | Toggle Orientation |

### `emulator exec`

```text
lumen emulator exec [--command COMMAND] [--device DEVICE] [--emulator] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--command` | `COMMAND` | Command |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator kill`

```text
lumen emulator kill [--device DEVICE] [--emulator] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator shutdown`

```text
lumen emulator shutdown [--device DEVICE] [--emulator EMULATOR] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `EMULATOR` | Value for --emulator |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator install`

```text
lumen emulator install [--device DEVICE] [--emulator] [--worktree] [--path] [--reinstall] <apkPath>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `—` | Workspace selector |
| `--path` | `—` | Path |
| `--reinstall` | `—` | Toggle Reinstall |

### `emulator launch`

```text
lumen emulator launch [--device DEVICE] [--emulator] [--worktree] [--package] [--activity ACTIVITY] <package>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `—` | Workspace selector |
| `--package` | `—` | Toggle Package |
| `--activity` | `ACTIVITY` | Value for --activity |

### `emulator permissions`

```text
lumen emulator permissions [--device DEVICE] [--emulator] [--worktree] [--op] [--package] [--permission] <grant|revoke>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `—` | Workspace selector |
| `--op` | `—` | Toggle Op |
| `--package` | `—` | Toggle Package |
| `--permission` | `—` | Toggle Permission |

### `emulator ax`

```text
lumen emulator ax [--device DEVICE] [--emulator] [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |

### `emulator logcat`

```text
lumen emulator logcat [--device DEVICE] [--emulator] [--worktree WORKTREE] [--lines LINES]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device` | `DEVICE` | Device id |
| `--emulator` | `—` | Toggle Emulator |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--lines` | `LINES` | Value for --lines |

### `host name`

```text
lumen host name [--name NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |

### `host list`

```text
lumen host list [--include-wsl]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--include-wsl` | `—` | Value for --name |

### `host rm`

```text
lumen host rm [--host]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--host` | `—` | Host |

### `environment add`

```text
lumen environment add [--name NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--name` | `NAME` | Name |

### `environment list`

```text
lumen environment list
```

No command-specific flags.

### `environment show`

```text
lumen environment show
```

No command-specific flags.

### `environment rm`

```text
lumen environment rm
```

No command-specific flags.

### `file diff`

```text
lumen file diff [--path] [--staged] [--worktree WORKTREE] [--focus] <path>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `—` | Path |
| `--staged` | `—` | Toggle Staged |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--focus` | `—` | Focus the result |

### `file open-changed`

```text
lumen file open-changed [--mode MODE] [--worktree WORKTREE] [--focus]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--mode` | `MODE` | Value for --mode |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--focus` | `—` | Focus the result |

### `drive search`

```text
lumen drive search
```

No command-specific flags.

### `drive list`

```text
lumen drive list <folder>
```

No command-specific flags.

### `drive read`

```text
lumen drive read <file>
```

No command-specific flags.

### `drive upload`

```text
lumen drive upload <path>
```

No command-specific flags.

### `drive mkdir`

```text
lumen drive mkdir <name>
```

No command-specific flags.

### `drive move`

```text
lumen drive move <file>
```

No command-specific flags.

### `drive share`

```text
lumen drive share <file>
```

No command-specific flags.

### `docs read`

```text
lumen docs read <doc>
```

No command-specific flags.

### `docs create`

```text
lumen docs create <title>
```

No command-specific flags.

### `docs append`

```text
lumen docs append <doc>
```

No command-specific flags.

### `docs replace`

```text
lumen docs replace <doc>
```

No command-specific flags.

### `docs comment`

```text
lumen docs comment <doc>
```

No command-specific flags.

### `sheets create`

```text
lumen sheets create <title>
```

No command-specific flags.

### `sheets read`

```text
lumen sheets read <sheet>
```

No command-specific flags.

### `sheets write`

```text
lumen sheets write <sheet>
```

No command-specific flags.

### `sheets append`

```text
lumen sheets append <sheet>
```

No command-specific flags.

### `sheets upsert`

```text
lumen sheets upsert <sheet>
```

No command-specific flags.

### `gmail search`

```text
lumen gmail search [--query] [--limit LIMIT] [--page PAGE] [--account ACCOUNT] <query>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--query` | `—` | Search query |
| `--limit` | `LIMIT` | Maximum rows |
| `--page` | `PAGE` | Value for --page |
| `--account` | `ACCOUNT` | Value for --account |

### `gmail read`

```text
lumen gmail read [--ref] [--offset OFFSET] [--download DOWNLOAD] [--out OUT] [--account ACCOUNT] <gmailthread|gmailmsg|Gmail
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--offset` | `OFFSET` | Value for --offset |
| `--download` | `DOWNLOAD` | Value for --download |
| `--out` | `OUT` | Output path |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar list`

```text
lumen calendar list [--from FROM] [--to TO] [--calendar CALENDAR] [--calendars] [--page PAGE] [--account ACCOUNT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--from` | `FROM` | Sender |
| `--to` | `TO` | Recipient |
| `--calendar` | `CALENDAR` | Value for --calendar |
| `--calendars` | `—` | Toggle Calendars |
| `--page` | `PAGE` | Value for --page |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar get`

```text
lumen calendar get [--ref] [--calendar CALENDAR] [--account ACCOUNT] <calendarevent>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--calendar` | `CALENDAR` | Value for --calendar |
| `--account` | `ACCOUNT` | Value for --account |

### `contacts find`

```text
lumen contacts find [--query] [--account ACCOUNT] <name>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--query` | `—` | Search query |
| `--account` | `ACCOUNT` | Value for --account |

### `gmail draft`

```text
lumen gmail draft [--to TO] [--cc CC] [--bcc BCC] [--subject SUBJECT] [--body BODY] [--body-file BODY_FILE] [--reply-to REPLY_TO] [--reply-all] [--forward FORWARD] [--draft DRAFT] [--attach ATTACH] [--account ACCOUNT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--to` | `TO` | Recipient |
| `--cc` | `CC` | Value for --cc |
| `--bcc` | `BCC` | Value for --bcc |
| `--subject` | `SUBJECT` | Value for --subject |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--reply-to` | `REPLY_TO` | Value for --reply-to |
| `--reply-all` | `—` | Toggle Reply All |
| `--forward` | `FORWARD` | Value for --forward |
| `--draft` | `DRAFT` | Value for --draft |
| `--attach` | `ATTACH` | Value for --attach |
| `--account` | `ACCOUNT` | Value for --account |

### `gmail send`

```text
lumen gmail send [--ref] [--account ACCOUNT] <gmaildraft>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--account` | `ACCOUNT` | Value for --account |

### `gmail archive`

```text
lumen gmail archive [--ref] [--account ACCOUNT] <gmailthread|gmailmsg|Gmail
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--account` | `ACCOUNT` | Value for --account |

### `gmail label`

```text
lumen gmail label [--ref] [--add ADD] [--remove REMOVE] [--account ACCOUNT] <gmailthread|gmailmsg|Gmail
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--add` | `ADD` | Value for --add |
| `--remove` | `REMOVE` | Value for --remove |
| `--account` | `ACCOUNT` | Value for --account |

### `gmail mark-read`

```text
lumen gmail mark-read [--ref] [--account ACCOUNT] <gmailthread|gmailmsg|Gmail
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar create`

```text
lumen calendar create [--title TITLE] [--start START] [--end END] [--duration DURATION] [--all-day] [--tz TZ] [--with WITH] [--where WHERE] [--body BODY] [--body-file BODY_FILE] [--repeat RRULE] [--meet] [--no-notify] [--calendar CALENDAR] [--account ACCOUNT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TITLE` | Title |
| `--start` | `START` | Value for --start |
| `--end` | `END` | Value for --end |
| `--duration` | `DURATION` | Value for --duration |
| `--all-day` | `—` | Toggle All Day |
| `--tz` | `TZ` | Value for --tz |
| `--with` | `WITH` | Value for --with |
| `--where` | `WHERE` | Value for --where |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--repeat` | `RRULE` | Value for --repeat |
| `--meet` | `—` | Toggle Meet |
| `--no-notify` | `—` | Toggle No Notify |
| `--calendar` | `CALENDAR` | Value for --calendar |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar update`

```text
lumen calendar update [--ref] [--title TITLE] [--start START] [--end END] [--duration DURATION] [--all-day] [--tz TZ] [--where WHERE] [--body BODY] [--body-file BODY_FILE] [--with WITH] [--without WITHOUT] [--meet] [--series] [--no-notify] [--calendar] [--account ACCOUNT] <calendarevent>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--title` | `TITLE` | Title |
| `--start` | `START` | Value for --start |
| `--end` | `END` | Value for --end |
| `--duration` | `DURATION` | Value for --duration |
| `--all-day` | `—` | Toggle All Day |
| `--tz` | `TZ` | Value for --tz |
| `--where` | `WHERE` | Value for --where |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--with` | `WITH` | Value for --with |
| `--without` | `WITHOUT` | Value for --without |
| `--meet` | `—` | Toggle Meet |
| `--series` | `—` | Toggle Series |
| `--no-notify` | `—` | Toggle No Notify |
| `--calendar` | `—` | Toggle Calendar |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar delete`

```text
lumen calendar delete [--ref] [--series] [--no-notify] [--calendar] [--account ACCOUNT] <calendarevent>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--series` | `—` | Toggle Series |
| `--no-notify` | `—` | Toggle No Notify |
| `--calendar` | `—` | Toggle Calendar |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar respond`

```text
lumen calendar respond [--ref] [--answer] [--series] [--calendar] [--account ACCOUNT] <calendarevent>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--answer` | `—` | Toggle Answer |
| `--series` | `—` | Toggle Series |
| `--calendar` | `—` | Toggle Calendar |
| `--account` | `ACCOUNT` | Value for --account |

### `calendar suggest-time`

```text
lumen calendar suggest-time [--with WITH] [--duration DURATION] [--hours] [--from FROM] [--to TO] [--account ACCOUNT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--with` | `WITH` | Value for --with |
| `--duration` | `DURATION` | Value for --duration |
| `--hours` | `—` | Toggle Hours |
| `--from` | `FROM` | Sender |
| `--to` | `TO` | Recipient |
| `--account` | `ACCOUNT` | Value for --account |

### `google status`

```text
lumen google status [--check]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--check` | `—` | Toggle Check |

### `google client import`

```text
lumen google client import [--file] <file>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--file` | `—` | File path |

### `google client export`

```text
lumen google client export [--out OUT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--out` | `OUT` | Output path |

### `google connect`

```text
lumen google connect [--account ACCOUNT] [--services]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--account` | `ACCOUNT` | Value for --account |
| `--services` | `—` | Toggle Services |

### `google disconnect`

```text
lumen google disconnect [--account ACCOUNT] [--revoke]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--account` | `ACCOUNT` | Value for --account |
| `--revoke` | `—` | Toggle Revoke |

### `google default`

```text
lumen google default [--account]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--account` | `—` | Toggle Account |

### `google bot`

```text
lumen google bot [--bot] [--on] [--off] [--accounts ACCOUNTS] <bot>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `—` | Toggle Bot |
| `--on` | `—` | Toggle On |
| `--off` | `—` | Toggle Off |
| `--accounts` | `ACCOUNTS` | Value for --accounts |

### `agent-context`

```text
lumen agent-context
```

No command-specific flags.

### `jira connection`

```text
lumen jira connection
```

No command-specific flags.

### `jira issue`

```text
lumen jira issue [--key] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |

### `jira list`

```text
lumen jira list [--filter FILTER] [--limit LIMIT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--filter` | `FILTER` | Filter expression |
| `--limit` | `LIMIT` | Maximum rows |

### `jira search`

```text
lumen jira search [--limit LIMIT] [--jql] <jql>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--jql` | `—` | Toggle Jql |

### `jira create`

```text
lumen jira create [--project PROJECT] [--type TYPE] [--title TITLE] [--body BODY] [--body-file BODY_FILE] [--fields-json FIELDS_JSON] [--user-field USER_FIELD]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |
| `--type` | `TYPE` | Value for --type |
| `--title` | `TITLE` | Title |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--fields-json` | `FIELDS_JSON` | Value for --fields-json |
| `--user-field` | `USER_FIELD` | Value for --user-field |

### `jira project list`

```text
lumen jira project list
```

No command-specific flags.

### `jira project types`

```text
lumen jira project types [--project PROJECT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |

### `jira project fields`

```text
lumen jira project fields [--project PROJECT] [--type TYPE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |
| `--type` | `TYPE` | Value for --type |

### `jira comment list`

```text
lumen jira comment list [--key] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |

### `jira comment add`

```text
lumen jira comment add [--key] [--body BODY] [--body-file BODY_FILE] <key> --body
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |

### `jira status list`

```text
lumen jira status list [--key] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |

### `jira status set`

```text
lumen jira status set [--key] [--to TO] [--to-id TO_ID] <key> --to
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--to` | `TO` | Recipient |
| `--to-id` | `TO_ID` | Value for --to-id |

### `jira assignee list`

```text
lumen jira assignee list [--key] [--query QUERY] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--query` | `QUERY` | Search query |

### `jira assignee set`

```text
lumen jira assignee set [--key] [--to-id TO_ID] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--to-id` | `TO_ID` | Value for --to-id |

### `jira assignee clear`

```text
lumen jira assignee clear [--key] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |

### `jira priority list`

```text
lumen jira priority list
```

No command-specific flags.

### `jira priority set`

```text
lumen jira priority set [--key] [--to-id TO_ID] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--to-id` | `TO_ID` | Value for --to-id |

### `jira priority clear`

```text
lumen jira priority clear [--key] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |

### `jira label set`

```text
lumen jira label set [--key] [--label LABEL] <key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--label` | `LABEL` | Label |

### `jira label verb`

```text
lumen jira label verb [--key] [--label]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--key` | `—` | Issue key |
| `--label` | `—` | Label |

### `linear save-issue`

```text
lumen linear save-issue [--current] [--team TEAM] [--title TITLE] [--description DESCRIPTION] [--body] [--body-file BODY_FILE] [--state STATE] [--assignee] [--priority PRIORITY] [--estimate ESTIMATE] [--due-date DUE_DATE] [--label LABEL] [--project PROJECT] [--parent-id PARENT_ID] [--write-id WRITE_ID] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--team` | `TEAM` | Team |
| `--title` | `TITLE` | Title |
| `--description` | `DESCRIPTION` | Description |
| `--body` | `—` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--state` | `STATE` | State |
| `--assignee` | `—` | Assignee |
| `--priority` | `PRIORITY` | Priority |
| `--estimate` | `ESTIMATE` | Value for --estimate |
| `--due-date` | `DUE_DATE` | Value for --due-date |
| `--label` | `LABEL` | Label |
| `--project` | `PROJECT` | Project |
| `--parent-id` | `PARENT_ID` | Value for --parent-id |
| `--write-id` | `WRITE_ID` | Value for --write-id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear list-issues`

```text
lumen linear list-issues [--team TEAM] [--cycle CYCLE] [--label LABEL] [--limit LIMIT] [--query QUERY] [--state STATE] [--cursor CURSOR] [--order-by] [--project PROJECT] [--release RELEASE] [--assignee ASSIGNEE] [--delegate DELEGATE] [--parent-id PARENT_ID] [--priority PRIORITY] [--created-at CREATED_AT] [--updated-at UPDATED_AT] [--include-archived] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--team` | `TEAM` | Team |
| `--cycle` | `CYCLE` | Value for --cycle |
| `--label` | `LABEL` | Label |
| `--limit` | `LIMIT` | Maximum rows |
| `--query` | `QUERY` | Search query |
| `--state` | `STATE` | State |
| `--cursor` | `CURSOR` | Value for --cursor |
| `--order-by` | `—` | Toggle Order By |
| `--project` | `PROJECT` | Project |
| `--release` | `RELEASE` | Value for --release |
| `--assignee` | `ASSIGNEE` | Assignee |
| `--delegate` | `DELEGATE` | Value for --delegate |
| `--parent-id` | `PARENT_ID` | Value for --parent-id |
| `--priority` | `PRIORITY` | Priority |
| `--created-at` | `CREATED_AT` | Value for --created-at |
| `--updated-at` | `UPDATED_AT` | Value for --updated-at |
| `--include-archived` | `—` | Toggle Include Archived |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear relation add`

```text
lumen linear relation add [--current] [--related RELATED] [--type TYPE] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--related` | `RELATED` | Value for --related |
| `--type` | `TYPE` | Value for --type |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear relation remove`

```text
lumen linear relation remove [--current] [--related RELATED] [--type TYPE] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--related` | `RELATED` | Value for --related |
| `--type` | `TYPE` | Value for --type |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear view list`

```text
lumen linear view list [--model MODEL] [--limit LIMIT] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--model` | `MODEL` | Model id |
| `--limit` | `LIMIT` | Maximum rows |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear view show`

```text
lumen linear view show [--model MODEL] [--workspace WORKSPACE] [--id] <id|url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--model` | `MODEL` | Model id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear view issues`

```text
lumen linear view issues [--limit LIMIT] [--workspace WORKSPACE] [--id] <id|url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear view projects`

```text
lumen linear view projects [--limit LIMIT] [--workspace WORKSPACE] [--id] <id|url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear connect`

```text
lumen linear connect
```

No command-specific flags.

### `linear issue`

```text
lumen linear issue [--current] [--comments] [--children] [--depth DEPTH] [--attachments] [--relations] [--activity] [--full] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--comments` | `—` | Toggle Comments |
| `--children` | `—` | Toggle Children |
| `--depth` | `DEPTH` | Value for --depth |
| `--attachments` | `—` | Toggle Attachments |
| `--relations` | `—` | Toggle Relations |
| `--activity` | `—` | Toggle Activity |
| `--full` | `—` | Toggle Full |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear search`

```text
lumen linear search [--limit LIMIT] [--workspace WORKSPACE] [--query] <query>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--query` | `—` | Search query |

### `linear team list`

```text
lumen linear team list [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear team members`

```text
lumen linear team members [--team TEAM] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--team` | `TEAM` | Team |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear team states`

```text
lumen linear team states [--team TEAM] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--team` | `TEAM` | Team |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear team labels`

```text
lumen linear team labels [--team TEAM] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--team` | `TEAM` | Team |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear project list`

```text
lumen linear project list [--query QUERY] [--limit LIMIT] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--query` | `QUERY` | Search query |
| `--limit` | `LIMIT` | Maximum rows |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear list`

```text
lumen linear list [--filter FILTER] [--team TEAM] [--limit LIMIT] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--filter` | `FILTER` | Filter expression |
| `--team` | `TEAM` | Team |
| `--limit` | `LIMIT` | Maximum rows |
| `--workspace` | `WORKSPACE` | Workspace path |

### `linear status set`

```text
lumen linear status set [--current] [--to TO] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--to` | `TO` | Recipient |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear assignee set`

```text
lumen linear assignee set [--current] [--me] [--to-id TO_ID] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--me` | `—` | Toggle Me |
| `--to-id` | `TO_ID` | Value for --to-id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear assignee clear`

```text
lumen linear assignee clear [--current] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear priority set`

```text
lumen linear priority set [--current] [--to TO] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--to` | `TO` | Recipient |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear priority clear`

```text
lumen linear priority clear [--current] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear estimate set`

```text
lumen linear estimate set [--current] [--to TO] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--to` | `TO` | Recipient |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear estimate clear`

```text
lumen linear estimate clear [--current] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear due-date set`

```text
lumen linear due-date set [--current] [--to TO] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--to` | `TO` | Recipient |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear due-date clear`

```text
lumen linear due-date clear [--current] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear label verb`

```text
lumen linear label verb [--current] [--label] [--workspace] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--label` | `—` | Label |
| `--workspace` | `—` | Workspace path |
| `--id` | `—` | Identifier |

### `linear comment add`

```text
lumen linear comment add [--current] [--body BODY] [--body-file BODY_FILE] [--reply-to REPLY_TO] [--write-id WRITE_ID] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--reply-to` | `REPLY_TO` | Value for --reply-to |
| `--write-id` | `WRITE_ID` | Value for --write-id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear comment edit`

```text
lumen linear comment edit [--body BODY] [--body-file BODY_FILE] [--workspace WORKSPACE] [--id] <commentId> --body
```

| Flag | Value | Description |
| --- | --- | --- |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear comment delete`

```text
lumen linear comment delete [--workspace WORKSPACE] [--id] <commentId>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear attach`

```text
lumen linear attach [--current] [--url URL] [--title TITLE] [--write-id WRITE_ID] [--workspace WORKSPACE] [--id]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--current` | `—` | Toggle Current |
| `--url` | `URL` | URL |
| `--title` | `TITLE` | Title |
| `--write-id` | `WRITE_ID` | Value for --write-id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--id` | `—` | Identifier |

### `linear create`

```text
lumen linear create [--title TITLE] [--body BODY] [--body-file BODY_FILE] [--team TEAM] [--project PROJECT] [--state STATE] [--assignee] [--priority PRIORITY] [--estimate ESTIMATE] [--due-date DUE_DATE] [--label LABEL] [--parent PARENT] [--parent-current] [--write-id WRITE_ID] [--workspace WORKSPACE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--title` | `TITLE` | Title |
| `--body` | `BODY` | Body text |
| `--body-file` | `BODY_FILE` | Value for --body-file |
| `--team` | `TEAM` | Team |
| `--project` | `PROJECT` | Project |
| `--state` | `STATE` | State |
| `--assignee` | `—` | Assignee |
| `--priority` | `PRIORITY` | Priority |
| `--estimate` | `ESTIMATE` | Value for --estimate |
| `--due-date` | `DUE_DATE` | Value for --due-date |
| `--label` | `LABEL` | Label |
| `--parent` | `PARENT` | Value for --parent |
| `--parent-current` | `—` | Toggle Parent Current |
| `--write-id` | `WRITE_ID` | Value for --write-id |
| `--workspace` | `WORKSPACE` | Workspace path |

### `environment status`

```text
lumen environment status
```

No command-specific flags.

### `environment update`

```text
lumen environment update [--force] [--yes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--force` | `—` | Force the action |
| `--yes` | `—` | Confirm without prompting |

### `environment rollback`

```text
lumen environment rollback
```

No command-specific flags.

### `environment recover`

```text
lumen environment recover [--accept-changed-state] [--yes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--accept-changed-state` | `—` | Toggle Yes |
| `--yes` | `—` | Confirm without prompting |

### `environment stop`

```text
lumen environment stop [--yes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `—` | Confirm without prompting |

### `environment forget`

```text
lumen environment forget [--yes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `—` | Confirm without prompting |

### `environment cancel-stop`

```text
lumen environment cancel-stop
```

No command-specific flags.

### `mcp list`

```text
lumen mcp list
```

No command-specific flags.

### `mcp connect`

```text
lumen mcp connect [--id] [--agent AGENT] [--workspace WORKSPACE] [--outside-workspace] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--agent` | `AGENT` | Agent id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--outside-workspace` | `—` | Value for --workspace |

### `mcp exec`

```text
lumen mcp exec [--id] [--agent AGENT] [--workspace WORKSPACE] [--outside-workspace] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--agent` | `AGENT` | Agent id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--outside-workspace` | `—` | Value for --workspace |

### `mcp env`

```text
lumen mcp env [--id] [--agent AGENT] [--workspace WORKSPACE] [--outside-workspace] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `—` | Identifier |
| `--agent` | `AGENT` | Agent id |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--outside-workspace` | `—` | Value for --workspace |

### `orchestration gate-create`

```text
lumen orchestration gate-create [--task TASK] [--question QUESTION] [--options OPTIONS] [--from FROM] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--task` | `TASK` | Task id |
| `--question` | `QUESTION` | Value for --question |
| `--options` | `OPTIONS` | Value for --options |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration gate-resolve`

```text
lumen orchestration gate-resolve [--id ID] [--resolution RESOLUTION] [--from FROM] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |
| `--resolution` | `RESOLUTION` | Value for --resolution |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration gate-list`

```text
lumen orchestration gate-list [--task TASK] [--status STATUS] [--run RUN] [--from FROM]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--task` | `TASK` | Task id |
| `--status` | `STATUS` | Status |
| `--run` | `RUN` | Run id |
| `--from` | `FROM` | Sender |

### `orchestration send`

```text
lumen orchestration send
```

No command-specific flags.

### `orchestration worker-start`

```text
lumen orchestration worker-start [--task TASK] [--spec SPEC] [--spec-file SPEC_FILE] [--keep-open] [--task-title TASK_TITLE] [--deps DEPS] [--parent PARENT] [--on ON] [--worktree WORKTREE] [--name NAME] [--repo REPO] [--base-branch BASE_BRANCH] [--display-name DISPLAY_NAME] [--comment COMMENT] [--setup SETUP] [--agent AGENT] [--model MODEL] [--effort EFFORT] [--terminal TERMINAL] [--retry-of RETRY_OF] [--timeout-ms TIMEOUT_MS] [--run RUN] [--from FROM] [--retry-request RETRY_REQUEST] [--item ITEM] [--for FOR] --task
```

| Flag | Value | Description |
| --- | --- | --- |
| `--task` | `TASK` | Task id |
| `--spec` | `SPEC` | Value for --spec |
| `--spec-file` | `SPEC_FILE` | Value for --spec-file |
| `--keep-open` | `—` | Toggle Keep Open |
| `--task-title` | `TASK_TITLE` | Value for --task-title |
| `--deps` | `DEPS` | Value for --deps |
| `--parent` | `PARENT` | Value for --parent |
| `--on` | `ON` | Value for --on |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--name` | `NAME` | Name |
| `--repo` | `REPO` | Repository path |
| `--base-branch` | `BASE_BRANCH` | Value for --base-branch |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |
| `--comment` | `COMMENT` | Value for --comment |
| `--setup` | `SETUP` | Value for --setup |
| `--agent` | `AGENT` | Agent id |
| `--model` | `MODEL` | Model id |
| `--effort` | `EFFORT` | Reasoning effort |
| `--terminal` | `TERMINAL` | Terminal id |
| `--retry-of` | `RETRY_OF` | Value for --retry-of |
| `--timeout-ms` | `TIMEOUT_MS` | Value for --timeout-ms |
| `--run` | `RUN` | Run id |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |
| `--item` | `ITEM` | Value for --item |
| `--for` | `FOR` | Value for --for |

### `orchestration worker-show`

```text
lumen orchestration worker-show [--dispatch DISPATCH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |

### `orchestration worker-read`

```text
lumen orchestration worker-read [--dispatch DISPATCH] [--source SOURCE] [--cursor CURSOR] [--limit LIMIT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--source` | `SOURCE` | Value for --source |
| `--cursor` | `CURSOR` | Value for --cursor |
| `--limit` | `LIMIT` | Maximum rows |

### `orchestration worker-stop`

```text
lumen orchestration worker-stop [--dispatch DISPATCH] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration approve`

```text
lumen orchestration approve [--dispatch DISPATCH] [--prompt PROMPT] [--reason REASON] [--from FROM] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--prompt` | `PROMPT` | Prompt text |
| `--reason` | `REASON` | Value for --reason |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration deny`

```text
lumen orchestration deny [--dispatch DISPATCH] [--prompt PROMPT] [--reason REASON] [--from FROM] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--prompt` | `PROMPT` | Prompt text |
| `--reason` | `REASON` | Value for --reason |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration worker-abandon`

```text
lumen orchestration worker-abandon [--dispatch DISPATCH] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration worker-release`

```text
lumen orchestration worker-release [--dispatch DISPATCH] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration worker-keep-open`

```text
lumen orchestration worker-keep-open [--dispatch DISPATCH] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration worker-retain`

```text
lumen orchestration worker-retain [--dispatch DISPATCH] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration worker-list`

```text
lumen orchestration worker-list [--run RUN] [--terminal-state TERMINAL_STATE] [--include-remote] [--on ON] [--cursor CURSOR] [--limit LIMIT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--run` | `RUN` | Run id |
| `--terminal-state` | `TERMINAL_STATE` | Value for --terminal-state |
| `--include-remote` | `—` | Toggle Include Remote |
| `--on` | `ON` | Value for --on |
| `--cursor` | `CURSOR` | Value for --cursor |
| `--limit` | `LIMIT` | Maximum rows |

### `orchestration run-create`

```text
lumen orchestration run-create [--objective OBJECTIVE] [--from FROM] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--objective` | `OBJECTIVE` | Value for --objective |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration run-use`

```text
lumen orchestration run-use [--id ID] [--from FROM] [--takeover-legacy] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |
| `--from` | `FROM` | Sender |
| `--takeover-legacy` | `—` | Toggle Takeover Legacy |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration run-current`

```text
lumen orchestration run-current [--from FROM]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--from` | `FROM` | Sender |

### `orchestration run-list`

```text
lumen orchestration run-list [--limit LIMIT] [--cursor CURSOR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--cursor` | `CURSOR` | Value for --cursor |

### `orchestration run-show`

```text
lumen orchestration run-show [--id ID] [--removed] [--cursor CURSOR]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |
| `--removed` | `—` | Toggle Removed |
| `--cursor` | `CURSOR` | Value for --cursor |

### `orchestration check`

```text
lumen orchestration check [--terminal TERMINAL] [--run RUN] [--ack ACK] [--unread] [--peek] [--all] [--types TYPES] [--format] [--wait] [--timeout-ms TIMEOUT_MS] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--run` | `RUN` | Run id |
| `--ack` | `ACK` | Value for --ack |
| `--unread` | `—` | Toggle Unread |
| `--peek` | `—` | Toggle Peek |
| `--all` | `—` | Include all |
| `--types` | `TYPES` | Value for --types |
| `--format` | `—` | Output format |
| `--wait` | `—` | Toggle Wait |
| `--timeout-ms` | `TIMEOUT_MS` | Value for --timeout-ms |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration reply`

```text
lumen orchestration reply --body
```

No command-specific flags.

### `orchestration inbox`

```text
lumen orchestration inbox [--limit LIMIT] [--terminal TERMINAL] [--run RUN] [--full]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--limit` | `LIMIT` | Maximum rows |
| `--terminal` | `TERMINAL` | Terminal id |
| `--run` | `RUN` | Run id |
| `--full` | `—` | Toggle Full |

### `orchestration task-create`

```text
lumen orchestration task-create [--spec SPEC] [--spec-file SPEC_FILE] [--task-title TASK_TITLE] [--display-name DISPLAY_NAME] [--deps DEPS] [--parent PARENT] [--run RUN] [--from FROM] [--retry-request RETRY_REQUEST] --spec
```

| Flag | Value | Description |
| --- | --- | --- |
| `--spec` | `SPEC` | Value for --spec |
| `--spec-file` | `SPEC_FILE` | Value for --spec-file |
| `--task-title` | `TASK_TITLE` | Value for --task-title |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |
| `--deps` | `DEPS` | Value for --deps |
| `--parent` | `PARENT` | Value for --parent |
| `--run` | `RUN` | Run id |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration task-list`

```text
lumen orchestration task-list [--status STATUS] [--ready] [--brief] [--run RUN] [--from FROM]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--status` | `STATUS` | Status |
| `--ready` | `—` | Toggle Ready |
| `--brief` | `—` | Toggle Brief |
| `--run` | `RUN` | Run id |
| `--from` | `FROM` | Sender |

### `orchestration task-update`

```text
lumen orchestration task-update [--id ID] [--status STATUS] [--result RESULT] [--note NOTE] [--note-file NOTE_FILE] [--run RUN] [--from FROM] [--dispatch-capability DISPATCH_CAPABILITY] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--id` | `ID` | Identifier |
| `--status` | `STATUS` | Status |
| `--result` | `RESULT` | Value for --result |
| `--note` | `NOTE` | Value for --note |
| `--note-file` | `NOTE_FILE` | Value for --note-file |
| `--run` | `RUN` | Run id |
| `--from` | `FROM` | Sender |
| `--dispatch-capability` | `DISPATCH_CAPABILITY` | Value for --dispatch-capability |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration dispatch`

```text
lumen orchestration dispatch [--task TASK] [--to TO] [--from FROM] [--run RUN] [--inject] [--dry-run] [--return-preamble] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--task` | `TASK` | Task id |
| `--to` | `TO` | Recipient |
| `--from` | `FROM` | Sender |
| `--run` | `RUN` | Run id |
| `--inject` | `—` | Toggle Inject |
| `--dry-run` | `—` | Toggle Dry Run |
| `--return-preamble` | `—` | Toggle Return Preamble |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration request-show`

```text
lumen orchestration request-show [--request REQUEST] [--on ON]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--request` | `REQUEST` | Value for --request |
| `--on` | `ON` | Value for --on |

### `orchestration dispatch-show`

```text
lumen orchestration dispatch-show [--task TASK] [--preamble] [--from FROM]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--task` | `TASK` | Task id |
| `--preamble` | `—` | Toggle Preamble |
| `--from` | `FROM` | Sender |

### `orchestration brief`

```text
lumen orchestration brief [--dispatch DISPATCH]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dispatch` | `DISPATCH` | Value for --dispatch |

### `orchestration ask`

```text
lumen orchestration ask [--to TO] [--run RUN] [--question QUESTION] [--resume RESUME] [--dispatch-capability] [--options OPTIONS] [--wait] [--timeout-ms TIMEOUT_MS] [--from FROM] [--retry-request RETRY_REQUEST] --question
```

| Flag | Value | Description |
| --- | --- | --- |
| `--to` | `TO` | Recipient |
| `--run` | `RUN` | Run id |
| `--question` | `QUESTION` | Value for --question |
| `--resume` | `RESUME` | Value for --resume |
| `--dispatch-capability` | `—` | Value for --resume |
| `--options` | `OPTIONS` | Value for --options |
| `--wait` | `—` | Toggle Wait |
| `--timeout-ms` | `TIMEOUT_MS` | Value for --timeout-ms |
| `--from` | `FROM` | Sender |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `orchestration reset`

```text
lumen orchestration reset [--all] [--tasks] [--messages] [--retry-request RETRY_REQUEST] --all
```

| Flag | Value | Description |
| --- | --- | --- |
| `--all` | `—` | Include all |
| `--tasks` | `—` | Toggle Tasks |
| `--messages` | `—` | Toggle Messages |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `pair`

```text
lumen pair [--mobile] [--relay] [--address ADDRESS] [--grant-desktop-control] [--rotate]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--mobile` | `—` | Toggle Mobile |
| `--relay` | `—` | Toggle Relay |
| `--address` | `ADDRESS` | Value for --address |
| `--grant-desktop-control` | `—` | Toggle Relay |
| `--rotate` | `—` | Toggle Rotate |

### `pair mobile`

```text
lumen pair mobile [--target-host]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--target-host` | `—` | Toggle Rotate |

### `pair devices`

```text
lumen pair devices
```

No command-specific flags.

### `pair revoke`

```text
lumen pair revoke [--device-id] <id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--device-id` | `—` | Toggle Rotate |

### `plugin dev hook`

```text
lumen plugin dev hook [--target] [--event] [--data DATA] <dir|plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--target` | `—` | Toggle Target |
| `--event` | `—` | Toggle Event |
| `--data` | `DATA` | Value for --data |

### `plugin dev request`

```text
lumen plugin dev request [--target] [--name] [--data DATA] [--panel PANEL] [--timeout-ms TIMEOUT_MS] <dir|plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--target` | `—` | Toggle Target |
| `--name` | `—` | Name |
| `--data` | `DATA` | Value for --data |
| `--panel` | `PANEL` | Value for --panel |
| `--timeout-ms` | `TIMEOUT_MS` | Value for --timeout-ms |

### `plugin catalog list`

```text
lumen plugin catalog list
```

No command-specific flags.

### `plugin catalog add`

```text
lumen plugin catalog add [--source] [--ref REF] [--approve APPROVE] <ownerrepo|git-url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--source` | `—` | Toggle Source |
| `--ref` | `REF` | Value for --ref |
| `--approve` | `APPROVE` | Value for --approve |

### `plugin catalog rm`

```text
lumen plugin catalog rm [--catalog] <id|name|url>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--catalog` | `—` | Toggle Catalog |

### `plugin open`

```text
lumen plugin open [--plugin] [--panel PANEL] [--editor EDITOR] <plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--plugin` | `—` | Toggle Plugin |
| `--panel` | `PANEL` | Value for --panel |
| `--editor` | `EDITOR` | Value for --editor |

### `plugin shot`

```text
lumen plugin shot [--plugin] [--panel PANEL] [--editor EDITOR] [--theme THEME] [--width WIDTH] [--height HEIGHT] [--act] [--in-place] [--out OUT] [--scenario SCENARIO] [--status-bar] [--window] <plugin-key|dir>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--plugin` | `—` | Toggle Plugin |
| `--panel` | `PANEL` | Value for --panel |
| `--editor` | `EDITOR` | Value for --editor |
| `--theme` | `THEME` | Value for --theme |
| `--width` | `WIDTH` | Value for --width |
| `--height` | `HEIGHT` | Value for --height |
| `--act` | `—` | Toggle Act |
| `--in-place` | `—` | Toggle In Place |
| `--out` | `OUT` | Output path |
| `--scenario` | `SCENARIO` | Value for --scenario |
| `--status-bar` | `—` | Toggle Status Bar |
| `--window` | `—` | Toggle Window |

### `plugin create`

```text
lumen plugin create [--dir] [--template] [--publisher] [--id] [--name]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |
| `--template` | `—` | Toggle Template |
| `--publisher` | `—` | Toggle Publisher |
| `--id` | `—` | Identifier |
| `--name` | `—` | Name |

### `plugin types`

```text
lumen plugin types [--dir] <dir>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |

### `plugin test`

```text
lumen plugin test [--dir]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |

### `plugin check`

```text
lumen plugin check [--dir]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |

### `plugin release-entry`

```text
lumen plugin release-entry [--path] <dir>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `—` | Path |

### `plugin system on`

```text
lumen plugin system on
```

No command-specific flags.

### `plugin system off`

```text
lumen plugin system off
```

No command-specific flags.

### `plugin restart`

```text
lumen plugin restart [--plugin] <plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--plugin` | `—` | Toggle Plugin |

### `plugin dev watch`

```text
lumen plugin dev watch [--dir] [--approve APPROVE] [--check] [--shot SHOT] [--shot-panel SHOT_PANEL] <dir>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |
| `--approve` | `APPROVE` | Value for --approve |
| `--check` | `—` | Toggle Check |
| `--shot` | `SHOT` | Value for --shot |
| `--shot-panel` | `SHOT_PANEL` | Value for --shot-panel |

### `plugin dev load`

```text
lumen plugin dev load [--dir] [--approve APPROVE] <dir>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |
| `--approve` | `APPROVE` | Value for --approve |

### `plugin dev reload`

```text
lumen plugin dev reload [--dir] [--approve APPROVE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--dir` | `—` | Directory |
| `--approve` | `APPROVE` | Value for --approve |

### `plugin dev inspect`

```text
lumen plugin dev inspect [--plugin] <plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--plugin` | `—` | Toggle Plugin |

### `plugin dev emit`

```text
lumen plugin dev emit [--target] [--event] [--data DATA] <dir|plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--target` | `—` | Toggle Target |
| `--event` | `—` | Toggle Event |
| `--data` | `DATA` | Value for --data |

### `plugin dev unload`

```text
lumen plugin dev unload [--target] <dir|plugin-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--target` | `—` | Toggle Target |

### `ports`

```text
lumen ports [--worktree WORKTREE] [--all]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--all` | `—` | Include all |

### `profile state exports`

```text
lumen profile state exports [--profile-id PROFILE_ID]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--profile-id` | `PROFILE_ID` | Value for --profile-id |

### `profile state rollback`

```text
lumen profile state rollback [--repair] [--revision REVISION] [--backup BACKUP] [--current-json] [--current-sqlite] [--latest-json] [--profile-id PROFILE_ID] --repair
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repair` | `—` | Toggle Repair |
| `--revision` | `REVISION` | Value for --revision |
| `--backup` | `BACKUP` | Value for --backup |
| `--current-json` | `—` | Toggle Current json |
| `--current-sqlite` | `—` | Toggle Current Sqlite |
| `--latest-json` | `—` | Toggle Latest json |
| `--profile-id` | `PROFILE_ID` | Value for --profile-id |

### `project setups`

```text
lumen project setups [--project PROJECT] [--host HOST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |
| `--host` | `HOST` | Host |

### `project setup-existing-folder`

```text
lumen project setup-existing-folder [--project PROJECT] [--host HOST] [--path PATH] [--kind KIND] [--display-name DISPLAY_NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |
| `--host` | `HOST` | Host |
| `--path` | `PATH` | Path |
| `--kind` | `KIND` | Value for --kind |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |

### `project setup-clone`

```text
lumen project setup-clone [--project PROJECT] [--host HOST] [--url URL] [--destination DESTINATION] [--folder-name FOLDER_NAME] [--display-name DISPLAY_NAME]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |
| `--host` | `HOST` | Host |
| `--url` | `URL` | URL |
| `--destination` | `DESTINATION` | Value for --destination |
| `--folder-name` | `FOLDER_NAME` | Value for --folder-name |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |

### `project setup-create`

```text
lumen project setup-create [--project PROJECT] [--host HOST] [--setup-id SETUP_ID] [--path PATH] [--kind KIND] [--display-name DISPLAY_NAME] [--worktree-base-path WORKTREE_BASE_PATH] [--git-username GIT_USERNAME] [--state STATE] [--method METHOD]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--project` | `PROJECT` | Project |
| `--host` | `HOST` | Host |
| `--setup-id` | `SETUP_ID` | Value for --setup-id |
| `--path` | `PATH` | Path |
| `--kind` | `KIND` | Value for --kind |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |
| `--worktree-base-path` | `WORKTREE_BASE_PATH` | Value for --worktree-base-path |
| `--git-username` | `GIT_USERNAME` | Value for --git-username |
| `--state` | `STATE` | State |
| `--method` | `METHOD` | Value for --method |

### `project setup-update`

```text
lumen project setup-update [--setup SETUP] [--host HOST] [--display-name DISPLAY_NAME] [--path PATH] [--worktree-base-path WORKTREE_BASE_PATH] [--git-username GIT_USERNAME] [--kind KIND] [--state STATE] [--method METHOD]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--setup` | `SETUP` | Value for --setup |
| `--host` | `HOST` | Host |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |
| `--path` | `PATH` | Path |
| `--worktree-base-path` | `WORKTREE_BASE_PATH` | Value for --worktree-base-path |
| `--git-username` | `GIT_USERNAME` | Value for --git-username |
| `--kind` | `KIND` | Value for --kind |
| `--state` | `STATE` | State |
| `--method` | `METHOD` | Value for --method |

### `project setup-delete`

```text
lumen project setup-delete [--setup SETUP] [--host HOST] [--force]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--setup` | `SETUP` | Value for --setup |
| `--host` | `HOST` | Host |
| `--force` | `—` | Force the action |

### `reference list`

```text
lumen reference list [--worktree WORKTREE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |

### `reference add`

```text
lumen reference add [--worktree WORKTREE] [--url] [--reference-site REFERENCE_SITE] <url-or-jira-key>...
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--url` | `—` | URL |
| `--reference-site` | `REFERENCE_SITE` | Value for --reference-site |

### `reference remove`

```text
lumen reference remove [--worktree WORKTREE] [--url] [--key KEY]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--url` | `—` | URL |
| `--key` | `KEY` | Issue key |

### `reference find`

```text
lumen reference find [--query] [--worktree WORKTREE] [--repo REPO] [--include-archived] [--limit LIMIT] <url-or-issue-key>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--query` | `—` | Search query |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--repo` | `REPO` | Repository path |
| `--include-archived` | `—` | Toggle Include Archived |
| `--limit` | `LIMIT` | Maximum rows |

### `repo list`

```text
lumen repo list
```

No command-specific flags.

### `repo add`

```text
lumen repo add [--path PATH] [--kind KIND]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `PATH` | Path |
| `--kind` | `KIND` | Value for --kind |

### `repo show`

```text
lumen repo show [--repo REPO]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `REPO` | Repository path |

### `repo set`

```text
lumen repo set [--repo REPO] [--external-worktree-visibility EXTERNAL_WORKTREE_VISIBILITY] [--browser-profile BROWSER_PROFILE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `REPO` | Repository path |
| `--external-worktree-visibility` | `EXTERNAL_WORKTREE_VISIBILITY` | Value for --external-worktree-visibility |
| `--browser-profile` | `BROWSER_PROFILE` | Value for --browser-profile |

### `repo hide`

```text
lumen repo hide [--repo REPO] [--host HOST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `REPO` | Repository path |
| `--host` | `HOST` | Host |

### `repo unhide`

```text
lumen repo unhide [--repo REPO] [--host HOST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `REPO` | Repository path |
| `--host` | `HOST` | Host |

### `repo set-base-ref`

```text
lumen repo set-base-ref [--repo REPO] [--ref REF]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `REPO` | Repository path |
| `--ref` | `REF` | Value for --ref |

### `repo search-refs`

```text
lumen repo search-refs [--repo REPO] [--query QUERY] [--limit LIMIT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--repo` | `REPO` | Repository path |
| `--query` | `QUERY` | Search query |
| `--limit` | `LIMIT` | Maximum rows |

### `search`

```text
lumen search [--query] [--scope SCOPE] [--fresh] [--limit LIMIT] [--cursor CURSOR] [--agent AGENT] [--path PATH] [--since SINCE] [--sort SORT] [--debug] [--index-status] <query>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--query` | `—` | Search query |
| `--scope` | `SCOPE` | Value for --scope |
| `--fresh` | `—` | Toggle Fresh |
| `--limit` | `LIMIT` | Maximum rows |
| `--cursor` | `CURSOR` | Value for --cursor |
| `--agent` | `AGENT` | Agent id |
| `--path` | `PATH` | Path |
| `--since` | `SINCE` | Value for --since |
| `--sort` | `SORT` | Value for --sort |
| `--debug` | `—` | Toggle Debug |
| `--index-status` | `—` | Toggle Index Status |

### `serve restore resume`

```text
lumen serve restore resume
```

No command-specific flags.

### `serve reset-identity`

```text
lumen serve reset-identity [--yes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--yes` | `—` | Confirm without prompting |

### `serve service install`

```text
lumen serve service install [--port PORT] [--bind BIND] [--pairing-address PAIRING_ADDRESS] [--allow-public] [--refuse-public] [--command COMMAND] [--dry-run]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--port` | `PORT` | Value for --port |
| `--bind` | `BIND` | Value for --bind |
| `--pairing-address` | `PAIRING_ADDRESS` | Value for --pairing-address |
| `--allow-public` | `—` | Toggle Allow Public |
| `--refuse-public` | `—` | Toggle Refuse Public |
| `--command` | `COMMAND` | Command |
| `--dry-run` | `—` | Toggle Dry Run |

### `serve service status`

```text
lumen serve service status
```

No command-specific flags.

### `serve service uninstall`

```text
lumen serve service uninstall
```

No command-specific flags.

### `skills installed`

```text
lumen skills installed
```

No command-specific flags.

### `skills share`

```text
lumen skills share [--skill SKILL] [--bundle-name BUNDLE_NAME] [--release-notes]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Value for --skill |
| `--bundle-name` | `BUNDLE_NAME` | Value for --bundle-name |
| `--release-notes` | `—` | Toggle Release Notes |

### `skills list`

```text
lumen skills list
```

No command-specific flags.

### `skills get`

```text
lumen skills get [--topic] [--full] [--reference REFERENCE] [--references] <topic>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--topic` | `—` | Toggle Topic |
| `--full` | `—` | Toggle Full |
| `--reference` | `REFERENCE` | Value for --reference |
| `--references` | `—` | Toggle References |

### `skills install`

```text
lumen skills install [--skill SKILL] [--all] [--agent AGENT] [--local] [--force] [--dry-run]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Value for --skill |
| `--all` | `—` | Include all |
| `--agent` | `AGENT` | Agent id |
| `--local` | `—` | Toggle Local |
| `--force` | `—` | Force the action |
| `--dry-run` | `—` | Toggle Dry Run |

### `skills update`

```text
lumen skills update [--skill SKILL] [--all] [--agent AGENT] [--local] [--force] [--dry-run]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--skill` | `SKILL` | Value for --skill |
| `--all` | `—` | Include all |
| `--agent` | `AGENT` | Agent id |
| `--local` | `—` | Toggle Local |
| `--force` | `—` | Force the action |
| `--dry-run` | `—` | Toggle Dry Run |

### `slack find`

```text
lumen slack find [--query] [--workspace WORKSPACE] [--search] [--limit LIMIT] <name|link|person>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--query` | `—` | Search query |
| `--workspace` | `WORKSPACE` | Workspace path |
| `--search` | `—` | Toggle Search |
| `--limit` | `LIMIT` | Maximum rows |

### `slack check`

```text
lumen slack check [--ref] [--join] <place>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--join` | `—` | Toggle Join |

### `slack read`

```text
lumen slack read [--ref] [--limit LIMIT] [--before BEFORE] [--download DOWNLOAD] [--out OUT] <place>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--limit` | `LIMIT` | Maximum rows |
| `--before` | `BEFORE` | Value for --before |
| `--download` | `DOWNLOAD` | Value for --download |
| `--out` | `OUT` | Output path |

### `slack post`

```text
lumen slack post [--ref] [--text] [--text-file TEXT_FILE] [--card-file CARD_FILE] [--at AT] <place|person> <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--text` | `—` | Text |
| `--text-file` | `TEXT_FILE` | Value for --text-file |
| `--card-file` | `CARD_FILE` | Value for --card-file |
| `--at` | `AT` | Value for --at |

### `slack attach`

```text
lumen slack attach [--ref] [--file FILE] [--text TEXT] [--text-file TEXT_FILE] <place|person>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--file` | `FILE` | File path |
| `--text` | `TEXT` | Text |
| `--text-file` | `TEXT_FILE` | Value for --text-file |

### `slack react`

```text
lumen slack react [--ref] [--emoji] [--remove] <message>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--emoji` | `—` | Toggle Emoji |
| `--remove` | `—` | Toggle Remove |

### `slack pin`

```text
lumen slack pin [--ref] [--remove] <message>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--remove` | `—` | Toggle Remove |

### `slack canvas`

```text
lumen slack canvas [--ref] [--title TITLE] [--text] [--text-file TEXT_FILE] <place> <markdown>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--title` | `TITLE` | Title |
| `--text` | `—` | Text |
| `--text-file` | `TEXT_FILE` | Value for --text-file |

### `slack list`

```text
lumen slack list [--ref] [--title TITLE] [--item ITEM] <place>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--title` | `TITLE` | Title |
| `--item` | `ITEM` | Value for --item |

### `slack scheduled`

```text
lumen slack scheduled [--ref] [--cancel CANCEL] <place>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--cancel` | `CANCEL` | Value for --cancel |

### `slack edit`

```text
lumen slack edit [--ref] [--text] [--text-file TEXT_FILE] <message> <text>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |
| `--text` | `—` | Text |
| `--text-file` | `TEXT_FILE` | Value for --text-file |

### `slack delete`

```text
lumen slack delete [--ref] <message>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--ref` | `—` | Toggle Ref |

### `speech openai-key status`

```text
lumen speech openai-key status
```

No command-specific flags.

### `speech openai-key set`

```text
lumen speech openai-key set
```

No command-specific flags.

### `speech openai-key clear`

```text
lumen speech openai-key clear
```

No command-specific flags.

### `terminal close`

```text
lumen terminal close [--terminal TERMINAL] [--tab] [--worktree WORKTREE] [--all] --terminal
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--tab` | `—` | Tab selector |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--all` | `—` | Include all |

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
| `--yes` | `—` | Confirm without prompting |

### `terminal-daemon run`

```text
lumen terminal-daemon run
```

No command-specific flags.

### `terminal send`

```text
lumen terminal send [--terminal TERMINAL] [--text TEXT] [--enter] [--interrupt] [--wait-submit WAIT_SUBMIT] [--retry-request RETRY_REQUEST]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--text` | `TEXT` | Text |
| `--enter` | `—` | Toggle Enter |
| `--interrupt` | `—` | Toggle Interrupt |
| `--wait-submit` | `WAIT_SUBMIT` | Value for --wait-submit |
| `--retry-request` | `RETRY_REQUEST` | Value for --retry-request |

### `terminal set-pane-title`

```text
lumen terminal set-pane-title [--terminal TERMINAL] [--title TITLE]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--terminal` | `TERMINAL` | Terminal id |
| `--title` | `TITLE` | Title |

### `vm env doctor`

```text
lumen vm env doctor [--path PATH] [--run-setup]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--path` | `PATH` | Path |
| `--run-setup` | `—` | Toggle Run Setup |

### `vm recipe doctor`

```text
lumen vm recipe doctor [--recipe-id] [--repo-path REPO_PATH] [--provision] [--connect] <recipe-id>
```

| Flag | Value | Description |
| --- | --- | --- |
| `--recipe-id` | `—` | Toggle Recipe id |
| `--repo-path` | `REPO_PATH` | Value for --repo-path |
| `--provision` | `—` | Toggle Provision |
| `--connect` | `—` | Toggle Connect |

### `webhooks list`

```text
lumen webhooks list [--bot BOT]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--bot` | `BOT` | Value for --bot |

### `webhooks show`

```text
lumen webhooks show [--hook HOOK]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--hook` | `HOOK` | Value for --hook |

### `webhooks calls`

```text
lumen webhooks calls [--hook HOOK] [--call CALL]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--hook` | `HOOK` | Value for --hook |
| `--call` | `CALL` | Value for --call |

### `webhooks check`

```text
lumen webhooks check [--hook HOOK] [--on]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--hook` | `HOOK` | Value for --hook |
| `--on` | `—` | Toggle On |

### `tab move`

```text
lumen tab move [--tab TAB] [--new-window] [--window WINDOW] [--back] [--focus] <id> --new-window
```

| Flag | Value | Description |
| --- | --- | --- |
| `--tab` | `TAB` | Tab selector |
| `--new-window` | `—` | Toggle New Window |
| `--window` | `WINDOW` | Value for --window |
| `--back` | `—` | Toggle Back |
| `--focus` | `—` | Focus the result |

### `workspace cleanup preview`

```text
lumen workspace cleanup preview
```

No command-specific flags.

### `workspace cleanup run`

```text
lumen workspace cleanup run
```

No command-specific flags.

### `workspace cleanup report`

```text
lumen workspace cleanup report
```

No command-specific flags.

### `worktree set`

```text
lumen worktree set [--worktree WORKTREE] [--display-name DISPLAY_NAME] [--issue ISSUE] [--pr PR] [--linear-issue LINEAR_ISSUE] [--gitlab-issue GITLAB_ISSUE] [--gitlab-mr GITLAB_MR] [--comment COMMENT] [--workspace-status WORKSPACE_STATUS] [--unread] [--read] [--parent-worktree PARENT_WORKTREE] [--parent-environment PARENT_ENVIRONMENT] [--no-parent]
```

| Flag | Value | Description |
| --- | --- | --- |
| `--worktree` | `WORKTREE` | Workspace selector |
| `--display-name` | `DISPLAY_NAME` | Value for --display-name |
| `--issue` | `ISSUE` | Value for --issue |
| `--pr` | `PR` | Value for --pr |
| `--linear-issue` | `LINEAR_ISSUE` | Value for --linear-issue |
| `--gitlab-issue` | `GITLAB_ISSUE` | Value for --gitlab-issue |
| `--gitlab-mr` | `GITLAB_MR` | Value for --gitlab-mr |
| `--comment` | `COMMENT` | Value for --comment |
| `--workspace-status` | `WORKSPACE_STATUS` | Value for --workspace-status |
| `--unread` | `—` | Toggle Unread |
| `--read` | `—` | Toggle Read |
| `--parent-worktree` | `PARENT_WORKTREE` | Value for --parent-worktree |
| `--parent-environment` | `PARENT_ENVIRONMENT` | Value for --parent-environment |
| `--no-parent` | `—` | Toggle No Parent |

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
