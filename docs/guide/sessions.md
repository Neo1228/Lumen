# Sessions and history

A session groups a chat transcript, title, fork lineage, workspace, and usage totals. Open multiple sessions as tabs and switch or search them from the left sidebar.

## Create and switch sessions

| Task | Method |
| --- | --- |
| New session | `Cmd/Ctrl+N`, `/new [title]`, command palette |
| Switch session | Jump palette `Cmd/Ctrl+J`, `Alt+↑` and `Alt+↓`, macOS `Cmd+Alt+1…9`, other `Ctrl+Shift+1…9` |
| Rename | `/rename <title>`, or rename the active tab (`Cmd/Ctrl+R`) |
| Search sessions | `/search <query>` or the sidebar search |
| Close a tab | `Cmd/Ctrl+W`. History stays in the store |
| Delete session | `/delete`. Restore the last deletion with `/undelete` |

Session history persists across restarts. Open tabs and the active session return on launch; terminal processes do not restart automatically.

## Work with history

```text
/retry                 retry the last turn
/undo                  undo the last change
/rewind [n]            rewind the transcript to an earlier turn
/rewind restore        restore the rewound transcript
/rewind files [n]      prepare a workspace file restore to the latest (or n-th earlier) turn
/rewind confirm        apply the pending file restore
/rewind cancel         drop the pending file restore
/clear                 clear messages in the current session
/copy                  copy the last answer
/export [path]         export as Markdown
```

- `/fork [title]` forks the current session into a new session with `parent_id`.
- `/tree` prints the session fork tree.
- `/compact [focus]` summarizes older turns with the active model into a pinned system message while keeping recent messages (deterministic local fallback when no model is available). It requires more than 6 messages. Automatic compaction runs the same path when the conversation no longer fits the model window.
- `/export` writes a Markdown file under `exports/` in the data directory by default, or to the path you give.
- Rewinding the transcript also checks the file checkpoints of the removed turns and prepares a file restore when files changed; `/rewind confirm` applies it (or use the **Restore files** button and **Confirm restore** on the turn's changed-files list). Restores always ask for confirmation and include files the agent created or deleted.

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
- The preview panel shows up to 64 KiB of the selected file (text only; binary files report their size), with **Copy path**, **Copy content** and **Reveal** (opens the file in the inspector viewer).
- Paths resolve against the workspace recorded for the session in the usage ledger, falling back to the current workspace.

## Persistence and recovery

| File | Role |
| --- | --- |
| `sessions.json` | Sessions, tabs, layout, and settings snapshot |
| `sessions.log.jsonl` | Snapshot and delta recovery log; rotates at 4 MiB |
| `sessions.lock` | Cross-process write lock |
| `draft.json` | Unsent draft; saved after a 650 ms debounce |
| `transcripts/` | Cold transcript storage |
| `checkpoints/` | Per-turn content-addressed file snapshots and changed-file index |

- Desktop saves debounce bursts for 400 ms and flush on `Drop`. Only changed sessions are re-encoded; changed sessions, order, and settings deltas are appended to the recovery log.
- If `sessions.json` is missing or corrupt, Lumen recovers from the last valid log record and keeps the damaged file as `sessions.json.corrupt.<timestamp>`.
- The store schema is v4. An older build's stored `approval: "auto"` default resets to `ask` with a notice.
- When another Lumen process changes the store, fingerprint comparison merges the external sessions.

## Inbox and notifications

- Finished turns and agents add inbox entries and mark inactive sessions unread. The inbox keeps up to 50 entries and supports read/unread, **Clear read**, clear all, filters (All, Unread, Turns, Agents, Approvals, Jobs, Errors) and opening the source session from any row's hover action or click.
- Manage it with `/inbox`, `/inbox read`, `/inbox unread <n>`, `/inbox clear`, `/inbox clear read`, and `/inbox filter <all|unread|turn|agent|approval|error|job>`.
- Applies to toasts and inbox: agent finished, turn complete, approval needed, error and background job done. Toasts group repeated completions from the same workspace with a count; turn, agent and job cards fade after 8 seconds, while approval and error cards stay until dismissed. Each card offers **Open** (jump to the source session), **Approve** on pending tool calls, and dismiss.
- Native desktop banners are delivered off the UI thread only while the Lumen window is unfocused: `osascript` on macOS, `notify-send` on Linux, and a PowerShell toast on Windows. Per-event switches, sounds, manual do-not-disturb and scheduled quiet hours (default 22:00–07:00 local time) control banners and sound; the inbox and toasts still record every event.
- `/notify on|off` toggles desktop notifications. `/notify dnd [on|off]`, `/notify quiet [on|off|HH:MM-HH:MM]`, and `/notify mute|unmute [path]` control delivery and per-workspace mute.
- **Settings → Notifications** has the delivery switches, per-event toggles and sounds, quiet hours, mute list, delivery test button, and a status card describing the backend, permission notes and what works on this OS. Dock/taskbar badges are not available on any packaged backend (AppKit `dockTile` and shell overlay APIs are unavailable without a native binding); the unread count stays on the Inbox button.

## CLI access

```sh
lumen sessions --json
lumen ask --workspace /path/to/repo --new --json "request"
```

`lumen ask` runs a one-shot session and does not inherit the desktop approval policy. It accepts only `--approvals deny` (default) or `--approvals auto`. Queue a request for a running desktop app with `lumen session send`.

## Related pages

- [Agent chat](agent-chat.md)
- [Configuration and data directories](../getting-started/configuration.md)
- [File formats and data layout](../reference/file-formats.md)
- [CLI reference](../reference/cli.md)
