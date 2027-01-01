# Packaging

## App icons

`scripts/app_icons.py` writes every icon file from the four paths of `assets/lumen-logo.svg`:
the system icons in `assets/app-icon/`, the small cut `assets/lumen-mark-small.svg` and the phone
page's icons in `crates/lumen-companion/assets/`. The script needs only Python's standard library.
`scripts/ci/app_icons_test.py` fails when a committed file differs from its output.

- The icon is a `#17171a` tile with an `#e6e6e6` mark. The margin is 100 of 1024 and the corner
  radius 185. The mark is 60 percent of the tile. Phone icons are full-bleed squares.
- Windows and the Linux sizes up to 48 px drop the margin. Up to 24 px the mark takes 75 percent.
- Under 24 px the mark is the small cut: each of the four channels is widened to 1.25 px at the
  target size by clipping the two petals beside it. Nothing else changes.

## macOS

`scripts/package_macos.sh` builds the release binary, assembles `Lumen.app`, generates the icon, signs, and creates a DMG.

| Step | Details |
| --- | --- |
| Build | `cargo build --release --locked -p lumen` |
| Bundle path | `target/release/bundle/osx/Lumen.app` |
| Executable | `Contents/MacOS/lumen` |
| Icon | `assets/app-icon/lumen.icns` (16 to 512 px at 1x and 2x), copied to `Contents/Resources/Lumen.icns` |
| Info.plist | Bundle ID `com.lumen.lumen`, `CFBundleShortVersionString` = workspace version, `CFBundleVersion` = `BUILD_NUMBER` or numeric version, `LSMinimumSystemVersion` 13.4, `NSHighResolutionCapable`, `NSMicrophoneUsageDescription`, `CFBundleDocumentTypes` for Markdown/tabular documents (`.md`, `.markdown`, `.mdx`, `.csv`, `.tsv`; Markdown/CSV/TSV UTI), `CFBundleURLTypes` scheme `lumen` |
| Validation | `plutil -lint` when available |
| Signing | ad-hoc by default: `codesign --force --sign "-" --timestamp=none`, then `codesign --verify --strict`. A non-`-` `CODESIGN_IDENTITY` signs with `--options runtime --timestamp` (hardened runtime plus secure timestamp) and minimal entitlements (app-sandbox false, network client/server, audio input for dictation; no JIT or unsigned-executable-memory entitlements for this native app); the entitlements plist is linted and duplicate keys are rejected |
| DMG | `hdiutil create -format ULFO` from a stage holding `Lumen.app` and an `/Applications` symlink into `Lumen-<version>.dmg` |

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
| Layout | `AppRun`, `usr/bin/lumen`, `lumen.desktop` at the root and in `usr/share/applications/`, `lumen.png` at the root and in hicolor icon directories (16, 24, 32, 48, 64, 128, 256, 512 px), `usr/share/metainfo/lumen.metainfo.xml`, `usr/share/lumen/version.txt`, `usr/share/doc/lumen/licenses/` |
| Archive | `Lumen-<arch>-<version>.tar.gz` containing `Lumen.AppDir/` |
| Desktop file | `Lumen-<arch>-<version>.desktop` (same file as inside the AppDir) |
| Icon source | `assets/app-icon/`: PNG sizes, `lumen.svg` (scalable), `lumen-symbolic.svg` (symbolic) and `.DirIcon` (256 px) |
| Entry contents | `Exec=lumen %U`, `TryExec=lumen`, `Icon=lumen`, `Categories=Development;IDE;TextEditor;`, `MimeType=inode/directory;text/plain;text/markdown;text/csv;text/tab-separated-values;application/json;x-scheme-handler/lumen;`, `StartupWMClass=Lumen`, `X-AppVersion=<version>` |
| AppRun | No shell interpolation: `exec "$HERE/usr/bin/lumen" "$@"` |
| Debian package | `Lumen-<arch>-<version>.deb` built with `dpkg-deb --root-owner-group`; installs `usr/bin/lumen`, the desktop entry, the hicolor icons, AppStream metainfo, `usr/share/lumen/version.txt` and `usr/share/doc/lumen/licenses/`; depends on `libc6, libgcc-s1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libxcb1, libxext6, libxrandr2, libxcursor1, libxi6, libxinerama1, libfontconfig1, libvulkan1, libegl1, libgl1, libasound2t64 | libasound2, ca-certificates`; `postinst` refreshes the desktop and icon caches when those tools exist |
| AppImage | `appimagetool` into `Lumen-<arch>-<version>.AppImage` (embedded AppStream metainfo) |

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

Without `appimagetool`, the script stops after the AppDir, tar.gz, desktop entry, and deb and prints guidance. Without `dpkg-deb`, it prints that the deb was skipped. The release workflow downloads appimagetool 1.9.1, verifies its SHA-256, and passes `APPIMAGE_EXTRACT_AND_RUN=1` so `libfuse2` is not required. The CI workflow checks the release archive binary with `--version`, checks the deb metadata/file list and runtime dependencies with `dpkg-deb`, validates the desktop entry, runs the AppImage with `--appimage-extract-and-run` and `--version`, and verifies the AppImage exists. The Linux package has not been verified on an interactive desktop session.

## Opening paths and URLs

`lumen <path>` opens a workspace folder or a file; `lumen "lumen://open?path=%2Fpath%2Ffile.rs&line=12"` opens a file and reveals a 1-based line. Paths are percent-decoded and may be absolute, relative to the launch directory, start with `~`, or use a `file://` URL inside `path`. The `line` parameter must be 1 or greater. Malformed URLs exit with code 2; a missing path exits with code 1.

### Desktop instance lock and forwarding

- Every interactive desktop run takes an advisory OS file lock on `<data dir>/desktop.lock` (created 0600 on Unix). The lock is released when the process exits.
- When the lock is held by another Lumen window, a later launch with targets writes them to the existing `cli-queue.json` under `cli-queue.lock` and exits with code 0. The running window drains the queue on its external poll (750 ms) and opens the folder or file. A later launch with no targets exits without opening a second window.
- When no window runs, the launching process takes the lock, queues its own targets before the first frame and opens them in the new window.
- A folder target becomes `OpenWorkspace`. A file target resolves a workspace containing it (nearest ancestor with `.git`, `.lumen`, or `Cargo.toml`, else the file's parent), queues `OpenWorkspace` for that root, then queues `OpenFile` with the workspace-relative path and `#L<line>` when a line was given. The existing `lumen file open` path stays confined to its workspace; the CLI refuses files it cannot place under a workspace root.
- Headless runs (`--snap`, `--tree`, `--script`, `--a11y`, `--help`) never take the desktop lock.

### macOS (Finder Open With and URL scheme)

- `Info.plist` declares `CFBundleDocumentTypes` with role `Editor` and rank `Alternate` for Markdown/tabular extensions (`.md`, `.markdown`, `.mdx`, `.csv`, `.tsv`) and UTIs `net.daringfireball.markdown`, CSV and TSV, plus `CFBundleURLTypes` for scheme `lumen` (`CFBundleTypeRole` `Viewer`). `LSMinimumSystemVersion` is 13.4. The OS association path filters documents to those declared types; plain `lumen <path>` opens any file.
- Finder, the Dock and LaunchServices hand files and `lumen://` links to the app as Apple events, at launch and while it runs, not as arguments. `winit 0.30` drops them, so `crates/framework/src/window/os_open.rs` receives them through `fmv-macos-events` (a safe wrapper, pinned exactly) and `apps/lumen/src/main.rs` parses them like launch arguments. The same handler receives the Dock's and logout's quit request and closes the window the normal way.
- Command-line paths and URLs (`lumen <path>`, `lumen "lumen://..."`) still arrive as arguments. If a second process starts while the window lock is held, it forwards the target through `cli-queue.json` as above; the running window opens it.
- The default `lumen` scheme handler is registered by bundle installation; no notarization or Developer ID is required for local ad-hoc bundles.

### Linux desktop entry

- `lumen.desktop` is installed at the AppDir root and `usr/share/applications/`. `Exec=lumen %U` passes each selected file or folder as a separate argument.
- `MimeType` lists `inode/directory`, `text/plain`, `text/markdown`, `text/csv`, `text/tab-separated-values`, `application/json`, and `x-scheme-handler/lumen`.
- After installing the desktop file into a user or system applications directory, refresh the desktop database (for a user install: `update-desktop-database ~/.local/share/applications`) so file managers and `xdg-open` pick up the associations. `xdg-open path/to/file` or `xdg-open 'lumen://open?path=...'` starts Lumen with the target argument; a second start forwards through `cli-queue.json` when a window already runs.
- `Exec` uses `%U`; URL scheme opens and file/folder opens both arrive as positional arguments the same parser accepts.

### Windows

`scripts/package_windows.sh` (run from Git Bash on Windows) builds the release binary and stages `target/release/bundle/windows/Lumen/` with `lumen.exe` (embedded icon and version resource via `apps/lumen/build.rs` and `assets/app-icon/lumen.ico` when `rc.exe` is available), `lumen.png`, `version.txt`, `lumen.cmd`, `register-associations.ps1`, `unregister-associations.ps1` and `licenses/` (project and bundled-font licenses). `OFFLINE=1` adds `--offline`; `SKIP_BUILD=1` with `BINARY=path` stages an existing executable; `BUNDLE_DIR` overrides the output directory. The release workflow packs the staged directory into `Lumen-<version>-windows-x86_64.zip` and verifies that the archive contains `lumen.exe` and `version.txt` and that `lumen.exe --version` runs.

Windows Authenticode signing is optional. When `WINDOWS_CERTIFICATE_PFX` (base64-encoded `.pfx`) and `WINDOWS_CERTIFICATE_PASSWORD` are set, the workflow signs the staged `lumen.exe` with the Windows SDK `signtool.exe` before zipping. Without the secrets the archive stays unsigned.

Installer and package-manager notes:

- **MSI (WiX v4):** install the tool on the runner with `dotnet tool install --global wix --version 4.0.5`, then `wix extension add WixToolset.UI.wixext/4.0.5` and `wix build -arch x64 -ext WixToolset.UI.wixext -out Lumen-<version>-x64.msi Lumen.wxs`. A `.wxs` source lists `lumen.exe`, the icon, and the `Lumen.Document` file association and `lumen` URL protocol registry keys; the MSI is not built by the current workflow.
- **NSIS:** an alternative single-file installer can wrap the staged directory with `makensis`. Keep the per-user install path under `%LOCALAPPDATA%\Programs\Lumen` so no elevation is required.
- **`winget`:** the release workflow writes the manifests; see [Package managers](#package-managers).

For manual installation or an installer wrapper:

- Register the executable on `PATH` or create a shortcut; `lumen.exe <path>` and `lumen.exe "lumen://open?path=...&line=N"` use the same argument parser and the same `desktop.lock` / `cli-queue.json` forwarding under `%APPDATA%\lumen\lumen`.
- Optional file associations: under `HKCU\Software\Classes`, a ProgID such as `Lumen.Document` with `shell\open\command` default `"C:\Program Files\Lumen\lumen.exe" "%1"`, and `HKCU\Software\Classes\.rs` (or other extensions) with default `Lumen.Document`. Use the OpenWithProgids list to avoid replacing existing editors.
- URL protocol: a packaged Windows desktop launch registers `lumen://` for the current user itself (`lumen-platform::url_scheme`: it queries `HKCU\Software\Classes\lumen\shell\open\command` and writes the keys below only when they point elsewhere; development builds never register). Manual equivalent: `HKCU\Software\Classes\lumen` with default `"URL:Lumen Protocol"`, `URL Protocol` empty value, `DefaultIcon`, and `shell\open\command` default `"C:\Program Files\Lumen\lumen.exe" "%1"`. `"lumen.exe" "%1"` receives the full `lumen://open?...` URL as one argument.

## Package managers

The `release` job runs `packaging/generate_manifests.sh` after the checksums and attaches four files to the release:

| File | For |
| --- | --- |
| `neo1228-lumen.rb` | Homebrew cask (installs the universal DMG and links `lumen`) |
| `Neo1228.Lumen.yaml`, `Neo1228.Lumen.installer.yaml`, `Neo1228.Lumen.locale.en-US.yaml` | winget multi-file manifest, schema 1.12.0 (portable `lumen.exe` inside the zip) |

The hashes come from `SHA256SUMS`, so the manifests match the signed release. A pre-release tag (`-beta.N`, `-rc.N`) writes none, because both package managers track stable releases. To try the script locally: `packaging/generate_manifests.sh <artifact-dir> <version> <out-dir>`.

### The manual step

Nothing is submitted automatically: it needs a maintainer account and token. After a tagged release, download the four files and submit them. Do not submit a release built with `allow_unsigned`: Gatekeeper blocks an unsigned macOS app.

**Homebrew.** Copy `neo1228-lumen.rb` to `Casks/neo1228-lumen.rb` in the tap repository `Neo1228/homebrew-lumen` (create it once), then commit and push. Users install with `brew install --cask neo1228/lumen/neo1228-lumen`. The token carries the owner name because `homebrew/cask` already has an unrelated `lumen` cask that also installs a `Lumen.app`; the two declare a conflict.

`homebrew/cask` itself is not open to this project yet. A self-submitted GitHub project needs at least 90 forks, 90 watchers or 225 stars, and a repository less than 30 days old is normally not eligible. Casks there must also pass Gatekeeper.

**winget.** Put the three YAML files alone in one folder on Windows, then run:

```powershell
winget validate --manifest <folder>
winget settings --enable LocalManifestFiles   # once, as administrator
winget install --manifest <folder>            # try it on a clean machine
wingetcreate submit <folder>                  # opens the pull request in microsoft/winget-pkgs
```

`wingetcreate submit` asks you to sign in to GitHub.

### arm64 coverage

| OS | arm64 today | Gap |
| --- | --- | --- |
| macOS | Covered. The DMG and app archives are universal (arm64 and x86_64) | None |
| Linux | Not released. The release matrix has one `ubuntu-latest` (x86_64) job, although `package_linux.sh` accepts `ARCH=aarch64` | An `ubuntu-24.04-arm` job, a pinned aarch64 `appimagetool`, and an update-signer upload limited to one of the two Linux jobs |
| Windows | No native build. The x86_64 zip runs under emulation on Windows 11 on Arm, and the winget manifest lists `x64` only | A `windows-11-arm` job or an `aarch64-pc-windows-msvc` cross build, a `windows-arm64.zip` asset and a second winget installer entry |

GitHub offers `ubuntu-24.04-arm` and `windows-11-arm` hosted runners. No arm64 Linux or Windows job runs in CI either.

## Bundled licenses

Every package includes `LICENSE-APACHE`, `LICENSE-MIT` and the notices for the bundled fonts (`fonts/`), Lucide icons (`icons/`) and provider brand marks (`brand-icons/`) under `licenses/` (macOS app Resources and Windows stage) or `usr/share/doc/lumen/licenses/` (Linux AppDir and deb). `scripts/install_notices.sh` copies them for all three packaging scripts.

`scripts/check_licenses.sh` (part of `scripts/check_docs.sh`) fails when a file under `assets/` has no licence rule, when a notice is missing or incomplete, or when a packaging script does not install the notices. To add an asset, add its notice next to it and a rule in that script.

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

A `preflight` job gates every build: it asserts a `v*` tag equals the `Cargo.toml` workspace version, runs `scripts/check_docs.sh`, `cargo fmt --all --check`, workspace clippy with `-D warnings`, the changelog check, and `cargo nextest run --locked --workspace --no-fail-fast`. A build that publishes (a `v*` tag, pushed or dispatched with `dry_run` off) requires complete macOS signing/notarization secrets and Windows signing secrets unless the manual `allow_unsigned` input is explicitly set; partial/missing secrets fail before building. No job-level environment holds a secret: each signing secret goes only to the step that uses it, and the macOS binary is built before the certificate is imported (`scripts/ci/release_workflow_check.rb`, run by `scripts/retro_guards.sh`, enforces this and the gate). Actions are pinned to commit SHAs. Each build job also writes a CycloneDX SBOM with `cargo-cyclonedx` (`lumen-<platform>.cdx.json`; the macOS one lists the x86_64 graph, which `scripts/ci/sbom_targets_check.sh` keeps a superset of the arm64 one), and the `release` job attests the artifacts' provenance and SBOMs before publishing. Each build job verifies its artifacts (`codesign`/`spctl`/`plutil`/DMG Applications symlink on macOS; desktop entry, deb dependencies and AppImage execution on Linux; Authenticode when signed on Windows). The `release` job merges every platform artifact, writes `SHA256SUMS`, signs it to `SHA256SUMS.minisig` with `lumen update sign` when the `LUMEN_UPDATE_KEY` secret holds the private key made by `lumen update keygen`, writes the Homebrew cask and winget manifests (see [Package managers](#package-managers)), uploads `lumen-release-artifacts`, and attaches the artifacts, checksums, signature and manifests to the GitHub release for a tag push. A manual run with `dry_run=true` stops before the publish step; a manual run with `dry_run=false` on a tag ref can publish. The keygen, embedding and verification steps are in the [updates guide](../guide/updates.md#embedding-a-release-signing-key).


## Reproducible builds

- `CARGO_INCREMENTAL=0`, `ZERO_AR_DATE=1`, `--remap-path-prefix` for the checkout and Cargo home.
- `--locked` pins dependency revisions.
- `[profile.release]`: `lto = "thin"`, `codegen-units = 1`, no strip.

## Not implemented

- No Windows MSI or NSIS installer is built by the workflow; the MSI and NSIS notes above are for a follow-up.
- No automatic submission to the Homebrew or winget repositories.
- No arm64 Linux or Windows release artifacts.
- macOS notarization and Developer ID signing require repository secrets on tag releases; manual dry runs without secrets remain unsigned only when `allow_unsigned` is set.
- No Linux desktop integration script beyond the `.deb` `postinst` hooks; desktop-file install and database refresh are manual steps for the archive and AppImage paths.

## Install a prebuilt release

No release exists yet, so these commands work only after the first one is published.

Each `v*` tag publishes checksums and one archive per platform to the GitHub release page. Checksums are signed when the `LUMEN_UPDATE_KEY` secret is configured; otherwise `SHA256SUMS` is checksum-only and the updater labels it that way. Manual workflow runs upload the same artifacts without creating a release.

| Platform | Archive | Contents |
| --- | --- | --- |
| macOS (Apple silicon and Intel) | `Lumen-<version>-macos-universal.app.zip` | `Lumen.app` (universal binary) |
| macOS disk image | `Lumen-<version>-macos-universal.dmg` | `Lumen.app` and an Applications drag target |
| Linux (x86_64) | `Lumen-<arch>-<version>.tar.gz` | `Lumen.AppDir/` with `AppRun`, `usr/bin/lumen`, desktop entry, and icon |
| Linux Debian package | `Lumen-<arch>-<version>.deb` | `/usr/bin/lumen`, desktop entry, and icon |
| Linux AppImage | `Lumen-<arch>-<version>.AppImage` | Single-file executable |
| Windows (x86_64) | `Lumen-<version>-windows-x86_64.zip` | `lumen.exe`, `lumen.png`, `version.txt`, `lumen.cmd`, `register-associations.ps1`, `unregister-associations.ps1`, and `licenses/` |
| Checksums | `SHA256SUMS` | SHA-256 digest of every artifact |

Set the version and base URL, then download the archive for the platform.

```sh
VERSION=0.1.0
BASE="https://github.com/Neo1228/Lumen/releases/download/v${VERSION}"
curl -fLO "${BASE}/SHA256SUMS"
```

### Verify checksums

Run the check from the directory that contains the downloaded files.

```sh
# Linux
sha256sum -c --ignore-missing SHA256SUMS

# macOS
shasum -a 256 -c --ignore-missing SHA256SUMS
```

On Windows, compare `Get-FileHash .\<archive> -Algorithm SHA256` with the matching line in `SHA256SUMS`.

### macOS

```sh
curl -fLO "${BASE}/Lumen-${VERSION}-macos-universal.app.zip"
shasum -a 256 -c --ignore-missing SHA256SUMS
unzip -q "Lumen-${VERSION}-macos-universal.app.zip"
mkdir -p ~/Applications
rm -rf ~/Applications/Lumen.app
mv Lumen.app ~/Applications/
~/Applications/Lumen.app/Contents/MacOS/lumen --version
```

Open `~/Applications/Lumen.app` or drag it to `/Applications`. Release builds are signed with the Developer ID when repository secrets are configured, notarized, and stapled; otherwise they are ad-hoc signed and the first launch uses **System Settings → Privacy & Security → Open Anyway** (right-click **Open** only works before macOS 15).

The disk image is mounted with `open "Lumen-${VERSION}-macos-universal.dmg"` and installed by dragging `Lumen.app` to Applications.

### Linux

Archive install without root:

```sh
ARCH="$(uname -m)"
curl -fLO "${BASE}/Lumen-${ARCH}-${VERSION}.tar.gz"
curl -fLO "${BASE}/Lumen-${ARCH}-${VERSION}.desktop"
curl -fLO "${BASE}/SHA256SUMS"
sha256sum -c --ignore-missing SHA256SUMS
mkdir -p ~/.local/opt ~/.local/bin ~/.local/share/applications \
  ~/.local/share/icons/hicolor/512x512/apps
tar -xzf "Lumen-${ARCH}-${VERSION}.tar.gz" -C ~/.local/opt
ln -sf ~/.local/opt/Lumen.AppDir/usr/bin/lumen ~/.local/bin/lumen
cp ~/.local/opt/Lumen.AppDir/usr/share/applications/lumen.desktop ~/.local/share/applications/
cp ~/.local/opt/Lumen.AppDir/usr/share/icons/hicolor/512x512/apps/lumen.png \
  ~/.local/share/icons/hicolor/512x512/apps/lumen.png
update-desktop-database ~/.local/share/applications
~/.local/bin/lumen --version
```

Install the Debian package with dependencies resolved by `apt`:

```sh
curl -fLO "${BASE}/Lumen-${ARCH}-${VERSION}.deb"
sha256sum -c --ignore-missing SHA256SUMS
sudo apt install "./Lumen-${ARCH}-${VERSION}.deb"
lumen --version
```

Run the AppImage directly after marking it executable:

```sh
curl -fLO "${BASE}/Lumen-${ARCH}-${VERSION}.AppImage"
sha256sum -c --ignore-missing SHA256SUMS
chmod +x "Lumen-${ARCH}-${VERSION}.AppImage"
./Lumen-${ARCH}-${VERSION}.AppImage --version
```

### Windows

Source Control needs [Git for Windows](https://gitforwindows.org/): Lumen runs its Git scripts with the bundled `sh.exe`.

Extract the zip; optionally run `register-associations.ps1` (PowerShell, per-user, additive) to add Markdown/CSV/TSV Open With entries and the `lumen://` protocol, or `unregister-associations.ps1` to remove only those keys. `lumen.cmd` forwards args to `lumen.exe` from a cmd session. The `licenses/` folder carries the project and bundled-font licenses.

```powershell
$Version = "0.1.0"
$Base = "https://github.com/Neo1228/Lumen/releases/download/v$Version"
$Zip = "Lumen-$Version-windows-x86_64.zip"
Invoke-WebRequest "$Base/$Zip" -OutFile $Zip
Invoke-WebRequest "$Base/SHA256SUMS" -OutFile SHA256SUMS
(Get-FileHash $Zip -Algorithm SHA256).Hash
Expand-Archive $Zip -DestinationPath "$env:LOCALAPPDATA\Programs\Lumen" -Force
& "$env:LOCALAPPDATA\Programs\Lumen\lumen.exe" --version
```

Add `%LOCALAPPDATA%\Programs\Lumen` to `PATH` to run `lumen` from a terminal. File associations, the `lumen://` URL protocol, and installer notes for MSI and `winget` are described in [Packaging](#windows).
