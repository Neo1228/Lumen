# Platform support

## Support matrix

| Platform | Status | Evidence |
| --- | --- | --- |
| macOS (aarch64, universal build) | Verified shipping target | Interactive window, input, GPU, IME, pixel gate, and packaging verified; the release workflow merges arm64 and x86_64 into one binary |
| Linux (x86_64, aarch64) | CI lint/test + launch verified | PR CI runs `scripts/check_docs.sh`, workspace clippy, `cargo machete`/`cargo deny`, workspace nextest and doctests, then `lumen --version`/`--help`; the release workflow builds tar.gz, desktop entry, `.deb` and AppImage. Interactive window, input, GPU, and live desktop session are unverified |
| Windows (x86_64) | CI lint/test + launch verified | PR CI runs workspace clippy, workspace nextest in slices and `lumen --version`/`--help`; the release workflow builds and verifies the zip (and Authenticode signs it when secrets exist). Interactive window, input, GPU, and live desktop session are unverified |

Platform code branches with `#[cfg(...)]`. Unix-only APIs sit behind `#[cfg(unix)]`. Test modules use separate `#[cfg(unix)]` and `#[cfg(test)]` attributes because clippy's test exception does not recognize `cfg(all(test, unix))`.

## Data and cache paths

| Target | Precedence |
| --- | --- |
| Data directory | `LUMEN_HOME`, `$XDG_DATA_HOME/lumen/lumen`, macOS `~/.lumen`, Windows `%APPDATA%\lumen\lumen`, otherwise `~/.local/share/lumen/lumen` |
| Model catalog | `LUMEN_MODELS_FILE`, `$XDG_CONFIG_HOME/lumen/models.yml`, `~/.config/lumen/models.yml`, `~/.omp/agent/models.yml` |
| Provider config | `LUMEN_PROVIDER_CONFIG` |
| MCP config | Workspace `.lumen/mcp.json` and `mcp.json` (after trust), `<data dir>/mcp.json` |
| Font scan cache | `LUMEN_FONT_CACHE_DIR`, macOS `~/Library/Caches/lumen`, Windows `%LOCALAPPDATA%\lumen`, Linux `$XDG_CACHE_HOME/lumen` (else `~/.cache/lumen`). `LUMEN_FONT_CACHE=off` disables |
| Trash | macOS `~/.Trash`, Linux `$XDG_DATA_HOME/Trash` or `~/.local/share/Trash` with `.trashinfo` |
| Home directory | `HOME`, else Windows `USERPROFILE` |
| Data directory mode | Created and tightened to 0700. Secret files are 0600 |

## Per-platform behavior

| Area | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Shortcut label | `⌘` / `Cmd` | `Ctrl` | `Ctrl` |
| Open URL / reveal file | `open`, `open -R` | `xdg-open` | `rundll32 url.dll`, `explorer /select,` |
| Launch targets | process args from Finder/LaunchServices (`open -a`, `lumen://`), or `cli-queue.json` forwarding | `Exec=lumen %U`, `MimeType`, `x-scheme-handler/lumen`; `cli-queue.json` forwarding | `lumen.exe <path>` / `lumen://` args; `cli-queue.json` forwarding |
| Desktop instance lock | `desktop.lock` OS advisory lock | same | same |
| Desktop notification | `osascript` (`display notification`, afplay sound) | `notify-send` | PowerShell toast via Windows Notification Center |
| Git scripts | `sh` | `sh` | `sh.exe` of Git for Windows |
| Default shell | `$SHELL` → account shell (`dscl`) → `/bin/zsh` → `/bin/bash` → `/bin/sh`. Starts as a login shell (`-l`) | `$SHELL` → account shell (`/etc/passwd`) → `/bin/bash` → `/bin/sh` | `%COMSPEC%`, else `powershell.exe` |
| Foreground-busy tab close | PTY process group leader | PTY process group leader | not detected (never busy) |
| Process tree kill | `ps` snapshot + process-group `kill` | same | `taskkill /T /F` |
| Trash | `~/.Trash` | XDG `Trash/files` | Recycle Bin |
| Font scan cache | used | scan only | scan only |
| Dock/taskbar badge | AppKit `dockTile` label | Unity `LauncherEntry` signal over `gdbus` or `dbus-send`; only docks that implement it show a count | not available (needs shell overlay API) |
| Rounded borderless window | used (transparent surface + shape pass) | not implemented | not implemented |
| First-key Hangul repair | `window/first_key.rs` | not applicable | not applicable |
| Reduce motion | `defaults read com.apple.universalaccess reduceMotion` | `gsettings get org.gnome.desktop.interface enable-animations` (off = reduced) | `reg.exe query HKCU\Control Panel\Desktop\WindowMetrics /v MinAnimate` (`0` = reduced) |
| High contrast | `defaults read com.apple.universalaccess increaseContrast` | `gsettings get org.gnome.desktop.a11y.interface high-contrast` | `reg.exe query HKCU\Control Panel\Accessibility\HighContrast /v Flags` (bit 0 set = on) |

## macOS details

### Window

- Defaults are `custom_titlebar`, `window_radius = 10.0`, and a faint outline. The app draws window controls instead of native traffic lights.
- Fullscreen, minimize, snap, inactive traffic lights, and Finder drag-and-drop are only partially verified live.
- `CompositeAlphaMode::PreMultiplied` for the rounded transparent window was verified on Metal.
- **Window translucency** (Settings → Appearance, off by default): the shaped window is already transparent, so the host asks winit for `Window::set_blur(true)` (winit 0.30 calls the private `CGSSetWindowBackgroundBlurRadius`, radius 80; winit 0.31 moves to a public `NSVisualEffectView` behind its `private-apple-apis` feature) and the renderer clears to transparent instead of black. The view paints the window's base fill with alpha (214/255 dark, 200/255 light) and leaves the rail, sidebar and status bar to it, so the tint never stacks; chat, editor, terminal, pages and every text colour stay opaque. A unit test keeps sidebar and muted text legible over the worst backdrop (white under dark, black under light). Windows, Wayland and X11 have their own path, described in [Window translucency on Windows and Linux](#window-translucency-on-windows-and-linux).

### Menu bar

macOS gets the system `NSMenu` bar, built with [`muda`](https://crates.io/crates/muda) (macOS-only dependency, `default-features = false`, so no GTK; the `unsafe` AppKit target class stays inside that crate and `unsafe_code = "forbid"` still holds for Lumen). winit 0.30 has no menu API: the framework turns winit's default menu off (`with_default_menu(false)`) and installs the Lumen menu in `resumed`, before the first frame.

- **One table.** `State::native_menu` (`crates/lumen-state/src/app_menu_native.rs`) maps the same `State::app_menu_items` rows the in-window bar draws into a `NativeMenuBar` (`crates/input/src/menu.rs`). The framework (`crates/framework/src/window/menu*.rs`) builds the `NSMenu` from it and reports a chosen row as an action id; `State::native_menu_activate` runs the same dispatch as a click in the in-window bar.
- **Roles.** Undo, Redo, Cut, Copy, Paste and Select All are host roles, not `muda` predefined items: AppKit would send `copy:`/`paste:` to winit's view, which implements none of them, and the item would still swallow the key. A role delivers the same `KeyInput` the keyboard produces (`Paste` reads the clipboard through the normal paste path), so text fields, the editor and the terminal behave exactly as with the key. Minimize, Zoom, Full Screen, Close Window and Quit are roles that reuse the window commands (Quit is the Cmd+Q exit path). Hide, Hide Others and Show All use AppKit's own items; there is no Services submenu.
- **Accelerators** are the keymap's first chord for the action (Quit uses `app.quit`, Minimize Cmd+M); a chord shown on two rows is attached to the first only, and rows disabled by state do not claim their key. While a modal dialog is open or a shortcut is being recorded every shortcut row is disabled, so the key reaches the window as before.
- **Dynamic state.** The model is re-read on a 200 ms throttle with a trailing update; unchanged shapes update in place (labels, enable state, accelerators), a changed Open Recent or Open Windows list rebuilds only that menu. Window and Help are registered with AppKit as the window list and the Help menu (with its search field).
- **Setting.** Settings → Appearance → Menu bar: *Native* (macOS default), *In window* or *Hidden*. With *Native* the in-window bar is hidden once the host reports the system bar is installed; headless runs and other platforms keep the in-window bar. With *In window* or *Hidden* macOS still gets the minimal application menu (About, Settings, Hide, Quit).

Windows and Linux keep the in-window bar (and the command palette); no native menu is built there.

### URL scheme and file open

`Info.plist` declares `CFBundleDocumentTypes` and `CFBundleURLTypes` for scheme `lumen`. `main.rs` parses positional paths and `lumen://open?path=...&line=N` URLs after CLI dispatch: the first window per data directory holds the `desktop.lock` OS file lock; later launches queue `OpenWorkspace`/`OpenFile` requests in `cli-queue.json` under `cli-queue.lock` and exit, and the running window drains them. macOS LaunchServices passes files and URLs as Apple events, which the framework receives through `fmv-macos-events` (see the packaging guide); winit 0.30 exposes no open-URL event. The Linux desktop entry uses `Exec=lumen %U` and lists `MimeType` including `x-scheme-handler/lumen`; Windows registry notes live in the packaging guide.

### Shell and PTY

- Shell selection: executable `$SHELL`, else account shell, else `/bin/zsh` (macOS) or `/bin/bash`, else `/bin/sh`.
- macOS starts a login shell (`-l`).
- Closing a session kills the process group and descendants with a pid-reuse guard.
- `pkill -s` does not exist on macOS, so session kill walks a `ps` snapshot (`kill_process_tree`).

## Single instance and signals

- `lumen serve` holds an exclusive advisory lock on `<data dir>/serve.lock` for its lifetime. A second daemon exits with an error.
- `lumen companion` has no extra lock; the port bind guards it.
- The desktop app holds an advisory OS lock on `desktop.lock` for its lifetime. A later launch with targets queues them in `cli-queue.json` and exits; a later bare launch exits. Concurrent session writers still take `sessions.lock` and merge sessions on save.
- SIGINT, SIGTERM and (on Unix) SIGHUP set a flag (`lumen_core::shutdown`, through `signal-hook`): the desktop app closes its window the usual way and the servers leave their loops, so pending saves are written. A second signal exits at once with status 130, which can lose the last change in the 400 ms debounce window; atomic replace never tears the store.

## Crash-safe writes

`lumen_core::fsutil` is the single path for durable user data.

- Unique sibling temp file → `sync_all` → rename over target → directory fsync.
- Keeps replaced file permission bits; removes the temp file on failure.
- `write_private`/`write_private_with` create 0600 from the first byte.
- `ensure_private_dir` makes the data directory 0700.
- Deliberately non-atomic: OS temp patches and path lists, font scan cache, `--tree` output.

## Window translucency on Windows and Linux

Settings → Appearance → Window translucency works on Windows 11 and on KDE (Wayland and X11), and says so honestly elsewhere. The host (`crates/framework/src/window/vibrancy*.rs`) probes the system once on a worker thread, reports a `GlassStatus` (phase plus a stable code) through `AppSpec::on_window_glass_status`, and the Appearance row shows the matching catalogue message: how it blurs here, that it needs a restart, or why it cannot. The window stays opaque and every chrome fill keeps its opaque colour whenever the status is not available, so text contrast never depends on the desktop. When it is active the same translucent base fill as macOS applies (232/255 dark, 244/255 light) and the contrast unit test already covers the worst backdrop.

| System | Surface | Blur request | Reported when it cannot work |
|---|---|---|---|
| Windows 11 22H2 (build 22621) or newer | wgpu DX12 presented through a DirectComposition visual (premultiplied alpha) | `DWMWA_SYSTEMBACKDROP_TYPE = DWMSBT_MAINWINDOW` (Mica) through winit's `WindowExtWindows::set_system_backdrop`, tone from `set_theme` | build older than 22621 (`windows-too-old`), build unreadable (`windows-unknown`), no premultiplied surface (`no-alpha-surface`) |
| Linux, Wayland | premultiplied-alpha surface | winit `Window::set_blur`, which binds KDE's `org_kde_kwin_blur_manager` | compositor without that global: `wayland-ext-only` when it offers `ext_background_effect_manager_v1` only (KWin 6.7 and newer, GNOME 51, niri), else `wayland-no-blur` |
| Linux, X11 | 32-bit visual | `_KDE_NET_WM_BLUR_BEHIND_REGION` (empty value, whole window) set with `x11rb`'s pure-Rust connection | the window manager does not list the atom in `_NET_SUPPORTED` (`x11-no-blur-hint`; KWin does) |

Design points:

- **Created transparent, not switched.** A DXGI swap chain made from an `HWND` offers opaque alpha only and DXGI cannot change it later; an X11 visual is fixed at creation. So the window is created transparent only when the preference is on at launch (`AppSpec::window_translucent_at_launch` reads `preferences.json` before any window exists). Turning it on later reports `NeedsRestart` ("Takes effect after you restart Lumen"); turning it off in a transparent window works at once. On Windows the first attempt uses DX12 + DirectComposition; when that adapter or driver offers no premultiplied alpha, the ordinary instance opens the window exactly as before and the row says the driver offers no transparent surface.
- **Detection off the UI thread.** The Windows build number comes from `reg.exe query HKLM\...\CurrentVersion /v CurrentBuildNumber` (second source `cmd /C ver`), the same way the host reads other Windows settings; Wayland globals are read on a separate, safe `wayland-client` connection; X11 properties through `x11rb`. All run on a worker thread; only a preference that is already on waits for the answer, because it decides how the window is created.
- **Wayland `ext-background-effect-v1` is not used yet.** KWin 6.7 removed its private blur protocol in favour of the standard one, and winit 0.30 speaks only the private one. Binding the standard protocol on winit's connection needs a foreign `wl_display`/`wl_surface` (`unsafe`), which Lumen forbids, and a winit 0.31 upgrade is blocked by `accesskit_winit`. The row says exactly this (`wayland-ext-only`); the window stays opaque there.
- **Mica on an undecorated window is unverified.** Windows draws the backdrop where the window frame is. Extending the frame over the client area (`DwmExtendFrameIntoClientArea`) needs `unsafe` that no vetted safe wrapper offers, so Lumen relies on winit's transparent window (`DwmEnableBlurBehindWindow` with an empty region) and the backdrop attribute. If a system does not paint the backdrop the window shows the desktop through the 232/255 chrome fill without a blur: still legible, never wrong text colours.
- **Not detected.** Compositors that honour the X11 blur property without listing it (picom, for instance) are treated as unsupported; the preference stays stored and works the day the compositor lists it.

All of this type-checks on the three cross targets below and its decisions (Windows build parsing, Wayland global to backend, X11 hint, status table) have unit tests that run on every host. None of it has run on a real Windows 11, KDE Plasma, GNOME or X11 desktop in this repository's CI.

## Cross-target type-check

From macOS:

```sh
cargo check --offline --workspace --all-targets --target x86_64-pc-windows-msvc
cargo check --offline --workspace --all-targets --target x86_64-unknown-linux-gnu
cargo check --offline --workspace --all-targets --target aarch64-unknown-linux-gnu
```

- `-p lumen-framework` keeps the check to the window host (no C build scripts): `cargo check --offline -p lumen-framework --all-targets --target x86_64-pc-windows-msvc` (and the two Linux targets) type-checks the Windows and Linux translucency code from macOS.
- Install `rust-std` for each target in the toolchain sysroot (unpack `rust-std-<ver>-<target>.tar.xz` from static.rust-lang.org into `lib/rustlib/<target>`).
- `check` still runs C build scripts (`aws-lc-sys` through rustls, rcgen and russh). Without a cross C toolchain, point `CC_<target>`/`AR_<target>` at no-op wrappers (touch the output, pass `-E` through to clang) and put a no-op `nasm` on `PATH` for Windows. This proves type-checking only, not linking.
- Real builds need only the platform's C compiler for TLS: no OpenSSL, CMake or NASM (Windows links the prebuilt NASM objects that ship with `aws-lc-sys`). `.cargo/config.toml` sets `AWS_LC_SYS_NO_JITTER_ENTROPY=1`. Linux also needs `pkg-config` for the desktop libraries, and `ca-certificates` at run time.
- The CI Linux package set (`libx11-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libxcb1-dev`, `libasound2-dev`, `pkg-config`) compiles and runs headless tests only; it is not verified in a local desktop session.

## Unverified list

- Window translucency on Windows 11 (Mica, DirectComposition surface), KDE Plasma Wayland and X11, and the Wayland and X11 probes on a real compositor; only the decisions are unit-tested.
- Windows and Linux interactive window, decorations, controls, input, GPU, IME, trash, and process-tree kill.
- Actual Linux `gsettings` and Windows `reg.exe` output on real desktops; the parsers are covered by unit tests and the probes stay off the UI thread.
- Linux AppImage execution and desktop file installation; Windows zip extraction and running `lumen.exe`.
- Release workflow execution on GitHub runners until the first tag push.
- macOS fullscreen, snap, Dock/Cmd+Q, live VoiceOver, NVDA and AT-SPI screen reader sessions (the macOS tree is checked by `scripts/ax_check.sh`), a physical-phone PWA install, and an external TLS proxy.
- Root fix for winit first-key handling; currently covered by a repair layer.
