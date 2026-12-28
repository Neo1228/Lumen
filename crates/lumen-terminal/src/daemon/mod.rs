//! The terminal daemon: a detached per-user process that owns shells and agent CLIs so they
//! survive the app quitting or crashing, and that a new app instance reattaches to with the
//! screen and scrollback intact. It also holds agents that speak over pipes ([`agent`]) for the
//! chat, so their turns go on while the app is closed.
//!
//! Layout under `$data_dir/ptyd/`: `v<N>.sock` (the daemon's Unix socket, mode `0600`), `token`
//! (shared secret, `0600`) and `lock` (held by the running daemon). The directory is `0700`, the
//! socket is only trusted when it belongs to the data directory's owner, and every connection
//! must open with the token, so another local user cannot reach the sessions. `N` is the
//! version of the wire format: daemons of different formats live side by side and never see
//! each other's clients. Within one format the protocol only gains requests, and the
//! handshake settles on what both sides know, so an updated app keeps the shells of a daemon
//! started before the update.
//!
//! The daemon exits when it has had no session and no connection for a while, on `Shutdown`,
//! or after `Retire` once its last session ended. Sessions end on an explicit close, when the
//! shell exits and nobody collects it, or when nobody attached for a day; leaving the daemon
//! always kills the shells it still holds.
//!
//! On Windows the socket is a named pipe: `v<N>.sock` holds its random name, the daemon runs
//! from a private copy of the program so updates can replace the original, and the data
//! folder's access rules take the place of the file modes. Other systems have no daemon:
//! every call says so and terminals stay local.

use std::path::{Path, PathBuf};

pub(crate) mod proto;

#[cfg(any(unix, windows))]
pub mod agent;
#[cfg(any(windows, test))]
mod bridge;
#[cfg(any(unix, windows))]
mod client;
#[cfg(any(unix, windows))]
mod conn;
#[cfg(any(unix, windows))]
mod pipe;
#[cfg(any(unix, windows))]
mod server;
#[cfg(unix)]
#[cfg(test)]
mod tests;
#[cfg(windows)]
#[cfg(test)]
mod tests_windows;
#[cfg(unix)]
#[path = "transport_unix.rs"]
mod transport;
#[cfg(windows)]
#[path = "transport_windows.rs"]
mod transport;

pub use proto::{PipeInfo, SessionInfo};

/// How to start the daemon when none runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// Where a session lives in the daemon: the data directory of the app and the session's key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersistTarget {
    pub data_dir: PathBuf,
    pub key: String,
    /// `None`: start the desktop binary's `terminal-daemon run` (only when the running
    /// executable is that binary; otherwise no daemon is started and shells stay local).
    pub launch: Option<Launch>,
    /// A spawn may take the place of an attached session of this key: set only by the client
    /// that holds it.
    pub replace: bool,
}

/// The program a new session runs.
#[derive(Clone, Copy, Debug)]
pub struct Program<'a> {
    pub cwd: &'a Path,
    pub program: &'a str,
    pub args: &'a [&'a str],
    pub env: &'a [(&'a str, &'a str)],
    pub rows: u16,
    pub cols: u16,
}

/// What a running daemon reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonStatus {
    pub pid: u32,
    pub build: String,
    pub protocol: u32,
    pub socket: PathBuf,
    pub sessions: Vec<SessionInfo>,
}

/// Whether a daemon holds its lock for `data_dir`.
#[cfg(windows)]
pub(crate) use transport::running;

/// Socket of the daemon for `data_dir` (on Windows the file that names its pipe).
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir
        .join("ptyd")
        .join(format!("v{}.sock", proto::SOCKET_VERSION))
}

#[cfg(any(unix, windows))]
pub(crate) use client::{attach_parts, attach_session, spawn_parts, spawn_session};
#[cfg(any(unix, windows))]
pub use client::{available, kill_session, shutdown, status};
#[cfg(any(unix, windows))]
pub use server::run;

#[cfg(not(any(unix, windows)))]
mod unsupported {
    use std::path::Path;

    use super::DaemonStatus;

    const MESSAGE: &str = "the terminal daemon needs a unix platform";

    /// Run the daemon in the foreground until it idles out.
    pub fn run(_data_dir: &Path) -> Result<(), String> {
        Err(MESSAGE.to_owned())
    }

    pub fn available(_data_dir: &Path) -> bool {
        false
    }

    pub fn status(_data_dir: &Path) -> Result<DaemonStatus, String> {
        Err(MESSAGE.to_owned())
    }

    pub fn shutdown(_data_dir: &Path) -> Result<(), String> {
        Err(MESSAGE.to_owned())
    }

    pub fn kill_session(_data_dir: &Path, _key: &str) -> Result<(), String> {
        Err(MESSAGE.to_owned())
    }
}

#[cfg(not(any(unix, windows)))]
pub use unsupported::{available, kill_session, run, shutdown, status};
