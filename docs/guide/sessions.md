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
/rewind [n]            rewind to an earlier turn
/rewind restore        restore the rewound turns
/clear                 clear messages in the current session
/copy                  copy the last answer
/export [path]         export as Markdown
```

- `/fork [title]` forks the current session into a new session with `parent_id`.
- `/tree` prints the session fork tree.
- `/compact [focus]` replaces older turns with a bounded summary while keeping recent messages. It requires more than 6 messages.
- `/export` writes a Markdown file under `exports/` in the data directory by default, or to the path you give.

## Persistence and recovery

| File | Role |
| --- | --- |
| `sessions.json` | Sessions, tabs, layout, and settings snapshot |
| `sessions.log.jsonl` | Snapshot and delta recovery log; rotates at 4 MiB |
| `sessions.lock` | Cross-process write lock |
| `draft.json` | Unsent draft; saved after a 650 ms debounce |
| `transcripts/` | Cold transcript storage |

- Desktop saves debounce bursts for 400 ms and flush on `Drop`. Only changed sessions are re-encoded; changed sessions, order, and settings deltas are appended to the recovery log.
- If `sessions.json` is missing or corrupt, Lumen recovers from the last valid log record and keeps the damaged file as `sessions.json.corrupt.<timestamp>`.
- The store schema is v4. An older build's stored `approval: "auto"` default resets to `ask` with a notice.
- When another Lumen process changes the store, fingerprint comparison merges the external sessions.

## Inbox and notifications

- Finished turns and agents add inbox entries and mark inactive sessions unread. The inbox keeps up to 50 entries.
- Manage it with `/inbox`, `/inbox read`, `/inbox unread <n>`, and `/inbox clear`.
- `/notify on|off` toggles desktop notifications. `/notify mute|unmute` mutes the current workspace while keeping unread markers.
- Per-event notification toggles and sounds live in **Settings → Notifications**.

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
