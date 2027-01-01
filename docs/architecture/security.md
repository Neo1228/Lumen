# Security model

## Principles

1. Fail closed: an unknown tool runs nothing, the built-in agent refuses a change nobody can approve, and an unreadable administrator policy blocks what it could restrict.
2. Explicit trust: repository files that run programs (hooks, MCP servers, plugins) require a user trust grant bound to the target path and content hash.
3. Private by default: secret files are 0600, the data directory is 0700, and writes are atomic.
4. Loopback by default: the companion server, daemon, and SSH server bind to local loopback unless explicitly opted out.
5. Credentials stay out of logs: API keys and tokens travel only in request headers and never appear in logs or `Debug` output.

## Trust gates

`lumen_common::trust` gates workspace hooks and MCP configuration.

| Target | File | Grant key |
| --- | --- | --- |
| Hooks | `.lumen/hooks.json` | `hooks:<canonical workspace path>` |
| Workspace MCP | `.lumen/mcp.json`, `mcp.json` | `mcp:<canonical workspace path>` |
| Repository settings | `.lumen/repo.json` | `repo-trust.json`, keyed by canonical repository root and file SHA-256 |

- Paths are canonical: symlinks and `..` are resolved. A look-alike path or a symlink to a trusted workspace gets no trust of its own.
- The grant stores the SHA-256 of the file contents. Editing the file (such as a `git pull` that changes a hook) revokes trust and prompts again.
- `read` returns the verified bytes, so parsing uses exactly what was trusted with no check-then-read race.
- Grants live in `<data dir>/workspace-trust.json`, mode 0600, rewritten atomically under a lock. Max 1 MiB, lock wait 3 s, stale lock 20 s.
- Manage with `/hooks trust|untrust` and `/mcp trust|untrust`. Default is `Ask`.
- `.lumen/repo.json` trust is separate: its setup script runs only after the user trusts the exact bytes from **Settings → Repository** or `lumen worktree trust --repo PATH`; edits withdraw the grant. Repository settings grants live in `<data dir>/repo-trust.json` (0600, atomic), keyed by the canonical repository root and bound to the SHA-256 of the file.

### Plugin trust

- `.lumen/plugins/<name>/lumen-plugin.json` or `<data dir>/plugins/<name>/`.
- Fingerprint: manifest SHA-256 plus the rest of the plugin directory, plus the repository path for repository plugins.
- Trust and enabling are separate. Only active plugins contribute command aliases, hooks, and MCP servers.
- The consent for a format-2 plugin that declares `on_pre_tool_use` names that ability. While it stands, a plugin that changed or disappeared refuses every call it would judge; a repository plugin of the same id does not hide it.
- Such a plugin that is not there to answer refuses the call; `onError: pass` covers only an answer that is none. It judges what an agent does through its tool calls. The limit is the user's own account: an unconfined agent in a terminal, a command while the sandbox is off, and any command on Windows without the sandbox helper run with the same rights as Lumen, and can change its files, end or replace its processes, and so get around the plugin.
- Manage with `/plugin trust|enable|disable|reload`.

## Tool approval

| Policy | Behavior |
| --- | --- |
| `ask` (default) | Per-call approval card for mutating tools such as writes and shell execution |
| `auto` | Mutating tools run without asking |
| `deny` | Mutating tools are denied |

- Switch with `/approvals auto|ask|deny`; the default is `ask` and the choice is stored.
- Modes: `Plan` (read and search only), `Build` (workspace tools), `Full` (unrestricted).
- `Stop` denies all pending approval requests.
- `lumen ask` is non-interactive and defaults to `--approvals deny`. `--approvals auto` allows every tool call for that invocation.
- When the sandbox refuses an approved call, the approval is recorded as `Denied` rather than consumed and left `AwaitingApproval` forever.
- Built-in `write_file`/`replace_in_file` perform an `expected_hash` optimistic concurrency check. Shell commands use a scrubbed environment, workspace cwd, 120 s default timeout (600 s maximum), and output caps. `.git` writes are blocked outside `Full`.

Which code decides each call, and the planned consolidation: [tool-call policy](policy.md).

## Command sandbox

`lumen_common::sandbox` confines agent-run shell commands when the user chooses a level; it is off by default. See the [user guide](../guide/agent-chat.md#command-sandbox) for levels and the per-system matrix.

### What holds on each system

| | macOS | Linux with `bwrap` | Windows with `wxc-exec.exe` | No mechanism |
| --- | --- | --- | --- | --- |
| Enforced by | `/usr/bin/sandbox-exec`, a profile that denies by default | bubblewrap namespaces and a system call filter | Microsoft MXC process container | Nothing |
| Files it reads | All of yours but the hidden ones | Same; `/tmp` and `/run` of other programs are not there | Same | A chosen level refuses the command; at Off all of yours |
| Files it writes | Workspace, temporary folders, Lumen's scratch folders, the shared git directory of a linked worktree | Same | Same | As above |
| Closed in writable folders | `.git` itself, and in it `config`, `config.worktree`, `commondir`, `hooks`, and nested repositories in `modules` and `worktrees` cannot be added, moved or reconfigured | Same names; all of `modules` and `worktrees` is read-only but for the workspace's own entry | Same as Linux | Nothing |
| The same for a name that is missing | The profile denies the name | An empty stand-in while the command runs | As Linux | |
| Network at No network | None | None: an empty network namespace | None | |
| A host list | Yes, through a loopback port | Yes, through a port inside the sandbox | No | |
| Unix sockets of other programs | Closed, but for name lookup | Closed: no Unix socket can be made | Not applicable | |
| Processes | Signals only its own | Sees only its own | Ends with the command | Windows: a job object ends what it leaves running, and limits nothing else |
| Hidden | Credential folders and files, Lumen's data folder, secret files of other commands, launcher locks | Same | Same, and the Windows places for them | Nothing |
| Asking for the network | `network: true`, a card only a person answers | Same | Same | |
| Running unasked, asking to leave | Yes, `outside_sandbox: true` | Yes | No | |
| It cannot be set up | The command is refused, and Settings and the card say why | Same | Same | Same |

Plugins that run a program have a [sandbox of their own](../guide/plugins.md#sandbox-for-command-plugins): only granted folders are readable, and there is no network on macOS and on Linux with `bwrap`; with `unshare` only the network is closed; on Windows there is none, and the consent dialog says so.

What was verified: the macOS and Linux columns by tests that run confined commands (`common/src/sandbox/tests.rs`, `lumen-cli/tests/sandbox_hosts.rs`), which fail rather than skip on the Linux runners when there is no sandbox. The Windows column with the helper follows Microsoft's documentation and **has not run against the real helper**: no runner has it, and Lumen does not fetch it. There it rests on the check below.

### How it is built

- Mechanisms are helper programs, so no `unsafe` code is involved. `bwrap` is taken from system folders only, never `PATH`, and only when this user can change neither the file nor its folder; the same holds for plugins. A level that cannot be enforced refuses the command.
- `sandbox::support` starts a confined command before Lumen says that it can confine one. `Standing` turns that and the setting into the one sentence that Settings and the approval card show.
- The scratch folders (`lumen_common::scratch`) have random names, are made with mode `0700` and never reused when they exist. A command without one does not run. A lock file beside each says that its owner runs; the sweep at the start removes only folders of this user whose lock is free.
- A linked worktree's shared git directory becomes writable only when it links back to the workspace and owns the named `worktrees` entry, so a rewritten `.git` file opens nothing.
- `commondir` in a git directory names another folder that git then takes `config` and `hooks` from, and a `config` can name a program that `git status` starts. It is closed for that reason, and so is moving a prepared folder into `modules` or `worktrees`. `git worktree add` therefore needs to run outside the sandbox.
- Stand-ins (`common/src/sandbox/holds.rs`): bubblewrap and Windows protect files, not names. What is missing is made empty for the time of the command (a folder; for `commondir` a file that says `.`, which to git is the same as none) and removed when the last command that relies on it ends. Git shows none of them. Records lie in `sandbox-holds` of the data folder; after a crash the next command cleans up. A file system that ignores case, and a link in such a place, refuse the command on Linux.
- The system call filter (`seccomp.rs`) refuses every socket family but internet and netlink (`socketpair` works), `io_uring`, key rings, and programs for another processor. It is a sealed memory file that the system's shell opens for `bwrap --seccomp`.
- The host list (`proxy.rs`, `handoff.rs`) opens one way out of a command without network. On macOS the profile allows one loopback port. On Linux Lumen's verified launcher, the first program inside, opens the port in the sandbox's own network and hands the listening socket to Lumen, so no other program can reach the proxy. The proxy resolves a name only after the list allows it, and follows no listed name to a private or loopback address. It has no control interface.
- Windows (`windows.rs`): the helper is used only at `C:\Program Files\MXC\wxc-exec.exe`, when a file cannot be made in its folder with this user's rights, when it is signed by Microsoft, held open so that nobody replaces it, and after a command confined by it was refused a write outside, a write to a protected folder, a hidden file and a loopback connection. One of these going through means no sandbox.
- Variables an ACP agent asks for are set inside the sandbox: on the helper, `LD_PRELOAD` would run the agent's code outside.
- Workspace gate hooks run under the same policy, rooted in the folder they run in, unless their trusted entry says `"sandbox": false`.
- Network access for one command is an explicit approval (`ApprovalContext::network`), and so is running outside the sandbox in the "ask to leave" mode. That mode marks other commands `ApprovalContext::contained`; only the desktop `ask` and `accept edits` hooks approve them unasked, so `deny` policies and other hosts keep their answer.
- One-click approval (`approval_risk::allows_one_click`) reads a small subset of the shell and refuses the rest. It is a reading aid: a plain command still runs whatever the named program does.

### Limits

- Reads outside the credential list are allowed; environment variables given to a command are readable by it. At the Workspace level local TCP services are reachable.
- Running unasked inside the sandbox protects the machine outside the workspace, not the workspace: commands may delete or rewrite project files. Entries that programs run by themselves (`policy.rs` `RUN_LATER`) stay closed at the top of writable folders; build files, nested repositories and settings below the top folder do not. A nested repository added to the index can name a program in its own configuration, which your next `git status` in the outer one starts.
- A hard link made before the command is the file itself: if one name lies in the workspace, the command can change it, wherever the other name is. A command cannot make such a link to a file it may not write.
- The host list trusts the host name a client sends (domain fronting and uploads to a listed host are possible), and a listed `localhost` reaches every local TCP service. On macOS any local process may use the port while the command runs.
- Linux: a credential file that another program replaces while a command runs is readable to that command until it ends; credential folders are not affected. Deleting an empty stand-in from outside while a command runs opens its name to that command.
- Linux: two commands at once, one confined to a folder that holds the other's workspace, can race the start of the second by putting a link in place of its workspace.
- A kernel, `sandbox-exec` or MXC flaw is outside this model. Landlock is not used: it can only allow paths, so it cannot hide a credential folder inside a readable tree or close one name in a writable folder, and there is no safe wrapper for it among Lumen's dependencies.

## Secrets typed for a command

A value entered for [`request_secret`](../guide/agent-chat.md#secrets-and-steps-by-hand) is not part of the approval decision: the card hands it to the waiting call directly. It is held in memory only, set in the environment of one `run_command` (or a mode 0600 temporary file), masked in that command's output before anything is buffered or saved, masked again in every later tool result of the turn, and overwritten when the turn ends. A command that receives it is always shown for approval. Unattended hooks cannot supply a value, and a phone can send one only over an encrypted or loopback connection, never through the file-based approvals queue. Masking cannot follow a value a command transforms or transmits.

## What an approval shows

Commands, paths, tool arguments, source lines and diffs can carry characters that are not drawn: direction overrides and isolates, zero-width characters, control characters, tag characters. A right-to-left override can make a program whose name ends in `.exe` read as a text file, and other characters can hide part of a command. Lumen draws each one as `‹U+202E›` and the approval card says so. Only the display changes: what runs, opens or is copied by a code block's copy button keeps the original characters.

Ordinary writing is left alone: emoji sequences and flags, Persian and Indic joiners, variation selectors and decomposed Hangul. Sentences on a card in right-to-left scripts keep their direction marks, but not overrides. Chat prose outside code is shown as written.

The same applies to tool rows, file names in the explorer and Source Control, tooltips and code blocks. The editor itself shows the file as written.

## Remote content

Text from a model or a file never fetches anything by being shown:

- Markdown images are not loaded.
- Mermaid diagrams are drawn by `mmdc` in a browser with no network. A diagram that names remote images or styles offers **Load remote content**, which draws that one diagram again with network access.
- The JSON and YAML language servers download no schemas unless **Settings → Editor → Download JSON and YAML schemas** is on. Local `file:` schemas always work.

## What child processes inherit

| Process | Environment |
| --- | --- |
| Terminal panes | Yours, unchanged. Only a status-hook token or SSH prompt channel inherited from an outer Lumen is dropped; each pane gets the ones meant for it |
| Agent CLIs and the commands they start through ACP | Yours, with provider keys, minus `LUMEN_REMOTE_PASSWORD`, `LUMEN_GITEA_TOKEN` and the two inherited values above |
| Built-in agent tool commands, MCP servers | A scrubbed environment |

Keys Lumen reads from its provider config or the credential store are never put into a child's environment. `LUMEN_IPC_TOKEN` stays, because the `lumen` command an agent runs signs in with it. API keys held by the provider layer are wrapped in a type that prints nothing and is overwritten when dropped.

## Path confinement

- File commands (`/newfile`, `/newdir`, `/mv`, `/rm [-r]`, `/undelete`) and `:w <file>` reject paths outside the workspace.
- `/export` defaults to the data directory's `exports/`.
- `.worktreeinclude` accepts relative paths only and ignores `.git`.
- Notes stay inside workspace `.lumen/notes/`.

## Credentials and transport

### URL transport policy

`lumen_common::url_policy::transport_problem` checks base URLs that receive API keys or tokens.

- `https://` allowed.
- `http://` allowed only for loopback (`localhost`, `127.0.0.0/8`, `::1`).
- Non-loopback `http://` requires `LUMEN_ALLOW_INSECURE_HTTP=1` (or `true`/`yes`).
- Other schemes and missing schemes are rejected.

### MCP sign-in

The metadata of an MCP server says where a sign-in leads, so a hostile server chooses those addresses.

- A token goes only to the server it was issued for. Metadata that names another server is refused (RFC 9728 section 3.3).
- Token and registration requests follow no redirect. Every address and every redirect of a metadata document is resolved, checked and connected to as resolved. A server cannot name an address closer to this computer than its own.
- An address of the metadata is refused when its query already holds a parameter of an authorization request (`client_id`, `redirect_uri`, `response_type`, `response_mode`, `scope`, `state`, `resource`, `audience`, `authorization_details`, `claims`, `prompt`, `request`, `request_uri`, `code_challenge*`), when its path has a `..` (also as `..;`) or an escaped `/`, `\` or `%`, or when it is longer than 2,000 characters.
- The authorization server should name itself with `iss` in the redirect (RFC 9207). A wrong `iss` is refused, and so is a missing one that the metadata promised. A redirect that has `iss`, `code`, `state` or `error` twice is refused. One without the right `state` is answered with an error and the sign-in keeps waiting.
- Lumen asks before the browser opens whenever an address of the sign-in (authorization server, sign-in page, token or registration endpoint) is not the server's own. Its own are those on its origin that lie below its path, with the same query if the server has one. Another path or query of a shared host may belong to someone else. Any address on the origin counts when the authorization server stands for the whole host (its identifier has no path) and the host says so itself, in the metadata at its well-known address for exactly this server. A promised `iss` does not matter here: it says who sent the code, not who may have the token.
- The question lists each such address in full with what it is for, and names the server that gets the access token. **Continue** is remembered in `<data dir>/tool-oauth-hosts.json` for that server and exactly those addresses; any change asks again. **Cancel** registers nothing and sends nothing. An agent cannot approve addresses itself: the file is a [protected file](../guide/extensions.md#protected-files).
- A stored sign-in is held to the same rule each time its token is used or refreshed. One that an earlier version made without asking is not used, and Settings → MCP servers says why until you sign in again. Earlier versions did not note who named the authorization server; that is checked at the next refresh.
- Without a person present such a sign-in is refused, with a message that says to approve it in the app.

Remaining risks:

- A hostile server that keeps every address its own is not asked about. Its page can register a client at an honest authorization server and forward the browser there. When the honest server sends no `iss`, Lumen sends the code to the hostile one, which can exchange it. A promise of `iss` in the hostile metadata does not help, because the hostile server can put its own `iss` into the redirect address it registers. Only the honest server can close this, by sending `iss`: the redirect then has two, or the wrong one, and is refused. The MCP specification accepts this risk. What a person can do is read the consent page: it names the service that is about to give access.
- A host whose own metadata names one authorization server for all its tenants vouches for each of them. When that server ignores `resource`, a token for one tenant is good for the others.
- An HTTP, `socks5h` or `socks4a` proxy looks names up itself, so Lumen cannot fix the address it checked, and a name this computer cannot resolve is left to the proxy. For `https` addresses the certificate still has to match the name. A `socks5` or `socks4` proxy is given the checked address.

### Secret files

| File | Protection |
| --- | --- |
| Remote host key, password | 0600, owner-only from temp-file creation. Loading rejects group/other-accessible permissions |
| Remote `authorized_keys` | Written by the user. Loading rejects a file that group or others can write; the server does not start |
| Companion device tokens | Stored as SHA-256 hashes, constant-time compare; a device stored with any other hash pairs again |
| MCP, gateway, remote config | `Debug` output masks secrets |
| Editor temp files | `.lumen-edit-<pid>-<nanos>-<counter>.tmp` then atomic replace |
| Session store, settings, hook trust, plugin state | `write_private`/`write_atomic` |

### Secret scanning

One scanner (`lumen_common::secrets::scan`) serves the git gates, shares and the phone, logs and crash reports, MCP server messages, bot replies and the diff sent for a commit message or pull request draft. Certain shapes (key prefixes, private keys, webhook addresses) stop or are removed; `name = value` guesses only warn. Ordinary tool output is not rewritten, since the agent edits from it. An ACP agent's `fs/read_text_file` of a secret path asks first.

## Companion server (PWA)

Shared HTTP surface of `lumen companion` and `lumen serve`.

| Item | Rule |
| --- | --- |
| Default bind | `127.0.0.1:7341` |
| Non-loopback bind | Built-in HTTPS with a local CA (`<data dir>/companion-tls/`, files `0600`); `--insecure-http` forces plain HTTP with a warning |
| Pairing | One-time six-digit code printed at startup. Exchanged via `POST /api/pair` JSON body; never in a URL query |
| Pairing code lifetime | Short TTL from startup (minutes constant); burned on success |
| Brute-force guard | Every wrong guess counts, against every live code (start-up code, `lumen pair new` code, QR secret), compared in constant time. After 10 failures in 60 s, all pairing requests get 429 until the window ends. A code that has had 30 wrong guesses is burned and then answers 403 |
| What the phone can read | Diffs and tool output are redacted: credential-shaped values are masked, and a credential file (`.env`, keys, `.ssh/`, the same list the viewer blocks) shows no content. This limits screenshots and shoulder-surfing only: a paired phone can type into a shell |
| Device token | At most 256 bytes; cookie `lumen_device`, `HttpOnly; SameSite=Strict; Path=/`, `Max-Age=30 days`, no `Domain` |
| TLS | Cookie gains `Secure` in built-in HTTPS mode, with `--tls-proxy` or with `X-Forwarded-Proto: https`; leaf fingerprint is served by `/api/tls` and encoded in the pairing QR |
| CSRF | A state-changing request with `Origin` must match `Host`; otherwise 403 |
| Basic auth | Only on loopback or with `--insecure-http` |
| Security headers | `nosniff`, CSP, frame denial |
| Error responses | 500 body leaks no paths or internals; oversized headers close with 431 |

- `/pair` serves the page without any code in the URL. Device list and revoke APIs never expose `token_hash`.
- The event stream re-requests every 2 s with `Last-Event-ID` for partial resume.
- TLS is built in for network binds (local CA + leaf, fingerprint verification on the pair page); a reverse proxy or `tailscale serve` still works with `--tls-proxy`. See [companion-tls.md](companion-tls.md).
- `lumen serve` holds `serve.lock` (one per data directory) and defaults approval to `ask`. Run it instead of the desktop app on the same data directory.

## Remote SSH clients and discovery

- Remote workspaces spawn the system `ssh` with the user's configuration; Lumen passes `ControlMaster=auto`, `ControlPath=<data dir>/ssh/cm-%C.sock` and `ControlPersist=600` and never sets `StrictHostKeyChecking=no` or replaces `UserKnownHostsFile`. Host key failures and changed keys stop the connection with an actionable message.
- `lumen remote --stdio` paths are canonicalized and must stay inside the active workspace (`..` and escaping symlinks refused); file reads are capped at 256 KiB; prompts reuse the REPL command allow-list and run with approvals denied.
- mDNS advertisement is a child process (`dns-sd` or `avahi-publish-service`) ended with the companion; TXT records carry only `path`, `proto` and an optional hex leaf fingerprint.
- A `tailscale cert` pair lives under `<data dir>/companion-tailscale/` in a `0700` directory and is only served on a non-loopback bind without `--insecure-http`/`--tls-proxy`.

## Remote SSH server

`lumen remote` (`lumen-remote`).

- Default bind `127.0.0.1:2222`; network exposure requires an explicit `--bind`.
- Creates and keeps an Ed25519 host key in the data directory. Existing keys must be 0600.
- Auth: public keys from `authorized_keys` or a generated data-directory password (fixed by `LUMEN_REMOTE_PASSWORD`). An empty password means no password and never allows a blank login.
- An `authorized_keys` line with options the server cannot enforce (`from=`, `command=`, ...) is ignored, so that key cannot log in. `restrict` and the `no-*` options are accepted.
- One connection may hold at most 4 channels.
- The REPL handles an allowlist only. `!cmd` lines and unlisted slash commands are refused, never forwarded to the model or a shell.
- Channel queues are bounded (output 256 chunks, input 1024).
- A connection that does not authenticate within 30 s is dropped; idle connections close after 24 h.

## Local data and contention

- Telemetry and crash reporting are local-first and opt-in. Events stay under `telemetry/` and redacted crash reports under `crashes/`; an optional upload endpoint is used only after opt-in, while `crash.json` remains the local panic record.
- `sessions.lock`, `workspace-trust.json`, and `plugin-state.lock` coordinate concurrent writers.
- Corrupt files leave a `.corrupt` copy before overwrite.

## Outgoing HTTPS

Every HTTPS and `wss://` connection Lumen opens uses rustls with the aws-lc-rs provider (`lumen_common::net_tls`): TLS 1.3, TLS 1.2 still allowed, X25519MLKEM768 key exchange offered first. The trust settings of the system decide which certificates are accepted, so a company proxy or an internal model server works once the computer trusts its authority. Nothing accepts an invalid certificate, and a refusal names the server.

**This is a change.** Earlier builds judged HTTPS with a Mozilla list of authorities shipped inside Lumen. Now the list is the computer's, as for browsers, curl and git. Any authority installed there (by an administrator, antivirus software or a debugging proxy) can read what Lumen sends over HTTPS, provider keys and bot tokens included. The updater still requires a signed release, whatever the certificates say.

On Linux and BSD, `SSL_CERT_FILE` or `SSL_CERT_DIR`, when set, **replaces** the system's certificate store rather than adding to it, and `openssl.cnf` is not read. Whoever sets the variable (a shell profile, a project script) decides whom Lumen trusts, so it is never silent: Settings → Advanced → Network, `lumen doctor` and the start-up log name the variable and the path. macOS and Windows ignore both. A desktop start imports them, and the proxy variables, from the login shell, as a terminal start has them.

HTTPS requests and websockets (browser control and the chat connectors) use the proxy in force; loopback never does. A proxy URL that cannot be used refuses requests instead of sending them directly.

## Open risks and unverified areas

- Some `lumen-state` APIs still return `Result<_, String>`.
- Companion built-in HTTPS is tested with a rustls client and an opt-in headless Chrome run; a physical phone and an external TLS reverse proxy are still unverified.
- Windows and Linux permission, sandbox and terminal-daemon paths are not verified at runtime outside CI. The Windows command sandbox has not run with Microsoft's helper at all.

### Outbound fetch DNS pinning

`web_fetch` and the integrations readable-fetch helper validate a URL by resolving its host once, checking every resolved address against the blocked ranges in `lumen_common::web_policy`, and then connecting only to those validated socket addresses through a pinned ureq resolver. The original host name is still sent as `Host` and used for TLS SNI, so a DNS answer that changes between validation and connect cannot reach another address. Redirects repeat the resolve-validate-pin step per hop. `run_command` snapshots workspace file hashes and bounded contents before and after the command for checkpoints; `.git`, `.lumen`, dependency and build folders are excluded.


## Platform services

The control endpoint is a private Unix socket (or loopback TCP) guarded by capability tokens, the MCP server is read-only unless the operator grants more, updates are verified (Ed25519/minisign signature or checksum) and installed only on a click, telemetry and crash upload are opt-in and need a user-configured https endpoint. See [MCP server](../guide/mcp-server.md).
