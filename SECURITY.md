# Security policy

## Supported versions

| Version | Supported |
| --- | --- |
| 0.1.x | Yes |
| Older | No |

Lumen is pre-1.0; security fixes land on the current `main` branch and in the next release.

## Reporting a vulnerability

Report vulnerabilities privately through the repository's GitHub Security Advisories ("Report a vulnerability"). Do not open a public issue, discussion, or pull request for an unfixed vulnerability.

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
- Built-in tool shell commands use a scrubbed environment, workspace cwd, 120 s default timeout (600 s maximum), and `.git` write protection outside `Full`.
- `lumen ask` defaults to `--approvals deny`.
- Remote SSH REPL exposes an allowlist and refuses `!cmd` or arbitrary shell commands.

## Known limitations

These are known limitations, not hidden:

- Policy path checks are lexical; symlink resolution belongs to the OS sandbox.
- Remote `authorized_keys` options (`from=`, `command=`) are accepted but not enforced.
- On a non-loopback bind the companion server serves HTTPS with its own local CA; phones verify the certificate fingerprint when pairing. `--insecure-http` turns this off and `--tls-proxy` leaves TLS to a reverse proxy. See [Companion TLS](docs/architecture/companion-tls.md).
- Real-device PWA, real TLS proxy, VoiceOver, and Windows/Linux runtime paths are not fully verified.
- The secondary agent platform uses a simulated sandbox; OS isolation is not implemented.
