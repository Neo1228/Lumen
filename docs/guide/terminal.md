# Terminal

Lumen embeds a PTY terminal with its own screen model, scrollback, search, and tabs. Open it with `/terminal`, the terminal rail button, or a new terminal tab.

## Open and manage terminals

| Task | Command or shortcut |
| --- | --- |
| Open terminal | `/terminal`, rail terminal button |
| New terminal tab | `Cmd/Ctrl+T`, `/terminal new` |
| Next or previous terminal tab | `/terminal next`, `/terminal prev` |
| Rename terminal tab | `/terminal rename <title>` |
| Restart session | `/terminal restart` |
| Close tab | `/terminal close` or tab close button |
| Clear or reset screen | `/terminal clear`, `/terminal reset` |
| Print working directory | `/terminal cwd` |
| Split right | `Cmd+D` (macOS), `Cmd/Ctrl+Shift+D` (other) |
| Split down | `Mod+Shift+D` (macOS), `Ctrl+Shift+\` (other) |
| Previous / next prompt | `Cmd+Up` / `Cmd+Down` (OSC 133 shell integration) |
| Toggle split | `/split [on|off]`, `/split axis` |
| Open terminal in split | `/split vertical` or `/split horizontal` |
| Interrupt foreground process | `Cmd/Ctrl+.` |
| Close split pane | `/split off`, command palette |

`/terminal tab close` and `/terminal tab new` address the active tab explicitly.

## Terminal behavior

- The session runs through `portable-pty` and renders through an `alacritty_terminal` screen model.
- Supports SGR styling (including curly underline, strikethrough, dim), 256-color and truecolor, alternate screen, scroll regions, wide and combining characters, reflow on resize, bracketed paste, mouse reporting, focus events, and cursor shapes.
- xterm key encodings cover modifiers, function keys, and Alt as Meta.
- Mouse wheel scrolls with a scrollbar and a jump-to-bottom chip.
- `Cmd/Ctrl+F` opens terminal search. `Enter`, `n`, and `N` cycle matches with highlights and a match count.
- Mouse drag selects; double-click selects a word; triple-click selects a line. `Cmd/Ctrl+C` copies a selection, or sends Ctrl-C when there is no selection.
- URLs, OSC 8 links, and printed `path:line` or `path:line:column` references open with `Cmd/Ctrl+click`; a path opens in the viewer at that line, resolved against the shell's working directory when relative.
- Split panes own their terminal session and tab list: splitting the terminal starts a fresh shell in the new pane, each pane keeps its own tabs, focus follows the pointer and keys, resize follows the drawn grid, closing a pane stops its shells, and saved snapshots restore per pane.
- When the shell exits, an exit banner offers **Restart**.
- Closing a terminal tab stops its shell process tree. Sessions are not daemonized and do not survive app exit. On restart, saved terminal screens show as `restored-stopped`.

## Shell integration and commands

Lumen reads OSC 133 shell integration markers (`A` prompt start, `B` prompt end, `C` command start, `D;<exit>` command finish) from the PTY stream. It never edits shell startup files; shells that emit the markers get:

- `Cmd+Up` and `Cmd+Down` jump to the previous and next prompt while the view is in the scrollback.
- Finished commands show a small exit badge at the right edge of their last row; a non-zero exit is red.
- The terminal context menu's **Copy last command output** copies the output between the last command's `C` and `D` markers.

## Shell and appearance

Configure terminal preferences in **Settings → Terminal** or `preferences.json`.

| Preference | Default | Notes |
| --- | --- | --- |
| Shell | Account shell from `$SHELL` (or `COMSPEC` on Windows) | Empty uses the account shell |
| Terminal font size | 12.5 px | Range 9–24 px, step 0.5 |
| Scrollback | 10,000 rows | Choices in Settings: 2,000, 10,000, 50,000. Clamped to 100–200,000 |
| Copy on select | Off | Copy a mouse selection as soon as the button releases |
| Color scheme | Midnight | Named palettes: Midnight, Paper, Tundra, Ember, Slate, Orchid. Sets foreground, background and the sixteen ANSI colours |

Changing the color scheme or scrollback applies to running shells immediately. The terminal font size also drives the grid metrics used to size the PTY before the first frame and while the terminal is hidden.

Workspace directory (`cwd`) is the shell startup directory unless the terminal session changed directories.

## Quick commands

Save reusable terminal command snippets from the command palette **Quick commands**. They live in `quick-commands.json` in the data directory, up to 40 entries, and can be edited or removed from the manage view.

## Related pages

- [Settings keys and panes](../reference/settings.md)
- [File formats and data layout](../reference/file-formats.md)
- [Shortcuts and keymap](../reference/shortcuts.md)
- [Documentation index](../README.md)
