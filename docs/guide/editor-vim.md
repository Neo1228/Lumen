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
- Formatting runs on a worker. If the buffer changed when the result lands, Lumen discards it. The limit is 10 seconds and 1 MiB of output.
- Secret paths (`.env`, `.ssh`, key files, and similar) are blocked from opening and editing.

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

`Mod` is Command on macOS and Control elsewhere. See the [shortcuts reference](../reference/shortcuts.md) for every default.

## Editor settings

| Setting | Location | Default |
| --- | --- | --- |
| Editor font size | Settings Editor pane / `preferences.json` `editor_font_size` | 13 px (9–24) |
| Word wrap | Settings Editor pane | On |
| Default indentation | Keep language default (0), 2, 4, or 8 | 0 |
| Vim mode | `/vim`, Settings Editor pane | Off |
| Format on save | `/format-on-save`, Settings Editor pane | Off |

## Related pages

- [LSP](lsp.md)
- [Debugging](debugging.md)
- [Files and viewer](files.md)
- [Notes](notes.md)
- [Shortcuts and keymap](../reference/shortcuts.md)
