# Plugins, hooks, and MCP

Lumen has three local extension mechanisms: declarative plugins, lifecycle hooks, and Model Context Protocol (MCP) servers. Plugins and workspace hook/MCP files run programs from a repository, so Lumen gates them behind content-hash trust.

## Plugins

Place a plugin under either location:

- Repository plugin: `<workspace>/.lumen/plugins/<id>/lumen-plugin.json`
- Local plugin: `<data dir>/plugins/<id>/lumen-plugin.json`

Repository plugins win when both define the same id. Discovery reads up to 64 plugins. The manifest must be a regular file, not a symlink, and at most 128 KiB.

### Manifest fields

| Field | Required | Notes |
| --- | --- | --- |
| `name`, `version` | Yes | Non-empty single-line strings |
| `description` | No | Up to 1,024 characters |
| `commands` | No | Up to 32 entries. String form `/alias=command` or object with `alias`, `command`, optional `description` |
| `hooks` | No | Up to 16 events, 8 commands per event |
| `mcp` | No | Up to 16 stdio servers with `name`, `command`, optional `args`, `env` |
| `permissions` | No | Subset of `commands`, `hooks`, `mcp`, `theme` |
| Metadata | No | `id`, `author`, `license`, `homepage`, `repository` are accepted and ignored |

Declared features require their permission. An unknown field fails validation so a typo cannot silently drop a restriction. Plugin manifests are declarative; plugin code is never executed directly.

### Trust and state

- Trust is bound to a manifest hash that includes the manifest, every other file in the plugin directory, and the canonical repository path for repository plugins. Editing any file revokes trust until re-trusted.
- State lives in `plugin-state.json` in the data directory (`trusted`, `enabled`, `manifest_hash`), kept apart for each plugin by where it comes from, its repository and its id.
- Only trusted and enabled plugins contribute commands, hooks, and MCP servers.
- Active plugin commands resolve aliases to shell commands. Active plugin hooks run through the same bounded hook runner. They are told about a new worktree also when **Run setup** is off, from the app, `lumen worktree`, an automation, a bot or an orchestration alike. Active plugin MCP servers join the MCP tool set with `LUMEN_PLUGIN_DIR` set to the plugin directory.

```text
/plugins list
/plugins trust <id>
/plugins untrust <id>
/plugins enable <id>
/plugins disable <id>
/plugins reload
```

Aliases: `/plugin` for `/plugins`. Invalid manifests are skipped with a problem list; `/plugins list` shows summary counts and trust/enabled state.

## Workspace hooks

Create `.lumen/hooks.json` in the workspace. Both forms are accepted:

```json
{
  "on_turn_complete": ["notify-send 'Lumen turn done'"],
  "on_agent_complete": ["printf '%s' \"$LUMEN_EVENT\" >> .lumen/events.log"]
}
```

```json
{
  "hooks": {
    "on_git_output": ["cat >/dev/null"]
  }
}
```

### Events

| Event | When it fires |
| --- | --- |
| `on_turn_complete` | A turn finishes |
| `on_agent_complete` | A subagent finishes |
| `on_worktree_checkpoint` | Checkpoint metadata changes |
| `on_git_output` | A push you start with Lumen's Git command fails; the payload has `operation` and `error` |
| `on_worktree_created` | A new workspace worktree is created |
| `on_pre_tool_use` | Before an agent's tool call; may deny it or require your approval |
| `on_post_tool_use` | After an agent's tool call; may report a failed check to the agent |
| `on_stop` | When an agent wants to finish its turn; may send it back |

### Execution rules

- The workspace hook file must be trusted with `/hooks trust`; `/hooks untrust` withdraws trust. `/hooks status` shows pending files and commands.
- Editing the file revokes trust because the grant stores the file hash.
- Commands run synchronously with a per-command timeout: `timeoutSeconds` on an object entry (`{ "command": "…", "timeoutSeconds": 600 }`, 1–3600), else 300 seconds for `on_worktree_created` and 3 seconds for other events. Output cap is 4 KiB per stream, and the JSON payload arrives on stdin.
- Environment variables `LUMEN_EVENT` and `LUMEN_HOOK_EVENT` carry the event name. Secret-looking variables from Lumen's environment are removed.
- Limits: 64 KiB file, 16 events, 8 commands per event, 512 characters per command.
- `LUMEN_NOTIFY_CMD` names an additional command that receives the completion payload for turn and agent events.
- Hooks use `/bin/sh -lc` on Unix and `cmd /C` on Windows with the workspace as working directory.

## Gate hooks

The last three events are policy, not notifications. They run under the same trust as every other hook, and they fail closed. Of these, a format-2 plugin can take `on_pre_tool_use`, and only to refuse a call: see [Plugins](plugins.md#hooks).

```json
{
  "on_pre_tool_use": [
    { "command": "./scripts/deny-deploy.sh", "tools": ["run_command"] }
  ],
  "on_post_tool_use": [
    { "command": "cargo fmt --check", "tools": ["write_file", "edit", "apply_patch"] }
  ],
  "on_stop": [
    { "command": "cargo test", "timeoutSeconds": 900, "retries": 2 }
  ]
}
```

Each command receives JSON on stdin: `event`, `cwd`, `agent` (`lumen` or the provider id), `subagent`, and for tool events `tool` and `arguments` (`on_post_tool_use` also gets `result` and `failed`).

`arguments` is the tool's own argument object for the built-in agent and Claude Code. For Codex and ACP agents it holds `path`, `paths`, `command`, `detail` (the line on the approval card) and `raw` (what the agent sent).

Write path rules against `arguments.path`. For every agent it names the file as it is on disk: symlinks, `..` and letter case resolved, relative to the workspace with `/` separators when inside it. When the agent wrote the path differently, its spelling is kept in `requested_path` (`file_path` stays as it was). A call that writes several files, such as a patch, runs the pre-tool hooks once per file; post-tool hooks run once.

| Event | Exit 0 | Exit 2 | Any other exit, a timeout or a crash |
| --- | --- | --- | --- |
| `on_pre_tool_use` | Allowed, unless it printed a decision | Denied; the output is the reason | Denied |
| `on_post_tool_use` | Nothing | The output is reported to the agent | The output is reported to the agent |
| `on_stop` | May finish | Sent back with the output | Sent back with the output |

A command may print `{"decision": "allow" | "ask" | "deny", "reason": "…"}` (Claude Code's `hookSpecificOutput.permissionDecision` form is read too). Deny wins over ask, and ask over allow. The administrator policy is checked first and a hook cannot loosen it. `ask` is answered by a person in every mode: `auto` approvals, full access, saved commands and unattended runs do not answer it, and without anyone to ask the call is denied. A decision is read also after other output, such as a line your shell profile prints. Output that names a decision and cannot be read, or a pre-tool hook that prints more than 4 KiB without a readable decision, counts as a denial.

A turn that still fails its `on_stop` check after `retries` attempts ends with an error. `on_stop` is skipped in Plan mode.

Once gates were trusted, a hook file that changes, is removed or becomes invalid refuses every tool call until you review it (`/hooks trust`) or withdraw trust (`/hooks untrust`, or `lumen worktree trust --repo <path> --hooks --untrust`). The refusal names the folder. The turn keeps the gates it started with, and a pre-tool script that is rewritten during the turn refuses its calls. The command-line trust review lists `on_*` keys that no event answers to, such as a misspelt one.

While the [command sandbox](agent-chat.md#command-sandbox) is on, gate hooks run confined like agent commands: they write only to the workspace and temporary folders, cannot read credential folders, and at **No network** have no network. A hook that cannot be confined does not run and counts as failed, so on a system without a sandbox the gates refuse. A check that needs more, such as one that writes to a build cache in your home folder, opts out on its own entry:

```json
{ "on_stop": [{ "command": "cargo test", "timeoutSeconds": 900, "sandbox": false }] }
```

The opt-out is part of the file you trust, and the trust review lists every command that has one. With the sandbox off, gate hooks run with your full access. The notification and worktree hooks above are not gates and are not confined.

A linked worktree without trust of its own takes over the main checkout's `on_pre_tool_use` gates, run in the main checkout; trust the worktree to run its `on_post_tool_use` and `on_stop` checks there.

[Plugins that judge tool calls](plugins.md#hooks) are asked after the gates. A plugin that is not there to answer, for whatever reason, refuses the call whatever its `onError` says. `"onError": "pass"` covers one case only: an unchanged plugin that answered in time with something that is no answer.

### Protected files

A tool call may not change these on its own: the hook and MCP files (`.lumen/hooks.json`, `.lumen/mcp.json`, `.claude/settings.json`, `.claude/settings.local.json`), the workspace scripts the gate commands run, and the data directory's `approval-rules.json`, `workspace-trust.json`, `content-pins.json`, `tool-oauth-hosts.json`, `plugin-consent.json` and its copy `plugin-consent.backup.json`, `plugin-state.json`, `plugins/dev-paths.json`, `hook-gates.json` and its copy `hook-gates.backup.json`. So are all files of a plugin that [judges tool calls](plugins.md#hooks), new ones in its folder and the folder itself; what cannot be read back counts as changed. When both gate memory files are damaged, every folder stays refused until you delete them and trust your hook files again. An "always allow" that Claude Code saves in the project settings at your request is not asked about a second time. When a call changes one, Lumen asks you whether to keep the change, in every mode. Without your approval the file is put back and the replaced content is kept in `<data dir>/reverted/`, with a secret you typed for the turn masked. A process a command leaves running outside its process group is not watched. When a folder on the way to a protected file was replaced by a link, Lumen writes nothing there: the question names the link and says that denying cannot undo it, and you have to put the folder back yourself. It keeps up to 1,000 files and 256 MiB of what a refusal takes away; the question and the note say how many files it cannot keep.

For a file edit, only the files the edit names are looked at. A command, a tool server or an agent CLI turn can write anything, so every protected file that changed while it ran is put to you, including one you changed yourself in another program meanwhile: allow it then. What you change in Lumen itself (a save in the editor, an approval) is not counted, and is what the file goes back to. An approval you give after the call already changed the file goes with that change: give it again. A file that another program changes again while the question is open is left as it is.

### Which agents the gates reach

| Agent | `on_pre_tool_use` | `on_post_tool_use` | `on_stop` | Protected files |
| --- | --- | --- | --- | --- |
| Built-in agent and its subagents (also bots, CLI and unattended runs) | Every call | Yes | Yes | After each call |
| Claude Code chats | Every call, through its hook protocol | Yes | Main turn only, not its subagents | After the turn |
| Codex chats | Every command and patch, and the tool-server calls Codex asks about | Yes, sent back when the turn would end | Yes, as a new prompt | After the turn |
| ACP chats | The calls the agent asks permission for, and the file writes and terminals it runs through Lumen | Yes, sent back when the turn would end | Yes, as a new prompt | After the turn |
| Claude Code, Gemini CLI, Droid, Qwen Code, Kimi and Copilot CLI in Lumen's terminals | Yes, with the status hooks on | No | No | No |
| Other agent CLIs in a terminal, Codex included | No: their hook cannot block or its reply format is unverified | No | No | No |

Every file a call touches is judged by the rules of the working directory and of each task folder that holds the file.

Calls to the MCP servers Lumen hands to Claude Code, Codex and ACP agents also pass through [`lumen mcp proxy`](#mcp-servers-for-claude-code-codex-and-acp-agents), which runs the gates on every one of them.

While a workspace has pre-tool gates, Lumen keeps Codex and ACP agents asking:

- Codex runs with the approval policy `untrusted`, as it does under **Ask first** and **Edit freely** without gates. Its `on-request` policy runs sandboxed commands and edits inside the workspace without asking, and asks nothing in full access. Under **Ask first** you therefore get a card for each command and patch; **Edit freely** and **Run without asking** answer what they normally answer; full access answers after the gates. Commands your own Codex exec-policy rules allow are not asked about. Codex before 0.149 also runs commands it considers safe, such as `cat` and `rg`, without asking; Lumen says so at the start of the turn. Codex 0.149 retired `untrusted` in its configuration files; the app server, which Lumen uses, still accepts it. If it refuses the policy, the turn does not start.
- An ACP agent is switched out of a bypass or auto-approving mode and started without its full-access flag. What an agent runs without asking, in any mode, no pre-tool gate sees: Lumen reports such a call after it ran, returns an agent that leaves the asking mode, and asks you about an edit that names no file.

Tool names differ per agent; `tools` patterns written for the built-in names also match the other agents' names for the same actions (`Bash`, `Write`, `Edit`, `Execute`, `run_shell_command`, and so on).

### Gates in terminal agents

Turning on agent status hooks also installs a blocking hook for the six agents above. It calls `lumen hook gate --agent <id>`, which reads the trusted `.lumen/hooks.json` files, so it works while the app is closed. The rules of the folder the agent stands in, of every folder above it, of Claude Code's project folder and of every folder above a named file all apply; a nested repository or hook file does not replace them. It acts only inside Lumen's terminal panes; `lumen hook everywhere on` applies it in any terminal. Gemini CLI and Kimi hooks cannot ask you, so there an `ask` refuses the call.

A gate that fails blocks the call, a payload that names no tool is refused, and the gates refuse after 570 seconds, before the agent's own limit. Claude Code entries also set `onFailure: "block"` (2.1.295 or later). Removing Lumen blocks nothing. A project's `.claude/settings.json` with `disableAllHooks: true` turns the terminal gate off.

Installing merges into the config as it is now, keeps the pre-Lumen text beside Lumen's install records, and refuses a file that cannot be read or parsed. Uninstalling removes only Lumen's entries. `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `COPILOT_HOME`, `KIMI_CODE_HOME`, `QWEN_HOME` and `GEMINI_CLI_HOME` are followed when the app itself was started with them.

## MCP servers

Lumen discovers MCP configuration in this order:

1. `<workspace>/.lumen/mcp.json` (requires workspace trust)
2. `<workspace>/mcp.json` (requires workspace trust)
3. `<data dir>/mcp.json` (user configuration, no workspace trust required)

### Configuration shape

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/workspace"],
      "env": { "TOKEN": "value" }
    },
    "remote-docs": {
      "url": "https://mcp.internal/mcp",
      "headers": { "Authorization": "Bearer token" }
    }
  }
}
```

- Stdio servers use `command`, optional `args` (up to 64) and `env` (up to 64 entries). Environment is an allow-list: `HOME`, `LOGNAME`, `PATH`, `SHELL`, `TERM`, `USER`, `LANG`, `LC_ALL`, `TMPDIR`, `TZ`, and `LC_*` inherit; configured `env` adds or overrides values. Lumen's API keys are not inherited.
- Streamable HTTP servers use `url` with optional `headers`.
- A server that answers `401` and offers OAuth gets a browser sign-in (PKCE, discovery from `WWW-Authenticate` or the well-known addresses). Lumen refuses a redirect whose `iss` is not the authorization server it started with (RFC 9207), and drops a stored sign-in once the server names another authorization server.
- The loader accepts up to 16 servers and 128 entries per file; a bare server map without `mcpServers` is also read.
- In Settings, disabled servers move from `mcpServers` to `disabledMcpServers`.
- Workspace files stay off until `/mcp trust` grants a content-hash-bound trust; `/mcp untrust` withdraws it. `/mcp` prints a configuration summary.

### Transport and tool exposure

- Lumen speaks protocol revisions 2026-07-28, 2025-06-18, 2025-03-26 and 2024-11-05. It asks a server `server/discover` first; a server that does not understand it gets the `initialize` handshake. It does not speak 2025-11-25 (a client must be able to resume an event stream the server drops). A server that only speaks a revision Lumen does not know is reported and not used.
- Stdio uses newline-delimited JSON messages. A legacy `Content-Length` framed server is still read, and so are batched replies (2025-03-26).
- Streamable HTTP follows `application/json` and `text/event-stream` responses. Older revisions use `Mcp-Session-Id`; 2026-07-28 requests carry `Mcp-Method`, `Mcp-Name` and the `Mcp-Param-*` headers a tool declares. A tool with an invalid header declaration is not offered.
- Tool lists refresh on `notifications/tools/list_changed` (older revisions) or once their `ttlMs` has passed (2026-07-28; Lumen does not open `subscriptions/listen`). Requests have bounded timeouts, and crashes restart with exponential backoff.
- Tools are exposed as `mcp__<server>__<tool>` and follow the permission: refused under **Plan only**, asked about under **Ask first** and **Edit freely**.
- If two tools would get the same name (servers `my server` and `my_server`, say), neither gets the plain name. Each is offered with a short suffix, and a call to the plain name is refused with the list of choices. Administrator rules apply to both the plain and the suffixed name.
- Malformed entries report warnings without aborting a turn.

### Input requests and tasks (2026-07-28)

A server may answer a tool call by asking for something, or by turning it into a task.

- **Input requests** become cards that wait in the attention queue: a form is a question card, and a link is a step for you to do, with the host shown. Lumen never opens the link itself. Only a person can answer: approval modes, saved rules and unattended hooks do not. Lumen does not offer sampling or roots, and refuses a server that asks for them.
- **Tasks** (the `io.modelcontextprotocol/tasks` extension) are polled until they end. What the task says appears in the status line, a task that needs input raises the same card, and **Stop** sends `tasks/cancel`. A turn waits at most one hour. Lumen does not keep task ids across restarts.

### Changed tool definitions

A server writes its own tool descriptions, and the model follows them. Lumen therefore keeps a hash of each tool's name, description and input schema, per server, in `<data dir>/mcp-tools.json`.

- The first time Lumen sees a tool it approves it, so existing setups keep working. A tool a server adds later is approved the same way.
- If an approved tool's definition changes, Lumen stops offering that tool and shows a warning in the chat.
- **Settings → MCP servers → Changed tools** shows what changed, with hidden characters written out. **Approve** turns the tool back on from the next turn.
- A server is recognised by its name, command, arguments and URL (and by the folder, for relative paths). If you change any of them, its tools count as new.
- A damaged `mcp-tools.json` switches MCP tools off and says so. Delete the file to approve the current tools again.

This covers Lumen's own agent (including direct Anthropic and Gemini models), and the servers from Lumen's configuration that Claude Code, Codex and ACP agents use through the proxy below.

### MCP servers for Claude Code, Codex and ACP agents

The servers Lumen knows (its `mcp.json`, trusted workspace files and plugins) are offered to these agents too. The agent does not get the server itself. It gets `lumen mcp proxy --server <name> --root <workspace>` under the same name, so tool names stay `mcp__<server>__<tool>` and your rules in the agent still match. The server's URL, headers and sign-in token stay in the proxy and are never written into the agent's configuration.

The proxy passes every message both ways: resources, prompts, completion, logging, progress, cancellation, list changes, questions and sampling requests from the server, pictures and audio. It steps in at two places:

- **Listing tools**: a tool whose pinned definition changed, or that your administrator denies, is left out. A description longer than what is pinned (1,024 characters) is cut to that length.
- **Calling a tool**: the administrator policy and the pre-tool gates run first. A refusal is a tool result marked as an error, with the reason, and the server never sees the call. The post-tool checks add their report to the result. A configured secret that comes back in a result is masked.

The proxy cannot ask you, so where it judges a gate, `ask` refuses the call. It leaves to the chat what the chat does, so that a call you approved on a card is not refused afterwards. The administrator policy and tool pins always apply in the proxy.

| Agent, in Build and Full | What the chat does for an MCP call | What the proxy adds |
| --- | --- | --- |
| Claude Code | All gates, through its hook protocol | Nothing from the gates |
| Codex, with pre-tool gates | Asks about every call of Lumen's servers (their `default_tools_approval_mode` is `prompt`); runs the post-tool checks | A pre-tool `deny` |
| Codex, without pre-tool gates | Post-tool checks | Pre-tool gates |
| ACP agents | Only the calls the agent chooses to ask permission for | All gates |

Limits:

- An ACP agent may show you a card for a call and the proxy still refuse it, because a gate answers `ask`.
- A Codex version that ignores `default_tools_approval_mode` does not ask about every call. A gate's `deny` still holds, but its `ask` is then not put to you.
- A Claude Code version that does not call hooks gets the pre-tool gates only on the calls it asks about.
- A server the proxy cannot find from the workspace (for instance from a plugin that the folder does not load) is handed to the agent directly: no pins, no gates from the proxy and no Lumen sign-in. Lumen writes a warning line for the turn.
- Post-tool checks and masking do not apply to results fetched through MCP tasks.
- Over HTTP, a dropped server event stream is not opened again.

Servers in the agent's own configuration files do not go through the proxy. To hand Lumen's servers over directly again, without any of the checks above, add `"mcp_proxy_external": false` beside `"mcpServers"` in `<data dir>/mcp.json`.

Settings also shows, under each server, how many tools it offers, the estimated tokens their definitions add to a request, and when one was last called. These figures appear after the server has been listed once. An `npx` or `uvx` command whose package has no exact version is flagged, because it can run different code on each start.

### Loading tools on demand

When the MCP tool definitions are estimated above 8,000 tokens, Lumen does not send them all. It sends one `tool_search` tool, whose description lists the tool names. The agent calls it with names or keywords, and the matching tools are sent from the next request on. Built-in tools are always sent. Turn this off with **Load tools on demand** in the same pane.

The provider's prompt cache matches a request from its start, and tools sit near the start. Lumen keeps their order fixed: built-in tools, `tool_search`, then loaded tools in the order they were loaded. Loaded tools stay loaded for the conversation while Lumen runs. The cache is missed once when:

- a tool is loaded;
- a server adds, removes or changes a tool, or a changed tool is switched off or approved;
- the setting is changed, or the definitions cross the threshold;
- Lumen is restarted, because loaded tools are then forgotten.

### Signing in

An HTTP server that answers without credentials with `401` shows **Needs sign-in** in Settings → MCP servers when it offers the MCP authorization flow (RFC 9728/8414 discovery, a client ID metadata document or dynamic client registration, PKCE; an authorization server that does not list S256 is refused, and so is metadata that names another server or that sends Lumen to a private or local address from a server that is not local), and **Needs a key** when it only takes a header. **Sign in** opens your browser. When the sign-in uses addresses that are not the server's own, Lumen first lists them and asks; it remembers the answer until one of them changes ([why](../architecture/security.md#mcp-sign-in)). After the sign-in the token is stored in `<data dir>/tool-oauth.json` (mode 0600), refreshed when due, and used for every agent. Lumen's own loop sends it itself; for Claude Code, Codex and ACP agents `lumen mcp proxy` sends it, so the agent never holds it. **Sign out** or removing the server deletes it.

## Related pages

- [Automations](automations.md)
- [File formats and data layout](../reference/file-formats.md)
- [Security model](../architecture/security.md)
- [Settings](settings.md)
