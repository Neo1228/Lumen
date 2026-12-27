# Notes

Notes are plain Markdown files under `.lumen/notes` in the workspace. They open in the editor with a side-by-side live preview and appear in the inspector's Notes tab.

## Create and open notes

1. Open the command palette and choose **New markdown note**, or select the Notes inspector tab.
2. Lumen creates `.lumen/notes/note-<unix-seconds>.md` with `# Note` as the starting body and opens it in the editor.
3. Save with `Cmd/Ctrl+S`. The notes list re-reads the folder when its modification time changes and updates the title.

Open an existing note from the Notes tab. Notes open only when the editor has no unsaved buffer for another file; save or discard first.

Right-click a note for **Rename** and **Move Note to Trash**. A note's name is its first heading, so **Rename** opens the note with that heading selected.

## Notes list and preview

- The list is sorted newest first and keeps up to 300 entries.
- A note title is the first Markdown heading within the first 2,048 bytes, truncated to 80 characters, or the file stem when no heading exists.
- The preview split is on by default. Toggle it from the command palette **Toggle notes preview split** or the Notes toolbar.
- Plain `.md` and `.markdown` files inside `.lumen/notes` are treated as notes. Symlinks and paths outside the notes folder are rejected.

## Related pages

- [Editor and Vim](editor-vim.md)
- [Files and viewer](files.md)
- [File formats and data layout](../reference/file-formats.md)
- [Documentation index](../README.md)
