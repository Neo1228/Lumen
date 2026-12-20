# EditorFiles: requests for files outside the EditorFiles globs

## 1. Editor right-click menu (ED-16)
Files: `crates/lumen-state/src/menus/entries.rs` (+ `menus/mod.rs`), `crates/lumen-state/src/input/pointer.rs`.
Change: add a context-menu kind for the editor body (rows keyed `edit.*`, `split.line.*`) with Cut, Copy, Paste, Select All, Format Document, Find, Go to Definition, Command Palette. The State methods already exist (`edit_buffer`, `format_editor_buffer`, `lsp_definition_at`, find). Open it from the secondary press on a key starting with `edit.`.
Reason: the editor has no right-click menu; the menu registry and pointer dispatch are not EditorFiles-owned.

## 2. Markdown preview type scale (VW-08, VW-09)
Files: `apps/lumen/src/view/chat/metrics.rs`, `apps/lumen/src/view/chat/blocks.rs`.
Change: give `build_markdown_window_with` / `index_markdown_with` a document style (line height 1.7 x body, h1 1.85em/h2 1.4em/h3 1.15em with letter-spacing -0.02em on h1, `margin 1.5em 0 0.5em` on headings, `0.75em` block margins) used when `mermaid == true` (the file preview), instead of the chat metrics.
Reason: reference `markdown-preview.css:3-5,344-380` differs from the chat metrics; the preview shares the chat block renderer.
