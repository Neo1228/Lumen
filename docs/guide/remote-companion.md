# Remote, serve, and companion

Lumen can run outside the desktop window through three headless modes. All bind to loopback by default; a network bind uses HTTPS with a local certificate authority unless plain HTTP is explicitly opted into.

| Mode | Command | Purpose |
| --- | --- | --- |
| SSH REPL / stdio | `lumen remote` | Headless session over SSH for phones and servers, and the JSON line protocol for SSH remote workspaces |
| Companion PWA | `lumen companion` | Serve the mobile web app only |
| Headless daemon | `lumen serve` | Run agent turns, queues, automations, and the companion web app |

Run `lumen serve` instead of the desktop app on the same data directory, not beside it. The daemon owns the session store, publishes `companion-state.json`, and stores approval changes.

## SSH remote workspaces

**Settings → Remote Lumen servers → Connect** opens a real remote session with the user's own `ssh`
client; ssh_config, keys and host key verification stay in charge (Lumen never passes
`StrictHostKeyChecking=no` or replaces the known_hosts file).

- Lumen runs `ssh -T <host> -- lumen remote --stdio` and speaks line-delimited JSON on that
  channel: `hello`, `list_workspaces`, `open_workspace`, `list_dir`, `read_file`, `prompt`,
  `quit`. A saved host may set a user (`user@host`), port, identity file (`-i`) and jump host
  (`-J`). Unset fields are left to `ssh` and `~/.ssh/config`.
- A standard SSH server works when the remote `lumen` is on the PATH. The server built into
  `lumen remote` also works: set port 2222 and put your public key in its `authorized_keys`. It
  runs no shell and forwards no ports, so **Terminal** opens its prompt and **SSH forward** is
  hidden.
- **Import** saves every concrete `Host` alias of `~/.ssh/config`, `Include` files too. Only the
  alias is stored, so later config changes apply. **Edit** changes a saved host.
- Every command shares one OpenSSH ControlMaster socket under `<data dir>/ssh/cm-%C.sock`
  (`ControlMaster=auto`, `ControlPersist=600`), so the remote terminal tab (`ssh -tt`, opened inside
  the selected workspace), the stdio session and a `-L` port forward reuse one login.
- The pane shows the session status, the remote host's workspaces with **Open**, the remote file
  tree with expandable directories and **Reload**, and a **Prompt** row that runs `/new`,
  `/sessions`, `/open`, `/diff`, `/git`, `/spawn`, `/agents`, `/approvals` and `/keepalive` or a
  plain agent turn on the remote headless state (tool approvals are denied there).
- **SSH forward** runs `ssh -N -L 127.0.0.1:<free-local-port>:127.0.0.1:7341` to reach the remote
  companion loopback with **Copy** and **Stop**.
- A dropped session is reconnected once and the request retried; host key failures, changed host
  keys, authentication failures and a missing remote `lumen` each get an actionable message.
  **Reconnect** retries twice, and the sidebar lists hosts with a live or in-progress session.

The same transport is available from a shell:

```sh
ssh -T build.internal -- lumen remote --stdio --workspace /srv/app
```

`lumen remote --stdio` reads one JSON request per line on stdin and writes one reply per line on
stdout; see [CLI reference](../reference/cli.md#remote).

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
- `--stdio [--data-dir DIR] [--workspace DIR]` serves the JSON line protocol on stdin/stdout instead of opening a listener (used by SSH remote workspaces). Ops: `hello`, `list_workspaces`, `open_workspace`, `list_dir`, `read_file`, `prompt`, `quit`; paths outside the active workspace are refused.
- Input lines are capped at 16,000 bytes. Client library: `lumen-remote` (feature `ssh`, enabled by default).

Connect with an SSH client on port 2222 as the local user.

## Companion PWA: `lumen companion`

```sh
lumen companion --bind 127.0.0.1:7341 --workspace /path/to/repo
```

- Default bind: `127.0.0.1:7341`.
- Serves a responsive phone web app with a manifest, service worker, pairing page, state snapshot, transcript, events, replies, approvals, a live terminal mirror with input and a phone-fit viewport lease, and device management.
- **Terminal mirror**: **Fit phone** leases the active terminal's grid (30–240 columns by 6–80 rows) to the phone's measured size and resizes the PTY; **Release** hands control back after the Settings → Mobile **Terminal size after leaving mobile** delay (keep phone size, 1, 5 or 30 minutes), and **Restore desktop** reclaims immediately. Rotation refits a fitted terminal; the card also lists terminal tabs (select, New tab, Close tab) and offers Ctrl+C, Esc, Tab, arrows and copying the visible output.
- Pairing uses a one-time numeric code shown at startup and in **Settings → Mobile**. The code is valid for 10 minutes and single-use.
- Paired devices receive tokens; revoke them from Settings or the device list. A paired device may unpair itself only.
- **Web Push**: a paired phone can turn notifications on from the page, so approvals and finished turns arrive while the page is closed. It needs trusted HTTPS (on iPhone, add the page to the Home Screen first). Messages are end-to-end encrypted to the browser and go only to the browser vendor's push service. Subscriptions are stored in `push-subscriptions.json` and the signing key in `push-vapid.p8`.
- Persists device records in `companion.json` and actions in `companion-actions.jsonl`. Approval queue files coordinate with a running desktop or daemon.
- `lumen companion` serves the UI and queue files; run `lumen serve` or the desktop app for agent execution.
- **Settings → Mobile** starts the same server; choosing **Local network** switches the listener to HTTPS with the local CA. The pane shows the connection security mode, the leaf certificate fingerprint, the CA address and a QR code carrying the pinned fingerprint.
- **Tailscale**: when the `tailscale` CLI is installed and connected, Settings → Mobile shows the MagicDNS name and offers **Serve on tailnet** (`tailscale serve --bg <port>` in front of the loopback listener with Secure cookies) and **Get certificate** / **Remove certificate** (`tailscale cert` into `<data dir>/companion-tailscale/`, served directly on a tailnet-reachable bind). Either flow shows a copyable `https://<magicdns>/pair` address and QR code; phones need no CA profile. See [companion TLS](../architecture/companion-tls.md#tailscale).
- **Local discovery**: while serving, the companion advertises `_lumen._tcp` on the `local` domain with `dns-sd` (macOS) or `avahi-publish-service` (Linux) and TXT records `path=/pair`, `proto=https|http` and, with built-in HTTPS, `fp=<leaf sha256>`. `--no-mdns` turns it off.
- On a network bind the server owns a local CA and leaf under `<data dir>/companion-tls/` (files `0600`): the CA is valid 10 years and stays stable, the leaf is valid 397 days and reissued before expiry or when the host set changes. `GET /api/tls` reports the fingerprints; `GET /tls/ca.pem` serves the CA profile for the phone.

## Headless daemon: `lumen serve`

```sh
lumen serve --bind 127.0.0.1:7341 --workspace /path/to/repo --approvals ask
```

- Starts a full `State` with external polling enabled: CLI queue, companion approvals, and scheduled automations. It also starts the local control endpoint, so the paired PWA terminal mirror and `lumen` CLI can drive the daemon.
- Serves the companion web app in front of that state.
- `--approvals ask` (default) lets a paired device answer approvals. `auto` and `deny` are also accepted and stored like `/approvals`.
- Holds `serve.lock` in the data directory. Only one daemon runs per data directory.
- Stop with `Enter` from an interactive terminal or by terminating the process. The session store saves continuously.
- The daemon is a full writer of the data directory and publishes `companion-state.json`. Run it instead of the desktop app.

## Security and HTTPS

- A non-loopback bind serves HTTPS with a local CA by default (PWA install and service workers need a secure context). Loopback stays plain HTTP.
- `--insecure-http` forces plain HTTP on a network address, prints a warning and leaves cookies without `Secure`; use it only on a network you trust.
- `--tls-proxy` marks that an HTTPS reverse proxy (Caddy, nginx, `tailscale serve`) on loopback terminates TLS, so device cookies are marked `Secure`. A network bind with `--tls-proxy` without `--insecure-http` is refused.
- `--tailscale` requires the CLI and a loopback bind, runs `tailscale serve --bg <port>` and turns on `--tls-proxy`; `--tailscale-cert` fetches a certificate with `tailscale cert` and serves it directly on a tailnet-reachable bind (not loopback, not with `--insecure-http` or `--tls-proxy`). Both print the MagicDNS pairing URL.
- Install the local CA profile on the phone once (`/tls/ca.pem`, or the CA address shown in Settings → Mobile), then scan the pairing QR code. The page verifies the QR fingerprint against `/api/tls` and blocks pairing on a mismatch. See [companion TLS](../architecture/companion-tls.md) for phone install steps and proxy configuration.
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
- [Companion web app over TLS](../architecture/companion-tls.md)
- [Documentation index](../README.md)
