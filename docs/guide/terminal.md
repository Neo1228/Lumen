# Terminal

Lumen embeds a PTY terminal with its own screen model, scrollback, search, and tabs. Open it with `/terminal`, the terminal rail button, or a new terminal tab.

## Open and manage terminals

| Task | Command or shortcut |
| --- | --- |
| Open terminal | `/terminal`, rail terminal button |
| New terminal tab | `Cmd/Ctrl+T`, `/terminal new` |
| Next or previous terminal tab | `/terminal next`, `/terminal prev` |
| Rename terminal tab | `/terminal rename <title>`, or **Set title…** in the terminal context menu (inline field) |
| Restart session | `/terminal restart` |
| Close tab | `/terminal close` or tab close button |
| Clear or reset screen | `/terminal clear`, `/terminal reset` |
| Print working directory | `/terminal cwd` |
| Split right | `Cmd+D` (macOS), `Cmd/Ctrl+Shift+D` (other) |
| Split down | `Mod+Shift+D` (macOS), `Ctrl+Shift+\` (other) |
| Command history picker | `Cmd+R` (macOS), `Ctrl+Shift+R` (other), toolbar History button, `/terminal history` |
| Toggle split | `/split [on|off]`, `/split axis` |
| Broadcast input toggle | Toolbar **Broadcast** button, `/terminal broadcast [on|off|toggle]` |
| Open terminal in split | `/split vertical` or `/split horizontal` |
| Interrupt foreground process | `Cmd/Ctrl+.` |
| Equalize pane sizes | Terminal context menu **Equalize pane sizes** while split |
| Expand or collapse pane | Terminal context menu **Expand pane** / **Collapse pane** while split |
| Close split pane | `/split off`, command palette |

`/terminal tab close` and `/terminal tab new` address the active tab explicitly.

## Terminal behavior

- The session runs through `portable-pty` and renders through an `alacritty_terminal` screen model.
- Supports SGR styling (including curly underline, strikethrough, dim), 256-color and truecolor, alternate screen, scroll regions, wide and combining characters, reflow on resize, bracketed paste, mouse reporting, focus events, and cursor shapes.
- xterm key encodings cover modifiers, function keys, and Alt as Meta.
- Mouse wheel scrolls with a scrollbar and a jump-to-bottom chip.
- `Cmd/Ctrl+F` opens terminal search. `Enter`, `n`, and `N` cycle matches with highlights and a match count. The **All tabs** toggle searches every terminal tab in the pane: the count covers all tabs, and stepping onto a hit in another tab switches to that tab and reveals the line. Case-sensitive and regular-expression toggles apply to both modes. The current hit is painted in orange and all other visible hits in yellow; the scrollbar and summary show the current position (`3 of 12`, `1000+ matches` on the per-tab cap or `5000+` across tabs).
- Mouse drag selects; double-click selects a word; triple-click selects a line. `Cmd/Ctrl+C` copies a selection, or sends Ctrl-C when there is no selection.
- URLs, OSC 8 hyperlinks (the label opens the OSC 8 target, never the visible text), and printed `path:line` or `path:line:column` references open with `Cmd/Ctrl+click`; hovering underlines the link. A path opens in the viewer at that line, resolved against the shell's working directory when relative. `ssh:` and other program-chosen schemes are refused.
- Multi-line pastes are held behind a confirmation card showing the line count and a short preview: **Paste** or `Enter` sends the text sanitised and bracketed as the program asked, **Cancel** or `Esc` discards it. Single-line pastes go straight through. Pasting from the context menu or the window follows the same rule.
- Split panes own their terminal session and tab list: splitting the terminal starts a fresh shell in the new pane, each pane keeps its own tabs, focus follows the pointer and keys, resize follows the drawn grid, closing a pane stops its shells, and saved snapshots restore per pane. Each dock split seam can be dragged (or moved from the keyboard when focused) and every split's ratio persists independently in the dock tree.
- **Broadcast** in the toolbar (visible when more than one terminal pane exists) selects a pane for broadcast input. While the typed-in pane is also selected, keystrokes, pastes and picked history commands go to every selected terminal pane; deselecting the source stops fan-out. A bell rings the pane's border briefly and flashes a yellow overlay; when the terminal pane is not focused (or the window is unfocused) it also raises a **Terminal bell** inbox entry, in-app toast and, when allowed, a desktop notification.
- **Set title…** in the context menu turns the toolbar title into an inline field with the current name selected: typing edits it, `Enter` applies it and `Esc` discards it without touching the composer. `/terminal rename` still works from the command line.
- While the dock is split, the terminal context menu also offers **Equalize pane sizes**, which resets every split ratio to a 50/50 split, and **Expand pane**, which paints the focused pane across the whole dock card with the seams hidden; the same row reads **Collapse pane** to restore the split. Closing the split clears an expanded pane.
- The bottom hint row shows a **Shell integration** indicator (filled dot) when the shell has emitted OSC 133 prompt markers, or **No integration** when it has not; the indicator hides in panes narrower than 420 px. See [Shell integration and commands](#shell-integration-and-commands).
- A terminal tab with no shell session yet shows a centered empty state with a **Restart** button that starts the shell.
- The toolbar reserves its right-hand controls first and shortens the title and tab strip to the pane width; below 420 px it folds History, Copy, Restart and Broadcast into the context menu while keeping New tab, Find and the pane controls. Exited tabs carry a red dot. Hovering a shortened title, tab label, working directory, hint, find query or find summary shows the full text in a tooltip.
- The find bar drops the **All tabs** toggle and match summary when the pane is too narrow for them, keeping the query field and navigation usable.
- When the shell exits, an exit banner offers **Restart**.
- Closing a terminal tab stops its shell process tree. A background daemon keeps the other shells and agent CLIs running after the app quits, and the next launch joins them again. It talks over a private Unix socket on macOS and Linux. On Windows it is opt-in (`LUMEN_WINDOWS_TERMINAL_DAEMON=1`): it then uses a named pipe and runs from a copy of `lumen.exe` in the data folder so that updates can replace the original. Without it, in headless runs, or when the daemon cannot start, shells stop with the app and saved screens show as `restored-stopped`.

## Shell integration and commands

Lumen reads OSC 133 shell integration markers (`A` prompt start, `B` prompt end, `C` command start, `D;<exit>` command finish) and the OSC 7 working directory from the PTY stream. New shells emit them without setup:

| Shell | How the integration is added |
| --- | --- |
| zsh | `ZDOTDIR` points at a `.zshenv` that restores yours, runs it, and adds the hooks at the first prompt. Your other startup files are read as usual. |
| bash (3.2 and later) | `--init-file` runs your startup files, then adds the hooks. A login shell reads `/etc/profile`, your profile and, on `exit` or `logout`, `~/.bash_logout`. `shopt -q login_shell` reads false; turning Shell integration off restores a plain login shell. |
| fish | A `vendor_conf.d` file found through `XDG_DATA_DIRS` adds what your fish does not write itself. |
| PowerShell | Loaded after your profiles. Commands are marked when PSReadLine is loaded. A script execution policy that blocks the file leaves the shell unchanged. |

No startup file of yours is edited; the scripts live in `shell-integration` in the data folder. Only interactive shells get them: programs, `-c` commands and agent CLIs do not. A prompt or hook that already writes OSC 133 keeps its own marks, and Lumen adds none. Turn it off with **Settings → Terminal → Shell integration**; the change applies to new shells. Other shells, `cmd.exe`, WSL (including its `bash.exe`) and remote hosts need their own integration; on Windows, bash gets it only when the shell is the full path of a Git Bash or MSYS2 `bash.exe`.

Shells that emit the markers get:

- `Cmd+Up` and `Cmd+Down` jump to the previous and next prompt while the view is in the scrollback.
- Finished commands show a small exit badge at the right edge of their last row; a non-zero exit is red.
- The terminal context menu's **Copy last command output** copies the output between the last command's `C` and `D` markers.
- The command history picker (toolbar History button, `Cmd+R` / `Ctrl+Shift+R`, **Command history…** in the context menu, `/terminal history`) lists the finished commands of this session newest first: the command line the shell reported with its `C` mark (zsh, fish, PowerShell), else the text between the `B` and `C` marks. Typing filters case-insensitively, `Up`/`Down` select, `Enter` pastes and runs the command (broadcast when active), and `Esc` closes. The picker reports when no commands with marks have finished yet.

## Shell and appearance

Configure terminal preferences in **Settings → Terminal** or `preferences.json`.

| Preference | Default | Notes |
| --- | --- | --- |
| Shell | Account shell from `$SHELL` (or `COMSPEC` on Windows) | Empty uses the account shell |
| Terminal font size | 14 px | Range 9–24 px, step 0.5 |
| Terminal line height | 1.36 × font size (19 px at 14 px) | Range 1.0–2.4, step 0.05; the row height in pixels is font size times the multiple |
| Terminal font family | Built-in | Built-in, Menlo, SF Mono, Monaco, JetBrains Mono, Fira Code, Cascadia Mono, Consolas, DejaVu Sans Mono, Liberation Mono, Noto Sans Mono. A missing face falls back to the built-in monospace face |
| Terminal bell (under Notifications) | On | Flash on every bell; inbox entry, toast and desktop banner when unfocused |
| Scrollback | 5,000 rows | Choices in Settings: 5,000, 10,000, 25,000, 50,000. Clamped to 1,000–50,000; the terminal memory budget (40 MiB, at most 10,000 rows) caps the effective history |
| Copy on select | Off | Copy a mouse selection as soon as the button releases |
| Colour scheme | Midnight | Named palettes: Midnight, Paper, Tundra, Ember, Slate, Orchid. Sets foreground, background and the sixteen ANSI colours |

**Theme library.** Settings → Terminal → *Theme library* lists the 30 bundled colour schemes as cards that preview the background, a foreground text and the eight ANSI colours; pressing a card applies it to every terminal at once (it is stored as `terminal_scheme` and wins over the named palette; the first card, *Palette*, returns to the palette). Importing iTerm2, Alacritty, Ghostty, Kitty and Warp (`.yaml`) files is under *Import colour scheme*.

**Pasted image chips.** Images pasted into or dropped on the terminal are saved as `0600` PNG files under `<data dir>/pasted-images` (64 MiB cap, oldest removed first), the quoted path is typed at the prompt, and up to four recent images stay as chips under the terminal toolbar with a thumbnail and the file name; pressing a chip opens the image. *Settings → Terminal → Image previews in pane headers* turns the row off.

Changing the colour scheme, scrollback, font family or line height applies immediately. The font size and line height drive the grid metrics and cell advance used by the view and by the PTY-size estimate before the first frame and while the terminal is hidden.

Workspace directory (`cwd`) is the shell startup directory unless the terminal session changed directories.

## Quick commands

Save reusable terminal command snippets from the command palette **Quick commands**. They live in `quick-commands.json` in the data directory, up to 40 entries, and can be edited or removed from the manage view.

A quick command can also be an agent preset. In the add or edit form, turn on **Start an agent with these instructions**, then choose the agent, model and permission mode. Choosing **Agent setting** keeps what the agent is set to. One press in the quick menu starts the agent in the terminal with those instructions. An administrator policy still limits the permission mode.

## Related pages

- [Settings keys and panes](../reference/settings.md)
- [File formats and data layout](../reference/file-formats.md)
- [Shortcuts and keymap](../reference/shortcuts.md)
- [Documentation index](../README.md)
