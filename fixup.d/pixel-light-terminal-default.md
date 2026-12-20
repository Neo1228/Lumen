# Light terminal palette default

File: `crates/lumen-state/src/settings/prefs.rs`

Line 680 in `impl Default for Prefs`:

```rust
terminal_follows_app_theme: false,
```

Change to:

```rust
terminal_follows_app_theme: true,
```

Why: the reference defaults to a separate light terminal theme
(`terminalUseSeparateLightTheme: true`, `Builtin Tango Light`: background `#ffffff`,
foreground `#2e3434`). Lumen's `State::terminal_colors()` only switches to
`TerminalPalette::Paper` (the same `#ffffff` / `#2e3434` pair) when
`terminal_follows_app_theme` is true. With the current default, every light-theme scene paints
the terminal, terminal tab strip and floating workspace in dark Midnight `#282c34`
(`light-terminal-empty`, `light-terminal-floating`, `light-centre-tabs`; audit rows FLT-01,
FLT-06, TERM-03). Dark themes still resolve to Midnight, so only the light path changes.
