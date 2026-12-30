# lumen-computer

Desktop computer use: screenshots, input and application focus.

- `action`: actions, key chords and per-OS blocked shortcuts.
- `backend`: the policy around each action and the macOS path.
- `desktop`: Linux and Windows input, capture and focus through `enigo` and `xcap`.
- `mac`: Quartz input, capture and the global kill-switch hotkey.
- `x11` / `windows_hotkey`: window focus and the stop chord.
- `helper`: time-limited, cancellable helper processes.
- `policy`: PNG size parsing, screenshot-to-screen mapping, permission onboarding steps and the screenshot secret warning.
- `settings`: `agent-tools.json` switches and the kill-switch sentinel.

No `unsafe`; macOS uses the safe `core-graphics` and `core-foundation` wrappers.

See [Computer use](../../docs/guide/computer-use.md) and the [crate layout](../../docs/architecture/crates.md).

## Dependencies

`lumen-common`, `serde`, `serde_json`, `png`; macOS: `core-foundation`, `core-graphics`; Linux: `x11rb`; Linux and Windows: `enigo`, `xcap`.
