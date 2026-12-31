//! SSH remote workspaces: connection sessions to hosts running `lumen remote` on the far side.
//!
//! The transport is the system `ssh` client (the user's own configuration, keys and host key
//! verification — Lumen never passes `StrictHostKeyChecking=no`). `ssh host -- lumen remote
//! --stdio` runs a line-delimited JSON session on the remote headless `State`: workspace listing,
//! remote file tree, file reads and writes, git, ports and agent turns. Connections share one
//! OpenSSH ControlMaster socket under `<data dir>/ssh/`, so the terminal (`ssh -tt`), the stdio
//! sessions and any `-L` port forward reuse a single login. A dropped stdio session is
//! reconnected once before reporting failure.

mod askpass;
mod chat;
mod files;
mod mention;
mod panel;
mod ports;
mod rejoin;
mod scenes;
mod setup;
mod sidebar;
mod store;
mod tailnet;
mod upload;

use lumen_common::proc::shell_quote;
use lumen_core::jobs::{Job, JobPoll};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::State;
use crate::settings::{RemoteHost, host_address, host_login};
use crate::status::StatusMessage;
use lumen_terminal::terminal_store::RemoteTerminal;

pub use self::askpass::{AskpassPrompt, askpass_helper};
pub use self::chat::{TurnEnd, TurnHooks};
#[cfg(all(test, unix))]
use self::connect::can_multiplex;
#[cfg(test)]
use self::connect::stdio_args;
pub use self::panel::{
    RemoteChange, RemoteFound, RemotePanel, RemoteRepo, RemoteTab, RemoteWorktree,
};
pub use self::ports::{RemoteHostPorts, RemotePort};
pub use self::setup::{RemoteSetup, install_script};
pub use self::sidebar::RemoteSidebarRow;
pub(crate) use self::store::SavedForward;
pub use self::store::{HostKey, RemoteChat, RemoteModel};

mod connect;
mod errors;
mod link;
mod session;
mod state;
mod worker;
pub(crate) use self::connect::{
    RemoteConnect, forward_args, forward_options, ssh_program, terminal_args,
};
use self::connect::{TAILSCALE_SSH_DENIED, backoff, permanent_ssh_error};
pub(crate) use self::errors::{RequestError, classify_ssh_error, tailscale_check_url};
pub use self::link::RemoteLink;
use self::link::{Forward, line_reader, piped_command};
pub use self::session::{RemoteHostsUi, RemoteSession};
pub(crate) use self::worker::RemoteWorker;

/// A saved host as `ssh` sees it: its address and options.
type LockKey = (String, Vec<String>);

/// Remote companion port forwarded with `-L` when the companion is reached through SSH.
pub(crate) const REMOTE_COMPANION_PORT: u16 = 7341;
/// How long a connection or a request may take before it is reported as timed out.
pub(crate) const REMOTE_TIMEOUT: Duration = patience(15);
/// Overall limit for one connect, reconnect or file-tree action (it may span several requests).
pub(crate) const REMOTE_ACTION_DEADLINE: Duration = patience(30);

/// `secs` for a host on the network. A test's host is a script on this machine, which starts
/// late when the machine is busy: there the limit is no part of what is tested.
const fn patience(secs: u64) -> Duration {
    Duration::from_secs(if cfg!(test) { secs * 8 } else { secs })
}
/// Directory under the data dir holding the SSH ControlMaster socket.
pub(crate) const SSH_DIR_NAME: &str = "ssh";
/// Persistent master connection idle time, seconds.
pub(crate) const CONTROL_PERSIST_SECS: u32 = 600;
/// The stdio server's command on the host, and the same with the usual install folders added:
/// a non-login `PATH` often misses them.
const REMOTE_COMMAND: &str = "lumen remote --stdio";
const REMOTE_COMMAND_WITH_PATH: &str = "sh -c 'PATH=\"$PATH:$HOME/.cargo/bin:$HOME/.local/bin:/usr/local/bin:/opt/homebrew/bin\" exec lumen remote --stdio'";

/// Connection state shown in Settings and the sidebar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteStatus {
    /// Never connected or closed by the user.
    Disconnected,
    /// The first connection is being established.
    Connecting,
    /// The stdio session answered and is usable.
    Connected,
    /// The session dropped and a new one is being opened.
    Reconnecting,
    /// The last attempt failed; `error` says why.
    Failed,
}

impl RemoteStatus {
    /// Short label for rows.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Connecting => "Connecting…",
            Self::Connected => "Connected",
            Self::Reconnecting => "Reconnecting…",
            Self::Failed => "Connection failed",
        }
    }
}

/// One directory listed by the remote host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteWorkspace {
    pub name: String,
    pub path: String,
    pub active: bool,
}

/// One entry of the remote file tree, already flattened with its indentation depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    /// `dir`, `file` or `link`.
    pub kind: String,
    pub size: u64,
    pub depth: usize,
    pub expanded: bool,
}

impl RemoteHostsUi {
    fn session_mut(&mut self, index: usize) -> Option<&mut RemoteSession> {
        self.sessions.get_mut(index).and_then(Option::as_mut)
    }
}

fn parse_workspaces(reply: &Value) -> Vec<RemoteWorkspace> {
    reply
        .get("workspaces")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some(RemoteWorkspace {
                        name: item.get("name")?.as_str()?.to_owned(),
                        path: item.get("path")?.as_str()?.to_owned(),
                        active: item.get("active").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn free_local_port() -> Option<u16> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").ok()?;
    listener.local_addr().ok().map(|addr| addr.port())
}

fn short_path(path: &str) -> String {
    path.rsplit('/')
        .find(|part| !part.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.to_owned())
}

pub(crate) mod ssh_dialog;
#[cfg(test)]
mod tests;
