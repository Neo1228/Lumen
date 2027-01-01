# MCP server mode and the local control endpoint

`lumen mcp serve` lets another agent drive Lumen through the Model Context Protocol. It speaks newline-delimited JSON-RPC 2.0 on stdio (protocol revisions 2025-11-25, 2025-06-18, 2025-03-26 and 2024-11-05 after `initialize`, where the requested supported version is echoed back, and 2026-07-28 without a handshake) and exposes Lumen's own tools. Lines up to 64 MiB are accepted. `initialize` advertises tools, resources and prompts; `resources/list`, `resources/templates/list` and `prompts/list` return empty lists, and `notifications/cancelled` is accepted and ignored while each synchronous request runs. When no app is running the server stays alive as a no-tools server instead of advertising tools that fail at call time. The headless fallback reuses one state handle across calls. Register it in an MCP-capable client as a stdio server whose command is `lumen` with the arguments `mcp serve --caps read,notes`.

## Tools

| Tool | Capability | Does |
| --- | --- | --- |
| `lumen_status` | read | Version, workspace, session counts, update state |
| `lumen_workspaces_list` | read | Windows and projects |
| `lumen_workspace_create` | workspaces | Create a git worktree workspace for `{repo, branch}` |
| `lumen_workspace_open`, `lumen_open_file` | open | Open a folder or a file inside the workspace |
| `lumen_sessions_list`, `lumen_session_read` | read | List sessions and read the newest messages of one |
| `lumen_agent_runs` | read | Runs in flight and queued prompts |
| `lumen_agent_prompt` | prompt | Queue a prompt; the run uses Lumen's own approval policy |
| `lumen_approvals_list` | read | Pending tool requests |
| `lumen_approval_resolve` | approve | Approve or deny one request (destructive hint set) |
| `lumen_notes_list`, `lumen_notes_add` | read, notes | Read and append workspace notes |
| `lumen_browser_tabs`, `lumen_browser_navigate` | browser | Tabs of the connected browser; navigate to http(s) |
| `lumen_orchestration_list`, `lumen_orchestration_status`, `lumen_orchestration_config` | read | List runs, read a run's graph and messages, read orchestration settings |
| `lumen_orchestration_start`, `lumen_orchestration_configure` | orchestrate | Start a run from a goal or plan; replace orchestration settings |
| `lumen_orchestration_add_task`, `lumen_orchestration_send`, `lumen_orchestration_inbox` | orchestrate | Add a task, send a mailbox message, read an agent's inbox |
| `lumen_orchestration_done`, `lumen_orchestration_gate` | orchestrate | Report a task result, approve or reject a review gate |
| `lumen_orchestration_tick`, `lumen_orchestration_recover`, `lumen_orchestration_cancel`, `lumen_orchestration_retry` | orchestrate | Run one scheduler step, requeue interrupted tasks, cancel a run or task, retry an ended task |

Results come back as text plus `structuredContent`. Errors the app reports are tool results with `isError: true`.

### Approving a request

`lumen_approvals_list` returns each pending request with its words, its diff, a `seen` digest and `unseen`, the files whose content cannot be shown. `lumen_approval_resolve` takes `id`, `decision` and two optional fields:

| Field | Meaning |
| --- | --- |
| `seen` | The digest the list returned for this request. A long request, or one with `unseen` files, is approved only with it. |
| `without_viewing` | `true` approves although the `unseen` files cannot be shown. Set it only when the user accepted each of them by name. Needs `seen`. |

A request marked `cut` cannot be shown in full and can only be denied.

## Security model

1. **Default is read-only.** `--caps` defaults to `read`. A tool is listed and callable only when its capability is in `--caps` **and** the token behind the connection holds it. Granting `approve` lets the connected agent approve its own tool requests: only do it for an agent you trust with that.
2. **Capability tokens.** The server authenticates to the app with `LUMEN_IPC_TOKEN` if set, else the owner-only master token in `<data dir>/runtime/token`. Issue a narrower token for an agent: `lumen ipc issue --label reviewer --caps read,notes --ttl 3600`, export it as `LUMEN_IPC_TOKEN` in that agent's server entry, revoke with `lumen ipc revoke <id>`. Only the SHA-256 of scoped tokens is stored. `lumen ipc rotate` replaces the master token.
3. **Private endpoint.** The app listens on a Unix domain socket in `<data dir>/runtime/` (directory 0700, socket 0600) or, where that is not possible (Windows, very long paths), on `127.0.0.1` with an ephemeral port; non-loopback peers are dropped and the metadata file is ignored if the directory is not private. Every request carries a token; three failed attempts close the connection and repeated failures are slowed down.
4. **Validated input.** Tool arguments are checked against the tool's JSON schema (required fields, types, enums, lengths, ranges, no unknown keys) before they leave the server; the app validates again (files must be inside the workspace, directories must exist, URLs must be http(s)).
5. **The app decides.** The server holds no state and touches no file itself. Prompts, file opens and approvals are carried out by the desktop app on its UI thread under its own policies; calls are answered within 15 s or fail as `busy`.
6. **No app, less power.** When the desktop app is not running, only `status`, `sessions.*`, `notes.*` and read-only orchestration methods (`orchestration.list`, `orchestration.status`, `orchestration.config`) fall back to a headless state in the current directory; everything else fails with a clear message. Grant `orchestrate` only to an agent that may start, resolve and cancel runs.
7. **Prompt injection.** A connected agent can be fed hostile text from elsewhere; keep capabilities minimal and prefer short-lived tokens.

## The control endpoint and the CLI

The same endpoint serves the CLI, replacing the polling of `cli-queue.json` (which stays as the fallback when no app is running):

```text
lumen status | workspaces | approvals [approve|deny <id>] | open <path>...
lumen session send <prompt> | file open <path>
lumen ipc status | issue | tokens | revoke <id> | rotate
```

The wire protocol and the method table are in the [IPC reference](../reference/ipc.md).
