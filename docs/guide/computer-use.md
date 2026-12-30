# Computer use

Computer use lets a native agent take desktop screenshots and send pointer and keyboard input on macOS, Linux and Windows. The feature is off by default (Settings → Browser & computer use → Computer use). Lumen code contains no `unsafe`; macOS input goes through the safe `core-graphics` wrappers and the rest runs helper programs.

## Tools

| Tool | Arguments | Behaviour |
| --- | --- | --- |
| `computer_screenshot` | optional `region {x,y,width,height}`, `display` | Captures a display (1 is the main one) or a region. The image has a long edge of at most 1440 px and at most 1568 patches of 28 px, so the model API does not resize it again. It is a PNG (JPEG only on the macOS helper fallback). `display` picks a further monitor. |
| `computer_activate` | `app` (name or bundle id) | Brings the app to the front and makes it the target of later input. Required before any input. macOS takes a name (in the system language or the app file name) or a bundle id, Linux a window class, Windows a process name. |
| `computer_mouse_move` | `x`, `y` | Moves the pointer. |
| `computer_click` | `x`, `y`, `button?`, `count?`, `modifiers?` | Clicks left, right or middle with 1–3 clicks and modifiers. |
| `computer_drag` | `from_x`, `from_y`, `to_x`, `to_y`, `button?`, `modifiers?` | Presses, moves and releases. |
| `computer_type` | `text` | Types text into the target application. |
| `computer_key` | `chord` (`cmd+c`, `ctrl+shift+t`, `enter`, ...) | Presses a key or chord; blocked OS shortcuts are refused with the effect named. |
| `computer_scroll` | `x`, `y`, `delta_x?`, `delta_y?` | Scrolls at a point (positive `delta_y` scrolls down). |

**Coordinates** are pixels of the latest screenshot. Lumen maps them to the screen, including region screenshots and Retina scaling. Before the first screenshot they are screen points. Screenshots accumulate up to five, then only the two newest stay, which keeps the provider prompt cache warm.

## Platform backends

Helper programs, where still used, run with argv arrays (never a shell), each limited to 20 s and killed when the request is cancelled or the kill switch trips.

- **macOS** — capture and scaling run in process (`screencapture` and `sips` are the fallback); input is posted as Quartz events; `open` and `lsappinfo` activate and check the target app. On layouts whose letters are not in US positions (Dvorak, AZERTY) chords go through System Events.
- **Linux** — capture and window focus use [`xcap`](https://github.com/nashaofu/xcap), input uses [`enigo`](https://github.com/enigo-rs/enigo): X11, and Wayland compositors with the virtual-keyboard and screencopy protocols (sway and other wlroots). GNOME and KDE Wayland only accept input to XWayland apps. No helper program is needed. Building needs `libclang`, `libpipewire-0.3`, `libxkbcommon`, `libwayland`, `libxcb`, `libxrandr`, `libdbus`, `libegl` and `libgbm` development packages; the binary links `libpipewire-0.3` at run time.
- **Windows** — `xcap` and `enigo` (`SendInput`), in process. PowerShell is used only to raise a window and to watch the stop chord.

Input is refused unless the target app is frontmost; Lumen brings it back first (approving an action leaves Lumen in front). A Wayland desktop that cannot report the focused window is the one exception: input goes to whatever has focus.

## Permissions and safety

- **Onboarding** — Settings → Browser & computer use shows the platform steps. On macOS, **Open System Settings** opens the Accessibility and Screen Recording panes with `open x-apple.systempreferences:…` and copies a `tccutil reset Accessibility|ScreenCapture <bundle-id>` reset command. Linux and Windows show display-server, input-group and policy notes.
- **Approval** — every mutating desktop action requires per-call approval by default (the approval card names the action, coordinates or text). Turning off **Ask before each action** lets tools run without prompts while computer use stays on.
- **Kill switch** — **Stop computer use** writes `<data dir>/computer-kill-switch`; every action checks that sentinel and the `LUMEN_COMPUTER_KILL_SWITCH=1` environment override. The default chord `Cmd+Shift+.` (`Ctrl+Shift+.` on Linux/Windows) engages it inside Lumen and, once a computer tool has run, from any app: an event tap on macOS (needs Accessibility), a key grab on X11, a PowerShell watcher on Windows. Wayland has no global chord: run `lumen computer stop`, which engages the switch from any terminal.
- **No input to Lumen** — a click, drag or scroll on a showing part of a Lumen window, and keys while Lumen has the focus, are refused at the moment they are sent. Input is also refused where the desktop does not report window positions or focus, which covers most Wayland sessions.\n- **Own window** — screenshots blank the parts of Lumen windows that show. Desktops that do not report window positions (Wayland) are not masked, and the result says so.
- **Blocked shortcuts** — lock, log out and force-quit combinations are refused per OS (Cmd+Ctrl+Q, Cmd+Option+Esc and Cmd+Shift+Q on macOS; Ctrl+Alt+Del, Win+L and Alt+F4 on Windows; Ctrl+Alt+Del and Ctrl+Alt+L on Linux) with an error naming the effect.
- **Screenshots are not redacted** — every visible window is captured. Passwords, tokens and private messages can reach the model; review before sharing. The tool result repeats this warning.
- **Plan mode** — all desktop actions are disabled in Plan mode.

## Limits

- Unit tests use fake helpers and never post input.
- Linux is verified end to end on a real X server and a headless sway compositor: `docker run --rm -v "$PWD":/src:ro -v lumen-linux-target:/target rust:1 bash /src/scripts/linux_computer_live.sh`. GNOME and KDE Wayland are not verified.
- macOS manual checks: `LUMEN_TEST_REAL_HOST=1 cargo test -p lumen-computer live_ -- --ignored --nocapture`. A screenshot takes about 0.1–0.2 s.
- Windows is compile-checked only.
