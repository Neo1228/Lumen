# Files and viewer

The right inspector hosts the file tree, viewer, editor, diff viewer, and notes. Toggle the inspector with `Cmd/Ctrl+I` or `/files`.

![Quick Open picker](../screenshots/lumen-picker.png)

## File tree

- The tree loads one directory at a time on worker threads. Hidden build directories, symlink directories, and excess entries are skipped; a directory shows at most 500 entries.
- Click a directory to expand or collapse it; click a file to read it asynchronously into the viewer.
- The explorer supports multi-select, inline create and rename, filtering, keyboard navigation with type-ahead, drag-and-drop moves, dotfile and git-ignored visibility toggles, and undo/redo of file operations.
- File rows show Git status decorations.
- Open a file with an external editor from the context menu (the app list includes common installed editors).
- `Cmd/Ctrl+I` or `/files` opens the inspector; **Wide inspector** in Settings or the viewer control widens it.

## Viewer

Open files with `/open <path>`, Quick Open (`Cmd/Ctrl+P`), the tree, or a file-like inline code pill in chat.

| Feature | Behavior |
| --- | --- |
| Text | Line numbers, syntax highlighting, wrapping, virtualized rows, scroll |
| Binary | Hex preview of the first 512 bytes |
| Images | PNG preview |
| Size cap | Reads up to 8 MiB, then truncates with a footer notice |
| Find | `/find <query>` cycles matches with highlights |
| Copy | Copy the selection from the viewer toolbar |
| Preview | `/preview` toggles a rendered Markdown preview for `.md` and `.markdown` files |
| Close | `Esc`, `/close`, or toolbar back |

`/open <path>` resolves relative to the workspace and blocks paths outside the workspace. Secret path components (`.env`, `.git`, `.ssh`, `.aws`, `.gnupg`, `.kube`, `.azure`, credential files, key extensions) are blocked at open time.

## File operations

```text
/files                      open workspace files
/open <path>                open a file in the viewer
/close                      close the viewer
/newfile <path>             create an empty file
/newdir <path>              create a directory
/mv <from> <to>             move or rename a path
/rm [-r] <path>             move a path to the system trash (recursive with -r)
/undelete                   restore the last trashed path
/cancel                     cancel active file jobs
```

- Deletions go to the system trash (macOS Trash or XDG trash on Linux). A volume without a trash folder refuses deletion instead of removing permanently.
- Explorer undo history keeps up to 50 reversible file steps.
- Recent files are capped at 16 entries and restored across restarts.

## Related pages

- [Editor and Vim](editor-vim.md)
- [Search](search.md)
- [Notes](notes.md)
- [File formats and data layout](../reference/file-formats.md)
