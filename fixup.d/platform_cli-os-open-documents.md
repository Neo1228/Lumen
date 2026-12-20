# Fixup: restrict OS "Open With" launches to declared document types

File: `apps/lumen/src/main.rs`
Change: the desktop target parser (`lumen_cli::open::parse_open_targets(&args)`) should use
`lumen_cli::open::parse_os_open_targets(&args)` for OS "Open With" launches (macOS `open-file`
events / Windows `%1` argv) so only `.md/.markdown/.mdx/.csv/.tsv` files open from the OS
association, matching `scripts/package_macos.sh` `CFBundleDocumentTypes` and the Windows
`register-associations.ps1` script. Plain `lumen <path>` CLI launches and `lumen file open`
must keep opening any file.

Reason: `open.rs` now exposes `parse_os_open_targets` and `is_os_document`, but the desktop
entry point is Fixup-owned. `crates/lumen-cli/src/open.rs` cannot tell an OS-open argv from
an explicit CLI path argument.
