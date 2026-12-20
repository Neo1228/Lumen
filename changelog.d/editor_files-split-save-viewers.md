section: Added
- **Editable split pane** — clicking either pane of the editor split puts the caret there; two panes on one file share a buffer with their own scroll, and with two files the clicked one becomes the editable pane. Arrow, Page and Home/End keys scroll the focused pane.
- **Large-file saves** — buffers of 256 KiB and more are written on a worker thread, one save per file at a time, with the disk-changed check run first; text typed during a save stays unsaved.
- **BMP and ICO images** open in the viewer.
- **Markdown front matter** — the YAML block at the top of a document shows as a fold-out card above the preview, and the reading column follows the 60 em measure with 32 px page padding.
- **CSV separators** — `.csv` files that use `;` or `|` open as tables with the separator they use, and keep it on save.
- **Remembered views** — an image keeps its zoom, rotation and pan, and a PDF its page and zoom, when you switch away and back.
- **Explorer drag** — dragging rows over a folder opens it after half a second, and holding the pointer near the top or bottom edge scrolls the list.
