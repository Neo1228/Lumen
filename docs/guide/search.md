# Search

Lumen has four search paths: the workspace Search panel, `/grep`, in-file `/find`, and chat or session search. Each serves a different scope.

### Search limits and backend

- Workspace search reads up to 5 MiB per file, keeps at most 2,000 matches, and clips each preview line to 500 characters.
- When `rg` (ripgrep) is on `PATH`, workspace search uses it; otherwise Lumen falls back to a built-in recursive walker (single-threaded, honoring root `.gitignore` rules).
- `/grep` is the quick in-workspace grep helper and reads files up to 512 KiB.
- Hidden/ignored files follow the search panel toggles; `.git` contents are skipped.

## Workspace Search panel

Open it with `Cmd/Ctrl+Shift+F` or the command palette. The panel runs in the right inspector.

- Query supports regex, case-sensitivity, and whole-word toggles.
- Include and exclude glob fields narrow the scan.
- Results stream from a worker thread and group by file, with match snippets and click-to-open.
- Typing is debounced for 150 ms; a new query cancels the previous scan.
- Replace has per-match, per-file, and all actions with a preview before applying.
- Replacements run as one job with an in-memory undo checkpoint. Undo restores the original text.
- Limits: query 240 characters, glob list 400 characters, replacement 500 characters.

## Quick workspace search

`/grep <query>` runs a bounded literal search over the indexed workspace files and appends up to 200 results to the session.

- Case-insensitive line matching with `path:line: snippet` output; snippets are capped at 140 characters.
- Skips `.env`, `.env.*`, binary files, and files over 512 KiB.
- Runs in the background and is cancellable.

## In-file and contextual find

| Scope | Action |
| --- | --- |
| Chat, editor, terminal | `Cmd/Ctrl+F` |
| Viewer | `/find <query>` cycles matches with highlights |
| Editor | `Mod+G` finds next, `Mod+Alt+F` opens replace |
| Terminal | `Cmd/Ctrl+F` with `Enter`, `n`, `N` navigation |

`Esc` closes the find bar.

## Session search

`/search <query>` sets the sidebar filter. Search sessions from the command palette with **Search sessions**. The sidebar search filters saved sessions by title or content and also filters the workspace list by workspace name, branch or repository; if nothing matches either list, the empty row offers **Clear search**.

## Related pages

- [Files and viewer](files.md)
- [Editor and Vim](editor-vim.md)
- [Terminal](terminal.md)
- [Shortcuts and keymap](../reference/shortcuts.md)
