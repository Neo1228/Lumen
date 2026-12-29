//! Lumen terminal pane backend: PTY session, `alacritty_terminal` screen model, xterm input encoders and the on-disk snapshot store.
//!
//! The screen is parsed on the PTY reader thread under a fair lock, so a flood of output never costs the UI thread more than a snapshot; unchanged rows are shared, not copied. Scrollback is capped by bytes. Closing a terminal tab stops its shell tree. Sessions held by the [`daemon`] outlive the app until closed, idle for a day or the daemon is stopped.
//!
//! See the [crate layout](../../../docs/architecture/crates.md).

#![warn(unreachable_pub)]
#![warn(unused_qualifications, rust_2018_idioms)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

// Wired ahead of the code that moves here; drop a line once the crate uses it.
use lumen_i18n as _;

pub mod daemon;
pub mod terminal;
pub mod terminal_store;

#[cfg(unix)]
#[cfg(test)]
mod testutil;
