//! The terminal daemon: a detached per-user process that owns shells and agent CLIs so they
//! survive the app quitting or crashing, and that a new app instance reattaches to with the
//! screen and scrollback intact.
//!
//! Layout under `$data_dir/ptyd/`: `v<N>.sock` (the daemon's Unix socket, mode `0600`), `token`
//! (shared secret, `0600`) and `lock` (held by the running daemon). The directory is `0700`, the
//! socket is only trusted when it belongs to the data directory's owner, and every connection
//! must open with the token, so another local user cannot reach the sessions. `N` is the
//! protocol version: daemons of different versions live side by side and never see each
//! other's clients.
//!
//! The daemon exits when it has had no session and no connection for a while, on `Shutdown`,
//! or after `Retire` once its last session ended. Sessions end on an explicit close, when the
//! shell exits and nobody collects it, or when nobody attached for a day; leaving the daemon
//! always kills the shells it still holds. Unix only: elsewhere every call reports that the
//! daemon is unavailable and terminals stay local.

use std::path::{Path, PathBuf};

pub(crate) mod proto;

#[cfg(unix)]
mod client;
#[cfg(unix)]
mod conn;
#[cfg(unix)]
mod server;
#[cfg(unix)]
#[cfg(test)]
mod tests;

pub use proto::SessionInfo;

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

/// Socket of the daemon for `data_dir`.
pub fn socket_path(data_dir: &Path) -> PathBuf {
    data_dir
        .join("ptyd")
        .join(format!("v{}.sock", proto::PROTO_VERSION))
}

#[cfg(unix)]
pub(crate) use client::{attach_parts, attach_session, spawn_parts, spawn_session};
#[cfg(unix)]
pub use client::{available, kill_session, shutdown, status};
#[cfg(unix)]
pub use server::run;

#[cfg(not(unix))]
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

#[cfg(not(unix))]
pub use unsupported::{available, kill_session, run, shutdown, status};
