# Packaging

## macOS

`scripts/package_macos.sh` builds the release binary, assembles `Lumen.app`, generates the icon, signs, and creates a DMG.

| Step | Details |
| --- | --- |
| Build | `cargo build --release --locked -p lumen` |
| Bundle path | `target/release/bundle/osx/Lumen.app` |
| Executable | `Contents/MacOS/lumen` |
| Icon | Ten sizes rendered from `assets/lumen-app-icon-1024.png` with `sips`, then `iconutil` into `Contents/Resources/Lumen.icns` |
| Info.plist | Bundle ID `com.lumen.lumen`, `CFBundleShortVersionString` = workspace version, `CFBundleVersion` = `BUILD_NUMBER` or numeric version, `LSMinimumSystemVersion` 11.0, `NSHighResolutionCapable`, `CFBundleDocumentTypes` (folders, data, source code, text, Markdown), `CFBundleURLTypes` scheme `lumen` |
| Validation | `plutil -lint` when available |
| Signing | ad-hoc by default: `codesign --force --deep --sign "-" --timestamp=none`, then `--verify --deep --strict`. A non-`-` `CODESIGN_IDENTITY` signs with `--options runtime --timestamp` (hardened runtime plus secure timestamp) so the bundle can be notarized |
| DMG | `hdiutil create -format UDZO` into `Lumen-<version>.dmg` |

| Environment variable | Effect |
| --- | --- |
| `OFFLINE=1` | Add `--offline` to cargo |
| `REPRODUCIBLE=0` | Disable the default `CARGO_INCREMENTAL=0`, `ZERO_AR_DATE=1`, and `--remap-path-prefix` |
| `SKIP_BUILD=1`, `BINARY=path` | Bundle an existing binary |
| `CODESIGN_IDENTITY` | Signing identity (default `-`); a Developer ID identity signs with hardened runtime and a secure timestamp |
| `SKIP_CODESIGN=1` | Skip signing |
| `SKIP_DMG=1` | Skip DMG creation |
| `BUILD_NUMBER` | Explicit `CFBundleVersion` (dotted numbers) |
| `UNIVERSAL=1` | Build `aarch64-apple-darwin` and `x86_64-apple-darwin` and merge them with `lipo` into `target/universal-apple-darwin/release/lumen` |
| `BUNDLE_DIR` | Output directory override |

- Without a Developer ID identity the signature is ad-hoc and not notarized. First launch needs right-click Open or Gatekeeper approval.
- The DMG container embeds timestamps, so it is not bit-for-bit reproducible even when the binary is.
- `sips`, `iconutil`, and `hdiutil` are macOS-only.

### Signing and notarization in CI

The release workflow signs with a Developer ID, notarizes, and staples only when all required repository secrets are present. Without them the build stays ad-hoc signed and skips notarization, so forks and dry runs need no secrets.

| Secret | Purpose |
| --- | --- |
| `APPLE_CERTIFICATE_P12` | Base64-encoded Developer ID Application certificate (`.p12`) |
| `APPLE_CERTIFICATE_PASSWORD` | Password used when exporting the `.p12` |
| `APPLE_SIGNING_IDENTITY` | Identity name shown by `security find-identity -v -p codesigning` |
| `APPLE_ID` | Apple ID email for notarization |
| `APPLE_APP_PASSWORD` | App-specific password from appleid.apple.com |
| `APPLE_TEAM_ID` | Ten-character Apple Developer Team ID |

Steps when the secrets exist:

1. Decode the certificate into `$RUNNER_TEMP`, create a temporary keychain, import the certificate for `codesign` and `security`, and add the keychain to the user search list.
2. Run `UNIVERSAL=1 CODESIGN_IDENTITY="$APPLE_SIGNING_IDENTITY" scripts/package_macos.sh` (hardened runtime, secure timestamp).
3. Zip `Lumen.app`, run `xcrun notarytool submit <zip> --wait`, run `xcrun stapler staple Lumen.app`, and re-zip the stapled app.
4. Create the DMG from the stapled app, sign the DMG with the same identity, submit it with `notarytool --wait`, and staple the DMG.

## Linux

`scripts/package_linux.sh` builds the release binary and an AppDir skeleton, creates a tar.gz archive and a standalone desktop entry, then creates an AppImage when the tool is available.

| Step | Details |
| --- | --- |
| Build | `cargo build --release --locked -p lumen` |
| AppDir path | `target/release/bundle/linux/Lumen.AppDir/` |
| Layout | `AppRun`, `usr/bin/lumen`, `lumen.desktop` at the root and in `usr/share/applications/`, `lumen.png` at the root and in `usr/share/icons/hicolor/512x512/apps/`, `usr/share/lumen/version.txt` |
| Archive | `Lumen-<arch>-<version>.tar.gz` containing `Lumen.AppDir/` |
| Desktop file | `Lumen-<arch>-<version>.desktop` (same file as inside the AppDir) |
| Icon source | `assets/lumen-app-icon-512.png` |
| Entry contents | `Exec=lumen %F`, `Icon=lumen`, `Categories=Development;IDE;TextEditor;`, `MimeType=inode/directory;text/plain;text/markdown;application/json;x-scheme-handler/lumen;`, `StartupWMClass=Lumen`, `X-AppVersion=<version>` |
| AppRun | No shell interpolation: `exec "$HERE/usr/bin/lumen" "$@"` |
| Debian package | `Lumen-<arch>-<version>.deb` built with `dpkg-deb --root-owner-group`; installs `usr/bin/lumen`, the desktop entry, the hicolor icon, and `usr/share/lumen/version.txt`; `postinst` refreshes the desktop and icon caches when those tools exist |
| AppImage | `appimagetool --no-appstream` into `Lumen-<arch>-<version>.AppImage` |

| Environment variable | Effect |
| --- | --- |
| `OFFLINE=1` | Add `--offline` |
| `REPRODUCIBLE=0` | Disable reproducible-build flags |
| `SKIP_BUILD=1`, `BINARY=path` | Use an existing binary |
| `APPIMAGE_TOOL` | appimagetool path (default: search `PATH`) |
| `APPIMAGE_EXTRACT_AND_RUN=1` | Run an appimagetool AppImage without FUSE (`--appimage-extract-and-run`) |
| `SKIP_APPIMAGE=1` | Stop after the AppDir, tar.gz, desktop entry and deb |
| `SKIP_DEB=1` | Skip the `.deb` even when `dpkg-deb` is available |
| `ARCH` | Architecture in archive, deb, and AppImage names (default `uname -m`) |
| `BUNDLE_DIR` | Output directory override |

Without `appimagetool`, the script stops after the AppDir, tar.gz, desktop entry, and deb and prints guidance. Without `dpkg-deb`, it prints that the deb was skipped. The release workflow downloads appimagetool 1.9.1, verifies its SHA-256, and passes `APPIMAGE_EXTRACT_AND_RUN=1` so `libfuse2` is not required. The CI workflow checks the release archive binary with `--version`, checks the deb metadata and file list with `dpkg-deb`, and checks that the AppImage exists. The Linux package has not been verified on an interactive desktop session.

## Opening paths and URLs

`lumen <path>` opens a workspace folder or a file; `lumen "lumen://open?path=%2Fpath%2Ffile.rs&line=12"` opens a file and reveals a 1-based line. Paths are percent-decoded and may be absolute, relative to the launch directory, start with `~`, or use a `file://` URL inside `path`. The `line` parameter must be 1 or greater. Malformed URLs exit with code 2; a missing path exits with code 1.

### Desktop instance lock and forwarding

- Every interactive desktop run takes an advisory OS file lock on `<data dir>/desktop.lock` (created 0600 on Unix). The lock is released when the process exits.
- When the lock is held by another Lumen window, a later launch with targets writes them to the existing `cli-queue.json` under `cli-queue.lock` and exits with code 0. The running window drains the queue on its external poll (750 ms) and opens the folder or file. A later launch with no targets exits without opening a second window.
- When no window runs, the launching process takes the lock, queues its own targets before the first frame and opens them in the new window.
- A folder target becomes `OpenWorkspace`. A file target resolves a workspace containing it (nearest ancestor with `.git`, `.lumen`, or `Cargo.toml`, else the file's parent), queues `OpenWorkspace` for that root, then queues `OpenFile` with the workspace-relative path and `#L<line>` when a line was given. The existing `lumen file open` path stays confined to its workspace; the CLI refuses files it cannot place under a workspace root.
- Headless runs (`--snap`, `--tree`, `--script`, `--a11y`, `--help`) never take the desktop lock.

### macOS (Finder Open With and URL scheme)

- `Info.plist` declares `CFBundleDocumentTypes` with role `Editor` and rank `Alternate` for `public.folder`, `public.data`, `public.source-code`, `public.plain-text`, `public.text`, and `net.daringfireball.markdown`, plus `CFBundleURLTypes` for scheme `lumen` (`CFBundleTypeRole` `Viewer`).
- Finder and LaunchServices pass files and URLs to the app as process arguments on launch. `winit 0.30` does not deliver them through an event, so the app reads them from `std::env::args` in `apps/lumen/src/main.rs` after CLI subcommand dispatch. `open -a Lumen.app /path/to/file.rs` and `open 'lumen://open?path=%2Fpath%2Ffile.rs&line=12'` both reach the parser.
- When Lumen is already running, Finder may launch a second process briefly or the URL open reaches the first instance through LaunchServices argument delivery. If a second process starts while the window lock is held, it forwards the target through `cli-queue.json` as above; the running window opens it. This is the only cross-process path used for an already running app.
- The default `lumen` scheme handler is registered by bundle installation; no notarization or Developer ID is required for local ad-hoc bundles.

### Linux desktop entry

- `lumen.desktop` is installed at the AppDir root and `usr/share/applications/`. `Exec=lumen %F` passes each selected file or folder as a separate argument.
- `MimeType` lists `inode/directory`, `text/plain`, `text/markdown`, `application/json`, and `x-scheme-handler/lumen`.
- After installing the desktop file into a user or system applications directory, refresh the desktop database (for a user install: `update-desktop-database ~/.local/share/applications`) so file managers and `xdg-open` pick up the associations. `xdg-open path/to/file` or `xdg-open 'lumen://open?path=...'` starts Lumen with the target argument; a second start forwards through `cli-queue.json` when a window already runs.
- `Exec` uses `%F`; URL scheme opens deliver the URL as a single argument, which the same parser accepts.

### Windows

`scripts/package_windows.sh` (run from Git Bash on Windows) builds the release binary and stages `target/release/bundle/windows/Lumen/` with `lumen.exe`, `lumen.png` and `version.txt`. `OFFLINE=1` adds `--offline`; `SKIP_BUILD=1` with `BINARY=path` stages an existing executable; `BUNDLE_DIR` overrides the output directory. The release workflow packs the staged directory into `Lumen-<version>-windows-x86_64.zip` and verifies that the archive contains `lumen.exe` and `version.txt` and that `lumen.exe --version` runs.

Windows Authenticode signing is optional. When `WINDOWS_CERTIFICATE_PFX` (base64-encoded `.pfx`) and `WINDOWS_CERTIFICATE_PASSWORD` are set, the workflow signs the staged `lumen.exe` with the Windows SDK `signtool.exe` before zipping. Without the secrets the archive stays unsigned.

Installer and package-manager notes:

- **MSI (WiX v4):** install the tool on the runner with `dotnet tool install --global wix --version 4.0.5`, then `wix extension add WixToolset.UI.wixext/4.0.5` and `wix build -arch x64 -ext WixToolset.UI.wixext -out Lumen-<version>-x64.msi Lumen.wxs`. A `.wxs` source lists `lumen.exe`, the icon, and the `Lumen.Document` file association and `lumen` URL protocol registry keys; the MSI is not built by the current workflow.
- **NSIS:** an alternative single-file installer can wrap the staged directory with `makensis`. Keep the per-user install path under `%LOCALAPPDATA%\Programs\Lumen` so no elevation is required.
- **`winget`:** after a tagged release, create a manifest with `wingetcreate new <release-url>` or `wingetcreate update Neo1228.Lumen --version <version> --urls <zip-url> --submit`. The manifest needs `InstallerType: zip`, `NestedInstallerType: portable`, and `NestedInstallerFiles` pointing at `lumen.exe`. Submission opens a pull request in the `microsoft/winget-pkgs` repository; secrets are not stored in this repository.

For manual installation or an installer wrapper:

- Register the executable on `PATH` or create a shortcut; `lumen.exe <path>` and `lumen.exe "lumen://open?path=...&line=N"` use the same argument parser and the same `desktop.lock` / `cli-queue.json` forwarding under `%APPDATA%\lumen\lumen`.
- Optional file associations: under `HKCU\Software\Classes`, a ProgID such as `Lumen.Document` with `shell\open\command` default `"C:\Program Files\Lumen\lumen.exe" "%1"`, and `HKCU\Software\Classes\.rs` (or other extensions) with default `Lumen.Document`. Use the OpenWithProgids list to avoid replacing existing editors.
- URL protocol: a packaged Windows desktop launch registers `lumen://` for the current user itself (`lumen-platform::url_scheme`: it queries `HKCU\Software\Classes\lumen\shell\open\command` and writes the keys below only when they point elsewhere; development builds never register). Manual equivalent: `HKCU\Software\Classes\lumen` with default `"URL:Lumen Protocol"`, `URL Protocol` empty value, `DefaultIcon`, and `shell\open\command` default `"C:\Program Files\Lumen\lumen.exe" "%1"`. `"lumen.exe" "%1"` receives the full `lumen://open?...` URL as one argument.

## Version stamping

- All three scripts read `[workspace.package].version` from the root `Cargo.toml`.
- Format: 2–4 dotted numeric parts with an optional `-` or `+` suffix.
- Bump the workspace version before a release. The binary version comes from `CARGO_PKG_VERSION`.
- The same version fills `CFBundleShortVersionString`, `CFBundleVersion`, `version.txt`, desktop `X-AppVersion`, the Linux archive and desktop file names, and the Windows zip name.

## Release workflow

`.github/workflows/release.yml` runs on `v*` tag pushes and on manual `workflow_dispatch` with a `dry_run` boolean input (default `true`):

| Platform | Runner | Outputs |
| --- | --- | --- |
| macOS | `macos-latest` | `Lumen-<version>-macos-universal.app.zip` (zipped `Lumen.app` via `ditto`) and `Lumen-<version>-macos-universal.dmg`; Developer ID signed and notarized when Apple secrets are set |
| Linux | `ubuntu-latest` | `Lumen-<arch>-<version>.tar.gz`, `Lumen-<arch>-<version>.desktop`, `Lumen-<arch>-<version>.deb`, and `Lumen-<arch>-<version>.AppImage` |
| Windows | `windows-latest` | `Lumen-<version>-windows-x86_64.zip`; Authenticode signed when Windows signing secrets are set |

Each build job verifies its own artifacts on the native runner before upload: the macOS archive's `Lumen.app/Contents/MacOS/lumen --version` runs and `hdiutil verify` checks the DMG; the Linux archive's `usr/bin/lumen --version` runs and `dpkg-deb` inspects the `.deb`; the Windows archive is expanded and `lumen.exe --version` runs.

The `release` job merges every platform artifact, writes `SHA256SUMS`, signs it to `SHA256SUMS.minisig` with `lumen update sign` when the `LUMEN_UPDATE_KEY` secret holds the private key made by `lumen update keygen`, uploads `lumen-release-artifacts`, and attaches the artifacts, checksums and signature to the GitHub release for a tag push. A manual run with `dry_run=true` stops before the publish step; a manual run with `dry_run=false` on a tag ref can publish. The keygen, embedding and verification steps are in the [updates guide](../guide/updates.md#embedding-a-release-signing-key).

### Linux documentation scene CI

`.github/workflows/ci.yml` has a `linux-doc-scenes` job that builds Lumen, selects Mesa lavapipe (`lvp_icd*.json`) as the Vulkan adapter, captures the nine documentation scenes (home, chat, approval-diff, editor-tabs, terminal, settings, stats, board, browser-live) under `xvfb-run` via `scripts/screenshots.sh`, and compares the normalized `--tree` hashes of those nine scenes with the Linux baseline in `tests/pixel-gate-linux-structure-baseline.txt` using the same fixed workspace and normalisation rules as `scripts/regression_gate.sh`. Linux uses different window chrome and font fallback than macOS, so the Linux tree hashes have their own baseline. PNGs and the baseline inputs are uploaded as the `linux-doc-scenes` artifact; hash mismatches fail the job and upload the rendered tree files. Run the workflow manually with `record_linux_scenes=true` after a UI change to upload a fresh `dist/linux-structure-baseline.txt` and copy its nine lines into the baseline file.

## Reproducible builds

- `CARGO_INCREMENTAL=0`, `ZERO_AR_DATE=1`, `--remap-path-prefix` for the checkout and Cargo home.
- `--locked` pins dependency revisions.
- `[profile.release]`: `lto = "thin"`, `codegen-units = 1`, no strip.

## Not implemented

- No Windows MSI or NSIS installer is built by the workflow; MSI, NSIS, and `winget` steps are documented above for a follow-up.
- No automatic `winget` manifest submission.
- No macOS notarization or Developer ID signing is exercised without repository secrets; the workflow keeps ad-hoc signing as the fallback.
- No Linux desktop integration script beyond the `.deb` `postinst` hooks; desktop-file install and database refresh are manual steps for the archive and AppImage paths.
