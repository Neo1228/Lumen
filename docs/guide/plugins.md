# Plugins (format 2)

Lumen plugins are native: no web view, no scripting host inside the app. A plugin is a folder with `lumen-plugin.json` (or `lumen-plugin.toml`).

## Execution profiles

| Profile | What it may do |
| --- | --- |
| `data` | Themes, terminal themes, language packs. Nothing runs, no consent needed. |
| `declarative` | Commands, shortcuts, quick commands, settings, static panels and pages, status bar items, skills, context-menu items, terminal profiles, agent entries. |
| `mcp` | Everything above plus MCP servers that agents may start. |
| `command` | A child process speaking JSON-RPC 2.0 over stdio (one message per line): host API, events, hooks, live UI. |

The 17 contribution points are `commands`, `keybindings`, `themes`, `terminalThemes`, `terminalProfiles`, `quickCommands`, `agents`, `mcpServers`, `settings`, `panels`, `pages`, `statusBarItems`, `skills`, `contextMenus`, `languagePacks`, `hooks`, `events`. Each has a minimum profile; the validator rejects anything above the declared one.

## Consent, capabilities and audit

Every plugin except `data` needs your consent. The dialog lists each program it can start with all arguments and variables, marking shells, downloads and variables that load code, the profile, each capability (with its scope: folders, hosts, programs) and what the plugin adds. Consent binds to the content hash of every file in the plugin and to the declared capability set; any change makes it stale. Host API calls are checked against the granted capabilities and every decision is appended to `<data>/plugins/audit.log.jsonl` (owner-only, secret values never logged).

### Sandbox for `command` plugins

A `command` plugin talks to Lumen over stdio and reaches the network, other programs and your workspace only through the host API, which checks every call against what you granted. Where the system offers a mechanism, Lumen also makes that the only way: the child process is started inside an operating-system sandbox built from the granted capabilities.

| System | Mechanism | What is enforced |
| --- | --- | --- |
| macOS | `sandbox-exec` with a generated `deny default` profile | No sockets at all. Files: system folders, the plugin folder and the granted `fs:read` / `fs:write` roots are readable; only the plugin's data folder and granted `fs:write` roots are writable. Execution only of the plugin program and system programs. |
| Linux with `bwrap` (bubblewrap) in `/usr/bin`, `/bin`, `/usr/local/bin` or the NixOS system profile | Mount namespace, no network, own PID/IPC/UTS namespaces | The same file rules through read-only and read-write binds; `/tmp` is private. |
| Linux without `bwrap`, with `unshare` | `unshare --user --net` | No network only. Files are not limited; the consent dialog says "partly sandboxed". |
| Windows and other systems | none | The program runs with your permissions. The consent dialog says "not sandboxed on this system". Job objects and restricted tokens would need `unsafe` or a helper executable and are not part of this build. |

Network hosts are not filtered inside the sandbox: the child gets no socket, and `net.fetch` (https, granted hosts, private addresses refused) is the only way out. `process.run` likewise runs from Lumen, not from the sandbox. The consent dialog names the real mechanism for your system; if the mechanism exists but cannot start the plugin, the start fails instead of running unconfined. When the system later offers less than it did when you allowed a plugin, the status line and the inbox say so; consents from before this was kept cannot tell. A plugin whose interpreter lives outside the system folders (such as a version manager under your home folder) must be started through a program the sandbox can read; its own folder is always readable and executable. So when the first `python3` on `PATH` is the shim of a version manager, start the system's from a file of the plugin: `#!/bin/sh` and `exec /usr/bin/python3 plugin.py`.

Terminal profiles and agent entries are different: when you pick one, Lumen starts that program as you, in a normal terminal. The consent dialog warns about them.

### Hooks

A `command` plugin names the events it wants under `contributes.hooks`:

```json
{ "hooks": [{ "event": "on_pre_tool_use", "onError": "deny" }, { "event": "on_turn_complete" }] }
```

`on_turn_complete`, `on_agent_complete`, `on_git_output`, `on_worktree_checkpoint` and `on_worktree_created` are notices: the plugin gets a `hook` notification with `{event, payload}` after the fact and answers nothing.

`on_pre_tool_use` lets the plugin stop tool calls. Before an agent's call runs, the plugin gets a `hook` request with the same `payload` as a [gate hook](extensions.md#gate-hooks) (`tool`, `arguments`, `cwd`, `agent`, `subagent`) and answers one of:

```json
{ "decision": "pass" }
{ "decision": "refuse", "reason": "No deploys on Friday" }
```

- It is asked last, after the administrator policy and the gates in `.lumen/hooks.json`, and only when those did not refuse. `pass` allows nothing by itself: approval, sandbox and every other rule still apply. A plugin cannot change a call.
- The agent and you see a refusal where a gate hook's refusal shows, with the plugin and its reason. The [same agents](extensions.md#which-agents-the-gates-reach) are reached.
- A plugin that is not there to answer refuses the call, whatever the reason and whatever `onError` says: its files or its consent changed, are gone, cannot be read or are too large, its program is missing, its process ended with any exit code, a question is not answered in 30 seconds, a call or an answer is larger than 1 MiB, a message is not valid JSON. When it did not get as far as `initialize`, the refusal names the program, the last line it wrote to stderr and its log. With `"pass"` the status line tells you, and the inbox names the plugin and the reason once per cause.
- `onError` decides about one failure only: the plugin, unchanged, answers in time with something else, an error included. When a host call of the plugin failed during that question, for a limit or any other reason, the call is refused all the same. `"deny"` refuses the call then, too. `"pass"`, the default, lets it go on with a notice. The notices have nothing to refuse, so a manifest with `"deny"` on one of them is not accepted, nor is any other value.
- For authors: an agent chooses the arguments your plugin reads, so a call can be made to trip it. Catch every error, those of host calls too, and answer `refuse`. Use `"deny"` for anything you want enforced; `"pass"` is for advice that may be missed. Keep reasons short, and do not repeat the whole call in them. Cut text between whole characters: half of an emoji is not valid JSON.
- The limit: a plugin holds against what an agent does through its tool calls. A program that runs as you and is not confined can change Lumen's own files and processes, and so get around it. That is an agent in a terminal, any command while the [command sandbox](agent-chat.md#command-sandbox) is off, and every command on Windows without the sandbox helper.
- Every such refusal ends with the two ways to take the plugin's say away: `/plugins untrust <id>` in Lumen, and `lumen plugin untrust '<id>'` at a terminal.
- The 30 seconds count once per call, the start of the plugin included, however many files the call touches. A plugin that lets them pass on a single question is not asked again until the next turn, and the calls stay refused. When it answers but the call has too many files for the time, that call is refused with the advice to split it, and the plugin goes on judging.
- The consent dialog lists **Stop tool calls** and says that the plugin sees every call with its arguments. A plugin you allowed before it declared the hook asks again.
- Once allowed, a plugin that changed, was deleted or cannot be read refuses every call it would judge. Allow it again, turn it off, or end its say with `/plugins untrust <id>`. A plugin of yours and one of a repository may share an id; each has its own consent and its own on and off. A message then names the one it means as `local:<id>`, `dev:<id>` or `repo:<path>:<id>`, which the same commands take. Safe mode turns plugins off, this ability included.
- Agents cannot take the say away. The plugin's files, `plugins/dev-paths.json` and the consent record are [protected files](extensions.md#protected-files). `lumen plugin disable`, `untrust`, `uninstall`, `trust`, `install` and `update` ask a person before they touch a plugin that judges calls: do it in the app, or at a terminal while no Lumen window is open (`lumen serve` has none). From an agent or without a terminal they are refused.
- The consent record has two copies. When neither can be read, every tool call is refused until `/plugins untrust all` clears it; then every plugin asks again.
- Before every start Lumen checks the plugin's files and runs it from a private copy of exactly what it checked, in `plugin-copies` of the data folder. The command sandbox closes that folder to every command. With the sandbox off a command could write there, so the copy is checked again around every question. Its folders are read-only, and Python is told to write no cache: a plugin keeps files of its own in the folder that `LUMEN_PLUGIN_DATA` names, because a new file in the copy counts as a change. The data folder must allow programs to run. Lumen makes the folder `LUMEN_PLUGIN_DATA` names before the start, for you alone; without it the plugin does not start. Links that leave the plugin's folder, pipes and other special files keep it from starting.
- The plugin that judges is a process of its own, in the same sandbox and with the same permissions, from the first call of a turn to its end. Host methods that need the app (panels, terminals, notifications) fail there; storage, files and `net.fetch` work. A plugin of a repository judges the work in every folder of the turn that is that repository or a linked worktree of it. Check commands of an orchestration are judged like the calls of an agent.

## Install, update, remove

`lumen plugin install <git URL | folder | .zip>` stages, validates and moves the plugin into `<data>/plugins/<id>`, records provenance in `plugins.lock.json`, and never grants consent. `lumen plugin update [--check]` compares with the origin; an update needs consent again.

The same command takes an [Agent Plugins](https://agent-plugins.org) 1.1 package (`plugin.json`, `skills/`, `mcp.json`). Its skills and MCP servers are imported. Portable hooks, `sse` servers, fixed HTTP headers and a server's own `cwd` are not supported; the plugin's description lists what was left out. A server command outside the package is skipped, and a package with a symbolic link is refused.

## Contributions in the app

- **Panels** open in the inspector's *Plugins* tab (a dock that appears once an enabled plugin has a panel); pages open over the main card. Text and number fields in plugin forms use the shared text field: caret, selection, IME, undo, copy, cut and paste; Enter or a click elsewhere commits, Escape cancels.
- **Terminal profiles** appear in the new-tab menu and the command palette (`<Plugin>: New terminal (<profile>)`).
- **Agent entries** join the agent catalog as `plugin/<plugin>/<id>`, are detected on `PATH` like built-in agents and launch the same way.
- **Skills** show in Skills (scope *Plugin*) and in the skills index sent to the model; only the title and description are indexed, the file is read when a task matches.
- **Context-menu items** are added to the file, folder, git change, editor tab, terminal and tab menus that match their `target`; the command receives `{target, path, absolutePath}`.
- Host effects: `terminal.create` (default shell or one of the plugin's own profiles, in a folder inside the workspace), `terminal.focus`, `terminal.close`, `workspace.open` (an existing absolute folder), `automation.create|update|delete` (workspace limited to the open folder; the schedule is validated like the Automations page) and `automation.list`.

## Catalogs

Until you add a catalog, the gallery and `lumen plugin catalog list` offer the plugins that ship with Lumen (`git-shortcuts`, `review-skills`). They install offline and are listed only while no catalog is added.

A catalog is a JSON index at an `https://` address or a local file. Add one with `/plugins catalog add <name> <address|file> [public key]` or `lumen plugin catalog add <name> <address|file> [--key HEX]`; Settings -> Plugins then lists what each catalog offers, with a search field, the catalog and its trust, the permissions the plugin asks for and an Install button.

```json
{ "catalogVersion": 1, "id": "acme", "name": "Acme plugins",
  "plugins": [ { "id": "hello", "name": "Hello", "version": "1.2.0", "description": "...", "author": "Acme",
                 "execution": "command", "capabilities": ["net:fetch"],
                 "source": { "kind": "archive", "url": "https://acme.dev/hello-1.2.0.zip", "sha256": "<hex>" } } ],
  "signature": { "alg": "ed25519", "keyId": "<hex>", "sig": "<hex>" } }
```

- An archive entry pins the SHA-256 of the file and a git entry pins the commit; a download that differs is dropped, and the manifest inside must carry the entry's id and version.
- The signature is Ed25519 over the SHA-256 of the canonical JSON (keys sorted, no `signature` member). A catalog added with a public key must verify with it; one added without a key shows as *unsigned*. `lumen plugin catalog sign <index.json> --seed <64 hex>` signs an index and prints the public key to publish.
- Every fetch is https only, never to private or local addresses, with each redirect checked again. Installing from a catalog records the catalog and its trust in `plugins.lock.json`, and never grants consent.

## Authoring

`lumen plugin new <id> --profile <p>`, `lumen plugin validate`, `lumen plugin pack`. Development folders can be listed in `<data>/plugins/dev-paths.json` (up to 16 absolute paths; `lumen_workspace::plugins::discover` loads them with source `dev`). Schema: `docs/schemas/plugins/lumen-plugin.v2.schema.json`; host API table: `docs/schemas/plugins/host-api-methods.md` (host API 1.0 to 1.10).

## Limits of this build

Plugin text fields edit one line (a multi-line field edits as one line). Context-menu items exist for the targets Lumen has a menu for (the editor target is the editor tab menu). A language pack overlays one interface language (`zh-Hant` and `zh-TW` mean Traditional Chinese); a pack for a language Lumen does not offer is ignored. The sandbox is not available on Windows.

See also: [Deep links and sharing](deep-links-and-sharing.md).
