# Security policy

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes |
| Older | No |

Lumen is pre-1.0; security fixes land on the current `main` branch and in the next release.

## Reporting a vulnerability

Report vulnerabilities privately through the repository's GitHub Security Advisories ("Report a vulnerability", <https://github.com/Neo1228/Lumen/security/advisories/new>). The maintainer who answers is [@Neo1228](https://github.com/Neo1228). Do not open a public issue, discussion, or pull request for an unfixed vulnerability.

Include:

- Affected version or commit.
- Platform and configuration.
- Reproduction steps or a minimal proof of concept.
- Impact assessment: what an attacker gains and what preconditions are required.
- Any suggested fix or mitigation.

Do not include real credentials, tokens, or personal data. Use synthetic values.

Expect an acknowledgement within a few days. We will confirm the report, agree on a fix window, and credit reporters who want attribution.

## Scope

In scope:

- Lumen desktop app (`apps/lumen`), CLI (`lumen-cli`), daemon (`lumen serve`), companion server (`lumen companion`), and remote SSH server (`lumen remote`).
- UI framework crates (`lumen-ui`, `lumen-render`, `lumen-framework`, `lumen-input`).
- Domain and agent crates, including tool execution, trust gates, and policy enforcement.
- Packaging scripts and CI configuration.

Out of scope:

- Issues in third-party dependencies without a Lumen-specific exploit path; report upstream and inform us.
- Anything requiring a local attacker with full control of the user account, the data directory, or the process environment, unless it crosses a documented trust boundary.
- Denial of service from intentionally malformed local files beyond bounded-read limits.
- Social engineering, spam, or physical access.
- The ad-hoc macOS signature and lack of notarization (documented current limits).

## Security model summary

The full model is in [docs/architecture/security.md](docs/architecture/security.md).

- **Default deny:** unknown tools, out-of-scope paths, and non-allowlisted hosts are rejected or require approval.
- **Approval policy:** default `ask`; writes and shell commands require per-call approval.
- **Trust gates:** `.lumen/hooks.json`, `.lumen/mcp.json`, and plugins require a grant bound to the canonical workspace path and content SHA-256.
- **Path confinement:** file commands, editor writes, exports, notes, and worktree includes stay inside their allowed roots.
- **Atomic private writes:** durable files use temp file + fsync + rename; secrets are 0600 from creation; the data directory is 0700.
- **Network defaults:** companion and daemon bind `127.0.0.1`; remote SSH binds `127.0.0.1`; non-loopback plain HTTP requires explicit opt-in.
- **Pairing:** one-time six-digit code in a JSON POST body, bounded attempts, SHA-256-hashed device tokens, `HttpOnly; SameSite=Strict` cookies, same-origin checks.
- **Credentials:** `https://` required except loopback; `LUMEN_ALLOW_INSECURE_HTTP` is a documented opt-in; secrets are masked in `Debug`.

## Hardening notes

- `unsafe_code = "forbid"` workspace-wide.
- HTTP, file, and child-process reads are bounded.
- Agent processes and terminals inherit your environment, your provider keys included, but not Lumen's own credentials. The terminal daemon's process gets only the variables it needs to run.
- A terminal shell may set such a variable again from its startup files: a `LUMEN_GITEA_TOKEN` exported in your profile is there in a login shell (the macOS default), and elsewhere if the shell's own rc file exports it; one that only the app's environment had is not.
- Every GitHub Action is pinned to a full commit SHA. Dependabot waits before proposing a new release, except for security updates. CodeQL scans Rust and the workflows weekly.
- Built-in tool shell commands use a scrubbed environment, workspace cwd, 120 s default timeout (600 s maximum), and `.git` write protection outside `Full`.
- `lumen ask` defaults to `--approvals deny`.
- Remote SSH REPL exposes an allowlist and refuses `!cmd` or arbitrary shell commands.

## Orchestration: what is and is not protected

Lumen runs command-line agents as your operating-system user. They are not isolated from your files, from Lumen's data folder, or from each other.

Each command agent process gets a short-lived value in its environment that tells Lumen which task it is; the run log keeps only its hash. Where the operating system allows it (macOS and Linux), Lumen also recognises an agent, a provider agent included, by the processes a command descends from. This keeps a cooperating agent from acting as another task or approving its own work by mistake. It is not a secret boundary: other processes running as you can read environment variables, and a hostile program can drop or copy the value or leave its process tree.

A process that drops the value and leaves its agent's process tree is taken for the coordinator, the agent that leads a run. Lumen has no secret for the coordinator, since a program running as you could read it too.

| Such a process cannot | It can |
| --- | --- |
| Judge a gate that the plan gives to a person, or accept a held result | Judge the other gates of a task with no live agent |
| Change who may approve, or review a folder | Start, change and drive runs |
| Answer a permission request (default settings) | Answer one, if you let coordinators approve permissions |

A gate that the plan gives to a person is therefore never judged by it.

A plan made by an agent may name only agents Lumen knows, and its check commands, like those of tasks an agent adds, run only after a person has seen them and said yes (in the app, at a terminal, or with `--allow-plan-commands`). This does not limit what a working agent runs itself, and the flag is as good as the person or program that passes it. The yes is kept in the run's log in Lumen's data folder, so a program that can write there can also forge it.

Changing what orchestration runs or who may approve, turning a check off, or raising a limit needs a person in the same way (`config --confirm` without a terminal). A program running as you can edit `orchestration/config.json` itself: these rules guard against mistakes and confused agents, not against hostile programs.

Lumen cannot prove that a command typed in a terminal came from a person. An agent with a shell can create a terminal and type into it. Approvals made that way are recorded as "from a terminal, not verified", and `terminal_approvals` turns them off. Approvals made in the app window are recorded as yours, but Lumen cannot stop a program that controls your desktop or edits Lumen's files from imitating them.

Before starting an agent, Lumen shows repository files that can run programs or change agent settings, and holds the task when they change. This list covers known files only. An agent CLI may load others, may change them while it runs, or may have its own trust settings that Lumen does not control. opencode runs repository plugins without asking.

The Git commands of an orchestration run have hooks turned off. Filters and merge drivers configured in the repository's Git configuration can still run.

Text from one agent is labelled as such when another agent reads it. A model may still follow it. No agent message can approve a permission or change a setting.

For work on code you do not trust, use a virtual machine or a separate account.

## Known limitations

These are known limitations, not hidden:

- Policy path checks are lexical; symlink resolution belongs to the OS sandbox.
- A remote `authorized_keys` line with an option the server cannot enforce (`from=`, `command=`) is ignored, so that key cannot sign in.
- On macOS, keys Lumen stores in the Keychain are written with the system's `security` tool. Any program that runs as you outside a sandbox, an agent CLI included, can read them with the same tool, and macOS does not ask. Lumen's command sandbox blocks this. Use keys with a spending limit.
- The command sandbox is on for a new installation on macOS and on Linux where `bwrap` works, and off elsewhere and for an existing one until you turn it on. It limits writes, hides credential folders and can cut the network; it does not protect the files of the workspace. Settings of editors, agents and tools are read-only to it, and Lumen itself starts nothing a command could have written unless you trusted it; build files (`Makefile`, `package.json`, `build.rs`) stay writable and can carry code that you run later. Its host list trusts the host name a program sends, so a listed host can still receive data. Details: [security model](docs/architecture/security.md#command-sandbox).
- On a non-loopback bind the companion server serves HTTPS with its own local CA; phones verify the certificate fingerprint when pairing. `--insecure-http` turns this off and `--tls-proxy` leaves TLS to a reverse proxy. See [Companion TLS](docs/architecture/companion-tls.md).
- Real-device PWA, real TLS proxy, VoiceOver, and Windows/Linux runtime paths are not fully verified.
- The updater trusts exactly one signing key and has no revocation list: a leaked key cannot be withdrawn from installed copies (see below).

## Incident response

### Advisory order

Work in this order, so users never learn of a flaw before they can act on it.

1. **Acknowledge** the report in its draft advisory and reproduce it. Keep every detail in the draft, not in issues, commit subjects, or branch names.
2. **Describe** the affected versions, severity and weakness in the draft, and request a CVE there if one is wanted. GitHub usually answers within 72 hours, and the request does not publish the draft.
3. **Fix** in the advisory's temporary private fork, with a regression test. GitHub Actions do not run on that fork, so run `scripts/check.sh` locally.
4. **Release** the fixed, signed version and check it with `lumen update verify` (see [Updates](docs/guide/updates.md)).
5. **Publish** the advisory with the fixed version filled in, then credit the reporter. An advisory published without a fixed version makes Dependabot alert people with nothing to upgrade to.

If the flaw is already being exploited, publish early with the mitigation and add the fixed version when it exists.

### Update signing key

Releases are signed with the private Ed25519 key in the `LUMEN_UPDATE_KEY` repository secret. Each build embeds the matching public key from the `LUMEN_UPDATE_PUBKEY` repository variable, and installs only releases that key signed. An installed copy cannot be told to trust another key except by installing a release signed with the key it already trusts.

**Planned rotation:**

1. `lumen update keygen --out ./keys-new` on a trusted machine.
2. Set `LUMEN_UPDATE_PUBKEY` to the new `.pub`, leave `LUMEN_UPDATE_KEY` as the old key, and release. This bridge release is signed with the old key and trusts the new one.
3. Set `LUMEN_UPDATE_KEY` to the new private key before the next release, and destroy the old one.
4. Say in the release notes that copies which skipped the bridge release must be reinstalled by hand: they refuse the newer signatures.

**Leaked or suspected key.** A thief also needs to get a file into the update feed, so secure that first:

1. Stop releasing. Delete the `LUMEN_UPDATE_KEY` secret, revoke the access tokens and sessions of everyone who can publish releases or edit workflows, and review recent workflow runs.
2. Compare every published asset and `SHA256SUMS` with the workflow run that built it. Remove any that differ.
3. Once the release channel is trustworthy again, rotate as above. The bridge release still has to be signed with the leaked key, because nothing else reaches installed copies.
4. Publish an advisory giving the old public key, the last version signed with it, and how to reinstall by hand from the release page.
