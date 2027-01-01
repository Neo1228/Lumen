# Files and viewer

The right inspector hosts the file tree, search, Source Control and notes. Files, Markdown previews and diffs open as tabs in the centre pane, in the same strip as chats, terminals and the browser. Toggle the inspector with `Cmd/Ctrl+I` or `/files`.

The tab bar at the top of the right sidebar switches between Files, Continue a session, Source Control, Checks, Search and Notes. **Continue a session** lists this workspace's past Claude Code and Codex sessions; press one to resume it in a terminal tab. **Checks** shows the current branch's checks.

## Files as centre tabs

- Opening a file from the explorer, Search, Source Control, a chat link or Quick Open adds an editor tab to the centre strip and shows it below the strip. The inspector keeps showing the explorer (or search or Source Control) and is not opened or widened by the file.
- A strip tab has an icon by kind: the file-type glyph, an eye for a Markdown page shown as a preview, two arrows for a diff, a globe for the browser, a terminal and a chat bubble for the others. A clean active tab shows the close button (`×`); an unsaved buffer shows a dot until the tab is hovered; a pinned tab shows a pin until hovered; a preview tab has an italic title.
- A single click in the explorer opens a **preview tab**: the next single click replaces it in place. Editing, double-clicking the tab, pinning or reordering it makes it permanent.
- The tab context menu offers Pin Tab, Close tab, Close other tabs, Close tabs to the left and right, Close all tabs, Move left and right, Reopen closed tab, the split rows, and **Move to new window**. Each window owns one workspace, so Move to new window hands this workspace, with the chosen tab in front, to a new window process and closes this window; the new window restores the tabs from the saved session.
- `Cmd/Ctrl+1`…`9` select the nth tab of the strip, `Ctrl+Tab` and `Ctrl+Shift+Tab` cycle tabs in the order chosen in Settings → General → Tabs, `Cmd/Ctrl+W` closes the active tab (a buffer with unsaved changes asks first) and `Cmd/Ctrl+Shift+T` reopens the last closed one. Drag a tab to reorder it; pinned tabs stay at the left.
- The strip, the active tab and every buffer's scroll, caret and edit state are saved with the session. A diff and the browser page are restored only when they sit in a split pane.
- The editor split (two panes in one tab) works inside one pane.
- **Settings → Editor → Opening files → Open files in side panel** brings back the previous layout: the inspector hosts the viewer with its own tab strip, the diff replaces the Source Control list, and the Widen button returns.

## Files, diffs and the browser beside a chat or terminal

Drag a file, diff or browser tab to the edge of a pane, or choose **Open in split horizontally** or **Open in split vertically** from its tab menu. The layout is saved with the session.

- Keys go to the focused pane, marked by a line under its tab strip. Press a pane to focus it; the **Focus next pane** and **Focus previous pane** shortcuts move between panes.
- One file buffer is live at a time. A second file pane shows its text and takes over when pressed, keeping its scroll position, caret and unsaved edits.
- A file opened from the chat or the explorer goes to the file pane that is already split off.
- Closing a tab or a pane closes the file, diff or page in it. Unsaved edits ask first.
- The window needs room for two panes of at least 320 px each.

## Add to chat

Select text in the editor or the Markdown preview and choose **Add to Chat** (**Add selection to chat** in the preview) from the context menu. The composer receives the text with the file name, and the line numbers for code. In the reading view of a file, the menu of a line adds that line.

## File tree

- The tree loads one directory at a time on worker threads. Hidden build directories, symlink directories, and excess entries are skipped; a directory shows at most 500 entries.
- Click a directory to expand or collapse it; click a file to read it asynchronously into the viewer.
- The explorer supports multi-select, inline create and rename, filtering, keyboard navigation with type-ahead, drag-and-drop moves, dotfile and git-ignored visibility toggles, and undo/redo of file operations.
- The explorer toolbar has search, **Collapse All** (disabled while no folder is open), refresh and a more-actions menu. Long names are cut in the middle and the hover shows the full path.
- File rows show Git status decorations.
- Open a file with an external editor from the context menu (the app list includes common installed editors).
- Below 1040 px wide the inspector opens as a drawer over the chat (header **Inspector** button, `Cmd/Ctrl+I`, or the Source Control and Search shortcuts); click outside it or press `Escape` to close it.
- `Cmd/Ctrl+I` or `/files` opens the inspector; **Wide inspector** in Settings or the viewer control widens it.

## Viewer

Open files with `/open <path>`, Quick Open (`Cmd/Ctrl+P`), the tree, a file-like inline code pill in chat, `File > Open Recent`, or `lumen <path>` / `lumen "lumen://open?path=...&line=N"` from a shell or the OS file manager. Quick Open shows a centered 68px message when the index is loading or no files match, and its footer carries `Enter Open`, `Esc Close` and `↑↓ Move` keycaps. A launch URL with `line` reveals that line in the viewer.

| Feature | Behavior |
| --- | --- |
| Text | Line numbers, syntax highlighting, per-viewer word-wrap toggle in the header, virtualized rows, scroll |
| Binary | Hex preview of the first 512 bytes |
| Images | PNG/APNG (including 16-bit), JPEG (baseline and progressive, EXIF orientation), GIF (every frame, disposal and loop count) and WebP (lossy, lossless, alpha and animation) previews decoded in-tree with ICC colour conversion, zoom/pan/rotate/checkerboard controls, clipboard copy and animation transport |
| Tabs | Every opened file gets a tab in the centre strip (or above the inspector viewer with the side-panel option) |
| Split | Two side-by-side panes with independent scroll and a **Sync** toggle for lockstep scrolling, same or different buffers |
| Breadcrumbs | Path segments followed by the enclosing symbol trail at the caret or viewed line |
| Symbols | `Cmd/Ctrl+Shift+O` lists in-file symbols and jumps on Enter |
| Table view | JSON, CSV and TSV files toggle between raw text and a column grid |
| Size cap | Reads and edits up to 128 MiB (see [Large files](#large-files-and-long-lines)); past that the first 128 MiB are shown with a footer notice and a **Read-only · large file** badge |
| Find | `/find <query>` cycles matches with highlights |
| Copy | Copy the selection from the viewer toolbar |
| Preview | `/preview` toggles a rendered Markdown preview for `.md` and `.markdown` files; the header's Source / Edit / Preview / Split segmented group switches between source, editing, rendered preview and a side-by-side source + rendered split preview |
| Close | `Esc`, `/close`, or toolbar back |

## Large files and long lines

A large file opens and edits; the parts that would have to read all of it after every keystroke are turned off, and one line above the text says which.

| Size | Off |
| --- | --- |
| up to 2 MiB | nothing |
| over 2 MiB | language server, code folding, symbol outline and sticky symbol, rendered previews (Markdown, table, SVG, notes) |
| over 8 MiB | also crash-recovery copies: unsaved text is only in memory until you save |
| over 128 MiB | editing: the first 128 MiB are shown read-only |
| over 4,000,000 lines | editing: the first 4,000,000 lines are shown read-only |

Syntax colours, line wrapping, find, undo and Vim keys stay on. A line longer than 10,000 bytes wraps into fixed-width rows of at most 200 characters, even with wrapping off, and is shown without syntax colours; only its rows on screen are built.

Measured on an Apple M3 Pro, release build, one keystroke and the frame after it:

| File | Keystroke | Frame | Open for editing | Memory |
| --- | --- | --- | --- | --- |
| 2 MiB | 0.2 ms | 0.5 ms | 5 ms | +26 MB |
| 8 MiB | 0.6 ms | 0.6 ms | 17 ms | +57 MB |
| 32 MiB | 2.6 ms | 1.0 ms | 67 ms | +150 MB |
| 128 MiB | 10 to 16 ms | 2 to 3 ms | 0.25 to 0.3 s | +540 MB |

### Text held for tabs

The tabs of a window hold at most 256 MiB of text. Past 192 MiB the tabs used longest ago give their text up and read it again when you return; scroll, caret and folds stay if the file still has the same size and modification time. An undo history goes with the text. The tab on screen, tabs a split pane shows and buffers with unsaved changes are always kept, even when they alone pass the limit.

## Editor buffers and tabs

- With **Open files in side panel** on, opening a file adds it to the tab strip above the viewer in the inspector, which appears as soon as at least two buffers are open. The rest of this section describes that strip; the centre strip behaves the same.
- The header's right-hand cluster is a segmented group of 26×22 icon buttons (Source, Edit, Preview, Split for Markdown; Source and Edit otherwise), an optional Table or Raw button, and the wrap icon. Preview shows the rendered Markdown page; Split shows source on the left and the rendered page on the right at half width each; Source clears both preview modes. The wrap button toggles word wrap for the file viewer and editor and persists in `preferences.json` (on by default).
- A **Read-only** badge in the header describes why a file stays out of the editor: a binary file (`Read-only · binary`), generated `git` output (`Read-only · generated`), or a file over the 128 MiB limit (`Read-only · large file`).
- The editor footer shows clickable **LF/CRLF/CR**, encoding and indentation segments: choosing one opens an option bar above the footer. Line ending and encoding changes mark the buffer dirty and are written on the next save (UTF-8, UTF-8 with BOM, UTF-16 LE or UTF-16 BE); the indentation choice changes the indent unit used by new edits (`Tabs`, `Spaces: 2`, `Spaces: 4`, `Spaces: 8`).
- Each tab shows the file name and one trailing slot: an unsaved dot while its buffer has changes, replaced by the close button (`×`) when the tab is hovered or focused, or the close button for a clean active tab. Click a tab to switch, drag a tab over another to reorder it, and middle-click a tab to close it without switching. Hovering a tab shows its full file name and path.
- **Preview tabs** (Settings → General → Tabs → Preview tabs, on by default): a single click in the file tree opens the file in a preview tab with an italic title. The next single click reuses that preview tab instead of adding another. Editing the buffer, double-clicking the tab or file, pinning it, or dragging it makes it a permanent tab. Turning the setting off makes every open a normal tab.
- **Pinned tabs** (tab context menu → Pin Tab, or `Cmd/Ctrl+Shift+P`): pinned tabs sit at the left of the strip in a compact width, are skipped by drag reordering across the pin boundary, are never closed by middle-click, and survive Close other tabs. Closing a pinned tab asks first while Settings → General → Confirmations → Closing a pinned tab is on (the dialog offers Don't ask again); turning that setting off closes pinned tabs at once.
- **Tab order** (Settings → General → Tabs → Tab order): Most recent makes `Ctrl+Tab` / `Ctrl+Shift+Tab` alternate by last use with a Switch Tab overlay open while cycling; Tab strip order walks the strip left to right instead. With the viewer focused, `Cmd/Ctrl+1`…`9` select editor tabs by position and `Ctrl+Tab` cycles editor tabs in the chosen order.
- Editor tabs have their own context menu (`Pin Tab` / `Unpin Tab`, `Close`, `Close other tabs`, `Reopen closed tab`).
- The header separates the muted directory prefix from the bright file name and keeps the name whole while shortening the prefix from the left; hovering either part shows the full path, and hovering the line/size note shows the complete note. Mode buttons size to the active language so Korean labels fit.
- Closing the active buffer with `Cmd/Ctrl+W` closes the editor tab while the viewer has focus; `Cmd/Ctrl+Shift+T` reopens the most recently closed buffer in its old position. The closed stack keeps the last 10 buffers, including unsaved text.
- Switching tabs keeps each buffer's text, selection, undo history, indent folds, scroll offset and edit state.
- A recent-buffer list (newest first, up to 24 paths) tracks the order buffers were focused; the file picker's recent-files list records every opened file and backs **File → Open Recent**.
- Open buffers, their active tab, scroll offsets, caret positions, pinned and preview state are saved with the session and restored on the next launch. A buffer that was in edit mode reopens in edit mode at its saved caret; pinned and preview tabs keep their flags and order.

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
- Entering edit mode from the header shows the raw text. CSV and TSV grids are editable in place: a click selects a cell, the arrow keys, `Tab` and `Shift+Tab` move the selection, `Enter` (or typing) edits the cell and `Enter` commits and moves down, `Esc` drops a half-typed value. The toolbar adds a row or column after the selection, removes the selected row or column (the header row stays) and saves; edits write through the editor buffer, so the file is saved, dirty-marked and conflict-checked like any other edit. JSON stays read-only.

## PDF, audio and video

PDF and SVG files are drawn in a process of their own, so a hostile or damaged file cannot take Lumen down ([how](../architecture/security.md#documents-drawn-outside-the-app)). When Lumen closed while it was opening such a file, the next start shows one line in its place, with **Open anyway**.

- A PDF opens in a page viewer: **Thumbnails** (a strip of page previews around the current page), previous and next page, a `page / pages` counter, **Fit width**, **Fit page**, **-**/**+** zoom (25 to 400 %) and **Open in default viewer**. On macOS a trackpad pinch over the page steps through the same zoom levels as **-** and **+** and keeps the height under the pointer in place. Keys while the viewer has focus: `PageUp`/`PageDown` or the arrows change page, `Home`/`End` jump, `+`/`-` zoom, `0` fits the width, `t` toggles thumbnails. Lumen draws the pages itself, on every system, on one background worker with a bounded page cache in memory. When the file changes on disk, for example because LaTeX builds it again, its new pages appear within about a second; the page and the zoom stay. A page is drawn on white paper in both themes; a font the file names but does not carry is replaced (Korean, Chinese and Japanese text by a face that has the script). A page that takes over 15 seconds or 1 GB of memory shows a message in its place, and the other pages are not affected. A file over 256 MB, a damaged file or one that needs a password shows a message and the default-viewer button instead. Forms, annotations you can edit, scripts and text selection are not there.
- Audio (`mp3`, `wav`, `ogg`, `oga`, `m4a`, `aac`, `flac`, `opus`) and video (`mp4`, `mov`, `webm`, `mkv`, `avi`, `m4v`) files show a card with the container metadata read from the file header (format, duration, resolution, rate (Hz), channels, title, artist, size) and a **Play** button (`Enter` or `Space`) that hands the file to the OS default player (`open`, `xdg-open` or PowerShell `Start-Process`; never a shell string).
- SVG files are drawn in Lumen, with their text, reused shapes, gradients, clips, masks and embedded pictures, and a toolbar for **Fit**, **1:1**, zoom steps with the percentage, and a transparency checkerboard toggle. A reference to another file or to an address is not followed. A file over 64 MB, or a drawing that takes over 15 seconds or 1 GB of memory shows a message instead. Scripts and animation do not run. On macOS a trackpad pinch over the drawing zooms it, as it does the image in the chat image viewer. Pinch is a macOS gesture only: the window library reports none on Windows or Linux, so use the toolbar there.

## Mermaid diagrams

In the Markdown preview a ```` ```mermaid ```` fence is drawn as a picture when the optional `mmdc` command (`@mermaid-js/mermaid-cli`) is on `PATH` (or in `/opt/homebrew/bin`, `/usr/local/bin`). Rendering runs once per diagram on the background worker (PNG at 2x, transparent background, cached by source) and the fence keeps its code block while it renders, when `mmdc` is missing and when it fails.

The browser `mmdc` drives gets no network, so showing a diagram never contacts anyone. When a diagram names remote images or styles, its header says they were not loaded and offers **Load remote content**, which draws that diagram again with network access. Lumen passes `mmdc` its own `-p` browser settings for offline rendering; they replace settings a wrapper script passes earlier on the command line.

## Minimap and inline blame

- **Settings → Editor → Minimap** draws the compressed file beside the code (one bar per line group, indentation and length kept, comment lines dimmer) with the visible window outlined; pressing the map scrolls the file to that part. It needs a pane at least 360 px wide.
- **Inline blame** shows the author, age and subject of the last commit that touched the caret line (or the selected line in the viewer) after the line's text, in muted type; the same answer feeds the status bar.

## Changed on disk

When a file changes on disk while the buffer has unsaved edits a warning banner offers **Compare** (opens a Source Control diff tab of the file on disk against the buffer, built in process with no temporary files; the banner stays so the choice is still pending), **Reload from Disk**, **Overwrite** and **Keep My Edits**. A clean buffer reloads silently.

## Images

- PNG/APNG, JPEG, GIF and WebP files are decoded in-tree and painted in the pane. The JPEG decoder handles baseline, extended sequential and progressive scans (spectral selection and successive approximation, 8-bit precision, grayscale and three-component YCbCr) and applies the EXIF orientation tag. The GIF decoder composites every frame with LZW, global or local colour tables, interlacing and transparency, honouring disposal methods (leave, restore background, restore previous) and the NETSCAPE loop count. Dimensions above 8192 px on a side or 16 megapixels are rejected from the header before any pixels are allocated.
- The WebP decoder reads the RIFF container and both bitstreams: lossless (`VP8L`, with the predictor, colour, subtract-green and palette transforms, colour cache and backward references) and lossy (`VP8 ` key frames with the loop filter and smooth chroma upsampling). It applies the `ALPH` transparency plane (raw or lossless, with the horizontal, vertical and gradient filters) and composites animated files (`VP8X`, `ANIM`, `ANMF`) with per-frame offsets, durations, alpha blending or overwrite and dispose-to-background or keep, plus the reported loop count. Corrupt or truncated files are rejected, never trusted: every size is range-checked before it allocates, and the same dimension limits as the other formats apply. A file that cannot be decoded shows a metadata card instead, with the format, pixel dimensions, variant and byte size.
- PNG support covers every colour type and bit depth (1/2/4/8/16, with 16-bit values rounded to 8-bit), Adam7 interlacing, `PLTE`/`tRNS`, `iCCP` colour profiles, `eXIf` orientation and APNG animation (`acTL`/`fcTL`/`fdAT`) with disposal, blending, frame delays and loop count.
- Embedded ICC profiles in PNG `iCCP`, JPEG `APP2` and WebP `ICCP` are parsed for matrix/TRC RGB profiles (primaries, curve or parametric curves, D50 to D65 adaptation) and converted to sRGB; LUT-based or non-RGB profiles are ignored gracefully and the pixels are shown unchanged.
- Animations play automatically unless reduced motion is enabled. Each animation keeps at most 512 composited frames and 64 MiB of pixel data; when a file exceeds the budget the frames decoded so far still play and the rest are dropped.
- The image toolbar below the picture offers **Fit** (whole image inside the pane), **1:1** (100% zoom), **-** and **+** zoom steps, **Rotate** (90° clockwise), **Checker** (transparency checkerboard behind the picture) and **Copy** (writes the displayed frame as PNG to the system clipboard). The scroll wheel over the picture zooms; dragging the picture pans it when it extends past the pane. On macOS a trackpad pinch over the picture zooms around the pointer, between the same limits as **-** and **+** (5 to 1600 %). Animated images add a transport row with **Play**/**Pause**, **Prev**, **Next** and a `frame / total` counter.
- The bottom information bar shows the file name, pixel dimensions, format, current zoom percentage and byte size; both halves shorten independently and show the full text on hover.
- Decoded images are cached per buffer content, frame and rotation, so repaints do not decode again.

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

## Tests

In a cargo, go or pytest project the inspector has a Tests tab. Projects in subfolders (`backend/`, `crates/*`, `packages/*`) are found too and run in their own folder. Tests are read from the source, so listing runs nothing. Run all, one file or one test; a failed row opens where it failed. Running executes the folder's code, so a folder with unreviewed files asks for review first. Runs follow the command sandbox level.

## Related pages

- [Editor and Vim](editor-vim.md)
- [Search](search.md)
- [Notes](notes.md)
- [File formats and data layout](../reference/file-formats.md)
