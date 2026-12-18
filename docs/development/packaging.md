# Packaging

## macOS

`scripts/package_macos.sh` builds the release binary, assembles `Lumen.app`, generates the icon, signs, and creates a DMG.

| Step | Details |
| --- | --- |
| Build | `cargo build --release --locked -p lumen` |
| Bundle path | `target/release/bundle/osx/Lumen.app` |
| Executable | `Contents/MacOS/lumen` |
| Icon | Ten sizes rendered from `assets/lumen-app-icon-1024.png` with `sips`, then `iconutil` into `Contents/Resources/Lumen.icns` |
| Info.plist | Bundle ID `com.lumen.lumen`, `CFBundleShortVersionString` = workspace version, `CFBundleVersion` = `BUILD_NUMBER` or numeric version, `LSMinimumSystemVersion` 11.0, `NSHighResolutionCapable` |
| Validation | `plutil -lint` when available |
| Signing | ad-hoc by default: `codesign --force --deep --sign "-" --timestamp=none`, then `--verify --deep --strict` |
| DMG | `hdiutil create -format UDZO` into `Lumen-<version>.dmg` |

| Environment variable | Effect |
| --- | --- |
| `OFFLINE=1` | Add `--offline` to cargo |
| `REPRODUCIBLE=0` | Disable the default `CARGO_INCREMENTAL=0`, `ZERO_AR_DATE=1`, and `--remap-path-prefix` |
| `SKIP_BUILD=1`, `BINARY=path` | Bundle an existing binary |
| `CODESIGN_IDENTITY` | Signing identity (default `-`) |
| `SKIP_CODESIGN=1` | Skip signing |
| `SKIP_DMG=1` | Skip DMG creation |
| `BUILD_NUMBER` | Explicit `CFBundleVersion` (dotted numbers) |
| `BUNDLE_DIR` | Output directory override |

- The signature is ad-hoc and not notarized. First launch needs right-click Open or Gatekeeper approval.
- The DMG container embeds timestamps, so it is not bit-for-bit reproducible even when the binary is.
- `sips`, `iconutil`, and `hdiutil` are macOS-only.

## Linux

`scripts/package_linux.sh` builds the release binary and an AppDir skeleton, then creates an AppImage when the tool is available.

| Step | Details |
| --- | --- |
| Build | `cargo build --release --locked -p lumen` |
| AppDir path | `target/release/bundle/linux/Lumen.AppDir/` |
| Layout | `AppRun`, `usr/bin/lumen`, `lumen.desktop` at the root and in `usr/share/applications/`, `lumen.png` at the root and in `usr/share/icons/hicolor/512x512/apps/`, `usr/share/lumen/version.txt` |
| Icon source | `assets/lumen-app-icon-512.png` |
| Desktop entry | `Exec=lumen`, `Icon=lumen`, `Categories=Development;IDE;TextEditor;`, `StartupWMClass=Lumen`, `X-AppVersion=<version>` |
| AppRun | No shell interpolation: `exec "$HERE/usr/bin/lumen" "$@"` |
| AppImage | `appimagetool --no-appstream` into `Lumen-<arch>-<version>.AppImage` |

| Environment variable | Effect |
| --- | --- |
| `OFFLINE=1` | Add `--offline` |
| `REPRODUCIBLE=0` | Disable reproducible-build flags |
| `SKIP_BUILD=1`, `BINARY=path` | Use an existing binary |
| `APPIMAGE_TOOL` | appimagetool path (default: search `PATH`) |
| `SKIP_APPIMAGE=1` | Stop after the AppDir skeleton |
| `ARCH` | Architecture in the AppImage name (default `uname -m`) |
| `BUNDLE_DIR` | Output directory override |

Without `appimagetool`, the script stops after the AppDir skeleton and prints guidance. The Linux package has not been verified on a desktop session.

## Version stamping

- Both scripts read `[workspace.package].version` from the root `Cargo.toml`.
- Format: 2–4 dotted numeric parts with an optional `-` or `+` suffix.
- Bump the workspace version before a release. The binary version comes from `CARGO_PKG_VERSION`.
- The same version fills `CFBundleShortVersionString`, `CFBundleVersion`, `version.txt`, and desktop `X-AppVersion`.

## Reproducible builds

- `CARGO_INCREMENTAL=0`, `ZERO_AR_DATE=1`, `--remap-path-prefix` for the checkout and Cargo home.
- `--locked` pins dependency revisions.
- `[profile.release]`: `lto = "thin"`, `codegen-units = 1`, no strip.

## Not implemented

- No Windows packaging script.
- No macOS notarization, Developer ID signing, or separate release pipeline.
- No Linux desktop integration script (desktop-file install, icon cache refresh).
