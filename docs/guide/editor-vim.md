# Editor and Vim

Open a file in the viewer, then enter in-place editing with **Edit** or `/edit`. The editor supports UTF-8, BOM and UTF-16 decoding, save conflict detection, Vim mode, formatters, and LSP features.

## Editing flow

1. Open a file with `/open <path>`, Quick Open, or the file tree.
2. Enter edit mode with **Edit** or `/edit`.
3. Edit the buffer. An unsaved marker appears.
4. Save with `Cmd/Ctrl+S` or `/save`.
5. If the disk file changed, choose **Overwrite** or **Reload** in the conflict banner.

| Command | Effect |
| --- | --- |
| `/save` | Save the current buffer |
| `/save!` | Overwrite disk changes and save |
| `/reload` (`/discard`) | Reload from disk and discard buffer edits |
| `/format` | Format through LSP when available, otherwise the external formatter |
| `/format-on-save [on|off]` | Toggle format on save |
| `/lsp` | Definition, references, symbols, rename, and other LSP actions |
| `/find <query>` | Find inside the viewer or editor |

- External formatting covers Rust (`rustfmt --edition <edition> --emit stdout`) and JSON (`python3 -m json.tool --no-ensure-ascii`). Rust edition comes from `rustfmt.toml` or `Cargo.toml`.
- Formatting runs on a worker. If the buffer changed when the result lands, Lumen discards it, and a waiting save is cancelled with an error. The limit is 10 seconds and 1 MiB of output.
- Saving again while a format runs keeps that save. Stopping or switching the language server saves the file unformatted and says so.
- Sending a message first saves the unsaved buffers in the turn's folder, without formatting, and lists them. Buffers in conflict with the disk and new files that were never saved stay unsaved. A save already running is waited for, up to 10 seconds, before the turn starts.
- Secret paths (`.env`, `.ssh`, key files, and similar) are blocked from opening and editing.

## Buffers, multi-cursor, breadcrumbs and Go to Symbol

- **Buffers**: the editor shares the viewer's tab strip. Switching tabs keeps unsaved edits, undo history, folds and scroll for each buffer.
- **Undo**: each buffer has one undo history. Typing, multi-cursor edits, replace, formatting and Vim commands share it, so turning Vim mode on or off keeps your undo steps. It keeps up to 500 steps or 16 MiB.
- **Multi-cursor** (plain editor):
  - `Cmd/Ctrl+D` selects the word at the caret; pressing it again adds the next occurrence of the selection as another cursor selection. A final press with no more matches says so in the status line.
  - `Cmd/Ctrl+Alt+Up` and `Cmd/Ctrl+Alt+Down` add a caret on the line above or below the outermost caret, at the same character column.
  - `Alt+click` adds a caret at the clicked position.
  - `Alt+Shift` drag selects a rectangle across lines (column selection). Typing, Tab or Enter replaces the rectangle on every covered line; Backspace or Delete clears it; `Esc` dismisses it. Shorter lines clamp to their end. A column edit is one undo step.
  - The find and replace bar has case, whole-word and regex toggles (`Mod+Alt+C`, `Mod+Alt+W`, `Mod+Alt+R`). In regex mode the replacement can use [captured groups](search.md#regular-expressions), and an invalid pattern is explained under the field.
  - In the find and replace bar, `Alt+Enter` (or the bar's `≡` button) selects every match as a cursor selection (capped at 200). Close the bar with `Esc` and type to edit every match at once; in the replace bar, pressing Enter with the replacement focused replaces every selected match in one undo step.
  - Typing, Enter, Tab, Backspace, Delete and the arrow/Home/End/Page keys apply to every caret; overlapping edits are resolved once. Typed brackets and quotes auto-close at every caret, wrap each selection, and step over a shared closer; Backspace between an empty pair removes both characters. A multi-cursor edit is one undo step (`Cmd/Ctrl+Z`) and redo restores it.
  - `Esc` drops the extra carets first; a second `Esc` collapses the selection or leaves edit mode.
  - Vim mode keeps its own `Cmd/Ctrl+D` scrolling; multi-cursor chords are for the plain editor.
- **Folding**: the gutter chevron folds an indentation block or a brace block (`{` ... `}` on spanning lines, ignoring braces inside strings and comments). Click the chevron to fold, click the `+-- N lines` row to unfold. Fold state is per buffer and one undoable edit replaces it.
- **Sticky scroll**: when a symbol header scrolls above the viewport, a pinned row at the top shows its kind glyph, name and line; it updates as the top visible line enters or leaves a symbol and disappears at the top of the file.
- **Breadcrumbs**: a row under the tab strip shows the file path segments followed by the enclosing symbol trail for the caret line (or the selected/viewed line in the viewer), built from the in-file outline.
- **Go to symbol in file** (`Cmd/Ctrl+Shift+O`): while editing with a language server that lists document symbols, the server outline opens; otherwise, and in the read-only viewer, a language-aware scan of the buffer opens a type-to-filter picker (same language names as the highlighter, covering Rust, Python, JavaScript/TypeScript, Go, Java-family, C-family, Markdown headings, JSON keys and TOML/YAML/INI sections, with brace-block fallback). Up/Down select, Enter jumps the caret or the viewer selection, `Esc` closes.

## Vim mode

Enable Vim mode with `/vim [on|off]` or **Settings → Editor → Editor keybindings**. The flag persists as `vim_mode` in `sessions.json`.

The built-in Vim engine implements the operator grammar from Vim help topics.

- Modes: Normal, Insert, Visual (character, line, block), and Ex command line
- Counts, operators, motions, text objects, and doubled operators (`dd`, `>>`, `gUU`)
- Registers, marks, search (`/`, `?`), `.` repeat, macros, undo and redo
- Manual folds (`:1,5fold`) and fold expansion
- Host Ex commands: `:w`, `:q`, `:e`

Vim Normal mode owns `Cmd/Ctrl+R` (redo) and `Cmd/Ctrl+D` (scroll) first. Tab rename and terminal split run when the text target does not consume the key.

## Editor shortcuts

These editor-scoped actions are fixed and cannot be rebound in `keybindings.json`.

| Action | macOS | Other |
| --- | --- | --- |
| Save | `Mod+S` | `Control+S` |
| Find next | `Mod+G` | `Control+G` |
| Replace | `Mod+Alt+F` | `Control+Alt+F` |
| Go to line | `Mod+L` | `Control+L` |
| Toggle line comment | `Mod+/` | `Control+/` |
| Go to definition | `Mod+Alt+D` | `Control+Alt+D` |
| Show hover | `Mod+Alt+I` | `Control+Alt+I` |
| Rename symbol | `Mod+Alt+N` | `Control+Alt+N` |
| Complete | `Mod+Alt+K` | `Control+Alt+K` |
| Toggle problems | `Mod+Alt+P` | `Control+Alt+P` |
| Toggle breakpoint | `Mod+Alt+B` | `Control+Alt+B` |
| Go to symbol in file | `Mod+Shift+O` | `Control+Shift+O` |
| Split editor | `Mod+\` | `Control+\` |
| Select all find matches as cursors | `Alt+Enter` in find/replace bar | `Alt+Enter` in find/replace bar |
| Column selection | `Alt+Shift` drag | `Alt+Shift` drag |
| Select next occurrence / add caret | `Mod+D`, `Mod+Alt+Up`, `Mod+Alt+Down`, `Alt+click` | `Ctrl+D`, `Ctrl+Alt+Up`, `Ctrl+Alt+Down`, `Alt+click` |

`Mod` is Command on macOS and Control elsewhere. See the [shortcuts reference](../reference/shortcuts.md) for every default.

## Editor settings

| Setting | Location | Default |
| --- | --- | --- |
| Editor font size | Settings Editor pane / `preferences.json` `editor_font_size` | 13 px (9–24) |
| Word wrap | Settings Editor pane | On |
| Default indentation | Keep language default (0), 2, 4, or 8 | 0 |
| Vim mode | `/vim`, Settings Editor pane | Off |
| Format on save | `/format-on-save`, Settings Editor pane | Off |
| Save files before sending | Settings Editor pane | On |

A split editor comes back after a restart. Both panes use the editor font, highlighting and diagnostics underlines; the second pane does not wrap long lines.

## Related pages

- [LSP](lsp.md)
- [Debugging](debugging.md)
- [Files and viewer](files.md)
- [Notes](notes.md)
- [Shortcuts and keymap](../reference/shortcuts.md)
