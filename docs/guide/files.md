# Files and viewer

The right inspector hosts the file tree, viewer, editor, diff viewer, and notes. Toggle the inspector with `Cmd/Ctrl+I` or `/files`.

![Quick Open picker](../screenshots/lumen-picker.png)

## File tree

- The tree loads one directory at a time on worker threads. Hidden build directories, symlink directories, and excess entries are skipped; a directory shows at most 500 entries.
- Click a directory to expand or collapse it; click a file to read it asynchronously into the viewer.
- The explorer supports multi-select, inline create and rename, filtering, keyboard navigation with type-ahead, drag-and-drop moves, dotfile and git-ignored visibility toggles, and undo/redo of file operations.
- The explorer toolbar has search, **Collapse All** (disabled while no folder is open), refresh and a more-actions menu. Long names are cut in the middle and the hover shows the full path.
- File rows show Git status decorations.
- Open a file with an external editor from the context menu (the app list includes common installed editors).
- `Cmd/Ctrl+I` or `/files` opens the inspector; **Wide inspector** in Settings or the viewer control widens it.

## Viewer

Open files with `/open <path>`, Quick Open (`Cmd/Ctrl+P`), the tree, a file-like inline code pill in chat, `File > Open Recent`, or `lumen <path>` / `lumen "lumen://open?path=...&line=N"` from a shell or the OS file manager. Quick Open shows a centered 68px message when the index is loading or no files match, and its footer carries `Enter Open`, `Esc Close` and `↑↓ Move` keycaps. A launch URL with `line` reveals that line in the viewer.

| Feature | Behavior |
| --- | --- |
| Text | Line numbers, syntax highlighting, wrapping, virtualized rows, scroll |
| Binary | Hex preview of the first 512 bytes |
| Images | PNG, JPEG (baseline and progressive), GIF (first frame) and WebP (lossy, lossless, alpha, first frame of animations) previews decoded in-tree |
| Tabs | Every opened file gets a tab in the strip above the viewer |
| Split | Two side-by-side panes with independent scroll and a **Sync** toggle for lockstep scrolling, same or different buffers |
| Breadcrumbs | Path segments followed by the enclosing symbol trail at the caret or viewed line |
| Symbols | `Cmd/Ctrl+Shift+O` lists in-file symbols and jumps on Enter |
| Table view | JSON, CSV and TSV files toggle between raw text and a column grid |
| Size cap | Reads up to 8 MiB, then truncates with a footer notice |
| Find | `/find <query>` cycles matches with highlights |
| Copy | Copy the selection from the viewer toolbar |
| Preview | `/preview` toggles a rendered Markdown preview for `.md` and `.markdown` files |
| Close | `Esc`, `/close`, or toolbar back |

## Editor buffers and tabs

- Opening a file adds it to the tab strip above the viewer in the inspector. The strip appears as soon as at least two buffers are open.
- Each tab shows the file name and one trailing slot: an unsaved dot while its buffer has changes, replaced by the close button (`×`) when the tab is hovered or focused, or the close button for a clean active tab. Click a tab to switch, drag a tab over another to reorder it, and middle-click a tab to close it without switching. Hovering a tab shows its full file name and path.
- The header separates the muted directory prefix from the bright file name and keeps the name whole while shortening the prefix from the left; hovering either part shows the full path, and hovering the line/size note shows the complete note. Mode buttons size to the active language so Korean labels fit.
- Closing the active buffer with `Cmd/Ctrl+W` closes the editor tab while the viewer has focus; `Cmd/Ctrl+Shift+T` reopens the most recently closed buffer in its old position. The closed stack keeps the last 10 buffers, including unsaved text.
- Switching tabs keeps each buffer's text, selection, undo history, indent folds, scroll offset and edit state.
- A recent-buffer list (newest first, up to 24 paths) tracks the order buffers were focused; the file picker's recent-files list records every opened file and backs **File → Open Recent**.
- Open buffers, their active tab, scroll offsets and caret positions are saved with the session and restored on the next launch. A buffer that was in edit mode reopens in edit mode at its saved caret.

## Split editor

- `Cmd/Ctrl+\` splits the viewer into two panes side by side showing the same buffer, and toggles the split closed again.
- Each pane has a title row with a focus dot. Click a title row to give that pane keyboard and mouse-wheel scrolling. The two panes keep separate scroll offsets.
- The split title row has a **Sync** button that toggles scroll sync: while on, wheel and keyboard scrolling in either pane moves both panes together; turning it off leaves them at the shared offset and lets them diverge again.
- The split pane's title row cycles its buffer to the next open tab through the pane controls, so the two panes can show different files; the primary pane keeps editing and saving the active buffer.
- On narrow inspectors the split falls back to the single pane so the text stays readable.

## Table view

- JSON (`.json`, `.jsonc`, `.json5`), CSV and TSV (`.tsv`, `.tab`) files show a **Table** button in the viewer header. It switches to a grid of columns and rows and changes to **Raw** to switch back.
- JSON arrays of objects use the union of their keys as columns; arrays of arrays use numbered columns; a single object reads as key and value rows, or as one row per nested object with its fields as columns. Nested values are shown as compact JSON.
- CSV and TSV honour quoted cells (doubled quotes, delimiters and newlines inside quotes); the first record is the header and short rows are padded.
- Tables keep up to 5,000 rows and note when more rows exist; a malformed JSON file stays in raw view with an error message in the status line.
- Entering edit mode always shows the raw text; the table button is hidden while editing.

## Images

- PNG, JPEG, GIF and WebP files are decoded in-tree and painted scaled to fit the pane. The JPEG decoder handles baseline, extended sequential and progressive scans (spectral selection and successive approximation, 8-bit precision, grayscale and three-component YCbCr); the GIF decoder reads the first frame with LZW, global or local colour tables, transparency, and interlaced row order. Dimensions above 8192 px on a side or 16 megapixels are rejected from the header before any pixels are allocated.
- The WebP decoder reads the RIFF container and both bitstreams: lossless (`VP8L`, with the predictor, colour, subtract-green and palette transforms, colour cache and backward references) and lossy (`VP8 ` key frames with the loop filter and smooth chroma upsampling). It applies the `ALPH` transparency plane (raw or lossless, with the horizontal, vertical and gradient filters) and, for an animation, shows the first frame on a transparent canvas of the animation's size. Corrupt or truncated files are rejected, never trusted: every size is range-checked before it allocates, and the same dimension limits as the other formats apply. A WebP that cannot be decoded shows a metadata card instead, with the format, pixel dimensions, variant (lossy, lossless or extended) and file size read from the file header; any other image whose pixels fail to decode falls back to the same card.
- A decoded image has a bottom information bar with the file name, pixel dimensions, format, fit percentage and byte size; both halves shorten independently and show the full text on hover.
- JPEG, GIF and WebP previews are cached per buffer content, so repaints do not decode again.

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
