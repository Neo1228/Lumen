# Control endpoint (IPC) reference

The desktop app that holds `desktop.lock` serves a local endpoint; later windows of the same data directory do not. Set `LUMEN_NO_IPC=1` to turn it off.

## Transport

* Unix: `<data dir>/runtime/ipc.sock` (socket 0600 inside a 0700 directory). Paths over 100 bytes use loopback TCP instead.
* Windows and the fallback: `127.0.0.1:<ephemeral port>`; non-loopback peers are dropped.
* `<data dir>/runtime/ipc.json` publishes `{protocol, pid, version, transport, address}`; clients ignore it when the runtime directory is not private or the protocol differs. Request and response lines are bounded to 4 MiB.
* `tokens.list` omits stored hashes and filters expired scoped tokens; the token store caches the master token digest and clears it on rotation.
* Workspace and app methods beyond the original set: `fs.read`/`fs.list`/`fs.write`/`fs.search` (paths are confined to the current workspace), `git.status`/`git.diff`/`git.branches`/`git.log`, `terminal.list`/`terminal.read`/`terminal.send`/`terminal.create`/`terminal.close`/`terminal.selectTab`/`terminal.resize`/`terminal.releaseViewport`/`terminal.restoreViewport`/`terminal.viewport`, `browser.tab_create`/`browser.tab_close`/`browser.tab_switch`/`browser.back`/`browser.forward`/`browser.reload`, `settings.get`, `telemetry.status`/`telemetry.opt_in`/`telemetry.opt_out`/`telemetry.flush`, `update.status`/`update.check`/`update.download`/`update.install`, `notifications.status`/`notifications.test`/`notifications.play_sound`/`notifications.clear`, `diagnostics.memory`, `window.list`/`window.focus`, `automations.list`/`automations.run`, `bots.list`, and `app.badge`/`app.set_badge`. Prompts and notes are capped at 20,000 characters and `open.file` requires an existing regular file.
* `git.*` and `diagnostics.memory` calls run on a worker, so a slow repository or `ps` does not hold the window; replies on other connections can arrive first.
* One JSON document per line (at most 1 MiB), UTF-8, request and response in order per connection; idle connections close after 120 s.

## Messages

```json
{"id": 1, "method": "status", "params": {}, "token": "<64 hex>"}
{"id": 1, "ok": true, "result": {"version": "0.1.0"}}
{"id": 1, "ok": false, "error": {"code": "forbidden", "message": "this token lacks the prompt capability"}}
```

Error codes: `parse_error`, `unauthorized`, `forbidden`, `unknown_method`, `invalid_params`, `not_found`, `busy`, `unavailable`, `io`, `not_implemented`.

## Capabilities and methods

`read`, `open`, `prompt`, `approve`, `workspaces`, `notes`, `browser`, `orchestrate`, `admin`. `admin` does not imply the others.

| Method | Capability | Params |
| --- | --- | --- |
| `hello`, `ping` | any valid token | none |
| `status`, `workspaces.list`, `sessions.list`, `runs.list`, `approvals.list`, `notes.list` | read | none; `status` says in `window` whether this Lumen has a window (`lumen serve` has none) |
| `sessions.read` | read | `id`, `limit` (1 to 200) |
| `open.file` | open | `path`, `line` |
| `open.workspace` | open | `path` |
| `open.link` | open | `url` (a routed `lumen://` link) |
| `open.session` | open | `id` |
| `prompt.send` | prompt | `text`, `workspace`, `session` |
| `approvals.resolve` | approve | `id`, `decision` (`approve` or `deny`), `seen`, `without_viewing` |
| `workspaces.create` | workspaces | `repo`, `branch` |
| `notes.add` | notes | `text` |
| `browser.tabs`, `browser.navigate` | browser | `url` for navigate |
| `orchestration.list`, `orchestration.status`, `orchestration.config` | read | `run` optional (latest run when omitted) |
| `orchestration.start` | orchestrate | `goal`, `repo`, `base`, `plan` object or `plan_text`, `depth` |
| `orchestration.configure` | orchestrate | `config`: full orchestration settings object |
| `orchestration.add_task` | orchestrate | `run`, `spec` object or `id`, `title`, `prompt`, `deps`, `agent`, `gate` |
| `orchestration.send` | orchestrate | `run`, `from`, `to`, `kind`, `subject`, `body`, `task` |
| `orchestration.inbox` | orchestrate | `run`, `agent`, `peek` |
| `orchestration.done` | orchestrate | `run`, `task`, `status` (`ok` or `failed`), `summary` |
| `orchestration.gate` | orchestrate | `run`, `task`, `approved`, `note` |
| `orchestration.tick`, `orchestration.recover`, `orchestration.cancel` | orchestrate | `run`, `task` for cancel |
| `orchestration.retry` | orchestrate | `run`, `task` (a failed or cancelled task) |
| `tokens.issue`, `tokens.list`, `tokens.revoke`, `app.quit` | admin | `label`, `caps`, `ttl_secs` / `id` |

`approvals.list` returns each request with its words, its diff, a `seen` digest, `cut` when it cannot be sent whole, and `unseen`: the files whose content cannot be shown (binary, over 8 MiB, unreadable, or a change the agent did not describe). `approvals.resolve` with `decision: "approve"` follows these rules, and answers `unread` otherwise:

- a long request needs `seen`, the digest from `approvals.list`;
- a request with `unseen` files needs `seen` and `without_viewing: true`;
- a `cut` request can only be denied.

Denying needs neither field.

The orchestration methods drive the engine inside the running app (`lumen orchestrate …` calls them when the app is up, and the app's own worker results stay on its engine). `orchestration.start` returns the new run, `status`/`done`/`gate`/`cancel` return the run, `tick` returns `{run, dispatched, finished}`, `recover` returns `{run, requeued}`, `list` returns `{runs}`, and `inbox` returns `{messages}`.

## Tokens

The master token (`runtime/token`, 0600) holds every capability. Scoped tokens are issued with a label, a capability list and an optional lifetime; only their SHA-256 is stored (`runtime/tokens.json`, 0600), comparisons are constant-time, and the secret is shown once. Clients read `LUMEN_IPC_TOKEN` first, then the master token file.
