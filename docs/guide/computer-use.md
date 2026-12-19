# Computer use

Computer use lets a native agent take desktop screenshots and send pointer and keyboard input on macOS, Linux and Windows **through helper processes** — Lumen itself contains no `unsafe` FFI and never synthesizes OS events directly. The feature is off by default (Settings → Browser & computer use → Computer use).

## Tools

| Tool | Arguments | Behaviour |
| --- | --- | --- |
| `computer_screenshot` | optional `region {x,y,width,height}` | Captures the screen or a region as PNG and returns the image to the model. Coordinates are logical screen points; the result reports pixel size and scale factor (Retina). |
| `computer_mouse_move` | `x`, `y` | Moves the pointer to logical coordinates. |
| `computer_click` | `x`, `y`, `button?`, `count?`, `modifiers?` | Clicks left, right or middle with 1–3 clicks and modifiers. |
| `computer_drag` | `from_x`, `from_y`, `to_x`, `to_y`, `button?`, `modifiers?` | Presses, moves and releases. |
| `computer_type` | `text` | Types text into the focused application. |
| `computer_key` | `chord` (`cmd+c`, `ctrl+shift+t`, `enter`, ...) | Presses a key or chord; blocked OS shortcuts are refused with the effect named. |
| `computer_scroll` | `x`, `y`, `delta_x?`, `delta_y?` | Scrolls at a point (positive `delta_y` scrolls down). |

## Platform helpers

Lumen runs ordinary programs with argv arrays (never a shell) found on `PATH`:

- **macOS** — screenshots use `screencapture -x` (plus `-R x,y,w,h` for regions); input prefers `cliclick` when present (`m:`, `c:`, `dc:`, `rc:`, `dd:`/`dm:`/`du:`, `t:`, `kd:`/`ku:`), else falls back to `osascript` System Events for a plain left click, typing and key chords. Pointer moves, right clicks, double clicks, drags and scrolling need `cliclick`. Desktop bounds come from an `osascript` query to derive the Retina scale factor from the PNG size.
- **Linux** — X11 uses `import -window root` (or `grim` when installed) for screenshots and `xdotool` for input and `getdisplaygeometry`; Wayland uses `grim` and `ydotool` (`ydotoold` must be running; key chords need `xdotool`). Positive scroll values map to X buttons 5/4 and 7/6.
- **Windows** — PowerShell (or `pwsh`) runs fixed scripts that use `System.Drawing` for screenshots, `user32.dll` `SetCursorPos`/`mouse_event` for pointer input and `System.Windows.Forms.SendKeys` for typing and chords. Values are passed through environment variables, never interpolated into the script.

## Permissions and safety

- **Onboarding** — Settings → Browser & computer use shows the platform steps. On macOS, **Open System Settings** opens the Accessibility and Screen Recording panes with `open x-apple.systempreferences:…` and copies a `tccutil reset Accessibility|ScreenCapture <bundle-id>` reset command. Linux and Windows show display-server, input-group and policy notes.
- **Approval** — every mutating desktop action requires per-call approval by default (the approval card names the action, coordinates or text). Turning off **Ask before each action** lets tools run without prompts while computer use stays on.
- **Kill switch** — **Stop computer use** writes `<data dir>/computer-kill-switch`; every action checks that sentinel and the `LUMEN_COMPUTER_KILL_SWITCH=1` environment override before running a helper. The default chord `Cmd+Shift+.` (`Ctrl+Shift+.` on Linux/Windows) inside Lumen engages it. **Release** removes the sentinel.
- **Blocked shortcuts** — lock, log out and force-quit combinations are refused per OS (for example Cmd+Ctrl+Q, Cmd+Option+Esc, Cmd+Shift+Q on macOS; Ctrl+Alt+Del, Win+L, Alt+F4 on Windows; Ctrl+Alt+Del, Ctrl+Alt+L on Linux) with an error naming the effect.
- **Screenshots are not redacted** — every visible window is captured. Passwords, tokens and private messages can reach the model; review before sharing. The tool result repeats this warning.
- **Plan mode** — all desktop actions are disabled in Plan mode.

## Limits

- Real System Settings grants, Screen Recording pixels and live input delivery are exercised only manually; automated tests use recorded helper-invocation fakes, synthetic PNG headers and pure policy tests.
- macOS scrolling is not implemented without a dedicated helper; cliclick has no scroll verb.
- Global kill-switch hotkeys are limited to chords delivered to the Lumen window; the sentinel and environment override work regardless.
