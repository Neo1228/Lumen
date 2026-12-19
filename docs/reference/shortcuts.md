# Shortcut reference

Every default action in `crates/lumen-state/src/keymap/table.rs`. `Mod` is Command on macOS and Control elsewhere. **Bindable** actions can be changed in **Settings → Keyboard shortcuts** or `keybindings.json`; **fixed** actions belong to a text field, editor, or host and are listed for reference only.

| Action ID | Title | Category | macOS | Other platforms | Kind |
| --- | --- | --- | --- | --- | --- |
| `app.settings` | Open settings | Global | `Mod+,` | `Mod+,` | bindable |
| `palette.commands` | Command palette | Global | `Mod+K` | `Mod+K` | bindable |
| `palette.quickOpen` | Go to file | Global | `Mod+P` | `Mod+P` | bindable |
| `palette.jump` | Jump to session or workspace | Global | `Mod+J` | `Mod+J` | bindable |
| `session.new` | New session | Global | `Mod+N` | `Mod+N` | bindable |
| `window.new` | New window | Global | `Mod+Shift+N` | `Mod+Shift+N` | bindable |
| `sidebar.toggle` | Toggle sidebar | Global | `Mod+B` | `Mod+B` | bindable |
| `inspector.toggle` | Toggle inspector | Global | `Mod+I` | `Mod+I` | bindable |
| `run.stop` | Stop generation | Global | `Mod+.` | `Mod+.` | bindable |
| `zoom.in` | Zoom in | Global | `Mod+=`, `Mod+Shift+=` | `Mod+=`, `Mod+Shift+=` | bindable |
| `zoom.out` | Zoom out | Global | `Mod+-` | `Mod+-` | bindable |
| `zoom.reset` | Reset zoom | Global | `Mod+0` | `Mod+0` | bindable |
| `app.quit` | Quit | Global | `Mod+Q` | `Mod+Q` | fixed |
| `tab.newTerminal` | New terminal tab | Tabs | `Mod+T` | `Mod+T` | bindable |
| `tab.reopenClosed` | Reopen closed tab | Tabs | `Mod+Shift+T` | `Mod+Shift+T` | bindable |
| `tab.close` | Close active tab | Tabs | `Mod+W` | `Mod+W` | bindable |
| `tab.rename` | Rename active tab | Tabs | `Mod+R` | — | bindable |
| `tab.moveLeft` | Move active tab left | Tabs | `Mod+Shift+Alt+Left` | — | bindable |
| `tab.moveRight` | Move active tab right | Tabs | `Mod+Shift+Alt+Right` | — | bindable |
| `tab.next` | Next tab | Navigation | `Mod+Shift+]`, `Mod+]` | `Mod+Shift+]`, `Mod+]` | bindable |
| `tab.previous` | Previous tab | Navigation | `Mod+Shift+[`, `Mod+[` | `Mod+Shift+[`, `Mod+[` | bindable |
| `tab.selectByIndex` | Select tab 1–9 | Navigation | `Mod+1` | `Mod+1` | bindable |
| `workspace.selectByIndex` | Select session 1–9 | Navigation | `Mod+Alt+1` | `Mod+Shift+1` | bindable |
| `workspace.previous` | Previous session | Navigation | `Alt+Up` | `Alt+Up` | bindable |
| `workspace.next` | Next session | Navigation | `Alt+Down` | `Alt+Down` | bindable |
| `history.back` | Session history back | Navigation | `Mod+Alt+Left` | `Alt+Left` | bindable |
| `history.forward` | Session history forward | Navigation | `Mod+Alt+Right` | `Alt+Right` | bindable |
| `chat.previousMessage` | Previous chat message | Navigation | `Mod+Alt+Up` | `Mod+Shift+Up` | bindable |
| `chat.nextMessage` | Next chat message | Navigation | `Mod+Alt+Down` | `Mod+Shift+Down` | bindable |
| `chat.dictation` | Dictate in composer | Text | `Mod+Shift+M` | `Mod+Shift+M` | bindable |
| `chat.dictationHold` | Hold to dictate | Text | `Ctrl+Space` | `Ctrl+Space` | bindable (hold combination) |
| `sidebar.search.toggle` | Search workspace | Find | `Mod+Shift+F` | `Mod+Shift+F` | bindable |
| `sidebar.sourceControl.toggle` | Show Source Control | Find | `Mod+Shift+G` | `Mod+Shift+G` | bindable |
| `find` | Find in chat, editor or terminal | Find | `Mod+F` | `Mod+F` | bindable |
| `terminal.splitRight` | Split terminal right | Terminal | `Mod+D` | `Mod+Shift+D` | bindable |
| `terminal.splitDown` | Split terminal down | Terminal | `Mod+Shift+D` | `Mod+Shift+\` | bindable |
| `editor.save` | Save file | Editor | `Mod+S` | `Mod+S` | fixed |
| `editor.findNext` | Find next | Editor | `Mod+G` | `Mod+G` | fixed |
| `editor.replace` | Replace in file | Editor | `Mod+Alt+F` | `Mod+Alt+F` | fixed |
| `editor.gotoLine` | Go to line | Editor | `Mod+L` | `Mod+L` | fixed |
| `editor.comment` | Toggle line comment | Editor | `Mod+/` | `Mod+/` | fixed |
| `editor.definition` | Go to definition | Editor | `Mod+Alt+D` | `Mod+Alt+D` | fixed |
| `editor.hover` | Show hover | Editor | `Mod+Alt+I` | `Mod+Alt+I` | fixed |
| `editor.rename` | Rename symbol | Editor | `Mod+Alt+N` | `Mod+Alt+N` | fixed |
| `editor.complete` | Complete | Editor | `Mod+Alt+K` | `Mod+Alt+K` | fixed |
| `editor.problems` | Toggle problems | Editor | `Mod+Alt+P` | `Mod+Alt+P` | fixed |
| `editor.breakpoint` | Toggle breakpoint | Editor | `Mod+Alt+B` | `Mod+Alt+B` | fixed |
| `editor.gotoSymbol` | Go to symbol in file | Editor | `Mod+Shift+O` | `Mod+Shift+O` | fixed |
| `editor.split` | Split editor | Editor | `Mod+\` | `Mod+\` | fixed |
| `input.send` | Send message | Text | `Enter` | `Enter` | fixed |
| `input.newline` | New line in the composer | Text | `Shift+Enter` | `Shift+Enter` | fixed |
| `input.escape` | Close picker or viewer, or stop | Text | `Esc` | `Esc` | fixed |
| `input.scroll` | Scroll the focused pane | Text | `PageUp`, `PageDown` | `PageUp`, `PageDown` | fixed |
| `edit.copy` | Copy | Text | `Mod+C` | `Mod+C` | fixed |
| `edit.cut` | Cut | Text | `Mod+X` | `Mod+X` | fixed |
| `edit.paste` | Paste | Text | `Mod+V` | `Mod+V` | fixed |
| `edit.selectAll` | Select all | Text | `Mod+A` | `Mod+A` | fixed |
| `edit.undo` | Undo | Text | `Mod+Z` | `Mod+Z` | fixed |
| `edit.redo` | Redo | Text | `Mod+Shift+Z` | `Mod+Shift+Z` | fixed |

## Notes

- Digit-range bindings (`tab.selectByIndex`, `workspace.selectByIndex`) bind one chord that covers digits 1 through 9.
- `tab.rename` and `terminal.splitRight` use `after_target`: the text target (Vim Normal mode, for instance) receives the chord before the action.
- In the terminal, `Cmd+Up` and `Cmd+Down` jump to the previous and next OSC 133 prompt mark, `Cmd+Shift+K` clears the screen, and `Cmd+R` (macOS) or `Ctrl+Shift+R` (other) opens the command history picker from OSC 133 marks. `Cmd/Ctrl+click` opens URLs, OSC 8 links and `path:line` references. Multi-line pastes wait for an Enter/Esc confirmation card.
- `app.quit` and all Editor and Text actions are fixed. Text chords work in the composer, viewer, editor, terminal, and fields.
- `Mod+Q` quits on every platform; on macOS the host also handles window close.
- `Mod+/` toggles the keyboard shortcut sheet from anywhere outside a text editor; the editor keeps it for Toggle line comment while editing. The sheet shows the effective chords, filters by category or text, and closes with `Esc`.
- Conflicts are computed with scope overlap: a Global action conflicts with any action on the same chord.
- Chord text normalization folds shifted symbols (`Mod+{` becomes `Mod+Shift+[`) and lowercases letters.
- `chat.dictationHold` is a press-and-release combination stored like a chord (`Ctrl+Space` default): the press starts dictation, the release ends it after a 60 ms grace, and presses shorter than 300 ms are rejected. It is recorded in **Settings → Keyboard shortcuts** with the same row controls as other actions.
- See [Shortcuts and keymap](../guide/shortcuts.md) for customization and [keybindings.json](file-formats.md#keybindingsjson) for the file shape.
