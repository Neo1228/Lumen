# Remote, serve, and companion

Lumen can run outside the desktop window through three headless modes. All bind to loopback by default and refuse plain HTTP on non-loopback addresses unless explicitly allowed.

| Mode | Command | Purpose |
| --- | --- | --- |
| SSH REPL | `lumen remote` | Headless session over SSH for phones and servers |
| Companion PWA | `lumen companion` | Serve the mobile web app only |
| Headless daemon | `lumen serve` | Run agent turns, queues, automations, and the companion web app |

Run `lumen serve` instead of the desktop app on the same data directory, not beside it. The daemon owns the session store, publishes `companion-state.json`, and stores approval changes.

## SSH REPL: `lumen remote`

```sh
lumen remote --bind 127.0.0.1:2222 --workspace /path/to/repo
lumen remote --show-password
```

- Default bind: `127.0.0.1:2222`.
- A persistent Ed25519 host key (`ssh_host_ed25519_key`) and `authorized_keys` live in the data directory.
- Login accepts `authorized_keys` or the generated password stored in `remote_password`. `LUMEN_REMOTE_PASSWORD` fixes the password; `--show-password` prints the stored generated password once.
- Prefer public-key authentication and keep the listener on loopback with an SSH tunnel or private network.
- The REPL handles `/help`, `/new`, `/sessions`, `/open`, `/diff`, `/git`, `/spawn`, `/agents`, `/approvals`, `/keepawake`, `/approve`, `/deny`, `/stop`, and `/quit`. `/approvals auto` is refused remotely.
- `!cmd` shell lines and any other slash command are refused, never forwarded to the model or shell. Plain text goes to the active session's agent.
- Input lines are capped at 16,000 bytes. Client library: `lumen-remote` (feature `ssh`, enabled by default).

Connect with an SSH client on port 2222 as the local user.

## Companion PWA: `lumen companion`

```sh
lumen companion --bind 127.0.0.1:7341 --workspace /path/to/repo
```

- Default bind: `127.0.0.1:7341`.
- Serves a responsive phone web app with a manifest, service worker, pairing page, state snapshot, transcript, events, replies, approvals, and device management.
- Pairing uses a one-time numeric code shown at startup and in **Settings → Mobile**. The code is valid for 10 minutes and single-use.
- Paired devices receive tokens; revoke them from Settings or the device list. A paired device may unpair itself only.
- Persists device records in `companion.json` and actions in `companion-actions.jsonl`. Approval queue files coordinate with a running desktop or daemon.
- `lumen companion` serves the UI and queue files; run `lumen serve` or the desktop app for agent execution.

## Headless daemon: `lumen serve`

```sh
lumen serve --bind 127.0.0.1:7341 --workspace /path/to/repo --approvals ask
```

- Starts a full `State` with external polling enabled: CLI queue, companion approvals, and scheduled automations.
- Serves the companion web app in front of that state.
- `--approvals ask` (default) lets a paired device answer approvals. `auto` and `deny` are also accepted and stored like `/approvals`.
- Holds `serve.lock` in the data directory. Only one daemon runs per data directory.
- Stop with `Enter` from an interactive terminal or by terminating the process. The session store saves continuously.
- The daemon is a full writer of the data directory and publishes `companion-state.json`. Run it instead of the desktop app.

## Security and HTTPS

- A non-loopback bind requires `--insecure-http`; otherwise startup fails with a refusal message.
- For remote access prefer loopback plus an SSH tunnel, a VPN, or a TLS reverse proxy.
- `--tls-proxy` marks that an HTTPS reverse proxy terminates TLS, so device cookies are marked `Secure`.
- See the companion TLS architecture notes for reverse-proxy placement.
- Device tokens, pairing codes, and approval payloads are never sent over plain HTTP on a network address without explicit opt-in.

## CLI queue

The desktop app and daemon consume `cli-queue.json` from the data directory.

```sh
lumen session send --workspace /path/to/repo "queue this prompt"
lumen file open --workspace /path/to/repo src/main.rs
```

`lumen file open` validates the path stays inside the workspace, reads at most 512 KiB, and queues the file for the running app.

## Related pages

- [CLI reference](../reference/cli.md)
- [Security model](../architecture/security.md)
- [File formats and data layout](../reference/file-formats.md)
- [Documentation index](../README.md)
