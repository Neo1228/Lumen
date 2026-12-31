# Sessions and history

A session groups a chat transcript, title, fork lineage, workspace, and usage totals. Open multiple sessions as tabs and switch or search them from the left sidebar.

## Create and switch sessions

| Task | Method |
| --- | --- |
| New session | `Cmd/Ctrl+N`, `/new [title]`, command palette |
| Switch session | Jump palette `Cmd/Ctrl+J`, `Alt+↑` and `Alt+↓`, macOS `Cmd+Alt+1…9`, other `Ctrl+Shift+1…9` |
| Rename | `/rename <title>`, rename the active tab (`Cmd/Ctrl+R`), or palette **Rename current session…** (a dialog with a title field) |
| Search sessions | `/search <query>` or the sidebar search (also matches workspace names; hover shows the shortcut keycap) |
| Close a tab | `Cmd/Ctrl+W`, or middle-click the tab or a split-pane tab. History stays in the store |
| New tab | The `+` button opens a menu: **New session**, **New terminal**, **Open browser**, **New workspace**, **Tasks** and **Settings**; arrow keys and Enter/Space choose a row |
| Fold sidebar sections | Press the chevron beside **Sessions**; folded sessions keep the header and count, and the choice persists in `workspace-nav.json` |
| Getting started | The sidebar shows a **Getting started** row with a progress ring; press **Hide** to fold it away |
| Usage details | Press the tokens/cost status-bar chip to open the usage popover (session tokens, cached tokens and cost; app provider, totals and cost); Escape or a press outside closes it |
| Delete session | `/delete`, or palette **Delete current session…** (a confirmation that starts on Cancel). Restore the last deletion with `/undelete` |

Session history persists across restarts. Open tabs and the active session return on launch. On macOS and Linux, running [terminal](terminal.md) shells are joined again; on Windows they do not restart automatically.

## Work with history

```text
/retry                 retry the last turn
/undo                  same as /rewind 1
/rewind [n]            rewind the transcript to an earlier turn
/rewind restore        restore the rewound transcript
/rewind files [n]      prepare a workspace file restore to the latest (or n-th earlier) turn
/rewind confirm        apply the pending file restore
/rewind cancel         drop the pending file restore
/clear                 clear messages (/rewind restore brings them back)
/copy                  copy the last answer
/export [--raw] [path] export as Markdown
```

- `/fork [title]` forks the current session into a new session with `parent_id`.
- `/tree` prints the session fork tree.
- `/compact [focus]` summarizes older turns with the active model into a pinned system message while keeping recent messages (deterministic local fallback when no model is available). It requires more than 6 messages. Automatic compaction runs the same path when the conversation no longer fits the model window.
- `/export` writes a Markdown file under `exports/` in the data directory by default, or to the path you give. Palette **Export session…** opens a card with the session title, message and character counts, and the exact destination path before **Export Markdown** writes it.
- Exports hide secrets and home folder paths, from the card, `/export` and the Session history page alike. To keep the original text, turn off **Hide secrets and home folder paths** on the card or use `/export --raw`. Redaction matches known credential shapes, so read a file before you share it.
- **Jump to a prompt…** in the palette lists your prompts in the open chat, newest selected. Type to narrow the list and press `Enter` to scroll to that turn.

## Confirmation and recovery dialogs

The palette and context actions use the same dialog shell: a centred panel over the 55% scrim, `Esc` and a scrim press close it, and the keyboard stays inside its buttons and fields.

- **Rename current session…** and **Rename current workspace…** show the current title in a text field; **Enter** saves, **Esc** cancels, and an empty title is refused with an inline message.
- **Delete current session…**, **Remove current workspace…** and **Discard unsaved changes…** focus **Cancel** first, so a stray `Enter` does not confirm. **Tab** moves to the destructive button.
- **Review workspace trust** lists everything the folder can run or redirect. See [Folder review](#folder-review).
- **Discard unsaved changes…** restores the open file from disk after confirmation; with a clean buffer it reports that there is nothing to discard.
- Rewinding the transcript also checks the file checkpoints of the removed turns and prepares a file restore when files changed; `/rewind confirm` applies it (a turn still on screen offers **Undo changes** on its changed-files card). Restores always ask for confirmation and include files the agent created or deleted.

## Folder review

**Review workspace trust** shows one row per file, with what decides whether it runs:

| Listed | Who decides |
| --- | --- |
| `.lumen/hooks.json`, `.lumen/mcp.json`, `mcp.json`, `.lumen/repo.json` | Off until you press **Trust project** |
| `.lumen/plugins/*` | Off until approved in plugin settings |
| Tasks and launch configurations under `.lumen` or `.vscode` | Runs only when you start it |
| Git hooks, including a moved `core.hooksPath` | Git runs them during Git commands |
| `.envrc`, dev container files, agent CLI settings, and endpoint or proxy lines (also from `.env` files) | Read by other tools; Lumen cannot block them |

Press a row to read the file. Secrets and home paths are hidden, and only the endpoint and proxy lines of `.env` files are read into the screen. Rows marked **New**, **Changed** or **Removed** differ from the last time you accepted this screen. **Trust project** grants exactly the text shown, so a file edited while the screen is open is refused. When nothing waits for trust, the button reads **Mark reviewed**. The record is kept in `folder-review.json` in the data directory.

## Session history page

Open **Session history** with `/history [query]` or the palette (`Open session history`). It lists every session across workspaces with:

- Search across titles and message text (type while the page is open; `Esc` closes the page).
- Filters for workspace and model (attributed from the usage ledger and the active session), date (`Any`, `24h`, `7d`, `30d`) and **Has errors**. **Reset** clears every filter.
- Per-row **Open**, **Fork**, **Export** and **Delete** actions plus a checkbox for bulk actions. With rows selected, the bulk bar offers **Select all** / **Clear**, **Export selected** (one Markdown file per session under `<data dir>/exports/`) and **Delete selected**, which needs a confirming second press.
- Each row shows workspace, model, age, message count, tokens, cost, preview and an error badge when any message failed.

Forking from the page creates a new session at the top of the list with `parent_id` set and keeps the source untouched.

## Artifacts

The **Artifacts** page (`/artifacts` or palette `Open artifacts`) collects files the agent created or changed from the edit tool events in every session transcript: `write_file`, `replace_in_file`, Codex `file_change` entries and Claude `Write`/`Edit` tool calls that finished successfully. Denied, failed and read-only tools are ignored.

- Filter by session with the toolbar button; **Refresh** rescans the transcripts.
- The preview panel shows up to 64 KiB of the selected file (text only; binary files report their size), with **Copy path**, **Copy content** and **Open** (shows the file in the inspector viewer).
- Paths resolve against the workspace recorded for the session in the usage ledger, falling back to the current workspace.

## Persistence and recovery

| File | Role |
| --- | --- |
| `sessions.json` | Sessions, tabs, layout, and settings snapshot |
| `sessions.log.jsonl` | Incremental journal with header, recovery checkpoint and per-save deltas; compacts after 4 MiB of deltas |
| `sessions.lock` | Cross-process write lock |
| `draft.json` | Unsent draft; saved after a 650 ms debounce |
| `transcripts/` | Cold transcript storage |
| `checkpoints/` | Per-turn content-addressed file snapshots and changed-file index |

- Desktop saves debounce bursts for 400 ms and flush on `Drop`. Large stores append only changed sessions (message-prefix patches when possible), order and settings to `sessions.log.jsonl`; `sessions.json` is compacted periodically. Small stores compact per save. Writes run on a background worker and coalesce.
- Legacy `sessions.json` files without a journal load unchanged and migrate on the first save. A journal header names the snapshot digest it extends, so a crash between snapshot and journal writes recovers the newer state from the journal checkpoint.
- If `sessions.json` is missing or corrupt, Lumen recovers from the last valid journal record and keeps the damaged file as `sessions.json.corrupt.<timestamp>`. A torn last journal line is skipped, keeping the last complete state.
- The store schema is v4. An older build's stored `approval: "auto"` default resets to `ask` with a notice.
- When another Lumen process changes the store, fingerprint comparison merges the external sessions.

## Inbox and notifications

Finished turns and agents add inbox entries and mark inactive sessions unread. The inbox keeps up to 50 entries with filters, read state, and source-session actions; toasts, native desktop banners, quiet hours, do-not-disturb and workspace mute are covered in [Notifications and inbox](notifications.md). Manage the inbox with `/inbox`, `/inbox read`, `/inbox unread <n>`, `/inbox clear`, `/inbox clear read`, and `/inbox filter <all|unread|turn|agent|approval|error|job>`.

## CLI access

```sh
lumen sessions --json
lumen ask --workspace /path/to/repo --new --json "request"
```

`lumen ask` runs a one-shot session and does not inherit the desktop approval policy. It accepts only `--approvals deny` (default) or `--approvals auto`. Queue a request for a running desktop app with `lumen session send`.

## Related pages

- [Agent chat](agent-chat.md)
- [Composer and command history](command-history.md)
- [Notifications and inbox](notifications.md)
- [Configuration and data directories](../getting-started/configuration.md)
- [File formats and data layout](../reference/file-formats.md)
- [CLI reference](../reference/cli.md)

## External agent sessions and usage

Settings → **Usage & history** reads local session stores from Claude Code, Codex, OpenCode, Gemini CLI, GitHub Copilot CLI and Cursor Agent. Every source is opt-in (off by default); the readers are read-only and nothing leaves the computer.

| Task | Method |
| --- | --- |
| Enable a source | Settings → Usage & history → **Agent session sources**, switch a source on. Lumen scans its store and refreshes the search index and usage rollups |
| List sessions | Each row shows title, agent, model, tokens, message count and working directory |
| Resume | **Resume** opens a terminal tab with the CLI's own resume arguments (`claude --resume <id>`, `codex resume <id>`, `opencode --session <id>`, `gemini --resume <id>`, `copilot --resume=<id>`, `cursor-agent --resume <id>`) |
| Import into a chat | **Import** copies the transcript into a new Lumen chat tab as messages, with tool calls shown as tool rows. A Claude Code or Codex chat resumes the listed session on its next message |
| Continue a chat in a terminal | **Continue in Terminal** in the menu of a chat tab resumes the chat's Claude Code or Codex session id in a terminal tab |
| Continue a terminal session in a chat | **Continue in Chat** in the menu of an agent terminal opens a chat with the transcript, bound to the same session id. The terminal keeps running |
| Copy resume command | **Copy** puts the shell-quoted command on the clipboard |
| Full-text search | Finds sessions that hold every word you type, inside longer words too, so `빌드` finds `빌드가`. Matches in the title come first, then the newest. The index is `<data dir>/agent-index/index.db` (SQLite, mode 0600); of a very long session it holds the beginning and the end |
| Token usage and cost | Enabled sources roll up tokens (input, output, cache read, cache write), active days, cache share and estimated cost per model from the built-in Claude and Codex price tables; models without a price are listed as unpriced |

Usage preferences live in `<data dir>/agent-history.json` (mode 0600). Token scan checkpoints are cached in `<data dir>/usage-cache/usage.json`; rate-limit readings are cached in `<data dir>/usage-cache/rate-limits.json` (mode 0600). Both settings and caches can be deleted at any time; the next scan rebuilds them.

### Provider rate limits

The **Poll provider rate limits** switch (off by default) reads the CLI's existing sign-in files read-only: `~/.claude/.credentials.json` for Claude and `~/.codex/auth.json` for Codex. Claude calls `GET https://api.anthropic.com/api/oauth/usage` and Codex calls `GET https://chatgpt.com/backend-api/wham/usage` (falling back to `x-codex-*` response headers). Tokens never appear in logs, errors or cached files. Readings appear in the status bar usage popover and as a percentage chip in the status bar, with a warning at 80% used. Requests are bounded (10 s timeout, 512 KiB response cap), validated by the outbound URL policy, and honor `Retry-After`.

### Supported stores

| Agent | Store |
| --- | --- |
| Claude Code | `~/.claude/projects/<slug>/*.jsonl` |
| Codex | `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`, `archived_sessions/`, `session_index.jsonl`, `state_*.sqlite` `threads` |
| OpenCode | `~/.local/share/opencode/opencode*.db` (SQLite, read-only; v1 `session`/`message`/`part`, v2 `session_v2`/`session_message`) |
| Gemini CLI | `~/.gemini/tmp/<project>/chats/session-*.json` and `.jsonl` |
| GitHub Copilot CLI | `~/.copilot/session-state/<id>/events.jsonl` (+ `workspace.yaml`) |
| Cursor Agent | `~/.cursor/projects/<slug>/agent-transcripts/<id>/` |

## Quitting while work runs

Closing the window asks first while a chat turn, a queued follow-up or a subagent is still running, and while a terminal process would be lost.
