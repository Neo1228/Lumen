# Agent CLIs in terminal tabs

Lumen launches the command-line agents you already use (Claude, Codex, Gemini, OpenCode, Cursor, Copilot, Droid, Aider, Goose, Amp and 37 more, 47 launch modes in all) in a terminal tab. The catalog, detection, launch planning, folder trust, failure classification and hibernation live in the `lumen-agents` crate; this page describes what you see and what Lumen changes on your machine.

## Finding the agents

Detection looks for each agent's command on the process `PATH`, then on the `PATH` your login shell exports (an app started from the dock has a thin one), then in the usual install folders (`/opt/homebrew/bin`, `/usr/local/bin`, `~/.local/bin`, `~/.cargo/bin`, `~/.bun/bin`, `~/.npm-global/bin`, `~/.volta/bin`, mise shims and the agents' own folders). An agent can have aliases (`codebuddy` or `cbc`, `kimi` or `kimi-code`) and required companions (DeepSeek Harness needs `dsh` next to `dsh-tui`). `--version` runs once per distinct binary, on three workers at most, with a 5 second limit. Settings → Chat & agent → **Detect again** repeats the scan.

The New tab menu lists the installed agents; each row shows the agent's own glyph (twelve neutral shapes, shared by agents of one family) and opens a model submenu. A missing agent's install command is shown, and copied, from the catalog overlay and from the failure card. Lumen never runs an install command for you: the command is text you run in a terminal tab.

## How a prompt reaches the agent

Every launch is an argument vector, never a shell string, so a prompt such as `- [ ] fix`, `help` or `$(rm -rf ~)` is data. How the prompt travels depends on the agent:

| Mode | Agents | What Lumen does |
| --- | --- | --- |
| Positional | Claude, Codex, Droid, Grok, Devin, Cursor, Pi, OMP | the prompt is the last argument, after `--` where the CLI would otherwise read it as a flag or subcommand |
| `--prompt` | OpenCode, OpenCode 2, MiMo Code | the TUI opens with the prompt submitted |
| `--prompt-interactive` | Gemini, Antigravity, Qoder | run the prompt, then stay interactive |
| `-i` | GitHub Copilot | interactive with an initial prompt |
| Query | Hermes | `chat --query=<prompt> --tui` |
| Paste after start | Aider, Goose, Amp, Kiro, Cline, Qwen Code and the rest | the bare TUI starts; when its composer is ready Lumen pastes the prompt (bracketed paste) and presses Enter |

A prompt that is too large for the command line (about 100 KB, 24 KB on Windows) is pasted after start for every agent. Escape bytes in a prompt are made inert (`ESC` becomes `<ESC>`) so a prompt cannot drive the TUI.

"Ready" is read from the screen: agents with a known composer (Claude, Codex, Grok, Copilot, Antigravity, ZCode, DeepSeek Harness, OpenCode) are recognised by a marker their start-up menus never draw; the others by bracketed paste being on and the output having gone quiet. Every wait has a deadline (8 seconds, 20 for slow starters) after which the prompt is pasted anyway. After Enter, agents that drop an early Enter get one more after their own delay.

## Permissions

Settings → Chat & agent → **Permissions** chooses what agents may do without asking: **Ask before acting** (the CLI's own prompts), **Approve edits** and **Full access**, with a per-agent override. Lumen adds each agent's own flag (`--dangerously-skip-permissions`, `--dangerously-bypass-approvals-and-sandbox`, `--yolo`, `--auto high`, `--approval-mode yolo`, and so on; 33 agents have a Full access preset, 8 an Approve edits one). A flag you already put in the agent's arguments is never added twice. Claude refuses its bypass flag when it runs as root, so Lumen starts it without the flag and says so, unless `IS_SANDBOX` or `CLAUDE_CODE_BUBBLEWRAP` is set. The default is Ask; Full access is a deliberate choice.

## Folder trust

Agents show a "do you trust this folder?" menu on first use in a folder, and that menu eats a pasted prompt. With Settings → Chat & agent → **Trust folders automatically** on (off by default), Lumen marks the launch folder as trusted before Claude, Codex, Cursor, Copilot, Qoder, Qwen Code, Kimi or Antigravity starts. That edits the agent's own configuration file, so it is opt-in and conservative:

| Agent | File | Entry |
| --- | --- | --- |
| Claude | `~/.claude.json` (`$CLAUDE_CONFIG_DIR/.claude.json`) | `projects["<folder>"].hasTrustDialogAccepted = true` |
| Codex | `~/.codex/config.toml` (`$CODEX_HOME`) | `[projects."<folder>"] trust_level = "trusted"` (edited with `toml_edit`, comments kept) |
| Cursor | `~/.cursor/projects/<folder-slug>/.workspace-trusted` | `{ trustedAt, workspacePath }` |
| Copilot | `~/.copilot/config.json` (`$COPILOT_HOME`) | `trustedFolders[]` |
| Qoder, Qoder CN | `~/.qoder/settings.json`, `~/.qoder-cn/settings.json` | `permissions.trustDirectories[]` |
| Qwen Code | `~/.qwen/settings.json` (`$QWEN_CONFIG_DIR`, `$QWEN_CLI_HOME`, `$QWEN_HOME`) | `permissions.trustDirectories[]` |
| Antigravity | `~/.gemini/antigravity-cli/settings.json` | `trustedWorkspaces[]` |
| Kimi | `~/.kimi-code/workspace-trust/wd_<name>_<hash>` (`$KIMI_CODE_HOME`) | `{ root, trustedAt }` |

Rules: a filesystem root, your home folder or an ancestor of it is never trusted (agents extend trust to every descendant); a file that does not parse is left alone and the agent simply asks; an explicit `trust_level = "untrusted"` is respected; JSON with comments is edited in place so comments, order and indentation survive (plain JSON objects such as `~/.claude.json` are rewritten with sorted keys); the first change to an existing file keeps a `<file>.lumen-backup` copy; files are written atomically and owner-only (`0600`). When a launch stops at a trust menu anyway, the failure card offers **Trust folders**.

## When a launch fails

A non-zero exit within 10 seconds raises a card with what ran, the exit status and the last output. The card classifies the failure from the exit code, the spawn error and the captured output (escape sequences removed, last 8 KiB read) and offers the next step:

| Kind | Typical signal | Offered |
| --- | --- | --- |
| Not installed | spawn `NotFound`, exit 127, `command not found` | copy the install command, project page |
| Cannot run | exit 126, `permission denied` | retry |
| Runtime missing | `requires Node.js`, `python: command not found` | install command, project page |
| Waiting for folder trust | `Do you trust the files in this folder?` | **Trust folders** (turns the setting on and retries) |
| Not signed in | `Not logged in`, `Invalid API key`, `401` | **Sign in** (runs the agent's login command in a terminal tab) or the in-TUI slash command |
| Usage limit | `429`, `rate limit`, `quota exceeded` | retry |
| Network | `ENOTFOUND`, `ECONNREFUSED` | retry |
| Crashed | a signal, `panicked at`, `Traceback` | retry |

**Copy output** copies up to 16 KiB of the captured output.

## Installing and updating

An agent that is not installed shows **Install** next to **Copy** and **Open page**. An installed agent with a newer release shows **Update**. Both open a confirmation that shows the exact command and what runs it: a plain command (`npm install -g @google/gemini-cli`) runs directly, a piped installer (`curl … | bash`, `irm … | iex`) runs through your login shell (`$SHELL -lc`, PowerShell on Windows), with the catalog text as its single argument. Nothing runs before **Run in terminal**; then the command runs in the terminal tab, where its output stays visible and Ctrl+C stops it. When the process ends, Lumen detects the agents again and the status line says whether the agent is now installed or at which version.

An update uses, in order: the agent's own update command when the installed version has one (`claude update`, `codex update` from 0.126.0), the catalog's manual command, `npm install -g <package>@latest` for npm-published agents, and the install command again. Agents whose update is only a web page show **Open page**.

**Check for agent updates** (Settings → Chat & agent, on by default) reads each installed agent's newest release once a day from npm or GitHub (one small request each, no credentials) and raises one notification per new version; **Update** appears on the row. The last check and the versions already announced are kept in `agent_updates.json`. Turn it off and no request is made.

## Open agents as

Settings → Chat & agent → **Open agents as** chooses where an agent opens: **Terminal** (default, the agent's own TUI in a terminal tab) or **Chat** (a chat session that drives the CLI through its structured protocol: Claude, Codex and the agents that speak ACP). One agent can override the default (`agent_surfaces` in `pane_prefs.json`). The New tab menu, the launcher and plugins' `agent.launch` follow it; an agent with no chat backend, or whose CLI cannot be found, opens in a terminal tab and the status line says so.

## Keys in agent tabs

While a tab runs a known agent (started by Lumen, or recognised from the status feed), some keys are encoded the way that agent's TUI reads them: **Shift+Enter** inserts a newline (`ESC CR`, or `CSI 13;2u` when the agent enabled the Kitty keyboard protocol); **Ctrl+Enter** sends `CSI 13;5u` for the agents that read it (Claude, Gemini, Cursor, Droid, Grok and others); **Ctrl+Delete** sends `ESC d` for Claude, Gemini and the like (not on Windows and not inside a full-screen editor the agent opened); **Cmd+Left/Right** send Home/End under the Kitty protocol, and Ctrl+A/E for the agents that bind Home/End themselves. A plain shell tab keeps the ordinary encodings.

## Hibernation

Settings → Chat & agent → **Hibernate idle agents** (off by default) with **Hibernate after** (5 minutes to 4 hours, default 30) stops a finished agent in a background terminal tab and resumes the same conversation when you show the tab. A tab sleeps only when all of these hold: it is not the tab you are looking at; the agent has a resume command (Claude, Codex, Gemini, Antigravity, OpenCode, Pi, MiMo Code, Droid, Grok, Devin, OMP); the agent's turn is finished (for Claude and Codex judged by quiet output, for the other agents by the status hooks' `done` state, with no subagents or background tasks); it has been idle for the whole window; its conversation id is known (read from Claude's and Codex's own session files, or reported by the status hooks for the others — so the other agents sleep only with **Agent status hooks** on). Each agent run has its own status key, so two agent tabs in one pane never share a status row. The sleeping tab keeps its place with "(asleep)" in its title; showing it runs the agent's resume form (`claude --resume <id>`, `codex resume <id>`, `gemini --resume <id>`, …) in the folder the agent ran in, with the same arguments, environment, model and permission. If a resume fails, the failure card appears as for any launch.

## Per-agent settings

In the launcher overlay, an agent's settings card has **Command** (a program to run instead of the detected one, optionally with leading arguments: `/opt/bin/claude`, `npx @openai/codex`; the agent then launches even when detection does not find it), **Arguments**, **Environment** (`KEY=VALUE` per line), a default prompt and a model. The command is split into words and run directly, never through a shell; the arguments of the override come first, then the agent's own fixed ones, then yours.

## Where things are stored

`agent_catalog.json` keeps per-agent command, arguments, environment, default prompt and model; `pane_prefs.json` keeps the default agent, permissions, the enabled set, folder trust, hibernation, the chat-or-terminal surface and the update check; `agent_updates.json` keeps the last release check. Ids saved by earlier versions (`cursor-agent`) are migrated to the catalog's ids (`cursor`) when read.
