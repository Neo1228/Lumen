# Remote, serve, and companion

Lumen can run outside the desktop window through three headless modes. All bind to loopback by default; a network bind uses HTTPS with a local certificate authority unless plain HTTP is explicitly opted into.

| Mode | Command | Purpose |
| --- | --- | --- |
| SSH REPL / stdio | `lumen remote` | Headless session over SSH for phones and servers, and the JSON line protocol for SSH remote workspaces |
| Companion PWA | `lumen companion` | Serve the mobile web app only |
| Headless daemon | `lumen serve` | Run agent turns, queues, automations, and the companion web app |

Run `lumen serve` instead of the desktop app on the same data directory, not beside it. The daemon owns the session store, publishes `companion-state.json`, and stores approval changes.

## SSH remote workspaces

**Settings → SSH hosts → Connect** opens a real remote session with the user's own `ssh`
client; ssh_config, keys and host key verification stay in charge (Lumen never passes
`StrictHostKeyChecking=no` or replaces the known_hosts file). Saved hosts also have a row under
**Remote hosts** in the sidebar, with **Connect**, **New session**, **Search**, **Changes**,
**Terminal** and **Files**. Hosts that were connected when Lumen closed are connected again at the
next launch.

- Lumen runs `ssh -T <host> -- lumen remote --stdio` and speaks line-delimited JSON on that
  channel. A saved host may set a user (`user@host`), port, identity file (`-i`) and jump host
  (`-J`). Unset fields are left to `ssh` and `~/.ssh/config`.
- When `ssh` needs a passphrase, a password or a yes/no on a new host key, the window asks. The
  answer goes to `ssh` over a loopback socket and is not stored. An `SSH_ASKPASS` you set yourself
  takes precedence.
- A standard SSH server works when `lumen` is installed on it. It is found on the PATH, then in
  `~/.cargo/bin`, `~/.local/bin`, `/usr/local/bin` and `/opt/homebrew/bin`. The server built into
  `lumen remote` also works: set port 2222 and put your public key in its `authorized_keys`. It
  runs no shell and forwards no ports, so **Terminal** opens its prompt and **SSH forward** is
  hidden.
- **Import** saves every concrete `Host` alias of `~/.ssh/config`, `Include` files too. Only the
  alias is stored, so later config changes apply. **Edit** changes a saved host.
- Every command shares one OpenSSH ControlMaster socket under `<data dir>/ssh/cm-%C.sock`
  (`ControlMaster=auto`, `ControlPersist=600`), so the remote terminal tab (`ssh -tt`, opened inside
  the selected workspace), the stdio session and a `-L` port forward reuse one login.
- The pane shows the session status and the host's folders with **Open**. The open folder is the
  one that new chats, terminals, **Changes** and **Files** act on.
- **SSH forward** runs `ssh -N -L 127.0.0.1:<free-local-port>:127.0.0.1:7341` to reach the remote
  companion loopback with **Copy** and **Stop**.
- A dropped session is reconnected once and the request retried; host key failures, changed host
  keys, authentication failures and a missing remote `lumen` each get an actionable message.

### Chats on a host

**New session** opens a session that is bound to the host and its open folder. The footer under the
composer names the host. Messages run as agent turns on that machine, with its providers, and
stream into the chat like local ones.

- Tool calls that need permission show the usual approval card here. The local approval setting
  applies: Ask, Auto or Deny. Questions and plans from the host's agent show as cards here in
  every mode, and typed answers go back to the agent.
- The composer's model button lists the models of the host, with their effort levels. The choice
  belongs to that chat; **Host model** leaves it to the host.
- The permission beside the message box holds here too, but never beyond the one stored on the
  host: under a host that stores **Ask first**, **Full access** still asks.
- What a turn spends on the host counts here too: Stats, the chat's spending pause and the chat's
  [evidence ledger](evidence-and-costs.md). The ledger also lists the files the host's agent
  reported changing, with line counts; their contents stay on the host, and no checkpoint of a
  folder on this computer is made. A host running an older Lumen sends none of this.
- After a turn that changed files, the chat says so. Send `/rewind files` to put the files of the
  chat's latest changing turn back, on the host, which backs up the current ones first.
- **Stop** ends the turn on the host. A turn has no time limit.
- A turn keeps running on the host when the connection drops, when you disconnect, or when Lumen
  quits. Connect again and the chat shows the rest of it. An approval that nobody answers for five
  minutes is denied. If the host process itself dies, the chat says that the turn did not finish.
- `/diff` and `/git` show the host's repository. `!` shell lines are refused, so nothing runs on
  this computer by mistake; use the host's terminal. Attached images are copied to the host.

### Files, changes, ports and drops

- **Files** in the sidebar lists the folder's tree. A file opens in the editor, with the host named
  in the header. Saving writes it to the host. If the file changed there since you opened it,
  nothing is overwritten: open it again, or save once more to overwrite. Files over 2 MiB open
  truncated and cannot be saved.
- **Search** finds files by name or lines by content (match case, whole word and regular expressions
  included) on the host; a result opens in the editor at its line. Credential files are not
  searched by content.
- **Changes** opens the host's source control: stage and unstage files, commit, switch or create
  a branch. **View diff** shows `git status` and the diff in the host's chat when it is open, else
  in the editor. In a remote chat, `/diff` does the same.
- **Worktrees** (a tab of the same dialog) lists the repository's worktrees, opens one as the
  host's folder, and creates one on a new branch next to the repository or in the host's
  **Workspace folder** setting. Repository setup scripts are not run.
- The **Ports** panel lists ports listening on connected hosts. **Forward** maps one to a free
  local port. Forwards are saved and start again when the host connects.
- A `localhost` link from a host's terminal or chat opens through a forward to that host. Links
  from this computer are not rewritten.
- Pasting an image or dropping a file into a host's terminal copies it to `~/.lumen/drops/` there
  and types that path.

### Terminals that stay

A shell opened with **Terminal** runs in a `tmux` session on the host (on its own `tmux -L lumen`
server, apart from yours) when `tmux` is installed. It keeps running when Lumen quits or the
connection drops; **Restart** on the tab, or a new **Terminal** after relaunch, joins it again.
Closing the tab ends it. Without `tmux`, the shell ends with the connection. On macOS and Linux
the local terminal daemon also keeps the `ssh` connection itself across a restart of the app.

### Test and install

**Test connection** (in **Settings → SSH hosts**, or the wrench on a failed host in the sidebar)
reports whether `ssh` logs in, and whether the host has `lumen`, `tmux` and `git`. When `lumen`
is missing, **Install lumen** runs a script in a terminal on the host: it downloads the release
matching this app, verifies its SHA-256 and installs to `~/.local/bin`, or builds with `cargo`
where no release fits (Linux on Arm, for example). **Copy script** gives you the script to run
yourself.

The same transport is available from a shell:

```sh
ssh -T build.internal -- lumen remote --stdio --workspace /srv/app
```

`lumen remote --stdio` reads one JSON request per line on stdin and writes one reply per line on
stdout; see [CLI reference](../reference/cli.md#remote). Its requests are `hello`,
`list_workspaces`, `open_workspace`, `list_dir`, `read_file`, `write_file`, `git_status`,
`git_diff`, `ports`, `prompt`, `approve`, `deny`, `stop`, `turns`, `attach` and `quit`. A `prompt`
with `"stream": true` also writes event lines (`started`, `thought`, `delta`, `tool`, `approval`)
before its reply; tools are refused unless the request sets `"approvals": true`. Each turn is
logged under `<data dir>/remote-turns/` for a day, so `attach` can replay it. An `approve` for a
change with files that cannot be shown needs `"without_viewing": true`.

## SSH REPL: `lumen remote`

```sh
lumen remote --bind 127.0.0.1:2222 --workspace /path/to/repo
lumen remote --show-password
```

- Default bind: `127.0.0.1:2222`.
- A persistent Ed25519 host key (`ssh_host_ed25519_key`) and `authorized_keys` live in the data directory.
- Login accepts `authorized_keys` or the generated password stored in `remote_password`. `LUMEN_REMOTE_PASSWORD` fixes the password; `--show-password` prints the stored generated password once.
- Prefer public-key authentication and keep the listener on loopback with an SSH tunnel or private network.
- The REPL handles `/help`, `/new`, `/sessions`, `/open`, `/diff`, `/git`, `/spawn`, `/agents`, `/permission`, `/approvals`, `/keepawake`, `/approve`, `/deny`, `/stop`, and `/quit`. A remote session can only make the permission stricter than the one stored on the machine.
- `/approve` answers only a request whose words and diff were printed. A file that cannot be shown (binary, over 8 MiB, or a change the agent did not describe) is listed instead, and allowing it takes `/approve unseen`. A request that cannot be printed in full can only be denied.
- `!cmd` shell lines and any other slash command are refused, never forwarded to the model or shell. Plain text goes to the active session's agent.
- `--stdio [--data-dir DIR] [--workspace DIR]` serves the JSON line protocol on stdin/stdout instead of opening a listener (used by SSH remote workspaces). Its requests are listed above; file paths outside the active workspace are refused.
- REPL input lines are capped at 16,000 bytes (8 MiB for the JSON protocol). Client library: `lumen-remote` (feature `ssh`, enabled by default).

Connect with an SSH client on port 2222 as the local user.

## Companion PWA: `lumen companion`

```sh
lumen companion --bind 127.0.0.1:7341 --workspace /path/to/repo
```

- Default bind: `127.0.0.1:7341`.
- Serves a responsive phone web app with a manifest, service worker, pairing page, state snapshot, transcript, events, replies, approvals, changed files, a live terminal mirror with input and a phone-fit viewport lease, and device management. The pages follow the phone's language (the 11 languages Lumen ships) and its light or dark setting.
- **Secrets and steps**: a paired phone answers the agent's [secret and step cards](agent-chat.md#secrets-and-steps-by-hand). A typed secret is accepted only over HTTPS, behind a declared TLS proxy or on a loopback listener, is handed to the desktop in memory and never written to the approvals queue. It reaches the agent only when the page is served by the process that runs it (the desktop app or `lumen serve`); otherwise the phone says to enter it on the computer.
- **Sessions first**: the page opens on pending approvals and the session list. Tapping a session follows its transcript (Markdown is rendered) without moving the computer; **Show on computer** switches the desktop to it. **New task** starts a session in the workspace open on the computer or a recent one.
- **Replies and new tasks** run in the session's own folder (or the chosen one) without switching the desktop workspace or selecting the session. The page says whether the computer delivered the message, queued it behind a running reply, or refused it, and why. Slash commands are not accepted from a phone.
- **Changed files**: the uncommitted files of a workspace with their line counts, and the diff of each. Read only; only workspaces the computer offers can be read. Credential files such as `.env` and private keys show no content, and credential-shaped values are masked, in diffs and tool output.
- **Terminal mirror**: **Fit phone** leases the active terminal's grid (30–240 columns by 6–80 rows) to the phone's measured size and resizes the PTY; **Release** hands control back after the Settings → Mobile **Terminal size after leaving mobile** delay (keep phone size, 1, 5 or 30 minutes), and **Restore desktop** reclaims immediately. Rotation refits a fitted terminal; the card also lists terminal tabs (select, New tab, Close tab) and offers Ctrl+C, Esc, Tab, arrows and copying the visible output.
- **Read all before approving**: **Approve** turns on once the end of the request was on screen. A diff too large for the state is loaded in parts, and the last part returns the `seen` token that the approval must send back. For files that cannot be shown, the button reads **Approve without viewing** with their names, and the request sends `without_viewing: true`. What the phone is not shown at all (such as a change to a credential file) is approved on the computer. Denying is always open.
- **Answered once**: `POST /api/approval` accepts the first answer to a request. A late, repeated or second phone's answer gets `409 Conflict` with `{"error":"already answered","resolved":{"id","allowed","by","at"}}`, where `by` is `local`, `phone`, `remote`, `chat`, `app`, `coordinator`, `timeout` or `cancelled`. `/api/state` lists the answers of the last ten minutes under `resolved`. The desktop keeps them in `approvals.resolved.json`.
- Pairing uses a one-time numeric code shown at startup and in **Settings → Mobile**. The code is valid for 10 minutes, counting sleep, and single-use.
- Paired devices receive tokens that expire 30 days after pairing. A full list (16 devices) drops expired entries, then the least recently used one; `POST /api/pair` names it under `removed`. A phone can unpair itself only (**Unpair this phone**); remove other devices on the computer (Settings, or `lumen pair revoke <id>`).
- `POST /api/approval` for a request the computer no longer lists answers `410 Gone` and queues nothing. A decision that cannot be recorded answers `500` and is taken off the queue again.
- Ten wrong pairing guesses in a minute get 429; a code with 30 wrong guesses is burned. Press **New code** or run `lumen pair new` for another.
- **Web Push**: a paired phone can turn notifications on from the page, so approvals and finished turns arrive while the page is closed. Tapping one opens its session. It needs trusted HTTPS (on iPhone, add the page to the Home Screen first). Messages are end-to-end encrypted to the browser and go only to the browser vendor's push service. Subscriptions are stored in `push-subscriptions.json` and the signing key in `push-vapid.p8`. A damaged key is replaced, the old subscriptions are dropped and each app subscribes again when opened.
- Persists device records in `companion.json` and actions in `companion-actions.jsonl`. Approval queue files coordinate with a running desktop or daemon.
- `lumen companion` serves the UI and queue files; run `lumen serve` or the desktop app for agent execution.
- **Settings → Mobile → Generate QR code** starts the same server. A phone cannot reach a server that listens on this computer only, so the first press asks to **Allow this Wi-Fi**, which switches the listener to HTTPS with the local CA. No QR code is shown for an address only this computer can open. The pane shows the connection security mode, the leaf certificate fingerprint, the CA address and a QR code carrying the pinned fingerprint.
- A server started from the desktop is started again, with the same network choice, the next time Lumen opens, until you press **Stop**. **Machine name** is what phones and network discovery show.
- Companion share links are only made for an address another device can reach (the local network, Tailscale, or an address you set); otherwise Lumen says why.
- **Tailscale**: when the `tailscale` CLI is installed and connected, Settings → Mobile shows the MagicDNS name and offers **Serve on tailnet** (`tailscale serve --bg <port>` in front of the loopback listener with Secure cookies) and **Get certificate** / **Remove certificate** (`tailscale cert` into `<data dir>/companion-tailscale/`, served directly on a tailnet-reachable bind). Either flow shows a copyable `https://<magicdns>/pair` address and QR code; phones need no CA profile. Through Serve only this computer's Tailscale account is answered unless you choose the whole tailnet. A certificate served from those files is [renewed while Lumen runs](tailscale.md#certificate-renewal). See [Tailscale](tailscale.md) and [companion TLS](../architecture/companion-tls.md#tailscale).
- **Local discovery**: while serving, the companion advertises `_lumen._tcp` on the `local` domain with `dns-sd` (macOS) or `avahi-publish-service` (Linux) and TXT records `path=/pair`, `proto=https|http` and, with built-in HTTPS, `fp=<leaf sha256>`. `--no-mdns` turns it off.
- On a network bind the server owns a local CA and leaf under `<data dir>/companion-tls/` (files `0600`): the CA is valid 10 years and stays stable, the leaf is valid 397 days and reissued before expiry or when the host set changes. `GET /api/tls` reports the fingerprints; `GET /tls/ca.pem` serves the CA profile for the phone.

## Headless daemon: `lumen serve`

```sh
lumen serve --bind 127.0.0.1:7341 --workspace /path/to/repo --permission ask
# from a phone on your tailnet: add --tailscale and scan the printed QR code
# later, pair another phone: lumen pair new   |   lumen pair devices / lumen pair revoke <id>
```

- Starts a full `State` with external polling enabled: CLI queue, companion approvals, and scheduled automations. It also starts the local control endpoint, so the paired PWA terminal mirror and `lumen` CLI can drive the daemon.
- Serves the companion web app in front of that state.
- `--permission ask` lets a paired device answer approvals. The other values are accepted too, and the choice is stored like `/permission`. Without the flag it is **Ask first**, or the stored permission when that is stricter.
- Holds `serve.lock` in the data directory. Only one daemon runs per data directory.
- Stop with `Enter` from an interactive terminal or by terminating the process. The session store saves continuously.
- The daemon is a full writer of the data directory and publishes `companion-state.json`. Run it instead of the desktop app.

## Security and HTTPS

- A non-loopback bind serves HTTPS with a local CA by default (PWA install and service workers need a secure context). Loopback stays plain HTTP.
- `--insecure-http` forces plain HTTP on a network address, prints a warning and leaves cookies without `Secure`; use it only on a network you trust.
- `--tls-proxy` marks that an HTTPS reverse proxy (Caddy, nginx, `tailscale serve`) on loopback terminates TLS, so device cookies are marked `Secure`. A network bind with `--tls-proxy` without `--insecure-http` is refused.
- `--tailscale` requires the CLI and a loopback bind, runs `tailscale serve --bg <port>` and turns on `--tls-proxy`; `--tailscale-cert` fetches a certificate with `tailscale cert` and serves it directly on a tailnet-reachable bind (not loopback, not with `--insecure-http` or `--tls-proxy`). Both print the MagicDNS pairing URL.
- Install the local CA profile on the phone once (`/tls/ca.pem`, or the CA address shown in Settings → Mobile), then scan the pairing QR code, which pairs without typing. The page verifies the QR fingerprint against `/api/tls` and blocks pairing on a mismatch. See [companion TLS](../architecture/companion-tls.md) for phone install steps and proxy configuration.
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
