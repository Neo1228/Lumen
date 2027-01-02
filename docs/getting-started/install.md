# Install and build

There is no release yet: no download, no Homebrew cask and no winget package. Build Lumen from source.

## Requirements

| Item | Requirement |
| --- | --- |
| Rust | 1.100.1, pinned in `rust-toolchain.toml`. [rustup](https://rustup.rs) downloads it on the first build |
| Git | To get the source, and for source control in the app |
| System | macOS (used daily), Linux, or Windows. The Linux and Windows windows have not been checked by hand. See [platform support](../development/platforms.md) |
| macOS | Xcode Command Line Tools: `xcode-select --install` |
| Windows | Visual Studio C++ build tools |
| Graphics | A GPU that wgpu supports |
| Agent | A signed-in Claude Code or Codex CLI, an API key, or a running Ollama server |

On Debian or Ubuntu, install the development packages first:

```sh
sudo apt-get update
sudo apt-get install -y pkg-config libx11-dev libxkbcommon-dev libwayland-dev libxcb1-dev \
  libasound2-dev libclang-dev libpipewire-0.3-dev libxrandr-dev libdbus-1-dev libegl-dev libgbm-dev
```

For the command sandbox on Linux, also install `bubblewrap`.

## Build and start

1. Get the source.

   ```sh
   git clone https://github.com/Neo1228/Lumen.git
   cd Lumen
   ```

2. Build.

   ```sh
   cargo build --release -p lumen
   ```

3. Start Lumen.

   ```sh
   ./target/release/lumen
   ```

   On Windows, run `.\target\release\lumen.exe`.

Then follow [First run](first-run.md) or the [tutorial](../guide/first-agent-task.md).

## Update

A build from source does not install updates itself. To update, quit Lumen, then run in the source folder:

```sh
git pull
cargo build --release -p lumen
```

[Updates](../guide/updates.md) describes how a release build updates itself.

## Where your data is kept

| System | Folder |
| --- | --- |
| macOS | `~/.lumen` |
| Linux | `~/.local/share/lumen/lumen` |
| Windows | `%APPDATA%\lumen\lumen` |

`LUMEN_HOME` or `XDG_DATA_HOME` moves it. See [Configuration](configuration.md).

### From an older build on macOS

Older builds kept data in `~/.hearth/lumen`. Lumen does not read that folder. Quit Lumen, then move it:

```sh
test ! -e ~/.lumen && mv ~/.hearth/lumen ~/.lumen
```

If `~/.lumen` already exists, the command does nothing. Rename `~/.lumen` first if you want the old data in its place.

## Build commands

| Task | Command |
| --- | --- |
| Debug build | `cargo build -p lumen` |
| Start a debug build | `cargo run -p lumen` |
| CLI help | `cargo run -p lumen -- help` |
| Run all tests | `cargo test --workspace` |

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
