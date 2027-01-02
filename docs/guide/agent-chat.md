# Agent chat

The chat tab combines provider requests, tool timelines, approvals, and subagent status in one view. Use the status bar and composer to switch sessions, models and the permission.

## Basic flow

1. Type a request in the composer and send it with `Enter` or `Cmd/Ctrl+Enter`.
2. The reply streams in with a `Thought for Ns` and `Used N tools` timeline.
3. When a tool call needs your answer, read the card and choose **Allow** or **Deny**.
4. Stop the main turn and active subagents with `Esc`, `/stop`, or `Cmd/Ctrl+.`.
5. Scroll more than 48 px above the bottom to reveal the **jump to latest** button.

`Shift+Enter` inserts a newline. `↑` in an empty draft walks back through sent prompts and `↓` walks forward; see [Composer and command history](command-history.md). Selection, clipboard, undo, and IME composition work in the composer.

## Images

Drop an image file (PNG, JPEG, GIF or WebP) on the chat, paste its path into the composer, or press Cmd/Ctrl+V with an image on the system clipboard to stage it as a vision attachment. Clipboard image paste runs an optional platform exporter on a worker thread (macOS `osascript`, Linux `wl-paste` or `xclip`, Windows PowerShell) and reports when no tool is installed. Staged images appear as chips above the text field with a remove button; each image is limited to 4 MiB and 4 images per message. The next user turn sends them as base64 vision content blocks to direct Anthropic, Gemini and OpenAI-compatible providers, and the image bytes are stored content-addressed under `<data dir>/attachments/` with references in `sessions.json` so later turns replay them (the store is bounded to 64 MiB / 512 files; missing or corrupt files are skipped). An image-only turn can be sent without text.

## Permission

| Value | What happens |
| --- | --- |
| **Plan only** (`plan`) | Reads and makes a plan. Nothing changes unless you allow it. An ACP agent without a plan mode is not held to this: it runs what it does not ask about |
| **Ask first** (`ask`, default) | Asks before edits and commands |
| **Edit freely** (`edit`) | Edits project files without asking. Commands, deletions and secret files still ask |
| **Run without asking** (`auto`) | Edits and commands run without asking. Rules, secrets and leaving the sandbox still ask |
| **Full access** (`full`) | Edits and commands run without asking, also outside the project. Rules, secrets and leaving the sandbox still ask, and so does an ACP agent without such a mode |

Change it with the control beside the message box, `/permission <plan|ask|edit|auto|full>` or **Settings -> Agents -> Permission**. While the desktop window is open, a pending approval waits for you. In headless, SSH and bot runs it is denied after 300 seconds, and a card for such a request shows the minutes left. **Stop**, closing the chat and quitting end waiting requests.

Behind the control are two settings, a mode and an approval policy, and each value is one pair of them: Plan, Build, Accept edits, Build with `auto`, and Full. `/mode <plan|build|full>` and `/approvals <auto|ask|deny>` change one and keep the other, and `Tab` steps through the modes. A pair without a name, such as Plan with `deny`, is shown as **Custom** with its two parts and stays until you choose another value.

## Providers and models

```text
/models                   open the model picker
/model <query>            select a model by partial name or ID
/provider <id>            select a model from an available provider
/effort <level>           set reasoning effort
/status                   provider, model, and session summary
/usage                    token and cost summary
```

- The Claude Code and Codex model lists are the ones the installed CLI reports (refreshed in the background, at most daily or after the CLI updates); An ACP agent that can report its options before a session exists (`session/options`) lists its models when you open its model picker or choose it (the answer is kept for a day, or until its program, arguments or environment change), the others after their first turn. An ACP agent with a speed option adds a **Fast** switch to the model picker, and renaming a session renames it in an agent that accepts titles. Type any other model id in the model picker and pick **Use model id** to keep it. The context meter uses the window the agent reports.
- `openai` is any OpenAI-compatible endpoint (OpenAI, OpenRouter, vLLM, LM Studio): base URL and key from **Settings → AI Accounts**, or `LUMEN_OPENAI_BASE_URL` / `OPENAI_BASE_URL` and `OPENAI_API_KEY`. Its models come from `GET /models`, and turns run through Lumen's own agent loop.
- Ollama is at `OLLAMA_HOST`, the address saved in AI Accounts, or this computer.
- Providers: `opengateway`, `openai`, `lumen-native`, `anthropic`, `gemini`, `codex-cli`, `claude-cli`, `ollama`, and one `acp-<agent>` provider per installed ACP agent (see [External agents](#external-agents)).
- Effort levels: `minimal`, `low`, `medium`, `high`, `xhigh`, `ultra`, `persistent`, `max`. Each provider exposes a subset; Codex offers `max`, `ultra` and `persistent` only for models that list them. The direct Anthropic provider sends each model family only what it accepts (see below); the direct Gemini provider maps the level to the thinking budget (2.5 names) or thinking level (Gemini 3 and later) of the model.
- OpenGateway retries transient failures with bounded exponential backoff, rotates API keys and base URLs, and falls back to the next model when a request fails before producing output.
- Direct Anthropic Messages requests stream SSE with tool use, inline images, prompt caching breakpoints (`cache_control`) on the system prompt, tools and last user turn, and extended thinking blocks replayed with their signatures. When the tool list changes within a turn, signed thinking is left out for the models that bind it to the request prefix.
- Direct Anthropic thinking follows the model id. Claude 4.6 and later get adaptive thinking (from `medium`; some think at every level) with the level sent as `output_config.effort`; 4.6 has no `xhigh`, so it is sent `high`. Opus 4.5 gets a thinking budget and effort up to `high`; other 4.5 models get the budget alone. An id Lumen does not know gets neither field. A model Anthropic has retired is refused before sending, with its replacement; this applies to Anthropic's own API, not to a custom base URL.
- Without configured `models`, the direct Anthropic provider offers Claude Sonnet 5.6 (first), Opus 5.6 and Haiku 5.5, and the direct Gemini provider Gemini 3.8 Flash (first) and 3.5 Flash-Lite. A "not found" answer names the model and what to choose instead.
- Gemini `generateContent` requests stream SSE with function declarations, inline image data and function-call loops.
- **Web search** is off by default. Turn it on under **Settings -> Agent -> Web search** (`LUMEN_WEB_SEARCH=1` or `0` overrides it). Direct Anthropic, and `api.openai.com` models served by `/responses`, then search on the provider's side: your queries leave the computer and each search is billed, USD 10 per 1,000, on top of the tokens. It is not limited by Plan mode or the command sandbox, as `web_fetch` is not. An [administrator](administrator-policy.md) can forbid it.
- Lumen Native and direct providers share the built-in tools: `list_dir`, `read_file`, `write_file`, `file_hash`, `replace_in_file`, `apply_patch`, `edit`, `search_files`, `glob`, `run_command`, `web_fetch`, `todo`, [`request_secret` and `wait_for_user`](#secrets-and-steps-by-hand), and `task` (native only). Write tools accept `expected_hash` for optimistic concurrency. `search_files` reads its query as a [regular expression](search.md#regular-expressions); `literal: true` searches the text as written.
- `apply_patch` and `edit` apply diff-based changes atomically across one or more workspace files: unified diffs (`--- a/path`, `+++ b/path`, `@@ -a,b +c,d @@`, with `/dev/null` to create or delete) or search/replace blocks (`*** Update File: path` with `<<<<<<< SEARCH` / `=======` / `>>>>>>> REPLACE`, `*** Add File:`, `*** Delete File:`), plus an `edits` array. Context matching tolerates indentation and trailing whitespace drift, keeps the file's own context lines, rejects path escapes and symlink targets, and makes no writes when any file fails. Failure text names the hunk or block, shows nearby file lines, and tells the model what to fix.

## External agents

Claude Code, Codex and every ACP agent run behind their own machine protocols, so their tool calls, approvals, questions, plans and usage arrive as data instead of terminal text. Each turn spawns the agent CLI, resumes its stored session, streams the answer into the transcript and tears the process down (a crash shows the exit status and the last stderr lines). An ACP turn also [goes on while the app is closed](#turns-that-outlive-the-app).

| Provider | Process and protocol |
|---|---|
| `claude-cli` | `claude -p --input-format stream-json --output-format stream-json --permission-prompt-tool stdio`: permission prompts, `AskUserQuestion` and `ExitPlanMode` arrive as `control_request` messages and are answered with a `control_response`; `--resume <session id>` continues the conversation. Without an approval channel the CLI still runs one-shot. |
| `codex-cli` | `codex app-server` (JSON-RPC): `thread/start` or `thread/resume`, `turn/start`, `turn/interrupt`; command, file-change, permission, user-input and MCP-elicitation requests are answered from Lumen. Without an approval channel it still runs `codex exec`. |
| `acp-<agent>` | Agent Client Protocol (JSON-RPC 2.0 over stdio): `initialize`, `session/new` (or `session/resume` / `session/load` for a stored session), `session/prompt`, `session/update`, `session/request_permission`, `elicitation/create`, `fs/read_text_file`, `fs/write_text_file` and `terminal/*`. Built in: OMP, OpenCode, Gemini CLI, Goose, Kimi, Qwen Code, Copilot, Cursor Agent, Auggie, Cline, CodeBuddy, Kilo, MiMo, Hermes, Devin, Droid, Grok and Qoder CN; only installed ones appear in the model picker. |

- **Subagents** (Claude Code's Task/Agent tool): their messages and tool calls are listed under the call that runs them, never mixed into the reply. A collapsed running task shows its latest step; **Stop this subagent** ends that task and the turn goes on.
- **What ACP agents may report**: notices show as status lines; context compaction and plans get their own rows; a subagent session is listed with its work under its own row, and the turn stays open while one says it is still working (up to ten minutes without a message).
- **Tokens of ACP turns** come from the agent's answer to the prompt. An agent that states none records no tokens; a cost it states is still recorded.
- **Slash commands** that are not Lumen's go to the agent as typed (`/review`, your `~/.claude/commands`, plugin commands), and the suggestion list includes the commands the agent reports.
- **Approvals** use the normal approval card. Where a choice can be remembered, **Always allow** covers what its label names and no more: the exact command, the domain of a web page, or one MCP tool; typing a reason in the composer and pressing **Deny** sends it to the agent (Claude Code and Codex). Under **Run without asking** the agent's tool calls are approved but questions and plan reviews still ask you. Under **Ask first** and **Edit freely**, Codex asks before each command and patch; Codex older than 0.149 still runs commands it considers safe without asking.
- **Question card**: tabs per question, numbered options (press `1`–`9` while the composer is empty), multi-select, and a typed answer from the composer (Enter). A single choice moves to the next unanswered question; **Submit answers** (or Enter) sends them. Answered cards leave an `ask_user` row in the transcript.
- **Plan review card**: the plan the agent proposes (Claude `ExitPlanMode`, ACP plan approval). **Approve plan** (Enter with an empty composer) lets it start; **Keep planning** sends the composer text back as feedback.
- **Files and commands**: `fs/*` is confined to the workspace (no `..`, no symlink escapes, no writes inside `.git`); writes show a diff approval first unless you already approved an edit this turn, and are refused under **Plan only**. `terminal/*` runs the requested program with its arguments directly (never through a shell string), with bounded output, after an approval.
- **Sessions resume** across turns and restarts while the chat transcript still matches the agent's memory (`agent_sessions.json`); rewinding, retrying, compaction or switching the provider starts a fresh agent session and replays the visible history.
- **Cancel** (`Esc`/Stop) interrupts the turn (`session/cancel`, a Claude `interrupt` request, Codex `turn/interrupt`), answers every open prompt as cancelled and kills the process tree if the agent does not stop within eight seconds.
- Add your own ACP agent in `<data dir>/acp_agents.json`: `[{"id": "my-agent", "label": "My agent", "command": "my-agent", "args": ["--acp"], "env": {"KEY": "value"}}]` (ids are lower-case letters, digits, `-` and `_`; an entry with a built-in id replaces it).
- **ACP registry**: the agent catalog's **Browse registry** reads the public [ACP registry](https://agentclientprotocol.com/get-started/registry). Each row shows the command **Add** would save. Package agents run through `npx` or `uvx` at a fixed version and are fetched on their first start. A binary-only agent can be added once its program is on `PATH`; Lumen does not download archives. The administrator's `providers` list applies. **Remove** only removes agents added this way.
- **Changed agent programs**: Lumen records a SHA-256 of each agent program on its first start (chat agents and terminal launches). When the file differs later, nothing starts until you allow it, with the path and the old and new versions and hashes. Updates cause this too; the dialog says whether the version moved. Only the started file is hashed, not the packages it loads.

- **Lumen's MCP servers** (the user's `mcp.json`, the trusted workspace file and plugin servers; none in Plan mode) are handed to the agent: ACP `mcpServers` of the session calls, Claude Code `--mcp-config <private temp file>` removed after the turn, Codex `config` overrides `mcp_servers.<name>` of `thread/start|resume` (the agent's own configured servers stay).
- **MCP elicitation** from an MCP server inside Claude Code uses the question card: a form becomes one question per field, a request without fields becomes Accept / Decline, a link request shows the URL and asks Accept / Decline (open the link yourself). No approval channel or an unknown mode answers decline; dismissing the card cancels. Claude Code receives the workspace's [gate hooks](extensions.md#gate-hooks) as `hook_callback`s registered in `initialize`; without gates Lumen registers none.
- **Codex file changes** show the diff of every file with one toggle per hunk. Codex applies a change as a whole, so a partial pick accepts it and then, once Codex reports it done, writes the accepted hunks back (declined hunks reverted) when the file is still exactly as Codex left it, and tells the agent through `turn/steer`. Declining with a typed reason sends the reason the same way. A diff Lumen cannot apply to the file as it is now falls back to a plain yes/no card.
- **Per-agent ACP behaviour**: Grok runs `grok agent [--always-approve] stdio` and signs in with `XAI_API_KEY` when set and offered, else its cached login (it never opens an interactive sign-in); OpenCode gets `OPENCODE_CLIENT=acp` and `OPENCODE_ENABLE_QUESTION_TOOL=false`; Droid gets its updater switched off and its autonomy option (`category: mode`) set to `normal` (ask) or `auto-high` (full access) and checked in the reply; Antigravity (`agy acp`) gets `--dangerously-skip-permissions` in full access and its self-update switched off.
- **Cost of resumed sessions**: ACP agents report the cost of the whole session. Lumen records the figure after each turn (`agent_sessions.json`) and charges a resumed turn only the difference; a replayed `session/load` does not count, and a session whose earlier cost was never recorded charges nothing for that turn instead of the whole session again.

Limits: a denial reason is delivered to Claude Code (permission `message`) and Codex (steering message); ACP's permission reply has no field for it. The ACP `terminal/*` and `fs/*` methods are offered but many agents ignore them and use their own tools.

### Turns that outlive the app

On macOS and Linux the [terminal daemon](terminal.md) that keeps shells also keeps the agent of an ACP turn. Quitting Lumen, or a crash, leaves the turn running; the next launch joins it, rebuilds the reply and brings back the cards the agent is waiting on. On Windows this needs the terminal daemon opt-in (`LUMEN_WINDOWS_TERMINAL_DAEMON=1`).

- The daemon only passes lines along. It never answers the agent: a permission request, a question, a file read or write or a command waits until you are back.
- Only one window holds a turn. A second window leaves it alone.
- **Stop** ends the agent as usual. So does `terminal-daemon restart`, which ends every shell too.
- An agent nobody is attached to is ended after two hours without output. Its lines are kept for a day, so a finished answer is still collected. After that, or after a reboot, the reply is marked interrupted and offers retry.
- The daemon keeps up to 16 MiB of a turn's lines in memory, never on disk. A turn that outgrows it loses its oldest lines, which the rebuilt reply says. Lines the app has not received are never dropped; the agent waits instead.
- The agent's program is checked (changed-program prompt, administrator policy) before it starts, and the policy again when the turn is joined. Its environment goes to the daemon over the authenticated socket only. Protected files the agent changed while the app was closed are asked about when the turn ends.
- That question needs the turn to be joined again. The files as they were when the turn began are held only in the daemon's memory, with the turn, so there is nothing to compare or put back after a reboot, after `terminal-daemon restart`, or once the daemon dropped the lines (a day). The reply is then marked interrupted: check `.claude/settings.json`, `.lumen/mcp.json` and the other [protected files](extensions.md#protected-files) yourself. A changed gate hook file still refuses every tool call until you review it.
- A secret you type into an agent's password field is sent to the agent as any answer is, so it stays in the daemon's memory with the turn's lines. The transcript shows it masked, and a joined turn does not ask for it again.
- The [evidence ledger](evidence-and-costs.md) records a call of a joined turn once. A call that ends while the app is closed is recorded when the turn is joined.
- Claude Code and Codex turns, subagent runs, headless commands (`lumen ask`, the queue) and a daemon that is unavailable or of an older version run the agent inside the app, where closing the app ends the turn. Commands Lumen runs for the agent (`terminal/*`) end with the app either way.

## Always-allowed commands

Under **Ask first** and **Edit freely** the built-in agent's card can save a command for this project (**Always allow this exact command in this project**). The saved entry is bound to the exact command and arguments, the content of the workspace scripts it runs (including `Makefile`, `package.json` and `justfile` for their runners, and where a symlink points), the variables Lumen adds for the folder, and its network destinations (URLs in the command and, for git network commands, the repository's remotes). Any difference asks again and the card says what changed. Scripts that a bound script calls in turn are not followed.

The dashboard card offers one-click approval only for a shell command made of literal words, joined by `;`, `&&`, `||` or `|`, with nothing high-risk in it. Quotes, escapes, variables, substitutions, patterns, redirections, several lines and every other kind of tool call are approved on the chat card, where the whole request is shown.

Risky commands, commands with variables or substitutions, and commands whose script cannot be pinned down (such as a glob) are never saved. **Settings → Repository → Always-allowed commands** lists the entries with what each is bound to and **Revoke**; `/approvals rules` and `/approvals forget N` do the same. [Gate hooks](extensions.md#gate-hooks) and protected files are decided before saved commands.

## Command sandbox

**Settings → Agents → Command sandbox** confines the shell commands Lumen runs for agents. It applies from the next command, under every permission, **Full access** included. A new installation starts with **Workspace** on macOS and on Linux where `bwrap` works; an existing one keeps what it has, and other systems start with **Off**. The card of a command says whether it runs inside the sandbox.

| Level | Files | Network |
| --- | --- | --- |
| Off | Your account's full access | On |
| Workspace | Writes only to the workspace and temporary folders. Key and credential folders cannot be read or written | On |
| No network | Same as Workspace | Off. The agent can ask to allow it for one command |
| Ask to leave | Same as Workspace | As No network. See below |

It covers `run_command` of Lumen Native and the direct providers (subagents included) and the terminals Lumen starts for ACP agents. It does not cover agent CLIs that run their own commands (use their sandbox), terminal panes, `!` and `/run` commands you type, hooks that are no gate, MCP servers or plugins. A workspace [gate hook](extensions.md#gate-hooks) runs in the sandbox as well, unless its trusted entry says `"sandbox": false`; such a hook runs what the agent wrote with your full access. Language servers, formatters and the compiler check run in the sandbox too, because they run what the project says. They only read the project, and write its build folders and a private temporary folder; see [language servers](lsp.md).

- **Fail closed.** If the level cannot be enforced, the command is refused; it never runs unconfined. A workspace that is your home folder or holds it is refused too.
- **Network.** Under **No network** the agent may set `network: true` on a command. The card then says so, and only a person can approve it: no mode, saved command, automatic policy or unattended run does. ACP terminals cannot ask, so their network stays off.
- **Ask to leave.** Offered on macOS and Linux. In `ask` approvals, `run_command` of Lumen Native and the direct providers runs inside the sandbox without a card, deletes included, and the chat records it as run without asking. You are asked when the agent needs the network (`network: true`) or must leave the sandbox (`outside_sandbox: true`); no mode, saved command or unattended run answers either. The card says that a command leaves the sandbox in a line of its own. Gate hooks, the administrator policy and typed secrets ask as before. Other tools ask as before.
- **What programs run later.** Whenever the sandbox is on, commands cannot write, at the top of the workspace or a temporary folder: `.agents`, `.bazelrc`, `.cargo`, `.claude`, `.codex`, `.cursor`, `.devcontainer`, `.devcontainer.json`, `.dir-locals.el`, `.envrc`, `.exrc`, `.gemini`, `.githooks`, `.husky`, `.idea`, `.lumen`, `.mcp.json`, `.mise.toml`, `mise.toml`, `.npmrc`, `.nvim.lua`, `.pnpmfile.cjs`, `rust-toolchain`, `rust-toolchain.toml`, `.tool-versions`, `.vscode`, `.yarnrc.yml` and `.zed`. Editors, agents, shells and package managers run what these hold. Build files (`Makefile`, `package.json`, `build.rs`) stay writable and carry code that you run later.
- **Allowed hosts (macOS and Linux).** Under No network you can list hosts (`crates.io, *.github.com`) that `run_command` still reaches, on ports 80 and 443. `host:8443` opens that port instead. Lumen sets `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` to a proxy on loopback, and the sandbox lets the command connect to that port only. On Linux the port exists only inside the sandbox. A program that ignores these variables, and every protocol other than HTTP and HTTPS tunnels, is refused. The proxy checks the host a client names and does not look inside the tunnel, so a listed host that accepts uploads, or a shared CDN behind it, can carry data out. A listed name that resolves to a private or loopback address is refused; write `localhost` or the address to reach one. So is a listed name that resolves to any address of this computer, a public one too: the proxy answers 403 and says so. To allow it, list the address itself and connect to it by that address. Lumen's proxy connects directly, not through your HTTP proxy setting.
- **Hidden credentials.** `.ssh`, `.aws`, `.azure`, `.gnupg`, `.kube`, `.okta`, the cloud, GitHub and Git credential files, `.netrc`, `.npmrc`, `.pypirc`, `.vault-token`, Docker, Terraform, Cargo and agent sign-in files, the keychain files, the profiles of Firefox, LibreWolf, Zen, Chrome, Chromium, Brave, Edge, Vivaldi, Opera, Arc and Safari (on Linux also as Snap and Flatpak packages), the places `KUBECONFIG`, `GNUPGHOME` and similar variables name, and Lumen's data folder. Other files stay readable, including `.env` files in the workspace and environment variables an ACP terminal inherits.
- **Secrets you typed.** A command reads the [secret file](#secrets-and-steps-by-hand) made for it and no other command's.
- **Git.** Commits work, also in linked worktrees. What git takes configuration or programs from is read-only (`config`, `hooks`, `commondir` and the like, the folder `core.hooksPath` names, and the state of a stopped rebase), because git runs what they name later, outside the sandbox. So a command cannot continue a rebase, and on macOS not start one. Run `git init`, `git config`, `git remote add`, `git worktree add` and `git submodule add` yourself. On Linux the data of submodules (`.git/modules`) is read-only too, so commit inside a submodule yourself.
- **Nested repositories.** A command can make a repository inside the project whose configuration names a program. Lumen's own git commands do not start it. A `git status` in a terminal does, Lumen's integrated terminal included, and a shell prompt that shows the state of git runs one by itself when it appears. Look at new folders with a `.git` of their own before you work in a terminal there.
- **Nothing runs on.** What a command leaves in the background ends with it.
- **Tools.** Caches in your home folder (`~/.cargo`, `~/.npm`) are not writable. ACP terminals keep your `HOME`, so a tool that writes there fails. Set the level to Off for that work.

| System | Enforced by | Notes |
| --- | --- | --- |
| macOS | `sandbox-exec` (Seatbelt), deny by default | No Apple events, `open`, `launchctl`, preference writes, keychain service or setuid programs (`ps`, `sudo`). Unix sockets only inside the workspace and the sandbox's temporary folder, plus name lookup |
| Linux with `bwrap` | bubblewrap: read-only system, writable binds, private `/tmp`, empty `/run`, own PID namespace, and a system call filter | No Unix sockets, also not for a build's own use (`socketpair` works), no `io_uring`, no 32-bit programs, no namespaces of its own (the sandbox of Chromium, rootless containers). While a command runs, empty folders such as `.vscode` can appear in the workspace; they keep a missing name closed and go when it ends. A link in the place of `.claude`, `.vscode` and the like, or a folder that ignores case, refuses the command |
| Linux without a working `bwrap` | Nothing | Commands are refused, and Settings says what is missing: the package `bubblewrap`, an AppArmor profile, or namespaces that a container does not allow. In such a container, the container itself is the limit: choose Off there |
| Windows 11 24H2 or later with `wxc-exec.exe` | [Microsoft MXC](https://github.com/microsoft/mxc) process container | No host list and no Ask to leave. Not yet tried with the real helper. See below |
| Windows without it | Nothing | Commands are refused. See below |

Windows has no command sandbox by itself. Lumen uses Microsoft's helper when you install it: take `wxc-exec.exe` for your processor from `mxc-release-binaries.zip` of an [MXC release](https://github.com/microsoft/mxc/releases) (MIT licence) and put it, as an administrator, at `C:\Program Files\MXC\wxc-exec.exe`; then restart Lumen. It needs the Windows update of August 2026 or later. Lumen uses it only from there, only when it is signed by Microsoft, and only after a trial in which it refused what it must refuse, for which the computer must be on a network when Lumen starts. Microsoft's helper [sends diagnostic data to Microsoft](https://github.com/microsoft/mxc/blob/main/docs/telemetry.md) about each run, which no setting turns off.

With or without it, each agent command on Windows runs in a Job Object, so what it leaves running ends with it. That is process containment, not a sandbox: it limits neither files nor the network.

The level is stored in `command-sandbox.json` in the data folder. A damaged file means **No network**.

## Secrets and steps by hand

Lumen Native and the direct providers have two tools that only you can answer. Their cards stay up for 30 minutes.

**`request_secret`** asks for a named value (an API key, a token, a password) and says why. Type or paste it into the masked field, on the computer or on a paired phone, and press **Send**; **Decline** tells the agent you did not give it.

- The value goes to the agent's next `run_command` only, as the environment variable it named. With `as_file` the variable holds the path of a file only you can read (mode 0600 on macOS and Linux), which is overwritten and deleted when the command ends.
- That command is shown for approval first, whatever the permission or saved commands say, and the card names the secret it receives.
- The model never sees the value. For the rest of the turn it is masked in what commands print (also in hex, base64 and percent encoding, and when only part of it is shown) and in what later tools return. A file that contains it is recorded without content, so no checkpoint keeps it.
- Lumen keeps it only in memory and overwrites its copy when the turn ends. The operating system's copy in the command's environment is outside that.
- Words typed in the composer are never taken as the secret and are not sent while the card is up.

Masking covers plain and encoded text. It cannot recognise a value a command encrypts, reorders or sends somewhere else, and a command that writes it to a file leaves it there. Read the command before you allow it. Values shorter than 4 characters are refused.

**`wait_for_user`** pauses for a step only you can do, such as approving a sign-in. Press **Done**, press **I can't**, or type a reply in the composer to send it to the agent instead.

Runs nobody watches (headless, automations without an approval channel, bots) get an error that tells the agent no one can answer. Chats on a [remote host](remote-companion.md#chats-on-a-host) and the SSH REPL cannot take a secret, because it would have to cross the link or be echoed; set it on that machine. Steps work there. Subagents and external agents do not have these tools.

## Diff approval cards

File-editing calls open an approval card with the real diff before anything is written:

- One **Allow** and one **Deny** answer for the whole change, and both show their key. Write why, or what to do instead, in the field beside them to send it with the denial. **Stop run** ends the turn.
- **Choose parts** shows **Deny file** / **Allow file** on each file, **Skip** / **Allow** on each hunk and the **Inline** / **Split** switch for a change with more than one part. Skipped parts stay skipped when the choices are hidden again, and the primary button says how many parts it approves. Colours, gutters and syntax highlighting match the Source Control diff viewer.
- A card says **Can't be undone** only when Lumen knows it: a deletion of files, data or history, a force push, or a change outside what checkpoints cover, also behind `sudo` and the like. For a command that Lumen does not know, that no sandbox holds and no checkpoint keeps, the card says so and does not highlight **Allow**.
- When the selection is partial, only the approved preview hunks are applied. A file that changed after the preview is rejected so the model can re-read it.
- A truncated preview (very large patch) is decided as a whole.

## Changed files and rollback

After a turn that edited files, the assistant message shows the changed-files list with per-file actions and line totals.

- **Undo changes** on the latest turn's card puts the files back to how they were before it; on an earlier card, **Undo from here** takes that turn and all later ones back. The card lists what each file gets, then **Confirm undo** / **Cancel**. `/rewind files [n]` instead restores to the end of a turn.
- Checkpoints snapshot every file an editing tool changed (created, modified or deleted) as content-addressed objects under `<data dir>/checkpoints/`, bounded to 200 turns, 200 files per turn, 2 MiB per object and 64 MiB of objects. Larger files are still listed but cannot be rolled back. `run_command` also snapshots workspace files before and after the command with a bounded walk (skipping `.git`, `.lumen`, dependency and build folders), so files a shell command creates, edits or deletes are rolled back with the turn.
- Restoring validates every relative path and refuses symlinks, `..`, absolute paths, and protected `.git` / `.lumen` targets. Files created after the chosen turn are removed and files deleted before it are restored.

## Web fetch and todo tools

`web_fetch` retrieves public `http://` and `https://` URLs and returns readable text. The policy is strict: only those two schemes, no credentials in the URL, no loopback, private, link-local, carrier-grade NAT, multicast or broadcast addresses after DNS resolution (including numeric host aliases such as decimal or hexadecimal IPv4), at most 5 redirects with every hop re-validated, a 15-second budget, a 2 MiB body cap, a 40,000-character text cap, and readable content types only. Each hop resolves the host once, validates every resolved address, and connects only to those validated addresses with the original `Host` header and TLS name, so a DNS server that answers differently on a second lookup cannot redirect the request. HTML scripts, styles, comments and tags are stripped and entities decoded.

`todo` replaces the workspace task list stored in `.lumen/todos.json` (up to 50 items). The chat shows the list in a panel above the composer with completed, in-progress and pending states. Both tools are allowed in Plan mode and need no approval.

## Queued messages

While a turn runs, `Enter` queues the draft instead of sending it. Queued prompts appear as cards above the composer, first to send first, with a numbered row each (a prompt with more lines shows `+N lines`; hover shows the whole text). Each row has buttons to **send now** (stops the running reply and starts that prompt at once), **edit** (moves the text back into the composer, ahead of any draft already there), **move up**, **move down** (hidden when only one prompt is queued) and **remove**. The card lists up to six rows and then `+N more`. A window too short for all of them lists fewer: `+N more` then turns to the next page, and **Back to start** returns. The composer always stays in the window. At most 32 prompts wait.

## Large pastes

Pasting more than 8,000 characters into the composer opens a review card instead of flooding the draft: it shows the character and line counts and the first 420 characters in a monospaced preview. **Insert** (`Enter`) puts the whole text into the composer, **Save as file** writes it under `<data dir>/pastes/paste-<timestamp>.txt` and inserts that path, and **Cancel** (`Esc`) discards it.

## Trimming older context

A long chat sends old tool logs, screenshots and pasted files again with every prompt. A **shake** leaves them out of later requests. The chat itself keeps them.

```text
/shake                    tool logs, images and blocks
/shake tools|images|blocks   one kind only
/shake preview            say what would be left out, change nothing
/shake undo               send everything in full again
```

- A tool log becomes a list of its calls. A long fenced or XML block keeps its first lines. Both name `shake:<id>`, and the model reads the whole text back with `read_file`. The texts are kept in `<data dir>/shake/` (private files, removed after 7 days without use and written again when a turn names them).
- An image is not sent again and cannot be read back by the model. `/shake undo` or attaching it again brings it back.
- `/shake` keeps the last exchange whole. The built-in agent and the direct Anthropic and Gemini providers also shake on their own before a turn, keeping the last four turns whole, when the history is close to the budget, when the provider's prompt cache has expired or the model changed, or when the saving repays re-reading the rest. Set `LUMEN_SHAKE` to `manual` to keep only the command, or `off` to turn shaking off.
- Claude Code, Codex and ACP agents manage their own context: `/shake` and `/compact` go to the agent when it has such a command. Ollama and chat-only models are not shaken.
- During a long tool loop, old results and long tool arguments are cleared the same way, with the same `shake:` references.
- The Context panel shows how much is left out.

### Attached files in saved chats

An `@file` expansion is saved inside the chat so later turns can send it again. Lumen takes the file text out of the saved chat in two cases:

- A shake cuts a block of an attached file (`/shake`, `/shake blocks` or the automatic shake).
- The attached files of one prompt are longer than 32,000 characters. This happens when the prompt is sent.

The chat then keeps only a stand-in that names `shake:<id>`, without any line of the cut files. The text itself is in `<data dir>/shake/`, where `read_file shake:<id>` and `/shake undo` find it. It is removed after 7 days without use. After that, `/shake undo` restores the typed prompt only and says the attachment has expired.

- `/shake undo` never puts an expansion over 32,000 characters back into the saved chat. Later turns send the stand-in.
- A provider without `read_file`, such as Ollama, sees only the stand-in in later turns.
- If the text cannot be written to `<data dir>/shake/`, it stays in the chat.
- Deleting the chat removes the stored text, unless another chat still refers to it.
- Journal and backup copies written before the text was taken out keep it until Lumen rewrites them.

## File mentions

Typing `@` after whitespace (or at the start of the draft) opens a file popover above the composer. It ranks workspace files with the same fuzzy scorer as Quick Open (file name matches beat folder matches, `src/ma` matches by segment, recent files first) and shows up to eight rows with the folder on the right. `Up`/`Down` select, `Tab` or `Enter` replace the whole `@token` with `@path ` (an existing following space is reused), `Esc` dismisses the popover until the token changes, and a click inserts a row. The first `@` builds the file index in the background and the popover says "Indexing workspace files…" until it is ready. Paths that contain whitespace are not offered because they cannot be written as one mention. The attached text is kept with the message, so later turns see the file as it was when you sent it. [Attached files in saved chats](#attached-files-in-saved-chats) says when it moves out of the chat.

## Image previews

Press a staged image chip in the composer, or an attachment chip above a sent message, to open the image full size over the window. The picture is scaled down to fit (never up), the caption shows the file name, the pixel size and, for a set, `n of N`. `Left`/`Right` (or the arrow buttons) step through the images of the same message or draft, `Esc` or a click outside closes it. Stored images are re-verified against their content hash before they are shown; a missing or altered file shows "This image can no longer be read." instead.

## Slash suggestions

While the draft starts with `/` and has no whitespace yet, a suggestion popover above the composer lists built-in commands, enabled skills, custom commands (workspace and `~/.claude/commands`), the agent's own commands and MCP prompts dynamically (refreshed while open, including after `list_changed`). Up/Down select, Tab or Enter accepts the row, Escape dismisses it for that draft; clicking a row accepts it, the hovered row is tinted, and a thin scroll thumb shows the window position when more than six rows match; typing a non-slash draft hides the popover with no layout change.

## MCP resources and prompts

```text
/mcp-prompts              list prompts offered by configured MCP servers
/mcp-resources            list resources offered by configured MCP servers
/mcp-read [server] <uri>  read one resource into the session
/mcp:<server>:<prompt> [arguments]   expand a prompt and send it as a user turn
```

Prompt arguments map positionally, or by `key=value` for prompts with several arguments. Resources and prompts are bounded (256 entries, 32 KiB text) and redacted with the server's configured secrets.

For credential precedence and variables, see [Environment variables](../reference/environment.md) and [File formats](../reference/file-formats.md).

A server with the Skills extension (`io.modelcontextprotocol/skills`) lists its skills as `/mcp:<server>:skill-<path>`. Picking one loads its `SKILL.md`, checked against the size and digest the server listed. The model does not pick server skills by itself, and supporting files are not fetched.

## Usage, cost and stats

Every turn that reports usage appends one JSON object to `usage.jsonl` in the data directory (`ts`, `session_id`, `workspace`, `provider`, `model`, `input_tokens`, `output_tokens`, `cached_tokens`, `cost_usd`). The ledger is capped at 256 KiB and compacted to its newest rows when it would pass the cap.

Open the **Usage & cost** page with `/stats` or the command palette (`Open usage & cost`). It shows:

- Totals for the selected range: tokens, cost, turns and sessions.
- Native bar charts of tokens and cost per day (plain rectangles, UTC days).
- Usage by model with input, output, cached tokens, turns and cost.
- Usage by session, including session message totals and error counts.
- A date-range filter (`7d`, `30d`, `90d`, `All`) and **Export CSV**, which writes `<data dir>/exports/usage-<timestamp>.csv` for the active range.

## Account profiles

Profiles keep named API key sets, base URLs, default models and optional `models` entries for one provider each (OpenGateway, OpenAI-compatible, Anthropic, Gemini or Ollama). Saving a profile writes that provider's section. They live in the private provider config JSON (`LUMEN_PROVIDER_CONFIG`, or `<data dir>/provider.json` when that variable is unset), mode 0600; API keys are never written to `sessions.json` and the UI shows only a key count.

- **Settings → AI Accounts** lists every profile with **Use**, **Edit** and **Remove**, plus a form for name, base URL, API keys (comma or newline separated), default model and optional `id=Name` model entries.
- The model picker header shows an **Account: <name>** chip that cycles to the next profile.
- `/account` lists profiles and opens the Settings section; `/account <name>` switches to that profile.
- Switching mirrors the profile into the `opengateway` block of the provider config file and rediscovers the providers; the profile's default model is selected when the registry exposes it. Because discovery reads `LUMEN_PROVIDER_CONFIG` at startup and on switch, set that variable to the same path for profile keys and base URLs to apply. Environment variables keep their documented precedence.
- The Accounts section shows the provider response headers captured from the last HTTP turn — rate-limit remaining/limit, reset window, `Retry-After` and request id — alongside the newest rate-limit or quota event found in the transcripts (such as a 429 or usage-limit failure). The composition footer adds a compact provider chip whose tooltip repeats the header figures; when no headers are present the row and chip stay hidden.

## Skills and commands

The **Skills & commands** page (`/skills`, or palette `Open skills & commands`) lists skills (`<root>/skills/<name>/SKILL.md`) and custom slash commands (`<root>/commands/**/*.md`) from `.claude`, `.agents` and `.lumen` in the user home and the workspace. Workspace entries shadow user entries of the same kind and name.

- Each row shows the kind, name, description, scope (`user` or `workspace`), root and file path.
- **On/Off** and **Enable/Disable** toggle the entry; disabled paths persist in `<data dir>/skills-state.json`. Disabled skills are removed from the system-prompt skills index on the next turn, and a disabled workspace command is refused by the slash router with a message pointing to the page.
- **Open** opens the file in the inspector editor; **New skill** and **New command** create templated files under `.lumen/skills/<name>/SKILL.md` and `.lumen/commands/<name>.md` without overwriting existing ones.
- **Remove** (press twice) moves a user or workspace skill folder, or a command file, to the Trash; `/undelete` brings it back. `lumen skills remove --skill NAME` does the same. A plugin's skills go with the plugin.
- `/skills new` and `/skills command` open the page and create the respective template.
- **Save as skill** (`/save-skill [name]` in a finished chat, or the button on its Evidence page) drafts `.lumen/skills/<name>/SKILL.md` with when to use it, the steps and the checks. The chat's model writes the draft from the transcript and the evidence ledger; the model for side work is asked first when you picked one. Secrets, home folder paths and tool output are left out of what the model reads. The draft opens in the editor **unsaved**: read and change it, then save. Nothing is a skill before that, and what you save is what gets approved. When no model answers, the draft lists the requests, commands, files and passing checks that were recorded.
- The project instruction files (`LUMEN.md`, `AGENTS.md`, `CLAUDE.md`) are listed too. They cannot be switched off, shared or removed there.
- Each row shows when its text reaches the model and about how many tokens it costs. Instruction files are **always loaded**. Skills and commands are **on demand**: a listed skill adds only its name and description to every request (the `+N always` figure), and its text is read when it is used.

### Approved contents

Lumen records the SHA-256 of every skill folder (the skill file and everything beside it), command file and project instruction file in `<data dir>/content-pins.json`, with the commit of the repository it was in. The first time Lumen sees an item it approves it without asking. When the contents change afterwards (a `git pull`, a plugin update, **Update** on an installed skill, another program or the agent writing to it):

- A changed skill is left out of the skills list sent to the model, and `/skill:<name>` refuses it. A changed command is refused.
- A changed instruction file is replaced in the prompt by the version you approved.
- The chat says once which items are held back. The Context panel marks a changed instruction file.
- A skill folder too large to check (over 32 MB, 512 files or 12 levels deep) is held back and cannot be approved until it is smaller. When a turn starts, very large skills may be left out of the chat's note; they are still checked before the model is offered them.

On the Skills page, **Review** shows the difference (with hidden characters written out) and **Approve** accepts exactly what was shown; if the files changed again meanwhile, the new difference is shown first. Going back to a version approved earlier, as a branch switch does, asks nothing. An edit you save in Lumen's editor over approved contents stays approved. If `content-pins.json` cannot be read, everything it covers is held back; delete the file to start over with what is on disk.

Agent programs that run on their own (Claude Code, Codex and ACP agents) read their instruction files and skills themselves; Lumen cannot hold those back.

### Warnings

The page and the skill import preview point out, with file and line:

- invisible or direction-changing characters,
- commands that download code and run it,
- commands that read or copy a credential file,
- long encoded data.

These are pattern checks to help a reading, not a guarantee. A warning does not switch anything off.

## Goals with a check, and review

`/goal [objective] --check <command>` lets a command decide when the goal is met. It runs after each turn. A failure is sent back to the agent, at most five times, and the loop pauses when the same failure returns, spending is paused or you press Stop. Two failures are the same when exit code and output match, ignoring only durations, times, dates, addresses and process ids, so a changed count is progress. The loop belongs to the chat where you set it; turns and Stop in other chats leave it alone. The check runs at your command sandbox level. Without `--check`, an agent with its own `/goal` receives it.

`/review [focus]` has one read-only reviewer with a fresh context read the uncommitted changes. Its findings become review notes on the diff. An agent with its own `/review` receives the command instead.

## Subagents

```text
/spawn <scout|reviewer|worker|tester> <prompt>
/agents
/agents show <id>
/agents stop <id>
/agents clear
```

| Role | Behavior |
| --- | --- |
| `scout` | Read-only investigation; always runs with Plan scope |
| `reviewer` | Read-only review; always runs with Plan scope |
| `worker` | Implementation work |
| `tester` | Verification and test work |

The sidebar and transcript roster show live status, elapsed time, tokens, and a stop control. Select an agent to open the bottom sheet with its output and state.

### Subagents the built-in agent starts

The built-in agent, on any of its providers (direct Anthropic and Gemini included), can also delegate by itself with its `task` tool, using the same four roles. When it asks for several subagents in one reply, they work at the same time:

![Three subagents working at the same time, each with its latest step, token and cost total and a stop button](../screenshots/subagents.png)

- **How many at once.** Four by default. Change it with **Settings → Agent → Subagents at once** (1, 2, 4 or 8). The others wait their turn, and the results reach the model in the order it asked.
- **Progress.** Each running subagent has its own line with its latest step, what it has spent so far (tokens and cost) and a **Stop this subagent** button, also while the run is folded. Open the line to see everything it did.
- **Permissions.** A subagent has the same permission as the turn that started it, and `scout` and `reviewer` stay in Plan scope. Approvals arrive one at a time, and each card names the subagent that asks, also on the phone.
- **Changing files.** Edits and commands of sibling subagents take turns. If one subagent changed a file after another last read it, the second one's edit is refused and it has to read the file again, so no edit is silently overwritten. A shell command is not checked before it runs.
- **Failures and stops.** A subagent that fails or is stopped reports that to the model; the others carry on. A rate-limited request is retried after a pause that all of them respect. **Stop** ends every subagent of the turn.
- **Cost.** Each subagent's usage counts toward the reply and the chat totals. **Subagent token budget** caps each one.

## Timeline and rendering

- User bubbles, thought and tool timeline, Markdown headings, lists, quotes, tables, inline code, `[label](target)` links (web URLs open in the browser, file paths open in the viewer; a label that wraps keeps every line pressable), syntax-highlighted fenced code, and copy buttons
- Grouped tool cards and error states
- Approval cards with diff previews, per-file and per-hunk controls, and Deny / Approve buttons
- Changed-files list per turn with confirmed file restore to a chosen turn
- `Cmd/Ctrl+K` command palette for models, effort, mode, stopping, and export
- `Cmd/Ctrl+F` to search inside chat

## Context and memory

Each request is built from the active model's context window in the in-tree model table (`crates/provider/src/model_table.rs`), with an output reserve (`window / 4`, clamped to 1,024–8,192 tokens). The remaining input budget is shared by the base system prompt, project memory, replayed history and the new prompt.

Token counting uses the best source available and reports which one produced the number:

- **Exact (OpenAI family)** — `gpt-4o`, `gpt-4.1`, `gpt-4.5`, `gpt-5`, `gpt-6`, `o1`/`o3`/`o4` and gateway OpenAI-family ids count with a byte-level BPE tokenizer using `o200k_base`; `gpt-4`, `gpt-3.5` and embedding ids use `cl100k_base`. Vocabulary files are never embedded in the binary: they live under `<data dir>/tokenizers/<encoding>.tiktoken`, load lazily, and download on demand from OpenAI's published encoding URLs with a pinned SHA-256. When the file is missing and cannot be fetched, the count is `estimated`.
- **Exact (provider endpoints)** — when an Anthropic or Gemini API key is configured, Lumen asks `POST /v1/messages/count_tokens` or `POST /v1beta/models/{model}:countTokens` for the structured prompt in the background once the prompt has been unchanged for 0.8 s, and at once when it is sent (connect and total timeouts, 512 KiB input cap, one in-flight request, 32-entry result cache). While the request is pending or after a failure the indicator shows `estimated`.
- **Calibrated heuristic** — DeepSeek, Llama, Gemini without a key and unknown families keep the per-family character-class estimator (DeepSeek, Claude, OpenAI, Llama, generic; CJK and code weighted higher). Measured provider input tokens from completed turns refine a per-family multiplier stored in `token_calibration.json`; calibrated counts are still labelled `estimated`.

The context indicator, Context panel and `/usage` all read the same summary.

- **Automatic compaction** — when the replayable history exceeds the input budget, the oldest turns are summarized with the active model before the turn is sent. The summary is pinned as a `[Compacted earlier session context]` system message at the top of the transcript and the placeholder is replaced when the summary arrives. If the summary call fails, a deterministic local summary is used.
- **Manual `/compact [focus]`** — summarizes older turns with the active model in the background (keeping the newest turns), records the summary call's tokens and cost, and falls back to local compaction when no model is available.
- **Tool history across turns** — completed tool calls keep bounded results (2,000 characters with a truncation note) and are replayed as a tool-activity block on later turns, so the model sees what it already ran.
- **Re-reading files** — within a turn, Lumen Native and the direct Anthropic and Gemini providers do not send a file the model can still see. Reading the same path and range again returns a short note when nothing changed, or only the changed lines when that is shorter. The whole content is sent again when the earlier result has been cleared, in a new or compacted turn, in a subagent and for another range. External agent CLIs manage their own context.
- **Stuck turns** — a turn stops with the reason when the same reads are answered 12 times with nothing new in between, or when old tool results have to be cleared 4 times while the model only re-reads. Send `continue` with guidance, or choose a model with a larger context window.
- **Project memory files** — `LUMEN.md`, `AGENTS.md` and `CLAUDE.md` are read from the repository root down through every parent to the workspace (inclusive), from regular files only, with an 8,000-character per-file cap and a 16,000-character total cap. They are appended to the system prompt and listed in the Context panel with their approximate token cost. A file that changed since it was approved is sent in its approved version until reviewed (see [Approved contents](#approved-contents)).
- **Cost accounting** — usage events carry prompt, cached-prompt and completion tokens. When a provider omits a cost, the model table's input/cached-input/output prices compute it; `/usage` reports cached tokens.
- **Context indicator** — the composer footer shows `used / window · exact` or `used / window · estimated` (yellow near the budget). Click it or run `/context` to open the Context panel with the input budget, output reserve, breakdown, transcript tool count, session usage and memory files.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Provider not ready | `OPENGATEWAY_API_KEY` or `LUMEN_PROVIDER_CONFIG`; Settings General and Agent panes |
| Tool call waiting | Pending approval card and the permission beside the message box; return with `/permission ask` |
| Reply stops at the tool budget | Send "continue" or raise `LUMEN_NATIVE_MAX_TURNS` (1–200) |
| Quota error | The provider error appears in the thread. Check key and billing state |
| Every HTTPS connection times out or is reset during the handshake, while a browser on the same network works | An old firewall or middlebox may drop the larger first message of the post-quantum key exchange. Quit Lumen, set `"tls_disable_post_quantum": true` in `pane_prefs.json` in the data directory, and start it again. TLS 1.3 stays on |
| "the certificate of … was refused" | Add the issuing authority to the computer's trust settings. `lumen doctor` shows which certificate store and proxy are in force |

## Related pages

- [Sessions and history](sessions.md)
- [Composer and command history](command-history.md)
- [Notifications and inbox](notifications.md)
- [Themes and colour schemes](themes.md)
- [Configuration and data directories](../getting-started/configuration.md)
- [Slash commands reference](../reference/slash-commands.md)
- [Security model](../architecture/security.md)


## External agent status

Terminal agents launched from Lumen or run by hand in a terminal pane report live state through three channels. They feed the workspace card dots and **Needs you** pill, the tab strip, notifications and inbox, the status-bar attention pill, and the dashboard lanes.

1. **Managed hooks (primary).** Settings → Agents → **Agent status hooks** opens a consent dialog before any third-party config is written. After consent, Lumen writes a hook script into its data directory (`<data dir>/agent-hooks/scripts/lumen-<agent>-hook.sh` or `.cmd`), starts a loopback server on `127.0.0.1` with a per-launch token, and adds a managed command entry to each agent CLI's own hook config: Claude-family JSON `settings.json` (`hooks`), Gemini `settings.json`, Cursor `hooks.json`, Copilot `hooks/lumen.json`, Codex `config.toml` (`notify`), Kimi `config.toml` (`[[hooks]]`), and the other managed agents in the installer table. Installs are idempotent, keep foreign entries, and refuse an invalid config untouched. Turning the setting off removes only Lumen's entries; when the file was not edited meanwhile the original bytes are restored. The hook re-reads `<data dir>/agent-hooks/endpoint.env` on every call, prints `{}` first so it never blocks the agent, and spools events when the app is down.
2. **OSC 7501 Program Status Protocol.** Agents that write their own state into the terminal stream (Claude Code, Grok, pi, oh-my-pi, Codex, Kimi, Kiro, Qoder) are read directly from the PTY bytes in `lumen-terminal`; the terminal answers the `OSC 7501 ; ?` probe with `terminal.program-status.v1` and the accepted states and kinds (`permission`, `question`, `auth`). A shell prompt (`OSC 133; A`) or full reset ends the program's records.
3. **Title glyphs and foreground process.** Where neither channel speaks, titles are classified from the known glyph sets (Claude `✳` idle and braille/quarter-circle spinners working, Gemini `✦ ⏲ ◇ ✋`, Grok frames, agent-gated permission suffixes and keywords). The terminal's foreground process group is checked for a recognised interactive agent; headless one-shot invocations such as `claude -p` or `codex exec` are excluded.

State is one of `working`, `blocked`, `waiting` or `done`. Precedence is strict: hooks win, OSC 7501 fills in wherever hooks are absent, and titles/process presence cover the rest. A pane with a working hook changes over to OSC only when the hook has said nothing for two minutes and OSC reports another state. After a finished turn, only the start of new work counts. One more hook event is enough for the hook to lead again. Whoever leads, the message and progress from OSC stay visible: they are kept beside the state as `programStatus`. Finishing announcements wait out a 1.5-second quiet window so brief done → working bounces do not announce; a blocked `auth` report waits 3 seconds before notifying so token-refresh spikes stay quiet, while a question or permission escalation publishes immediately. Plugin tool hooks after `Stop` never reopen a finished turn.

Files live under `<data dir>/agent-hooks/`: `endpoint.env`, `last-status.json`, `scripts/`, `spool/` and `install-state/`. The CLI mirrors the settings switch: `lumen agent hooks on|off|status --json` and `lumen agent status --json`.
