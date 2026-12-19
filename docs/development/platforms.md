# Platform support

## Support matrix

| Platform | Status | Evidence |
| --- | --- | --- |
| macOS (aarch64, universal build) | Verified shipping target | Interactive window, input, GPU, IME, pixel gate, and packaging verified; the release workflow merges arm64 and x86_64 into one binary |
| Linux (x86_64, aarch64) | CI headless smoke verified | `cargo check --workspace --all-targets` passes. CI builds the app, runs `lumen --version`, `lumen --help` and a headless scene capture under `xvfb-run` when present, and the release workflow builds the tar.gz and desktop entry. Interactive window, input, GPU, and package run are unverified |
| Windows (x86_64) | CI smoke verified | `cargo check --workspace --all-targets` passes. CI builds the app and runs `lumen --version` and `lumen --help`; the release workflow builds the zip. Interactive window, input, GPU, and linking locally are unverified |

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
| Launch targets | process args from Finder/LaunchServices (`open -a`, `lumen://`), or `cli-queue.json` forwarding | `Exec=lumen %F`, `MimeType`, `x-scheme-handler/lumen`; `cli-queue.json` forwarding | `lumen.exe <path>` / `lumen://` args; `cli-queue.json` forwarding |
| Desktop instance lock | `desktop.lock` OS advisory lock | same | same |
| Desktop notification | `osascript` (`display notification`, afplay sound) | `notify-send` | PowerShell toast via Windows Notification Center |
| Default shell | `$SHELL` → account shell (`dscl`) → `/bin/zsh` → `/bin/bash` → `/bin/sh`. Starts as a login shell (`-l`) | `$SHELL` → account shell (`/etc/passwd`) → `/bin/bash` → `/bin/sh` | `%COMSPEC%`, else `powershell.exe` |
| Foreground-busy tab close | PTY process group leader | PTY process group leader | not detected (never busy) |
| Process tree kill | `ps` snapshot + process-group `kill` | same | `taskkill /T /F` |
| Trash | `~/.Trash` | XDG `Trash/files` | none |
| Font scan cache | used | scan only | scan only |
| Dock/taskbar badge | not available (needs AppKit `dockTile`; `osascript`/`lsappinfo` cannot set it) | not available (no portable panel API) | not available (needs shell overlay API) |
| Rounded borderless window | used (transparent surface + shape pass) | not implemented | not implemented |
| First-key Hangul repair | `window/first_key.rs` | not applicable | not applicable |
| Reduce motion | `defaults read com.apple.universalaccess reduceMotion` | `gsettings get org.gnome.desktop.interface enable-animations` (off = reduced) | `reg.exe query HKCU\Control Panel\Desktop\WindowMetrics /v MinAnimate` (`0` = reduced) |
| High contrast | `defaults read com.apple.universalaccess increaseContrast` | `gsettings get org.gnome.desktop.a11y.interface high-contrast` | `reg.exe query HKCU\Control Panel\Accessibility\HighContrast /v Flags` (bit 0 set = on) |

## macOS details

### Window

- Defaults are `custom_titlebar`, `window_radius = 10.0`, and a faint outline. The app draws window controls instead of native traffic lights.
- Fullscreen, minimize, snap, inactive traffic lights, and Finder drag-and-drop are only partially verified live.
- `CompositeAlphaMode::PreMultiplied` for the rounded transparent window was verified on Metal.

### Menu bar

No native `NSMenu` application menu. winit 0.30 has no menu API, `muda` is not a dependency, and `objc2-app-kit` is only transitive, so it cannot be imported without a new dependency. `unsafe_code = "forbid"` also blocks raw AppKit calls. The app keeps winit's default menu (Quit/Hide) and draws an in-window menu bar (File, Edit, View, Go, Window, Help) with shortcuts from the keymap table, plus the command palette and chords. The bar can be hidden in Settings → General → Menu bar.

### URL scheme and file open

`Info.plist` declares `CFBundleDocumentTypes` and `CFBundleURLTypes` for scheme `lumen`. `main.rs` parses positional paths and `lumen://open?path=...&line=N` URLs after CLI dispatch: the first window per data directory holds the `desktop.lock` OS file lock; later launches queue `OpenWorkspace`/`OpenFile` requests in `cli-queue.json` under `cli-queue.lock` and exit, and the running window drains them. macOS LaunchServices passes files and URLs as process arguments on launch; winit 0.30 exposes no open-URL event, so launch-time arguments are the documented path. The Linux desktop entry uses `Exec=lumen %F` and lists `MimeType` including `x-scheme-handler/lumen`; Windows registry notes live in the packaging guide.

### Shell and PTY

- Shell selection: executable `$SHELL`, else account shell, else `/bin/zsh` (macOS) or `/bin/bash`, else `/bin/sh`.
- macOS starts a login shell (`-l`).
- Closing a session kills the process group and descendants with a pid-reuse guard.
- `pkill -s` does not exist on macOS, so session kill uses a `ps` snapshot (`session_kill`).

## Single instance and signals

- `lumen serve` holds an exclusive advisory lock on `<data dir>/serve.lock` for its lifetime. A second daemon exits with an error.
- `lumen companion` has no extra lock; the port bind guards it.
- The desktop app holds an advisory OS lock on `desktop.lock` for its lifetime. A later launch with targets queues them in `cli-queue.json` and exits; a later bare launch exits. Concurrent session writers still take `sessions.lock` and merge sessions on save.
- No signal handler (`unsafe` forbidden, no signal crate). SIGINT/SIGTERM terminate immediately and can lose the last change in the 400 ms debounce window; atomic replace never tears the store. Normal exit flushes on `Drop`.

## Crash-safe writes

`lumen_core::fsutil` is the single path for durable user data.

- Unique sibling temp file → `sync_all` → rename over target → directory fsync.
- Keeps replaced file permission bits; removes the temp file on failure.
- `write_private`/`write_private_with` create 0600 from the first byte.
- `ensure_private_dir` makes the data directory 0700.
- Deliberately non-atomic: OS temp patches and path lists, font scan cache, `--tree` output.

## Cross-target type-check

From macOS:

```sh
cargo check --offline --workspace --all-targets --target x86_64-pc-windows-msvc
cargo check --offline --workspace --all-targets --target x86_64-unknown-linux-gnu
cargo check --offline --workspace --all-targets --target aarch64-unknown-linux-gnu
```

- Install `rust-std` for each target in the toolchain sysroot (unpack `rust-std-<ver>-<target>.tar.xz` from static.rust-lang.org into `lib/rustlib/<target>`).
- `check` still runs C build scripts (`aws-lc-sys` via russh, `openssl-sys` via ureq/native-tls on Linux). Without a cross C toolchain, point `CC_<target>`/`AR_<target>` at no-op wrappers (touch the output, pass `-E` through to clang), put a no-op `nasm` on `PATH` for Windows, and set `<TARGET>_OPENSSL_DIR` to any OpenSSL 3 prefix. This proves type-checking only, not linking.
- Real Linux builds need `libssl-dev` and `pkg-config`. Windows uses SChannel.
- The CI Linux package set (`libx11-dev`, `libxkbcommon-dev`, `libwayland-dev`, `libxcb1-dev`, `libasound2-dev`, `libssl-dev`, `pkg-config`) compiles and runs headless tests only; it is not verified in a local desktop session.

## Unverified list

- Windows and Linux interactive window, decorations, controls, input, GPU, IME, trash, and process-tree kill.
- Actual Linux `gsettings` and Windows `reg.exe` output on real desktops; the parsers are covered by unit tests and the probes stay off the UI thread.
- Linux AppImage execution and desktop file installation; Windows zip extraction and running `lumen.exe`.
- Release workflow execution on GitHub runners until the first tag push.
- macOS fullscreen, snap, Dock/Cmd+Q, VoiceOver, real-device PWA, and real TLS proxy.
- Root fix for winit first-key handling; currently covered by a repair layer.
