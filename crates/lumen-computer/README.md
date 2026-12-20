# lumen-computer

Desktop computer use through helper processes.

- `action`: actions, key chords, per-OS blocked shortcuts and SendKeys translation.
- `backend`: platform helper runners (`screencapture`/`osascript`/`cliclick`, `grim`/`import`/`xdotool`/`ydotool`, PowerShell) invoked with argv arrays, never a shell.
- `policy`: PNG size parsing, Retina coordinate scaling, permission onboarding steps and the screenshot secret warning.
- `settings`: `agent-tools.json` switches and the kill-switch sentinel.

No `unsafe`, no FFI and no extra third-party dependencies.

See [Computer use](../../docs/guide/computer-use.md) and the [crate layout](../../docs/architecture/crates.md).
