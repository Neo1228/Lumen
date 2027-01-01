# Install and build

Build Lumen from source, then run the desktop app, headless renderer, or CLI from the same binary.

## Requirements

| Item | Requirement |
| --- | --- |
| Rust | `1.100` or newer, edition 2024 (source builds only) |
| Platform | macOS, Linux, or Windows (interactive verification target: macOS) |
| Graphics | A wgpu-capable GPU. Headless snapshots also use offscreen wgpu |
| Optional tools | `git`, `rg` (ripgrep; faster workspace search), `gh` or `glab`, language servers, debug adapters, Chrome or Chromium |

Linux runtime libraries: the `.deb` declares `libc6, libgcc-s1, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libxcb1, libxext6, libxrandr2, libxcursor1, libxi6, libxinerama1, libfontconfig1, libvulkan1, libegl1, libgl1, libasound2t64 | libasound2, ca-certificates`. The AppImage does not bundle them, so install at least Vulkan/EGL/Mesa, X11/XCB/Wayland, xkbcommon, fontconfig and ALSA libraries on a bare system.

Source builds on Linux need the following development packages.

```sh
sudo apt-get update
sudo apt-get install -y pkg-config libx11-dev libxkbcommon-dev \
  libwayland-dev libxcb1-dev libasound2-dev
```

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
