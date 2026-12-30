//! Native SSH remote access for Lumen: transport, authentication, host keys, channel framing and lifecycle.
//!
//! The crate owns transport and framing. Applications provide a line/byte channel factory via [`serve_blocking`], so the SSH layer stays independent from UI and agent state.
//!
//! See the [crate layout](../../../docs/architecture/crates.md) and the [companion TLS note](../../../docs/architecture/companion-tls.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

mod auth;
mod files;
#[cfg(test)]
mod net_tests;
mod server;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::mpsc as std_mpsc;

use thiserror::Error;
use tokio::sync::mpsc as tokio_mpsc;

pub use files::{add_authorized_key, ensure_host_key, ensure_password_file, load_authorized_keys};
pub use server::serve_blocking;

/// The exec command of a desktop workspace connection.
pub const STDIO_COMMAND: &str = "lumen remote --stdio";

#[derive(Debug, Error)]
pub enum RemoteError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("key error: {0}")]
    Key(String),
    #[error("ssh error: {0}")]
    Ssh(String),
    #[error("bind error: {addr}: {source}")]
    Bind {
        addr: String,
        #[source]
        source: std::io::Error,
    },
}

/// Chunks of application output queued for one SSH client before the application is made to wait.
pub(crate) const OUTPUT_QUEUE_CHUNKS: usize = 256;

/// Terminal size requested through SSH `pty-req` / `window-change`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PtySize {
    pub cols: u16,
    pub rows: u16,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

impl PtySize {
    pub fn new(cols: u32, rows: u32, pixel_width: u32, pixel_height: u32) -> Self {
        Self {
            cols: u16::try_from(cols).unwrap_or(u16::MAX),
            rows: u16::try_from(rows).unwrap_or(u16::MAX),
            pixel_width,
            pixel_height,
        }
    }

    /// `(columns, rows)`, the values a terminal emulator needs.
    pub fn dimensions(self) -> (u16, u16) {
        (self.cols, self.rows)
    }
}

/// Authenticated byte channel between an SSH shell and the application.
///
/// Both directions are bounded so a stalled peer cannot grow memory without limit: the application
/// parks in `output.blocking_send` while the client is slow, and a client that floods input faster
/// than the application reads it is disconnected.
#[derive(Debug)]
pub struct RemoteChannel {
    /// True when the client ran [`STDIO_COMMAND`]: the channel carries that line protocol
    /// instead of a terminal.
    pub stdio: bool,
    pub input: std_mpsc::Receiver<Vec<u8>>,
    pub output: tokio_mpsc::Sender<Vec<u8>>,
    /// User name the client authenticated as (not a local OS account).
    pub username: String,
    /// Size from the client's `pty-req`; `None` when the shell was started without a PTY.
    pub pty_size: Option<PtySize>,
    /// Size updates after the shell started (`window-change`), in order.
    pub resize: std_mpsc::Receiver<PtySize>,
}

/// Configuration for the SSH server.
#[derive(Clone)]
pub struct RemoteConfig {
    pub bind: String,
    pub host_key_path: PathBuf,
    pub authorized_keys_path: PathBuf,
    pub password: Option<String>,
}

impl std::fmt::Debug for RemoteConfig {
    /// The login password is a secret: only whether one is set is shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteConfig")
            .field("bind", &self.bind)
            .field("host_key_path", &self.host_key_path)
            .field("authorized_keys_path", &self.authorized_keys_path)
            .field("password", &self.password.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}
