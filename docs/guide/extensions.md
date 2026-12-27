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
- State lives in `plugin-state.json` in the data directory (`trusted`, `enabled`, `manifest_hash`).
- Only trusted and enabled plugins contribute commands, hooks, and MCP servers.
- Active plugin commands resolve aliases to shell commands. Active plugin hooks run through the same bounded hook runner. Active plugin MCP servers join the MCP tool set with `LUMEN_PLUGIN_DIR` set to the plugin directory.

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
| `on_git_output` | A Git command completes |
| `on_worktree_created` | A new workspace worktree is created |

### Execution rules

- The workspace hook file must be trusted with `/hooks trust`; `/hooks untrust` withdraws trust. `/hooks status` shows pending files and commands.
- Editing the file revokes trust because the grant stores the file hash.
- Commands run synchronously with a per-command timeout: `timeoutSeconds` on an object entry (`{ "command": "…", "timeoutSeconds": 600 }`, 1–3600), else 300 seconds for `on_worktree_created` and 3 seconds for other events. Output cap is 4 KiB per stream, and the JSON payload arrives on stdin.
- Environment variables `LUMEN_EVENT` and `LUMEN_HOOK_EVENT` carry the event name. Secret-looking variables from Lumen's environment are removed.
- Limits: 64 KiB file, 16 events, 8 commands per event, 512 characters per command.
- `LUMEN_NOTIFY_CMD` names an additional command that receives the completion payload for turn and agent events.
- Hooks use `/bin/sh -lc` on Unix and `cmd /C` on Windows with the workspace as working directory.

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
- The loader accepts up to 16 servers and 128 entries per file; a bare server map without `mcpServers` is also read.
- In Settings, disabled servers move from `mcpServers` to `disabledMcpServers`.
- Workspace files stay off until `/mcp trust` grants a content-hash-bound trust; `/mcp untrust` withdraws it. `/mcp` prints a configuration summary.

### Transport and tool exposure

- Stdio uses newline-delimited JSON messages (protocol revisions 2024-11-05, 2025-03-26, 2025-06-18). A legacy `Content-Length` framed server is still read, and so are batched replies (2025-03-26).
- Streamable HTTP follows `Mcp-Session-Id`, `application/json`, and `text/event-stream` responses.
- `initialize` negotiates the revision, `tools/list` refreshes on `notifications/tools/list_changed`, requests have bounded timeouts, and crashes restart with exponential backoff.
- Lumen's client offers 2025-06-18. It does not speak 2025-11-25 (a client must be able to resume an event stream the server drops) or 2026-07-28 (no `initialize` handshake). A server that only speaks a revision Lumen does not know is reported and not used.
- Tools are exposed as `mcp__<server>__<tool>` and route through the Plan and approval policy. Mutating tools require approval outside Full.
- If two tools would get the same name (servers `my server` and `my_server`, say), neither gets the plain name. Each is offered with a short suffix, and a call to the plain name is refused with the list of choices. Administrator rules apply to both the plain and the suffixed name.
- Malformed entries report warnings without aborting a turn.

### Changed tool definitions

A server writes its own tool descriptions, and the model follows them. Lumen therefore keeps a hash of each tool's name, description and input schema, per server, in `<data dir>/mcp-tools.json`.

- The first time Lumen sees a tool it approves it, so existing setups keep working. A tool a server adds later is approved the same way.
- If an approved tool's definition changes, Lumen stops offering that tool and shows a warning in the chat.
- **Settings → MCP servers → Changed tools** shows what changed, with hidden characters written out. **Approve** turns the tool back on from the next turn.
- A server is recognised by its name, command, arguments and URL (and by the folder, for relative paths). If you change any of them, its tools count as new.
- A damaged `mcp-tools.json` switches MCP tools off and says so. Delete the file to approve the current tools again.

This covers Lumen's own agent (including direct Anthropic and Gemini models). Claude Code, Codex and ACP agents connect to MCP servers themselves, so Lumen cannot check what those servers tell them.

Settings also shows, under each server, how many tools it offers, the estimated tokens their definitions add to a request, and when one was last called. These figures appear after the server has been listed once. An `npx` or `uvx` command whose package has no exact version is flagged, because it can run different code on each start.

### Loading tools on demand

When the MCP tool definitions are estimated above 8,000 tokens, Lumen does not send them all. It sends one `tool_search` tool, whose description lists the tool names. The agent calls it with names or keywords, and the matching tools are sent from the next request on. Built-in tools are always sent. Turn this off with **Load tools on demand** in the same pane.

The provider's prompt cache matches a request from its start, and tools sit near the start. Lumen keeps their order fixed: built-in tools, `tool_search`, then loaded tools in the order they were loaded. Loaded tools stay loaded for the conversation while Lumen runs. The cache is missed once when:

- a tool is loaded;
- a server adds, removes or changes a tool, or a changed tool is switched off or approved;
- the setting is changed, or the definitions cross the threshold;
- Lumen is restarted, because loaded tools are then forgotten.

### Signing in

An HTTP server that answers without credentials with `401` shows **Needs sign-in** in Settings → MCP servers when it offers the MCP authorization flow (RFC 9728/8414 discovery, dynamic client registration, PKCE), and **Needs a key** when it only takes a header. **Sign in** opens your browser; the token is stored in `<data dir>/tool-oauth.json` (mode 0600), refreshed when due, and sent by every agent (Lumen's own loop, Claude Code, Codex and ACP agents). **Sign out** or removing the server deletes it.

## Related pages

- [Automations](automations.md)
- [File formats and data layout](../reference/file-formats.md)
- [Security model](../architecture/security.md)
- [Settings](settings.md)
