# Administrator policy

An administrator can set limits that the people using a machine cannot change. Lumen reads them from one file. Settings show the limited items as managed, and `lumen policy` prints what is in force.

![Mobile settings marked as managed by the administrator, with the phone companion turned off and its controls dimmed](../screenshots/managed-settings.png)

## Where the file goes

| System | Path |
| --- | --- |
| macOS | `/Library/Application Support/Lumen/policy.json` |
| Linux | `/etc/lumen/policy.json` |
| Windows | `%ProgramData%\Lumen\policy.json` |

Lumen reads the file once, when it starts. Restart Lumen after a change.

## Who may be able to write it

Lumen uses the file only if unprivileged users cannot change it. Otherwise it ignores the file and says so, at startup, in Settings and in `lumen policy`.

- macOS and Linux: the file and every folder above it must be owned by `root`, and none may be writable by group or others. Access control lists are not examined.
- Windows: only `SYSTEM`, `Administrators` and `TrustedInstaller` may own or change the file and its folder. Folders under `%ProgramData%` let users add files by default, so remove inherited permissions.

```sh
# macOS (on Linux use /etc/lumen)
sudo install -d -m 755 -o root -g 0 "/Library/Application Support/Lumen"
sudo install -m 644 -o root -g 0 policy.json "/Library/Application Support/Lumen/policy.json"
```

```powershell
# Windows, in an elevated prompt
New-Item -ItemType Directory -Force "$env:ProgramData\Lumen"
Copy-Item policy.json "$env:ProgramData\Lumen\policy.json"
icacls "$env:ProgramData\Lumen" /inheritance:r /grant "*S-1-5-18:(OI)(CI)F" "*S-1-5-32-544:(OI)(CI)F" "*S-1-5-32-545:(OI)(CI)RX" /t
```

## When the file is wrong

A file that cannot be read or understood blocks everything the policy can restrict: agent turns, tools, MCP servers, agent launches, the phone companion, remote connections and update checks. This includes bad JSON, an unknown key, an unknown value and a `version` other than `1`. Lumen shows the reason. `lumen policy` exits with status 1.

A missing file means no limits.

## Format

The file is JSON, at most 256 KiB. Only `version` is required. A key that is absent leaves that subject unrestricted.

```json
{
  "version": 1,
  "permissionModes": ["plan", "build"],
  "deniedCommands": ["curl", "git push"],
  "deniedTools": ["web_fetch", "mcp__browser__*"],
  "providers": ["claude-cli", "opengateway", "lumen-native"],
  "baseUrls": ["https://gateway.corp.internal/v1", "https://*.models.corp.internal"],
  "mcpServers": [
    { "name": "files", "command": "/opt/corp/bin/files-mcp", "args": ["--read-only"] },
    { "name": "docs", "url": "https://docs.corp.internal/mcp" }
  ],
  "companion": false,
  "webSearch": false,
  "remoteHosts": ["build.corp.internal", "*.dev.corp.internal"],
  "updateChannel": "stable"
}
```

| Key | Meaning |
| --- | --- |
| `permissionModes` | Permissions that may be chosen: `plan` (Plan only), `build` (Ask first and Run without asking), `accept-edits` (Edit freely), `full` (Full access). Lumen moves a disallowed saved mode to a stricter allowed one and refuses turns in other modes. |
| `deniedCommands` | Commands the agent may not run. Every word must appear, the first as the program name. |
| `deniedTools` | Tools the agent may not use. A trailing `*` matches any rest. Naming one of a group covers it: shell (`run_command`, `Bash`), file writing (`write_file`, `edit`, `apply_patch`, `Write`), web fetch and file reading. |
| `providers` | Provider ids: `opengateway`, `lumen-native`, `anthropic`, `gemini`, `openai`, `ollama`, `claude-cli`, `codex-cli`, `acp-<agent>`. A trailing `*` matches any rest. |
| `baseUrls` | Where model, dictation and token-count requests may go. Scheme, host and port must match; the path must be the listed one or under it. `*.` matches subdomains. |
| `mcpServers` | Servers that may start. Name and `command` with `args`, or name and `url`, must all match. `[]` allows none. |
| `companion` | `false` turns the phone companion off. |
| `webSearch` | `false` stops the built-in agent from using a provider's web search. |
| `remoteHosts` | Hosts Lumen may reach with `ssh`. `*.` matches subdomains. `[]` allows none. |
| `updateChannel` | The only channel Lumen checks: `stable` or `beta`. |

## What is covered

The limits apply to the chat, the built-in agent and its subagents, bots, `lumen ask` and the other commands, requests over the control endpoint and from the phone, and agent CLIs that Lumen starts.

- **Built-in agent.** Modes, tools, commands, providers, base URLs and MCP servers are enforced by Lumen itself, before anyone is asked to approve.
- **Claude Code.** Lumen refuses denied calls when Claude Code asks for permission, and also passes `--disallowedTools` so that the rules hold when it does not ask. With `mcpServers` it passes `--strict-mcp-config`.
- **Codex and ACP agents.** Under `deniedTools` or `deniedCommands`, chats keep them asking under every permission but Plan only and Lumen refuses denied calls; under Ask first this means a card for each command. Codex older than 0.149 still runs commands it considers safe without asking. Launched in a terminal tab, they keep their approval prompts.
- **Agent launches.** A disallowed provider or base URL stops the launch. When `full` mode is not allowed, or tools are denied, Lumen drops your extra arguments and the full-access preset.
- **Remote hosts.** Lumen asks `ssh -G` where a name really leads. Every jump host must be allowed, and a `ProxyCommand` is refused.

## What Lumen cannot control

Use operating system controls, such as a firewall, application allow lists and account permissions, for these.

- A person typing in a terminal, including inside Lumen's terminal, and programs they start there.
- What an agent CLI does from its own configuration files: its own approval rules, hooks, MCP servers and base URLs. Codex and most ACP agents run some commands without asking.
- A denied command run by another program. Command rules read text: a script, a build tool or a renamed copy of a program is not detected. Lumen refuses some disguises, such as a program name built from a variable, `eval`, or a shell reading its input, even when no denied command is involved.
- Hooks, automations' prechecks, test commands and other commands that you configure yourself.
- A different program in place of an agent CLI or `ssh`, set through the agent's command setting, `PATH` or `LUMEN_SSH`.
- Another copy or build of Lumen.

## Show the effective policy

```sh
lumen policy          # what is in force, or why the file was ignored
lumen policy --json   # the same for scripts
```
