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
| `tab.togglePin` | Pin or unpin tab | Tabs | `Mod+Shift+P` | `Mod+Shift+P` | bindable |
| `tab.moveLeft` | Move active tab left | Tabs | `Mod+Shift+Alt+Left` | — | bindable |
| `tab.moveRight` | Move active tab right | Tabs | `Mod+Shift+Alt+Right` | — | bindable |
| `tab.next` | Next tab | Tab Navigation | `Mod+Shift+]`, `Mod+]` | `Mod+Shift+]`, `Mod+]` | bindable |
| `tab.previous` | Previous tab | Tab Navigation | `Mod+Shift+[`, `Mod+[` | `Mod+Shift+[`, `Mod+[` | bindable |
| `tab.selectByIndex` | Select tab 1–9 | Tab Navigation | `Mod+1` | `Mod+1` | bindable |
| `workspace.selectByIndex` | Select session 1–9 | Tab Navigation | `Mod+Alt+1` | `Mod+Shift+1` | bindable |
| `workspace.previous` | Previous session | Tab Navigation | `Alt+Up` | `Alt+Up` | bindable |
| `workspace.next` | Next session | Tab Navigation | `Alt+Down` | `Alt+Down` | bindable |
| `history.back` | Session history back | Tab Navigation | `Mod+Alt+Left` | `Alt+Left` | bindable |
| `history.forward` | Session history forward | Tab Navigation | `Mod+Alt+Right` | `Alt+Right` | bindable |
| `chat.previousMessage` | Previous chat message | Tab Navigation | `Mod+Alt+Up` | `Mod+Alt+Up` | bindable |
| `chat.nextMessage` | Next chat message | Tab Navigation | `Mod+Alt+Down` | `Mod+Alt+Down` | bindable |
| `chat.dictation` | Dictate in composer | Text | `Mod+E` | `Mod+E` | bindable |
| `chat.dictationHold` | Hold to dictate | Text | `Ctrl+Space` | `Ctrl+Space` | bindable (hold combination) |
| `sidebar.search.toggle` | Search workspace | Find | `Mod+Shift+F` | `Mod+Shift+F` | bindable |
| `sidebar.sourceControl.toggle` | Show Source Control | Find | `Mod+Shift+G` | `Mod+Shift+G` | bindable |
| `find` | Find in chat, editor or terminal | Find | `Mod+F` | `Mod+F` | bindable |
| `terminal.splitRight` | Split terminal right | Terminal Panes | `Mod+D` | `Mod+Shift+D` | bindable |
| `terminal.splitDown` | Split terminal down | Terminal Panes | `Mod+Shift+D` | `Mod+Shift+\` | bindable |
| `editor.save` | Save file | Editors | `Mod+S` | `Mod+S` | fixed |
| `editor.findNext` | Find next | Editors | `Mod+G` | `Mod+G` | fixed |
| `editor.replace` | Replace in file | Editors | `Mod+Alt+F` | `Mod+Alt+F` | fixed |
| `editor.gotoLine` | Go to line | Editors | `Mod+L` | `Mod+L` | fixed |
| `editor.comment` | Toggle line comment | Editors | `Mod+/` | `Mod+/` | fixed |
| `editor.definition` | Go to definition | Editors | `Mod+Alt+D` | `Mod+Alt+D` | fixed |
| `editor.hover` | Show hover | Editors | `Mod+Alt+I` | `Mod+Alt+I` | fixed |
| `editor.rename` | Rename symbol | Editors | `Mod+Alt+N` | `Mod+Alt+N` | fixed |
| `editor.complete` | Complete | Editors | `Mod+Alt+K` | `Mod+Alt+K` | fixed |
| `editor.problems` | Toggle problems | Editors | `Mod+Alt+P` | `Mod+Alt+P` | fixed |
| `editor.breakpoint` | Toggle breakpoint | Editors | `Mod+Alt+B` | `Mod+Alt+B` | fixed |
| `editor.gotoSymbol` | Go to symbol in file | Editors | `Mod+Shift+O` | `Mod+Shift+O` | fixed |
| `editor.split` | Split editor | Editors | `Mod+\` | `Mod+\` | fixed |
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
| `worktree.navigateUp` | Previous workspace | Global | `Mod+Shift+Up` | `Mod+Shift+Up` | bindable |
| `worktree.navigateDown` | Next workspace | Global | `Mod+Shift+Down` | `Mod+Shift+Down` | bindable |
| `workspace.openBoard` | Toggle workspace board | Global | — | — | bindable |
| `view.tasks` | Open Tasks | Global | — | — | bindable |
| `view.plugins` | Open Plugins | Global | `Mod+Alt+X` | `Mod+Shift+Y` | bindable |
| `sidebar.explorer.toggle` | Show Explorer | Global | `Mod+Shift+E` | `Mod+Shift+E` | bindable |
| `sidebar.ports.toggle` | Show Ports | Global | `Mod+Shift+I` | — | bindable |
| `sidebar.projects.toggleCollapse` | Collapse or expand projects | Global | `Mod+Alt+Shift+P` | `Mod+Shift+H` | bindable |
| `terminal.toggleNativeChat` | Switch between chat and terminal | Global | `Mod+Shift+J` | `Mod+Shift+J`, `Mod+Shift+F11` | bindable |
| `tab.closeAll` | Close all tabs | Tabs | `Mod+Alt+W` | `Mod+Alt+W` | bindable |
| `tab.nextSameType` | Next tab (same type) | Tab Navigation | `Mod+Alt+]` | `Mod+Alt+]` | bindable |
| `tab.previousSameType` | Previous tab (same type) | Tab Navigation | `Mod+Alt+[` | `Mod+Alt+[` | bindable |
| `tab.nextTerminal` | Next terminal tab | Tab Navigation | `Ctrl+PageDown` | `Ctrl+PageDown` | bindable |
| `tab.previousTerminal` | Previous terminal tab | Tab Navigation | `Ctrl+PageUp` | `Ctrl+PageUp` | bindable |
| `tab.previousRecent` | Previous recent tab | Tab Navigation | — | — | bindable |
| `tab.openQuickCommandsMenu` | Toggle Quick Commands menu | Quick Commands | — | — | bindable |
| `browser.showHistory` | Show Browser History | Browser | `Mod+Y` | `Mod+H` | bindable |
| `browser.hardReload` | Hard Reload Browser Page | Browser | `Mod+Shift+R` | `Mod+Shift+R` | bindable |
| `editor.markdownPreview` | Show Markdown Preview | Editors | `Mod+Shift+V` | `Mod+Shift+V` | bindable |
| `terminal.clear` | Clear active pane | Terminal Panes | — | — | bindable |
| `terminal.equalizePaneSizes` | Equalize pane sizes | Terminal Panes | — | — | bindable |
| `terminal.expandPane` | Expand or collapse pane | Terminal Panes | `Mod+Shift+Enter` | `Mod+Shift+Enter` | bindable |
| `terminal.copySessionId` | Copy Session ID | Terminal Panes | — | — | bindable |
| `terminal.clearPaneTitle` | Clear Pane Title | Terminal Panes | — | — | bindable |
| `dashboard.toggle` | Toggle Agent Dashboard | Global | — | — | bindable |
| `floatingTerminal.toggle` | Toggle Floating Terminal | Global | `Mod+Alt+A` | `Mod+Alt+A` | bindable |
| `floatingWorkspace.maximize` | Maximize Floating Workspace Panel | Global | `Mod+Alt+Shift+A` | — | bindable |
| `floatingWorkspace.minimize` | Minimize Floating Workspace Panel | Global | — | — | bindable |
| `workspace.create` | Create worktree | Global | — | — | bindable |
| `workspace.delete` | Delete worktree | Global | `Mod+Shift+Backspace` | `Mod+Shift+Backspace` | bindable |
| `workspace.rename` | Rename worktree | Global | `Mod+Alt+R` | — | bindable |
| `tab.newBrowser` | New browser tab | Tabs | `Mod+Shift+B` | `Mod+Shift+B` | bindable |
| `fileExplorer.copyPath` | Copy file path | File Explorer | `Mod+Alt+C` | `Mod+Alt+C` | bindable |
| `fileExplorer.copyRelativePath` | Copy relative file path | File Explorer | `Mod+Alt+Shift+C` | `Mod+Alt+Shift+C` | bindable |
| `editor.toggleWordWrap` | Toggle Word Wrap | Editors | — | — | bindable |
| `browser.back` | Go Back in Browser | Browser | — | — | bindable |
| `browser.forward` | Go Forward in Browser | Browser | — | — | bindable |
| `browser.reload` | Reload Browser Page | Browser | — | `Mod+R` | bindable |
| `browser.find` | Find in Browser | Browser | — | — | bindable |
| `settings.search` | Search Settings | Settings | — | — | bindable |
| `sidebar.checks.toggle` | Show Checks | Global | — | — | bindable |
| `sidebar.childWorkspaces.toggle` | Toggle child workspaces | Global | — | — | bindable |
| `sidebar.sleepingWorkspaces.toggle` | Toggle sleeping workspaces | Global | — | — | bindable |
| `sidebar.focusWorktreeList` | Focus workspace list | Global | `Mod+Shift+0` | `Mod+Shift+0` | bindable |
| `app.forceReload` | Force reload | Global | — | — | bindable |
| `sourceControl.sendReviewNotes` | Send review notes to agent | Global | — | — | bindable |
| `page.search` | Search this page | Global | — | — | bindable |
| `tab.newAgent` | New agent tab | Tabs | `Mod+Alt+T` | — | bindable |
| `tab.newMarkdown` | New markdown tab | Tabs | `Mod+Shift+M` | `Mod+Shift+M` | bindable |
| `tab.openMarkdown` | Open markdown tab | Tabs | `Mod+Shift+O` | `Mod+Shift+O` | bindable |
| `tab.newBrowserSplitRight` | New browser tab in right split | Tabs | — | — | bindable |
| `browser.focusAddressBar` | Focus browser address bar | Browser | `Mod+L` | `Mod+L` | bindable |
| `browser.grabElement` | Grab page element | Browser | — | — | bindable |
| `browser.annotateElement` | Annotate page element | Browser | `Mod+Shift+C` | — | bindable |
| `editor.copyContext` | Copy context | Editors | `Mod+Alt+C` | `Mod+Alt+C` | bindable |
| `editor.nextChange` | Go to next change | Editors | `F7` | `F7` | bindable |
| `editor.previousChange` | Go to previous change | Editors | `Shift+F7` | `Shift+F7` | bindable |
| `editor.addReviewNote` | Add review note | Editors | `Mod+Shift+A` | `Mod+Shift+A` | bindable |
| `editor.toggleChangesView` | Toggle changes view | Editors | — | — | bindable |
| `editor.navigateBack` | Navigate back | Editors | — | — | bindable |
| `editor.navigateForward` | Navigate forward | Editors | — | — | bindable |
| `editor.goToSymbolInWorkspace` | Go to symbol in workspace | Editors | `Mod+Shift+S` | `Mod+Shift+S` | bindable |
| `fileExplorer.undo` | Undo file operation | File Explorer | `Mod+Z` | `Mod+Z` | bindable |
| `fileExplorer.redo` | Redo file operation | File Explorer | `Mod+Shift+Z` | `Mod+Shift+Z`, `Mod+Y` | bindable |
| `fileExplorer.delete` | Delete file | File Explorer | `Mod+Backspace` | `Mod+Backspace` | bindable |
| `fileExplorer.toggleDotfiles` | Toggle dotfiles | File Explorer | `Mod+Shift+.` | `Mod+Shift+.` | bindable |
| `terminal.closePane` | Close active pane | Terminal Panes | — | — | bindable |
| `terminal.focusNextPane` | Focus next pane | Terminal Panes | — | — | bindable |
| `terminal.focusPreviousPane` | Focus previous pane | Terminal Panes | — | — | bindable |
| `terminal.search` | Search active pane | Terminal Panes | — | — | bindable |
| `terminal.setTitle` | Set pane title | Terminal Panes | — | — | bindable |
| `terminal.copySelection` | Copy terminal selection | Terminal Panes | — | `Mod+Shift+C` | bindable |
| `terminal.paste` | Paste into terminal | Terminal Panes | — | — | bindable |
| `terminal.selectAll` | Select all terminal text | Terminal Panes | — | — | bindable |
| `botItem.back` | Back to items | Bots | — | — | bindable |
| `botItem.previous` | Previous item | Bots | `Alt+Shift+Up` | `Alt+Shift+Up` | bindable |
| `botItem.next` | Next item | Bots | `Alt+Shift+Down` | `Alt+Shift+Down` | bindable |
| `sidebar_home.workspaceMenu` | Open the workspace menu | Tab Navigation | `Mod+Alt+M` | `Ctrl+Alt+M` | bindable |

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
