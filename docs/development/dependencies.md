# Third-party dependencies

Every direct third-party dependency of the workspace crates (`[workspace.dependencies]` in the root `Cargo.toml`, plus the two direct entries in `crates/lumen-companion/Cargo.toml`) with the reason it is there. Transitive crates are covered by `cargo deny check` (licences, advisories, duplicates) and pinned in `Cargo.lock`. A new dependency needs an MIT, Apache-2.0, BSD or ISC-style licence, a clean `cargo deny check` and `cargo machete`, no build-script network access, and a row here. `unsafe` stays forbidden in Lumen's own crates; unsafe inside a vetted dependency is accepted only when no safe alternative exists, and is called out below.

| Crate | Licence | Why |
|---|---|---|
| `winit` | Apache-2.0 | Window and event loop. Its macOS backend contains the AppKit `unsafe`, including the private `CGSSetWindowBackgroundBlurRadius` call behind `Window::set_blur` (0.30) used for window translucency. Its Windows backend wraps `DwmSetWindowAttribute` (`WindowExtWindows::set_system_backdrop`, Mica) and its Wayland backend binds KDE's blur manager behind the same `set_blur`, so those two systems need no extra crate. |
| `wgpu`, `pollster` | MIT OR Apache-2.0 | GPU renderer and its blocking device setup. |
| `glyphon` (git, pinned rev) | MIT OR Apache-2.0 | Text rendering over `cosmic-text`; the pinned commit upgrades it to wgpu 31. |
| `bytemuck`, `tiny-skia`, `png`, `roxmltree` | MIT OR Apache-2.0 (png: MIT OR Apache-2.0) | Instance buffers, SVG icon rasterisation, PNG encode/decode, SVG parsing. |
| `accesskit`, `accesskit_winit` | MIT OR Apache-2.0 | Screen-reader tree and platform adapters: `accesskit_winit` (Apache-2.0) selects `accesskit_macos` (NSAccessibility), `accesskit_windows` (UI Automation) and, with the `accesskit_unix` feature on Linux/BSD, `accesskit_unix` (AT-SPI over `zbus`, `async-io`). No Lumen `unsafe`; the adapters contain the platform FFI (a subclass of winit's `NSView`, COM objects), which is why a hand-written `NSAccessibility` bridge over `objc2` was rejected: it would need `unsafe` in Lumen's own crates, cover one platform, and re-implement the text-range model. See the round 26 accessibility research note. |
| **`x11rb`** (Linux/BSD only, `default-features = false`) | MIT OR Apache-2.0 | Sets `_KDE_NET_WM_BLUR_BEHIND_REGION` on the X11 window and reads `_NET_SUPPORTED` for window translucency, over its pure-Rust `RustConnection` (the crate forbids `unsafe` unless `allow-unsafe-code` is on, which winit enables for itself). No new crate in the lock: winit already pulls it. |
| **`wayland-client`** (Linux/BSD only) | MIT | Reads the compositor's globals on a separate connection to tell KDE blur, the standard `ext-background-effect-v1` and none apart, so Settings can say why translucency is unavailable. Safe API only; no new crate in the lock (winit pulls it). |
| **`muda`** (macOS only, `default-features = false`) | Apache-2.0 OR MIT | The native macOS menu bar (`NSMenu`): item target class, key-equivalent mapping, Window/Help menu registration and in-place updates. New transitive crates in the lock: `keyboard-types` and `crossbeam-channel` (both MIT OR Apache-2.0); it also uses crates already present through winit/wgpu (`objc2` 0.6, `objc2-app-kit`, `objc2-foundation`, `objc2-core-foundation`, `block2`, `png`, `dpi`, `thiserror`, `windows-sys`) and bumps `objc2-ui-kit` 0.2.2 to 0.3.2. No GTK on Linux because the feature is off and the dependency is `cfg(target_os = "macos")`. Its `unsafe` (the `define_class!` menu item target and `msg_send!` calls) stays inside the crate. Alternatives (hand-written `objc2-app-kit`, `cacao`, winit's default menu) are compared in the round 26 research note. |
| `arboard` | MIT OR Apache-2.0 | Text clipboard only (`default-features = false`). |
| `portable-pty`, `alacritty_terminal` | MIT / Apache-2.0 | PTY spawning and the terminal emulation core. |
| `ureq` (native-tls), `russh`, `tokio` | MIT OR Apache-2.0 | HTTP for providers and forges, the SSH server, async runtime for the remote and companion services. |
| `serde`, `serde_json`, `thiserror`, `sha2`, `rand` | MIT OR Apache-2.0 | Serialisation, typed errors, content hashes, randomness. |
| `unicode-width`, `unicode-segmentation` | MIT OR Apache-2.0 | Cell widths and grapheme clusters. |
| `keepawake` | MIT | Keep-awake assertions. |
| **`rustls`** (=0.23.46, `default-features = false`, features `std`, `ring`, `tls12`, `logging`; direct in `lumen-companion`) | Apache-2.0 OR ISC OR MIT | Built-in local HTTPS for `lumen-companion` network binds; picks the `ring` provider so no aws-lc-sys/cmake build is needed. |
| **`rcgen`** (=0.14.12, `default-features = false`, features `crypto`, `pem`, `ring`; direct in `lumen-companion`) | MIT OR Apache-2.0 | Signs the local companion CA and ECDSA leaf with the `ring` backend and emits PEM. |

The two rows above add these crates to `Cargo.lock` beyond the direct entries: `ring` 0.17 (Apache-2.0 AND ISC; contains audited assembly, no `unsafe` in Lumen crates), `rustls-webpki` and `untrusted` (both ISC), `pem` and `nom` (both MIT), `minimal-lexical` (MIT OR Apache-2.0), and `asn1-rs`, `asn1-rs-derive`, `asn1-rs-impl`, `der-parser`, `oid-registry`, `rusticata-macros`, `x509-parser` and `yasna` (all MIT OR Apache-2.0). Compared with HEAD, `Cargo.lock` gains only these two dependency edges in `lumen-framework` (`wayland-client` and `x11rb`); no package entry is added. Compared with Tailscale/Caddy/mkcert in the round 26 research note.

## Platform services (`lumen-platform`)

| Crate | Licence | Why |
|---|---|---|
| `ed25519-dalek` | BSD-3-Clause | Verifies (and, for `lumen update sign`, creates) Ed25519 release signatures. Already in the lock through `russh`; the default `zeroize` and `fast` features are used. No new package entry. |
| `blake2` | MIT OR Apache-2.0 | BLAKE2b-512 prehash of the minisign `ED` signature scheme, so releases signed with stock `minisign` verify. Already in the lock through `russh`. |
| `flate2` | MIT OR Apache-2.0 | Gunzip for `.tar.gz` update payloads and raw deflate for `.zip` entries, read by our own bounded tar and zip readers (path traversal, link escape, size and entry caps). Already in the lock through `ureq`. |

`sha2`, `rand`, `ureq` and `thiserror` are shared workspace dependencies. No new package was added to `Cargo.lock`; only dependency edges to `lumen-platform`.
