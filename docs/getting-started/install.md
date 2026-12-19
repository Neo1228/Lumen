# Install and build

Build Lumen from source and run the desktop app, headless renderer, or CLI from the same binary.

## Requirements

| Item | Requirement |
| --- | --- |
| Rust | `1.100` or newer, edition 2024 |
| Platform | macOS or Linux (interactive verification target: macOS) |
| Graphics | A wgpu-capable GPU. Headless snapshots also use offscreen wgpu |
| Optional tools | `git`, `gh` or `glab`, language servers, debug adapters, Chrome or Chromium |

Linux needs the following system packages.

```sh
sudo apt-get update
sudo apt-get install -y libssl-dev pkg-config libx11-dev libxkbcommon-dev \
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
scripts/package_linux.sh   # Lumen.AppDir, Lumen-<arch>-<version>.tar.gz, .desktop, AppImage when available
scripts/package_windows.sh # target/release/bundle/windows/Lumen/ (run in Git Bash; the release workflow zips it)
```

The scripts accept `OFFLINE=1` and `SKIP_BUILD=1`; the macOS and Linux scripts also accept `REPRODUCIBLE=0`. macOS signing uses `CODESIGN_IDENTITY`; skip it with `SKIP_CODESIGN=1` or `SKIP_DMG=1`. Tag pushes (`v*`) run `.github/workflows/release.yml`, which builds the macOS universal app zip and DMG, Linux tar.gz and desktop entry, Windows zip, and `SHA256SUMS` and attaches them to the GitHub release.

## Verify the build

```sh
scripts/check.sh --quick
```

`--quick` runs only `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`. See [Testing](../development/testing.md) for the full suite and pixel gate.

## Related pages

- [First run and onboarding](first-run.md)
- [Configuration and data directories](configuration.md)
- [CLI reference](../reference/cli.md)
- [Documentation index](../README.md)
