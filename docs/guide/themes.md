# Themes and colour schemes

Lumen ships a built-in dark and light theme, lets you pick terminal colour palettes, and loads custom colour themes from JSON files in the data directory.

## Built-in themes and terminal palettes

- **Theme** in **Settings → Appearance** (or `/theme`) switches the built-in Dark and Light themes, stored as `theme_dark` in `sessions.json`.
- **Terminal → Colour scheme** selects one of six built-in terminal palettes: Midnight, Paper, Tundra, Ember, Slate, and Orchid. The choice is stored as `terminal_palette` in `preferences.json` and applies to running shells immediately.
- **Terminal → Terminal font size** and **Appearance → UI zoom** scale the interface independently.

## Custom colour themes

Theme files live in `<data dir>/themes/<id>.json`, where `<data dir>` is the Lumen data directory (`$LUMEN_HOME`, or the platform data directory) and `<id>` is the file stem.

- The directory is scanned while the app runs. Adding, editing or removing a file reloads the list on the next poll and updates the active theme when its file changes.
- Files up to 64 KiB are read; larger files are skipped. Invalid JSON, a missing name, or an unsupported colour value skips that file.
- **Settings → Appearance → Colour theme** steps through the built-in theme and every loaded custom theme. The chosen file stem persists as `theme_id` in `preferences.json`; an empty value uses the built-in theme.

### Theme file format

```json
{
  "name": "Moss",
  "version": 2,
  "dark": true,
  "colors": {
    "surface": "#102010",
    "text": "#e6f0e6",
    "surface_raised": "#182818",
    "selected": "#2f6f4f",
    "border": "#ffffff16",
    "text_muted": "#9eb89e"
  },
  "terminal": {
    "background": "#102010",
    "foreground": "#e6f0e6",
    "ansi": [
      "#000000", "#cc6666", "#b5bd68", "#f0c674",
      "#81a2be", "#b294bb", "#8abeb7", "#c5c8c6",
      "#666666", "#ff3334", "#b9ca4a", "#e7c547",
      "#7aa6da", "#c397d8", "#70c0b1", "#eaeaea"
    ]
  }
}
```

- `name` is required and must be non-empty.
- `dark` selects the built-in dark or light palette as the base (default `true`).
- Every key in `colors` is optional and overrides one semantic token of that base. Missing keys keep the base value; unknown keys are ignored.
- `"version": 2` says the keys are the current token names. A file without it keeps working with the older names ([what each now sets](../design/colour.md#theme-files)).
- Colours accept `#rgb`, `#rgba`, `#rrggbb`, or `#rrggbbaa` (the leading `#` is optional) and are normalised to `#rrggbb` or `#rrggbbaa`.
- The optional `terminal` object sets the terminal background, foreground and sixteen ANSI colours. When present it overrides `terminal_palette` for new output and OSC colour replies. Missing or short `ansi` entries keep the palette defaults.

The full list of supported `colors` keys is in the [settings reference](../reference/settings.md#custom-colour-themes).

## Terminal theme library

**Settings → Terminal → Theme library** shows the bundled schemes as swatch cards (background, foreground text, eight ANSI colours). Selecting one sets the terminal colours without touching the app theme; *Palette* goes back to the named palette. Bundled schemes can also be installed as a full custom theme with the import action.

## Importing terminal colour schemes

**Settings → Terminal → Import colour scheme** accepts a file path, converts the scheme into a theme file under `themes/`, saves it, and selects it. The format is detected from the extension and contents:

| Format | Recognised input |
| --- | --- |
| iTerm2 | `.itermcolors` XML plist: `Ansi 0 Color` through `Ansi 15 Color`, `Foreground Color`, `Background Color` |
| Alacritty TOML | `[colors.primary]`, `[colors.normal]`, `[colors.bright]` |
| Alacritty YAML | `colors.primary`, `colors.normal`, `colors.bright` |
| Ghostty | `background =`, `foreground =`, `palette = N=#rrggbb` |
| Kitty | `background`, `foreground`, `color0` through `color15` |
| Lumen theme JSON | Validated and copied into `themes/` |

- The imported theme derives UI tokens from the scheme (background, foreground, surfaces, accent, diagnostic and syntax colours) and stores the full terminal colours so the terminal grid and OSC replies use the imported scheme.
- The theme name comes from the file stem; importing a file with the same name replaces that theme.
- Import files are limited to 512 KiB. Parser errors leave existing themes untouched and report the failure in the status line.

## Related pages

- [Settings](settings.md)
- [Terminal](terminal.md)
- [Settings keys and panes](../reference/settings.md#custom-colour-themes)
- [File formats and data layout](../reference/file-formats.md)
