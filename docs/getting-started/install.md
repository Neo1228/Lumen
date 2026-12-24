# Install and build

Install a prebuilt release archive or build Lumen from source, then run the desktop app, headless renderer, or CLI from the same binary.

## Requirements

| Item | Requirement |
| --- | --- |
| Rust | `1.100` or newer, edition 2024 (source builds only) |
| Platform | macOS, Linux, or Windows (interactive verification target: macOS) |
| Graphics | A wgpu-capable GPU. Headless snapshots also use offscreen wgpu |
| Optional tools | `git`, `rg` (ripgrep; faster workspace search), `gh` or `glab`, language servers, debug adapters, Chrome or Chromium |

Linux runtime libraries: the `.deb` declares `libc6, libgcc-s1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libxcb1, libxext6, libxrandr2, libxcursor1, libxi6, libxinerama1, libfontconfig1, libvulkan1, libegl1, libgl1, libasound2t64 | libasound2, libssl3t64 | libssl3`. The AppImage does not bundle them, so install at least Vulkan/EGL/Mesa, X11/XCB/Wayland, xkbcommon, fontconfig and ALSA libraries on a bare system.

Source builds on Linux need the following development packages.

```sh
sudo apt-get update
sudo apt-get install -y libssl-dev pkg-config libx11-dev libxkbcommon-dev \
  libwayland-dev libxcb1-dev libasound2-dev
```

## Install a prebuilt release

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

Add `%LOCALAPPDATA%\Programs\Lumen` to `PATH` to run `lumen` from a terminal. File associations, the `lumen://` URL protocol, and installer notes for MSI and `winget` are described in [Packaging](../development/packaging.md#windows).

## Build from source

Check out the repository into a local directory, then build:

```sh
cd lumen
cargo build -p lumen
```

| Task | Command |
| --- | --- |
| Debug build | `cargo build -p lumen` |
| Release build | `cargo build -p lumen --release` |
| Launch desktop app | `cargo run -p lumen` |
| CLI help | `cargo run -p lumen -- help` |
| Run all tests | `cargo test --workspace` |

When the project-local `.local/` toolchain and offline cache exist, build offline.

```sh
CARGO_HOME="$PWD/.local/cargo" PATH="$PWD/.local/cargo/bin:$PWD/.local/toolchain/bin:$PATH" \
  cargo build --offline -p lumen
```

## Optional tools

Lumen looks up the following tools on `PATH`. The app still runs when a tool is missing; only its feature is disabled.

| Tool | Used for | Install |
| --- | --- | --- |
| `git` | Workspaces, worktrees, Source Control, diffs | System package manager |
| `gh`, `glab` | GitHub and GitLab pull requests and issues | GitHub CLI, GitLab CLI |
| `rust-analyzer` | Rust LSP | `rustup component add rust-analyzer` |
| `typescript-language-server`, `pyright-langserver`, `gopls`, `clangd` | Language servers | Per-language package manager |
| `lldb-dap`, `debugpy`, `dlv`, `js-debug-adapter`, `codelldb` | DAP debugging | LLVM, `pip install debugpy`, Go tools, npm package |
| Chrome or Chromium family | `/browser` integrated browser | System browser or `LUMEN_BROWSER` |
| `codex`, `claude` | Corresponding CLI provider models | Install the CLI |

Check discovery results in **Settings → Advanced → Environment doctor**, or with `/lsp servers` and `/debug`. See [First run and onboarding](first-run.md) and [Environment variables](../reference/environment.md) for provider setup.

## Package release builds

Release bundles are built by repository scripts.

```sh
scripts/package_macos.sh   # Lumen.app, Lumen-<version>.dmg (UNIVERSAL=1 merges arm64 + x86_64)
scripts/package_linux.sh   # Lumen.AppDir, Lumen-<arch>-<version>.tar.gz, .desktop, .deb, AppImage when available
scripts/package_windows.sh # target/release/bundle/windows/Lumen/ (run in Git Bash; the release workflow zips it)
```

The scripts accept `OFFLINE=1` and `SKIP_BUILD=1`; the macOS and Linux scripts also accept `REPRODUCIBLE=0`. macOS signing uses `CODESIGN_IDENTITY` (a Developer ID identity enables hardened runtime and a secure timestamp); skip signing with `SKIP_CODESIGN=1` or DMG creation with `SKIP_DMG=1`. Linux packaging skips `.deb` with `SKIP_DEB=1` and stops before AppImage creation with `SKIP_APPIMAGE=1`.

Tag pushes (`v*`) run `.github/workflows/release.yml`, which builds the macOS universal app zip and DMG, Linux tar.gz, desktop entry, `.deb`, and AppImage, Windows zip, and `SHA256SUMS`. Manual dispatches run the same builds as a dry run by default (`dry_run=true`) and upload artifacts without creating a release. See [Packaging](../development/packaging.md) for signing secrets and artifact verification.

## Verify the build

```sh
scripts/check.sh --quick
```

`--quick` runs only `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`. See [Testing](../development/testing.md) for the full suite and pixel gate.

## Related pages

- [First run and onboarding](first-run.md)
- [Configuration and data directories](configuration.md)
- [CLI reference](../reference/cli.md)
- [Packaging](../development/packaging.md)
- [Documentation index](../README.md)
