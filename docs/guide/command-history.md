# Composer and command history

Lumen keeps a per-session history of sent prompts and a full searchable session history. Both are reachable from the keyboard.

## Recall sent prompts

The composer acts like a shell prompt history for the active session:

- Press `↑` in an empty composer to load the most recent sent prompt. Press `↑` again for the one before it; the oldest prompt stops the walk.
- Press `↓` to walk forward through newer prompts. Past the newest prompt the draft clears.
- The history is built from every non-empty user message in the active session, in order, with consecutive duplicates collapsed. Prompts from other sessions are not included.
- Multi-line prompts keep normal caret movement: after recall, `↑` moves the caret within the draft until it reaches the first visual line, then the next `↑` recalls the older prompt. The same applies to `↓` at the last line.
- Recall only starts from an empty draft. A draft you have typed is never replaced; `↑` moves the caret to the start of the first line and `↓` to the end of the last line instead.
- Editing a recalled prompt ends recall. Switching sessions, sending, or clearing the draft resets the recall position.

For the multi-line draft rules, `Shift+Enter` inserts a newline and `Enter` or `Mod+Enter` sends.

## Draft undo and redo

The composer keeps an undo stack for the draft:

- `Mod+Z` undoes typing, paste, and recall steps; `Mod+Shift+Z` redoes them.
- Each send clears the draft and its undo history, so the next turn starts clean.
- The draft persists in `draft.json` after a 650 ms debounce and is restored on the next launch, while sent prompts persist in the session transcript.

## Session history

- **Session history page** (`/history [query]` or palette `Open session history`) searches every session across workspaces; see [Sessions and history](sessions.md#session-history-page).
- **Jump palette** (`Mod+J`) searches one ranked list of recent workspaces, sessions, forge pull requests and issues, and open tabs, grouped under uppercase section headings. Filter chips (`All`, `Workspaces`, `Sessions`, `PRs`, `Issues`, `Tabs`, `Bots`, `Prompts`) set the source filter, and `Tab` / `Shift+Tab` cycle it from the keyboard. Rows are 40px with a border on the selected entry and the footer keeps `Enter Open`, `Esc Close`, `↑↓ Move` and `Tab Filter` hints visible.
- **Jump to a prompt…** (palette) opens the Jump palette on the `Prompts` filter, one row for each of your prompts in the open chat.
- **Chat find** (`Mod+F`) searches the open transcript in place.
- **Sidebar filter** (`/search <query>`) narrows the session list.
- **Terminal history** belongs to the interactive shell; shell line editing and its own history file work as usual inside the PTY.

## Related pages

- [Agent chat](agent-chat.md)
- [Sessions and history](sessions.md)
- [Shortcuts and keymap](shortcuts.md)
- [Shortcuts reference](../reference/shortcuts.md)
