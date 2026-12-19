# Shortcuts and keymap

The keymap table (`crates/lumen-state/src/keymap/table.rs`) drives dispatch, `/keys`, palette shortcut labels, the menu bar (File, Edit, View, Go, Window, Help — the system menu bar on macOS, drawn in the window elsewhere), and the Shortcuts settings pane. Every default is listed in the [shortcuts reference](../reference/shortcuts.md).

The menu bar can be native (macOS), in the window or hidden in **Settings → General → Menu bar**; on macOS a native menu row owns its key equivalent while it is enabled, and runs the same action the chord would; the command palette (`Mod+K`) and chords keep working when it is hidden. Every menu row and context-menu row that maps to a keymap action shows the effective chord from the keymap table and runs the same action as its chord or palette row.

## Common shortcuts

`Mod` is Command on macOS and Control on other platforms.

| Action | Shortcut |
| --- | --- |
| Command palette | `Mod+K` |
| Go to file (Quick Open) | `Mod+P` |
| Jump to session or workspace | `Mod+J` |
| New session | `Mod+N` |
| New terminal tab | `Mod+T` |
| Close active tab | `Mod+W` |
| Toggle sidebar | `Mod+B` |
| Toggle inspector | `Mod+I` |
| Search workspace | `Mod+Shift+F` |
| Show Source Control | `Mod+Shift+G` |
| Find in chat, editor, or terminal | `Mod+F` |
| Open settings | `Mod+,` |
| Stop generation | `Mod+.` |
| Zoom in, out, reset | `Mod+=`, `Mod+-`, `Mod+0` |
| New line in composer | `Shift+Enter` |
| Recall sent prompt in empty composer | `↑` / `↓` (see [command history](command-history.md)) |
| Close picker/viewer or stop | `Esc` |

Platform-specific defaults from the table:

| Action | macOS | Other |
| --- | --- | --- |
| Select session 1–9 | `Mod+Alt+1` | `Mod+Shift+1` |
| Session history back/forward | `Mod+Alt+Left`/`Right` | `Alt+Left`/`Right` |
| Previous/next chat message | `Mod+Alt+Up`/`Down` | `Mod+Shift+Up`/`Down` |
| Split terminal right | `Mod+D` | `Mod+Shift+D` |
| Split terminal down | `Mod+Shift+D` | `Mod+Shift+\` |
| Rename active tab | `Mod+R` | unbound |

## Key rules

- `Mod` means Command on macOS and Control elsewhere.
- A chord needs at least one modifier; plain keys are text input.
- Single binding with a digit range (`Mod+1`) covers digits 1 to 9.
- Some actions are **fixed**: owned by a text field, editor, or host and not rebindable. Fixed actions include save, find next, replace, go to line, comment toggle, editor LSP actions, and text editing chords.
- The keymap detects overlapping scopes: a global chord conflicts with any other binding.
- Vim Normal mode consumes `Mod+R` and `Mod+D` before some tab and terminal actions (`after_target` actions).
- The platform defaults avoid keys that are text input on that platform (such as Option+digit on macOS or Ctrl+Alt on Windows/Linux).

## Customize in the UI

1. Open **Settings → Shortcuts**.
2. Click a chord cap to record a replacement, or click **+** to add another chord to an action.
3. Use **Cancel** to leave recording, **Remove** to delete one chord slot, and **Reset** to restore one action's defaults. **Reset all** clears every override.
4. Resolve conflicts shown inline. Removing every chord leaves the action disabled with an empty list.

`keybindings.json` is updated atomically and removed when no overrides remain.

## Customize with keybindings.json

File: `$LUMEN_HOME/keybindings.json` (or the platform data directory). Maximum size: 1 MiB.

```json
{
  "bindings": {
    "tab.close": ["Mod+Shift+W"],
    "palette.quickOpen": ["Mod+P", "Mod+Shift+P"],
    "run.stop": []
  }
}
```

- Keys are action IDs from the [shortcuts reference](../reference/shortcuts.md).
- Values are chord strings such as `Mod+Shift+T`, `Alt+Up`, `Mod+Alt+BracketLeft`, or `Mod++`.
- An empty list disables the action. An omitted ID keeps its defaults.
- Unknown IDs, fixed actions, and invalid chords are reported as diagnostics and ignored.
- Chords normalize shifted symbols (`Cmd+{` becomes `Cmd+Shift+[`) and lowercase letters.
- `Mod` is stored in portable form and displayed with platform symbols.

Inspect effective bindings and diagnostics with `/keys`.

## Related pages

- [Shortcuts reference](../reference/shortcuts.md)
- [Settings](settings.md)
- [Editor and Vim](editor-vim.md)
- [File formats and data layout](../reference/file-formats.md)
