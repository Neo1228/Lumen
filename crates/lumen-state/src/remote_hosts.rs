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
pub use self::panel::{
    RemoteChange, RemoteFound, RemotePanel, RemoteRepo, RemoteTab, RemoteWorktree,
};
pub use self::ports::{RemoteHostPorts, RemotePort};
pub use self::setup::{RemoteSetup, install_script};
pub use self::sidebar::RemoteSidebarRow;
pub(crate) use self::store::SavedForward;
pub use self::store::{HostKey, RemoteChat, RemoteModel};

/// A saved host as `ssh` sees it: its address and options.
type LockKey = (String, Vec<String>);

/// Remote companion port forwarded with `-L` when the companion is reached through SSH.
pub(crate) const REMOTE_COMPANION_PORT: u16 = 7341;
/// How long a connection or a request may take before it is reported as timed out.
pub(crate) const REMOTE_TIMEOUT: Duration = Duration::from_secs(15);
/// Overall limit for one connect, reconnect or file-tree action (it may span several requests).
pub(crate) const REMOTE_ACTION_DEADLINE: Duration = Duration::from_secs(30);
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

/// SSH executable: `$LUMEN_SSH` when set, else `ssh` from PATH.
#[must_use]
pub(crate) fn ssh_program() -> String {
    lumen_common::proc::login_env::var("LUMEN_SSH")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "ssh".to_owned())
}

/// OpenSSH options shared by every remote command: one ControlMaster per target under
/// `control_dir`, kept alive for [`CONTROL_PERSIST_SECS`] after the last session closes. Host key
/// verification stays with the user's `ssh_config` and `known_hosts`.
#[must_use]
pub(crate) fn control_options(control_dir: &Path) -> Vec<String> {
    let mut options = Vec::new();
    if can_multiplex(control_dir) {
        options.extend([
            "-o".to_owned(),
            "ControlMaster=auto".to_owned(),
            "-o".to_owned(),
            format!("ControlPath={}", control_dir.join("cm-%C.sock").display()),
            "-o".to_owned(),
            format!("ControlPersist={CONTROL_PERSIST_SECS}"),
        ]);
    }
    options.extend(["-o".to_owned(), "ConnectTimeout=10".to_owned()]);
    options
}

/// Options of a port forward. It never shares a connection: with a ControlMaster the listener
/// belongs to the background master and stays open after the forward is removed.
#[must_use]
pub(crate) fn forward_options() -> Vec<String> {
    ["ControlMaster=no", "ControlPath=none", "ConnectTimeout=10"]
        .iter()
        .flat_map(|option| ["-o".to_owned(), (*option).to_owned()])
        .collect()
}

/// Whether `ssh` can share a connection through a socket in `control_dir`. Windows OpenSSH has no
/// multiplexing, and a socket path longer than the system allows makes `ssh` refuse to connect.
fn can_multiplex(control_dir: &Path) -> bool {
    // `sun_path` holds 104 bytes on macOS; `ssh` appends `/cm-<40 hex>.sock.<16 random>`.
    const MAX_CONTROL_DIR: usize = 104 - 67;
    !cfg!(windows) && control_dir.as_os_str().len() <= MAX_CONTROL_DIR
}

/// `ssh` arguments for the stdio session (`lumen remote --stdio` on the remote host).
#[must_use]
pub(crate) fn stdio_args(host: &RemoteHost, control_dir: &Path) -> Vec<String> {
    let mut args = control_options(control_dir);
    // A dead network is noticed within seconds instead of at the request timeout. Prompts stay
    // with ssh (agent, askpass, host key): no `BatchMode`.
    for option in ["ServerAliveInterval=5", "ServerAliveCountMax=2"] {
        args.push("-o".to_owned());
        args.push(option.to_owned());
    }
    args.push("-T".to_owned());
    args.extend(host.ssh_options());
    args.extend(["--".to_owned(), host.host.clone()]);
    args.extend(REMOTE_COMMAND.split(' ').map(str::to_owned));
    args
}

fn command_missing(stderr: &str) -> bool {
    stderr.contains("lumen: command not found")
        || stderr.contains("lumen: not found")
        || stderr.contains("Unknown command: lumen")
}

/// Everything needed to start an `ssh` process to one host from a worker thread.
#[derive(Clone)]
pub(crate) struct RemoteConnect {
    pub program: String,
    control_dir: PathBuf,
    config: RemoteHost,
    /// The address, for messages.
    pub host: String,
    /// Askpass variables, when there is a window to ask in.
    pub env: Vec<(String, String)>,
}

impl RemoteConnect {
    /// `ssh` arguments running `command` on the host, without a terminal.
    pub(crate) fn command_args(&self, command: &str) -> Vec<String> {
        let mut args = control_options(&self.control_dir);
        args.push("-T".to_owned());
        args.extend(self.config.ssh_options());
        args.extend([
            "--".to_owned(),
            self.config.host.clone(),
            command.to_owned(),
        ]);
        args
    }

    /// How long the first answer may take: a passphrase may be typed meanwhile.
    fn greeting_timeout(&self) -> Duration {
        if self.env.is_empty() {
            REMOTE_TIMEOUT
        } else {
            askpass::ASKPASS_WAIT
        }
    }

    /// Start a stdio session and greet it, retrying with the usual install folders on `PATH`.
    fn greet(&self) -> Result<(RemoteLink, Value), String> {
        let attempt = |args: &[String]| -> Result<(RemoteLink, Value), (String, String)> {
            let mut link = RemoteLink::spawn(&self.program, args, &self.env)
                .map_err(|err| (err, String::new()))?;
            match link.request("hello", json!({}), self.greeting_timeout()) {
                Ok(hello) => Ok((link, hello)),
                Err(err) => {
                    let stderr = if err.session_closed || !link.is_alive() {
                        link.settled_stderr()
                    } else {
                        Some(link.stderr_text())
                            .filter(|text| tailscale_check_url(text).is_some())
                            .unwrap_or_default()
                    };
                    Err((err.message, stderr))
                }
            }
        };
        let mut result = attempt(&stdio_args(&self.config, &self.control_dir));
        if result
            .as_ref()
            .is_err_and(|(_, stderr)| command_missing(stderr))
        {
            let mut args = stdio_args(&self.config, &self.control_dir);
            args.truncate(args.len() - REMOTE_COMMAND.split(' ').count());
            args.push(REMOTE_COMMAND_WITH_PATH.to_owned());
            result = attempt(&args);
        }
        result.map_err(|(message, stderr)| {
            if stderr.is_empty() {
                message
            } else {
                classify_ssh_error(&stderr, &self.host)
            }
        })
    }

    /// A ready session, working in `workspace` when given.
    pub(crate) fn open(&self, workspace: Option<&str>) -> Result<RemoteLink, String> {
        let (mut link, _) = self.greet()?;
        if let Some(workspace) = workspace {
            link.call("open_workspace", json!({"path": workspace}))?;
        }
        Ok(link)
    }
}

/// `ssh` arguments for an interactive session in a pty (the remote terminal tab), optionally
/// starting a shell inside `workspace`, kept on the host under `session`. Without either the
/// server picks what runs.
#[must_use]
pub(crate) fn terminal_args(
    host: &RemoteHost,
    control_dir: &Path,
    workspace: Option<&str>,
    session: Option<&str>,
) -> Vec<String> {
    let mut args = control_options(control_dir);
    args.push("-tt".to_owned());
    args.extend(host.ssh_options());
    args.extend(["--".to_owned(), host.host.clone()]);
    args.extend(setup::shell_command(workspace, session));
    args
}

/// `ssh` arguments for `-N -L 127.0.0.1:<local>:127.0.0.1:<remote_port>`: reach a service on the
/// remote loopback (such as the companion web app) through a local port.
#[must_use]
pub(crate) fn forward_args(host: &RemoteHost, local_port: u16, remote_port: u16) -> Vec<String> {
    let mut args = forward_options();
    args.extend([
        "-N".to_owned(),
        "-o".to_owned(),
        "ExitOnForwardFailure=yes".to_owned(),
        "-L".to_owned(),
        format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}"),
    ]);
    args.extend(host.ssh_options());
    args.extend(["--".to_owned(), host.host.clone()]);
    args
}

/// POSIX single-quoted word.
#[must_use]
pub(crate) fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Wait before reconnect attempt `attempts + 1`: 2 s doubling up to a minute.
fn backoff(attempts: u32) -> Duration {
    Duration::from_secs((2_u64 << attempts.min(5)).min(60))
}

/// A failure that retrying cannot fix: the key or the login was refused.
fn permanent_ssh_error(error: &str, host: &RemoteHost) -> bool {
    // A sign-in Tailscale SSH asks for needs the user as well; retrying only mints new links.
    error.contains("https://login.tailscale.com/")
        || [
            "REMOTE HOST IDENTIFICATION HAS CHANGED",
            "Host key verification failed",
            "Permission denied",
            TAILSCALE_SSH_DENIED,
        ]
        .iter()
        .any(|stderr| classify_ssh_error(stderr, &host.host) == error)
}

/// What the Tailscale SSH server says when the tailnet policy refuses a login.
const TAILSCALE_SSH_DENIED: &str = "tailnet policy does not permit you";

/// The link of a Tailscale SSH check-mode banner. The banner is text from the other machine, so
/// only a Tailscale sign-in address is taken from it.
pub(crate) fn tailscale_check_url(stderr: &str) -> Option<String> {
    stderr
        .contains("Tailscale SSH requires an additional check")
        .then(|| lumen_companion::tailnet::login_url(stderr))
        .flatten()
}

/// Turn ssh's stderr into an actionable message; the host key is never weakened.
#[must_use]
pub(crate) fn classify_ssh_error(stderr: &str, host: &str) -> String {
    let text = stderr.trim();
    let target = host;
    let login = host_login(host);
    let host = host_address(host);
    // A changed key also prints "Host key verification failed", so it is checked first.
    if text.contains("REMOTE HOST IDENTIFICATION HAS CHANGED") {
        crate::i18n::tr_with(
            "korean.msg.the_host_key_for_changed_verify_the_new",
            &[("host", &host)],
        )
    } else if text.contains("Host key verification failed") {
        crate::i18n::tr_with(
            "korean.msg.host_key_verification_failed_for_confirm",
            &[("host", &host), ("target", &target)],
        )
    } else if let Some(url) = tailscale_check_url(text) {
        crate::i18n::tr_with(
            "platform_cli.tailscale.ssh.check",
            &[("host", &host), ("url", &url)],
        )
    } else if text.contains(TAILSCALE_SSH_DENIED) {
        crate::i18n::tr_with("platform_cli.tailscale.ssh.policy", &[("host", &host)])
    } else if text.contains("Permission denied") {
        match login {
            Some(login) => crate::i18n::tr_with(
                "korean.msg.ssh_authentication_failed_for_allow_your",
                &[("host", &host), ("login", &login)],
            ),
            None => crate::i18n::tr_with("terminal_browser.ssh.err_auth", &[("host", &host)]),
        }
    } else if text.contains("Connection refused") {
        crate::i18n::tr_with(
            "korean.msg.ssh_connection_refused_by_check_the_host",
            &[("host", &host)],
        )
    } else if text.contains("Could not resolve hostname") {
        crate::i18n::tr_with(
            "korean.msg.could_not_resolve_host_name_add_it_to_ss",
            &[("host", &host)],
        )
    } else if text.contains("Connection timed out") || text.contains("Operation timed out") {
        crate::i18n::tr_with(
            "korean.msg.ssh_connection_to_timed_out_check_the_ne",
            &[("host", &host)],
        )
    } else if text.contains("lumen: command not found")
        || text.contains("lumen: not found")
        || text.contains("No such file or directory")
    {
        crate::i18n::tr_with(
            "korean.msg.the_remote_host_did_not_run_lumen_remote",
            &[("host", &host)],
        )
    } else if text.is_empty() {
        crate::i18n::tr_with(
            "korean.msg.the_ssh_session_to_closed_before_answeri",
            &[("host", &host)],
        )
    } else {
        let first = text.lines().next().unwrap_or(text);
        first.chars().take(240).collect()
    }
}

/// Why a request got no reply: the wording to show, and whether the session itself is gone.
#[derive(Debug)]
pub(crate) struct RequestError {
    message: String,
    session_closed: bool,
}

impl RequestError {
    /// A failure that leaves the session usable.
    fn failed(message: String) -> Self {
        Self {
            message,
            session_closed: false,
        }
    }
}

/// `program args` with every stream piped. Spawned and waited for on worker threads only.
fn piped_command(
    program: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<Command, String> {
    crate::admin::check_ssh(program, args)?;
    let mut command = lumen_common::proc::command(lumen_common::host::program(program));
    command
        .args(args)
        .envs(env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    Ok(command)
}

/// Read `pipe` line by line on a thread of its own.
fn line_reader(pipe: impl Read + Send + 'static) -> Result<Receiver<String>, String> {
    let (sender, lines) = mpsc::channel();
    std::thread::Builder::new()
        .name("lumen-remote-stdout".to_owned())
        .spawn(crate::i18n::inherit(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        }))
        .map_err(|err| format!("could not start reader: {err}"))?;
    Ok(lines)
}

/// One stdio session with a remote `lumen remote --stdio` process.
pub struct RemoteLink {
    child: Option<Child>,
    stdin: Box<dyn Write + Send>,
    lines: Receiver<String>,
    stderr: Arc<Mutex<String>>,
    next_id: u64,
}

impl std::fmt::Debug for RemoteLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteLink")
            .field("next_id", &self.next_id)
            .finish_non_exhaustive()
    }
}

impl RemoteLink {
    /// Speak the protocol over a pair of streams.
    pub fn from_pipes(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
    ) -> Result<Self, String> {
        Ok(Self {
            child: None,
            stdin: Box::new(writer),
            lines: line_reader(reader)?,
            stderr: Arc::default(),
            next_id: 0,
        })
    }

    /// Spawn `program` with `args` and start the stdout/stderr reader threads.
    pub(crate) fn spawn(
        program: &str,
        args: &[String],
        env: &[(String, String)],
    ) -> Result<Self, String> {
        let mut child = piped_command(program, args, env)?
            .spawn()
            .map_err(|err| format!("could not run {program}: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| format!("{program}: no stdin pipe"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| format!("{program}: no stdout pipe"))?;
        let lines = line_reader(stdout)?;
        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(pipe) = child.stderr.take() {
            let buffer = Arc::clone(&stderr);
            let _ = std::thread::Builder::new()
                .name("lumen-remote-stderr".to_owned())
                .spawn(crate::i18n::inherit(move || {
                    for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                        let Ok(mut guard) = buffer.lock() else {
                            return;
                        };
                        if guard.len() > 4096 {
                            guard.clear();
                        }
                        guard.push_str(&line);
                        guard.push('\n');
                    }
                }));
        }
        Ok(Self {
            child: Some(child),
            stdin: Box::new(stdin),
            lines,
            stderr,
            next_id: 0,
        })
    }

    /// ssh's stderr, waiting briefly for the reader thread after the process closed.
    fn settled_stderr(&self) -> String {
        let mut stderr = String::new();
        for _ in 0..20 {
            stderr = self.stderr_text();
            if !stderr.trim().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        stderr
    }

    /// Write one request without waiting; its id.
    pub(crate) fn send(&mut self, op: &str, params: Value) -> Result<u64, RequestError> {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        let mut body = json!({"id": id, "op": op});
        if let (Some(object), Value::Object(fields)) = (body.as_object_mut(), params) {
            for (key, value) in fields {
                object.insert(key, value);
            }
        }
        let line = serde_json::to_string(&body)
            .map_err(|err| RequestError::failed(format!("json: {err}")))?;
        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|err| RequestError {
                message: crate::i18n::tr_with(
                    "korean.msg.the_ssh_session_closed",
                    &[("err", &err)],
                ),
                session_closed: true,
            })?;
        Ok(id)
    }

    /// `Self::request` with the usual timeout and only the wording of a failure.
    pub fn call(&mut self, op: &str, params: Value) -> Result<Value, String> {
        self.request(op, params, REMOTE_TIMEOUT)
            .map_err(|err| err.message)
    }

    /// Everything the process wrote to stderr so far.
    pub(crate) fn stderr_text(&self) -> String {
        self.stderr
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// True while the process is still running.
    pub(crate) fn is_alive(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
    }

    /// Send one request and wait for the reply with the same `id`.
    pub(crate) fn request(
        &mut self,
        op: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RequestError> {
        let id = self.send(op, params)?;
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(RequestError::failed(crate::i18n::tr_with(
                    "korean.msg.timed_out_waiting_for_the_remote_host",
                    &[("op", &op)],
                )));
            }
            match self
                .lines
                .recv_timeout(remaining.min(Duration::from_millis(200)))
            {
                Ok(line) => {
                    let Ok(reply) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    if reply.get("id").and_then(Value::as_u64) != Some(id) {
                        continue;
                    }
                    if reply.get("ok").and_then(Value::as_bool) == Some(true) {
                        return Ok(reply);
                    }
                    let error = reply.get("error").and_then(Value::as_str).map_or_else(
                        || crate::i18n::tr_source("the remote host refused the request"),
                        str::to_owned,
                    );
                    return Err(RequestError::failed(error));
                }
                Err(RecvTimeoutError::Timeout) => {
                    // The greeting (the first request) waits on a Tailscale sign-in the user
                    // cannot see from here: stop and show the link instead.
                    if id == 1 && tailscale_check_url(&self.stderr_text()).is_some() {
                        return Err(RequestError::failed(crate::i18n::tr_with(
                            "korean.msg.timed_out_waiting_for_the_remote_host",
                            &[("op", &op)],
                        )));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    return Err(RequestError {
                        message: crate::i18n::tr("korean.msg.the_ssh_session_closed_2"),
                        session_closed: true,
                    });
                }
            }
        }
    }
}

impl Drop for RemoteLink {
    /// Kill now, reap on a helper thread: closing a session never waits on a wedged `ssh`.
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let _ = child.kill();
        let _ = std::thread::Builder::new()
            .name("lumen-remote-reap".to_owned())
            .spawn(crate::i18n::inherit(move || {
                let _ = child.wait();
            }));
    }
}

/// A running port forward: the ssh process and the local address it serves always go together.
#[derive(Debug)]
struct Forward {
    child: Child,
    url: String,
}

impl Forward {
    fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runtime state of one saved host.
#[derive(Debug)]
pub struct RemoteSession {
    /// The saved entry this session was made from.
    config: RemoteHost,
    /// False for the server built into `lumen remote`, which has no shell or port forwarding.
    pub shell: bool,
    pub host: String,
    pub label: String,
    pub status: RemoteStatus,
    pub error: Option<String>,
    pub version: String,
    pub hostname: String,
    pub workspaces: Vec<RemoteWorkspace>,
    /// Directory the remote session's headless state works in.
    pub workspace: Option<String>,
    /// Root directory `list_workspaces` browsed.
    pub root: Option<String>,
    /// Flattened remote file tree of the open workspace.
    pub tree: Vec<RemoteEntry>,
    /// Ports listening on the host, as last asked.
    pub(crate) ports: Vec<RemotePort>,
    pub reconnect_attempts: u32,
    /// Connected once and not closed by the user: a drop is retried.
    wanted: bool,
    /// When the next automatic reconnect starts.
    pub(crate) retry_at: Option<Instant>,
    /// A folder was opened or closed while the host was busy.
    refresh_pending: bool,
    /// An action runs on a worker thread: the transport is with it, new actions wait.
    pub busy: bool,
    /// Identity of this runtime session; a finished action for an older one is dropped.
    generation: u64,
    transport: Option<RemoteLink>,
    /// The `-L` port forward to the remote companion, while one runs.
    forward: Option<Forward>,
    expanded: Vec<String>,
    program: String,
}

impl RemoteSession {
    fn new(host: &RemoteHost, program: &str, generation: u64) -> Self {
        Self {
            config: host.clone(),
            shell: true,
            host: host.host.clone(),
            label: host.label.clone(),
            status: RemoteStatus::Disconnected,
            error: None,
            version: String::new(),
            hostname: String::new(),
            workspaces: Vec::new(),
            workspace: None,
            root: None,
            tree: Vec::new(),
            ports: Vec::new(),
            reconnect_attempts: 0,
            wanted: false,
            retry_at: None,
            refresh_pending: false,
            busy: false,
            generation,
            transport: None,
            forward: None,
            expanded: Vec::new(),
            program: program.to_owned(),
        }
    }

    /// The remote `lumen` is another minor release than this app, so some actions may be missing
    /// or behave differently.
    #[must_use]
    pub fn version_differs(&self) -> bool {
        fn minor(version: &str) -> Vec<&str> {
            version.split('.').take(2).collect()
        }
        !self.version.is_empty() && minor(&self.version) != minor(env!("CARGO_PKG_VERSION"))
    }

    /// True while the stdio session exists (or an action holds it on a worker).
    pub fn connected(&self) -> bool {
        self.transport.is_some() || (self.busy && self.status == RemoteStatus::Connected)
    }

    /// Local address of the port forward, while one runs.
    #[must_use]
    pub fn forward_url(&self) -> Option<&str> {
        self.forward.as_ref().map(|forward| forward.url.as_str())
    }

    /// Close the stdio session and any port forward.
    pub fn disconnect(&mut self) {
        self.wanted = false;
        self.retry_at = None;
        self.transport = None;
        // A running action is abandoned: its result no longer matches this generation.
        self.busy = false;
        self.generation = self.generation.wrapping_add(1 << 32);
        if let Some(forward) = self.forward.take() {
            forward.stop();
        }
        self.status = RemoteStatus::Disconnected;
        self.error = None;
        self.tree.clear();
        self.ports.clear();
        self.expanded.clear();
    }
}

/// All remote host sessions, in saved-host order.
#[derive(Debug, Default)]
pub struct RemoteHostsUi {
    /// Session per saved-host index (empty `None` slots for hosts never connected).
    sessions: Vec<Option<RemoteSession>>,
    /// Executable used for ssh; `None` uses `$LUMEN_SSH` or `ssh`.
    ssh_bin: Option<PathBuf>,
    /// Source of session generations.
    next_generation: u64,
    editing: Option<usize>,
    /// What is remembered between runs, read on first use.
    store: OnceCell<store::RemoteStore>,
    /// Remote chat turns with a worker.
    live: Vec<chat::LiveTurn>,
    /// Turns already followed since their host connected.
    followed: BTreeSet<String>,
    /// Unconfirmed answers and retries of turns whose link dropped.
    turns: rejoin::TurnMemory,
    /// Host the link being opened came from.
    link_origin: Option<HostKey>,
    /// Hosts whose files the sidebar lists.
    files_open: BTreeSet<usize>,
    /// Extra rows of a host's tree the user asked to see.
    files_more: BTreeMap<usize, usize>,
    mention: mention::RemoteMention,
    tailnet: tailnet::TailnetSearch,
    askpass: Option<askpass::AskpassServer>,
    question: Option<AskpassPrompt>,
    /// Hosts connected last time have been reconnected.
    restored: bool,
    /// The open search, source control, worktree, model or setup dialog.
    panel: Option<RemotePanel>,
    /// Mirrored files being written to their host; true when saved again meanwhile.
    saving: BTreeMap<String, bool>,
    /// Whether the administrator refuses a saved host, by address and `ssh` options. Asking
    /// takes `ssh -G`, so a worker asks once for each.
    refused: BTreeMap<LockKey, bool>,
    lock_job: Option<Job<Vec<(LockKey, bool)>>>,
}

impl RemoteHostsUi {
    /// The session for saved host `index`, if any.
    #[must_use]
    pub fn session(&self, index: usize) -> Option<&RemoteSession> {
        self.sessions.get(index).and_then(Option::as_ref)
    }

    /// Every session created so far, in saved-host order.
    pub fn sessions(&self) -> impl Iterator<Item = &RemoteSession> {
        self.sessions.iter().filter_map(Option::as_ref)
    }

    /// Sessions that hold a live stdio connection.
    pub fn connected(&self) -> impl Iterator<Item = &RemoteSession> {
        self.sessions()
            .filter(|session| session.status == RemoteStatus::Connected)
    }

    /// Number of connected remote hosts (sidebar badge).
    #[must_use]
    pub fn connected_count(&self) -> usize {
        self.connected().count()
    }

    /// Override the ssh executable (tests and custom installs).
    pub fn set_ssh_bin(&mut self, bin: Option<PathBuf>) {
        self.ssh_bin = bin;
    }

    /// Executable to spawn for ssh commands.
    #[must_use]
    pub fn program(&self) -> String {
        match &self.ssh_bin {
            Some(path) => path.display().to_string(),
            None => ssh_program(),
        }
    }

    /// The saved host the open host dialog edits; `None` when it adds one.
    #[must_use]
    pub fn editing(&self) -> Option<usize> {
        self.editing
    }

    pub(crate) fn set_editing(&mut self, index: Option<usize>) {
        self.editing = index;
    }

    /// Close and drop the session at `index` without moving the later ones.
    pub(crate) fn reset(&mut self, index: usize) {
        if let Some(mut session) = self.sessions.get_mut(index).and_then(Option::take) {
            session.disconnect();
        }
    }

    /// Forget the runtime session at `index` and close its connection/forward; later hosts
    /// shift down with their saved list entries so no session is shown under another host.
    pub(crate) fn remove(&mut self, index: usize) {
        if let Some(mut session) = self.sessions.get_mut(index).and_then(Option::take) {
            session.disconnect();
        }
        if index < self.sessions.len() {
            self.sessions.remove(index);
        }
    }

    fn slot(&mut self, index: usize, host: &RemoteHost, program: &str) -> &mut RemoteSession {
        if self.sessions.len() <= index {
            self.sessions.resize_with(index + 1, || None);
        }
        let same = self.sessions[index].as_ref().is_some_and(|session| {
            session.config
                == RemoteHost {
                    label: session.config.label.clone(),
                    ..host.clone()
                }
        });
        if !same {
            self.next_generation += 1;
            let generation = self.next_generation;
            self.sessions[index] = Some(RemoteSession::new(host, program, generation));
        }
        let session =
            self.sessions[index].get_or_insert_with(|| RemoteSession::new(host, program, 0));
        session.label.clone_from(&host.label);
        session.program = program.to_owned();
        session
    }
}

/// Facts from a successful `hello` / `list_workspaces` exchange, applied to the session.
struct RemoteOpened {
    shell: bool,
    version: String,
    hostname: String,
    workspace: Option<String>,
    workspaces: Option<(Option<String>, Vec<RemoteWorkspace>)>,
    /// The remembered folder when the host no longer has it.
    folder_gone: Option<String>,
}

/// One user action's view of a remote session, owned by the worker thread running it. It holds
/// the stdio transport, so the blocking requests, the reconnect and the tree walk never touch
/// the UI thread. Every request is clamped to the action's overall deadline.
pub(crate) struct RemoteWorker {
    transport: Option<RemoteLink>,
    connect: RemoteConnect,
    deadline: Instant,
    /// Reconnects this action may still make (one per action, not one per request).
    reconnects_left: u32,
    opened: Option<RemoteOpened>,
    /// The folder the user had open, opened again on every new session.
    folder: Option<String>,
}

impl RemoteWorker {
    /// Start a new stdio session: spawn ssh, `hello`, list the workspaces.
    fn open(&mut self) -> Result<(), String> {
        self.transport = None;
        let (transport, hello) = self.connect.greet()?;
        self.transport = Some(transport);
        // Typing a passphrase does not count against the action's own time.
        if !self.connect.env.is_empty() {
            self.deadline = Instant::now() + REMOTE_ACTION_DEADLINE;
        }
        let mut folder_gone = None;
        let mut opened_folder = None;
        if let Some(folder) = self.folder.clone()
            && hello.get("workspace").and_then(Value::as_str) != Some(folder.as_str())
        {
            match self.request("open_workspace", json!({"path": folder}), REMOTE_TIMEOUT) {
                Ok(reply) => {
                    opened_folder = reply
                        .get("workspace")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                }
                Err(_) => folder_gone = Some(folder),
            }
        }
        let listed = self
            .call("list_workspaces", json!({}), REMOTE_TIMEOUT, false)
            .ok();
        let text = |key: &str| hello.get(key).and_then(Value::as_str);
        self.opened = Some(RemoteOpened {
            shell: hello.get("shell").and_then(Value::as_bool) != Some(false),
            version: text("version").unwrap_or("").to_owned(),
            hostname: text("hostname").unwrap_or("").to_owned(),
            workspace: opened_folder.or_else(|| text("workspace").map(str::to_owned)),
            folder_gone,
            workspaces: listed.map(|reply| {
                (
                    reply.get("root").and_then(Value::as_str).map(str::to_owned),
                    parse_workspaces(&reply),
                )
            }),
        });
        Ok(())
    }

    fn request(
        &mut self,
        op: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, RequestError> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(RequestError::failed(crate::i18n::tr_with(
                "korean.msg.timed_out_waiting_for_the_remote_host",
                &[("op", &op)],
            )));
        }
        let Some(transport) = self.transport.as_mut() else {
            return Err(RequestError::failed(crate::i18n::tr(
                "korean.msg.not_connected",
            )));
        };
        transport.request(op, params, timeout.min(left))
    }

    /// Send one request; when the session died, reconnect once per action and retry.
    fn call(
        &mut self,
        op: &str,
        params: Value,
        timeout: Duration,
        allow_reconnect: bool,
    ) -> Result<Value, String> {
        let err = match self.request(op, params.clone(), timeout) {
            Ok(reply) => return Ok(reply),
            Err(err) => err,
        };
        let Some(transport) = self.transport.as_mut() else {
            return Err(err.message);
        };
        // A refused request (ok:false) keeps the session; only a dead process reconnects.
        if transport.is_alive() && !err.session_closed {
            return Err(err.message);
        }
        let stderr = self
            .transport
            .as_ref()
            .map(RemoteLink::settled_stderr)
            .unwrap_or_default();
        if allow_reconnect && self.reconnects_left > 0 {
            self.reconnects_left -= 1;
            if self.open().is_ok()
                && let Ok(reply) = self.request(op, params, timeout)
            {
                return Ok(reply);
            }
        }
        self.transport = None;
        Err(classify_ssh_error(&stderr, &self.connect.host))
    }

    /// The flattened file tree with the `expanded` folders open.
    fn tree(&mut self, expanded: &[String]) -> Result<Vec<RemoteEntry>, String> {
        let mut rows = Vec::new();
        self.collect_tree("", 0, expanded, &mut rows)?;
        Ok(rows)
    }

    fn collect_tree(
        &mut self,
        path: &str,
        depth: usize,
        expanded: &[String],
        rows: &mut Vec<RemoteEntry>,
    ) -> Result<(), String> {
        if depth > 6 {
            return Ok(());
        }
        let reply = self.call("list_dir", json!({"path": path}), REMOTE_TIMEOUT, true)?;
        let entries = reply
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for entry in entries {
            let Some(name) = entry.get("name").and_then(Value::as_str) else {
                continue;
            };
            let Some(entry_path) = entry.get("path").and_then(Value::as_str) else {
                continue;
            };
            let kind = entry
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("file")
                .to_owned();
            let is_dir = kind == "dir";
            let is_open = is_dir && expanded.iter().any(|item| item == entry_path);
            rows.push(RemoteEntry {
                name: name.to_owned(),
                path: entry_path.to_owned(),
                kind,
                size: entry.get("size").and_then(Value::as_u64).unwrap_or(0),
                depth,
                expanded: is_open,
            });
            if is_open {
                self.collect_tree(entry_path, depth + 1, expanded, rows)?;
            }
        }
        Ok(())
    }
}

impl State {
    /// What a worker needs to reach saved host `index`; `None` when it is gone.
    pub(crate) fn remote_connect_for(&mut self, index: usize) -> Option<RemoteConnect> {
        let host = self.remote_target(index)?;
        Some(self.remote_connect_to(&host))
    }

    pub(crate) fn remote_connect_to(&mut self, host: &RemoteHost) -> RemoteConnect {
        RemoteConnect {
            program: self.app.settings_ui.remote.program(),
            control_dir: self.ssh_control_dir(),
            host: host.host.clone(),
            config: host.clone(),
            env: self.askpass_env(),
        }
    }

    /// Say which host the link about to be opened came from (`None`: this computer).
    pub(crate) fn set_remote_link_origin(&mut self, origin: Option<HostKey>) {
        self.app.settings_ui.remote.link_origin = origin;
    }

    pub(crate) fn remote_link_origin(&self) -> Option<HostKey> {
        self.app.settings_ui.remote.link_origin.clone()
    }

    /// Open a `localhost` address of this computer, such as the local end of a forward.
    pub(crate) fn open_local_url(&mut self, url: &str) {
        self.set_remote_link_origin(None);
        let _ = self.open_web_link(url, self.terms.term.link_opener, false);
    }
    /// ControlMaster socket directory under the data dir.
    pub(crate) fn ssh_control_dir(&self) -> PathBuf {
        let dir = self.host.data_dir.join(SSH_DIR_NAME);
        let _ = lumen_core::fsutil::ensure_private_dir(&dir);
        dir
    }

    /// True for CLI, daemon and test states (no window, no terminal UI to open).
    #[must_use]
    pub const fn is_headless(&self) -> bool {
        self.host.headless
    }

    /// True when the administrator policy refuses connecting to `host`. False until the
    /// answer is in; connecting is refused either way.
    #[must_use]
    pub fn remote_host_blocked(&self, host: &RemoteHost) -> bool {
        let key = (host.host.clone(), host.ssh_options());
        self.app.settings_ui.remote.refused.get(&key) == Some(&true)
    }

    /// Ask about the saved hosts that have no answer yet, and take the answers that are in.
    pub(crate) fn poll_remote_locks(&mut self) -> bool {
        if let Some(job) = &self.app.settings_ui.remote.lock_job {
            let answers = match job.poll() {
                JobPoll::Pending => return false,
                JobPoll::Done(answers) => answers,
                JobPoll::Lost => Vec::new(),
            };
            self.app.settings_ui.remote.lock_job = None;
            let found = !answers.is_empty();
            self.app.settings_ui.remote.refused.extend(answers);
            return found;
        }
        let policy = lumen_common::admin_policy::current();
        if !policy.restricts_remote_hosts() {
            return false;
        }
        let control_dir = self.host.data_dir.join(SSH_DIR_NAME);
        let asked: Vec<(LockKey, Vec<String>)> = self
            .remote_hosts()
            .iter()
            .filter_map(|host| {
                let key = (host.host.clone(), host.ssh_options());
                (!self.app.settings_ui.remote.refused.contains_key(&key))
                    .then(|| (key, terminal_args(host, &control_dir, None, None)))
            })
            .collect();
        if asked.is_empty() {
            return false;
        }
        let program = self.app.settings_ui.remote.program();
        self.app.settings_ui.remote.lock_job = Some(Job::spawn(crate::i18n::inherit(move || {
            asked
                .into_iter()
                .map(|(key, args)| (key, policy.check_ssh_with(&program, &args).is_err()))
                .collect()
        })));
        false
    }

    pub(crate) fn remote_locks_pending(&self) -> bool {
        self.app.settings_ui.remote.lock_job.is_some()
    }

    /// Runtime state of every remote host session.
    #[must_use]
    pub fn remote_hosts_ui(&self) -> &RemoteHostsUi {
        &self.app.settings_ui.remote
    }

    /// Runtime session for saved host `index`.
    #[must_use]
    pub fn remote_session(&self, index: usize) -> Option<&RemoteSession> {
        self.app.settings_ui.remote.session(index)
    }

    /// Remote hosts with a live connection (sidebar status).
    pub fn remote_connected(&self) -> Vec<(&str, &str, RemoteStatus)> {
        self.app
            .settings_ui
            .remote
            .sessions()
            .filter(|session| session.status != RemoteStatus::Disconnected)
            .map(|session| {
                (
                    session.label.as_str(),
                    session.host.as_str(),
                    session.status,
                )
            })
            .collect()
    }

    /// Override the ssh executable for remote sessions (`None` restores `$LUMEN_SSH`/`ssh`).
    pub fn settings_set_remote_ssh_bin(&mut self, bin: Option<PathBuf>) {
        self.app.settings_ui.remote.set_ssh_bin(bin);
    }

    /// Saved host `index` and its ssh arguments, or an error when the host is gone.
    fn remote_target(&self, index: usize) -> Option<RemoteHost> {
        self.remote_hosts().get(index).cloned()
    }

    /// Run `work` for host `index` on a worker thread that owns the stdio session meanwhile, then
    /// `done` on the UI thread. `fresh` marks a connect (`false`) or reconnect (`true`): the
    /// session shows that status and starts with an empty tree. An action that arrives while one
    /// runs is dropped; the status line already reads "Working…".
    fn remote_run<T: Send + 'static>(
        &mut self,
        index: usize,
        fresh: Option<bool>,
        deadline: Duration,
        work: impl FnOnce(&mut RemoteWorker) -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut State, usize, T) + 'static,
    ) {
        let Some(host) = self.remote_target(index) else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        if !self.can_spawn_task() {
            return;
        }
        let connect = self.remote_connect_to(&host);
        let session = self
            .app
            .settings_ui
            .remote
            .slot(index, &host, &connect.program);
        if session.busy {
            return;
        }
        if let Some(reconnect) = fresh {
            session.transport = None;
            session.status = if reconnect {
                RemoteStatus::Reconnecting
            } else {
                RemoteStatus::Connecting
            };
            session.error = None;
            session.reconnect_attempts = if reconnect {
                session.reconnect_attempts.saturating_add(1)
            } else {
                0
            };
            session.tree.clear();
            session.expanded.clear();
        }
        session.busy = true;
        session.retry_at = None;
        let generation = session.generation;
        let mut worker = RemoteWorker {
            transport: session.transport.take(),
            connect,
            deadline: Instant::now() + deadline,
            reconnects_left: 1,
            opened: None,
            folder: session.workspace.clone(),
        };
        if worker.folder.is_none() {
            worker.folder = self
                .remote_hosts()
                .get(index)
                .map(HostKey::of)
                .and_then(|key| self.remote_store().folder(&key));
        }
        self.spawn_task(
            "ssh",
            move || {
                let result = work(&mut worker);
                (worker, result)
            },
            move |state, (worker, result)| {
                let gone = worker
                    .opened
                    .as_ref()
                    .and_then(|opened| opened.folder_gone.clone());
                // The host may have moved in the list while the action ran.
                let Some(index) = state.remote_settle(generation, worker, result.as_ref().err())
                else {
                    return;
                };
                match result {
                    Ok(value) => done(state, index, value),
                    Err(err) => state.status = StatusMessage::error(err),
                }
                if let Some(folder) = gone {
                    state.status = StatusMessage::error(crate::i18n::tr_with(
                        "terminal_browser.remote.folder_gone",
                        &[("path", &folder)],
                    ));
                }
                let pending = state
                    .app
                    .settings_ui
                    .remote
                    .session_mut(index)
                    .is_some_and(|session| std::mem::take(&mut session.refresh_pending));
                if pending {
                    state.settings_remote_refresh_tree(index);
                }
            },
        );
    }

    /// Take the session back from a finished worker and say where it is now. `None` when the
    /// session was closed or replaced meanwhile (the worker's connection is dropped and its
    /// result ignored).
    fn remote_settle(
        &mut self,
        generation: u64,
        worker: RemoteWorker,
        failure: Option<&String>,
    ) -> Option<usize> {
        let (index, session) = self
            .app
            .settings_ui
            .remote
            .sessions
            .iter_mut()
            .enumerate()
            .filter_map(|(index, slot)| Some((index, slot.as_mut()?)))
            .find(|(_, session)| session.generation == generation)?;
        session.busy = false;
        session.transport = worker.transport;
        let mut opened_now = false;
        if let Some(opened) = worker.opened {
            opened_now = session.transport.is_some();
            session.shell = opened.shell;
            session.version = opened.version;
            session.hostname = opened.hostname;
            session.workspace = opened.workspace;
            if let Some((root, workspaces)) = opened.workspaces {
                session.root = root;
                session.workspaces = workspaces;
            }
        }
        if session.transport.is_some() {
            session.status = RemoteStatus::Connected;
            session.error = None;
            session.wanted = true;
            session.reconnect_attempts = 0;
        } else if let Some(err) = failure {
            session.status = RemoteStatus::Failed;
            session.error = Some(crate::error_text::localize(err));
            if session.wanted && !permanent_ssh_error(err, &session.config) {
                session.retry_at = Some(Instant::now() + backoff(session.reconnect_attempts));
                session.status = RemoteStatus::Reconnecting;
            }
        }
        if opened_now {
            self.remote_host_connected(index);
        }
        Some(index)
    }

    /// A host answered: remember it for the next launch, start its saved forwards, follow the
    /// turns it still runs and ask for its ports.
    fn remote_host_connected(&mut self, index: usize) {
        let Some(key) = self.remote_hosts().get(index).map(HostKey::of) else {
            return;
        };
        if !self.remote_store().reconnect.contains(&key) {
            let remember = key.clone();
            self.edit_remote_store(|store| store.reconnect.push(remember));
        }
        self.app.settings_ui.remote.followed.clear();
        self.app.settings_ui.remote.turns.retry.clear();
        if self
            .remote_session(index)
            .is_some_and(|session| session.shell)
        {
            self.restore_port_forwards(&key);
            self.remote_refresh_ports();
        }
    }

    /// Connect again, once per launch, the hosts that were connected when the app closed.
    fn restore_remote_connections(&mut self) {
        if self.app.settings_ui.remote.restored || self.host.headless {
            return;
        }
        self.app.settings_ui.remote.restored = true;
        for key in self.remote_store().reconnect.clone() {
            if let Some(index) = self.remote_host_index(&key) {
                self.settings_remote_reconnect(index);
            }
        }
    }

    /// Connect saved host `index`: open the stdio session, list its workspaces and open a remote
    /// terminal in the host's workspace. This is the pane's **Connect** action. The work runs on
    /// a worker thread; the result lands on a later tick.
    pub fn settings_remote_connect(&mut self, index: usize) {
        self.remote_run(
            index,
            Some(false),
            REMOTE_ACTION_DEADLINE,
            |worker| {
                worker.open()?;
                Ok(worker.tree(&[]))
            },
            move |state, index, tree| {
                let label = state
                    .remote_session(index)
                    .map(|session| session.label.clone())
                    .unwrap_or_default();
                state.settings_remote_apply_tree(index, tree);
                state.settings_note(crate::i18n::tr_with(
                    "korean.msg.connected_to",
                    &[("label", &label)],
                ));
                if !state.host.headless {
                    state.settings_remote_terminal(index);
                }
            },
        );
    }

    /// Close the session for host `index`; a connect still running is abandoned.
    pub fn settings_remote_disconnect(&mut self, index: usize) {
        if let Some(key) = self.remote_hosts().get(index).map(HostKey::of) {
            // Turns keep running on the host; forwards stop but stay saved.
            self.detach_remote_turns(&key);
            self.stop_port_forwards(&key);
            self.edit_remote_store(|store| store.reconnect.retain(|host| *host != key));
        }
        let label = self
            .app
            .settings_ui
            .remote
            .session_mut(index)
            .map(|session| {
                session.disconnect();
                session.label.clone()
            });
        if let Some(label) = label {
            self.settings_note(crate::i18n::tr_with(
                "korean.msg.disconnected_from",
                &[("label", &label)],
            ));
        }
    }

    /// Re-open the session for host `index`; one automatic retry keeps transient failures quiet.
    pub fn settings_remote_reconnect(&mut self, index: usize) {
        self.remote_run(
            index,
            Some(true),
            REMOTE_ACTION_DEADLINE,
            |worker| {
                if worker.open().is_err() {
                    std::thread::sleep(Duration::from_millis(120));
                    worker.open()?;
                }
                Ok(worker.tree(&[]))
            },
            move |state, index, tree| {
                let label = state
                    .remote_session(index)
                    .map(|session| session.label.clone())
                    .unwrap_or_default();
                state.settings_remote_apply_tree(index, tree);
                state.settings_note(crate::i18n::tr_with(
                    "korean.msg.reconnected_to",
                    &[("label", &label)],
                ));
            },
        );
    }

    /// Open a remote terminal tab (`ssh -tt`, sharing the ControlMaster socket) for host `index`.
    pub fn settings_remote_terminal(&mut self, index: usize) {
        let Some(host) = self.remote_target(index) else {
            return;
        };
        // The built-in server runs its own prompt and refuses shell commands.
        let shell = self
            .remote_session(index)
            .is_none_or(|session| session.shell);
        let workspace = self
            .remote_session(index)
            .filter(|session| session.shell)
            .and_then(|session| session.workspace.clone());
        let session = shell.then(|| self.new_remote_shell(&host, workspace.as_deref()));
        self.open_remote_terminal(&host, workspace, session);
    }

    fn open_remote_terminal(
        &mut self,
        host: &RemoteHost,
        workspace: Option<String>,
        session: Option<String>,
    ) {
        let program = self.app.settings_ui.remote.program();
        let control_dir = self.ssh_control_dir();
        let args = terminal_args(host, &control_dir, workspace.as_deref(), session.as_deref());
        let remote = RemoteTerminal {
            host: host.host.clone(),
            port: host.port,
            jump_host: host.jump_host.clone(),
            workspace,
            session,
        };
        let title = self.remote_terminal_title(&remote);
        if let Err(reason) = crate::admin::check_ssh(&program, &args) {
            self.status = StatusMessage::error(reason);
            return;
        }
        match self.open_terminal_program(&program, &args, &[], &title) {
            Ok(()) => self.terms.term.remote = Some(remote),
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// The saved host a remote terminal was opened on, while it is still saved.
    pub(crate) fn saved_host(&self, remote: &RemoteTerminal) -> Option<&RemoteHost> {
        self.remote_hosts().iter().find(|host| {
            host.host == remote.host
                && host.port == remote.port
                && host.jump_host == remote.jump_host
        })
    }

    /// Tab title of a remote terminal: `label — host`.
    pub(crate) fn remote_terminal_title(&self, remote: &RemoteTerminal) -> String {
        match self.saved_host(remote) {
            Some(host) => format!("{} — {}", host.label, host.host),
            None => remote.host.clone(),
        }
    }

    /// Restart a remote tab: a new `ssh` session to the same host, never a local shell.
    pub(crate) fn reconnect_remote_terminal(&mut self, remote: &RemoteTerminal) {
        let Some(host) = self.saved_host(remote).cloned() else {
            self.status = StatusMessage::error(crate::i18n::tr("settings_a.remote.host_gone"));
            return;
        };
        if let Some(mut session) = self.terms.term.session.take() {
            session.kill();
        }
        self.open_remote_terminal(&host, remote.workspace.clone(), remote.session.clone());
    }

    /// Notice sessions and port forwards whose `ssh` died, so no host stays "Connected" after its
    /// connection is gone. True when something changed.
    pub(crate) fn remote_poll(&mut self) -> bool {
        self.restore_remote_connections();
        let mut changed = self.poll_askpass();
        changed |= self.poll_remote_turns();
        for session in self.app.settings_ui.remote.sessions.iter_mut().flatten() {
            if session.busy {
                continue;
            }
            if let Some(transport) = session.transport.as_mut()
                && !transport.is_alive()
            {
                let stderr = transport.stderr_text();
                session.transport = None;
                session.status = RemoteStatus::Failed;
                let error = classify_ssh_error(&stderr, &session.host);
                if session.wanted && !permanent_ssh_error(&error, &session.config) {
                    session.retry_at = Some(Instant::now() + backoff(session.reconnect_attempts));
                    session.status = RemoteStatus::Reconnecting;
                }
                session.error = Some(crate::error_text::localize(&error));
                changed = true;
            }
            if let Some(forward) = session.forward.as_mut()
                && !matches!(forward.child.try_wait(), Ok(None))
            {
                session.forward = None;
                changed = true;
            }
        }
        let due: Vec<usize> = self
            .app
            .settings_ui
            .remote
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, slot)| {
                slot.as_ref().is_some_and(|session| {
                    !session.busy && session.retry_at.is_some_and(|at| at <= Instant::now())
                })
            })
            .map(|(index, _)| index)
            .collect();
        for index in due {
            self.settings_remote_reconnect(index);
            changed = true;
        }
        changed |= self.poll_remote_mentions();
        changed
    }

    /// Open remote workspace `path` on host `index`: switch the remote session there and load its
    /// file tree.
    pub fn settings_remote_open_workspace(&mut self, index: usize, path: &str) {
        let path = path.to_owned();
        self.remote_run(
            index,
            None,
            REMOTE_ACTION_DEADLINE,
            {
                let path = path.clone();
                move |worker| {
                    let reply = worker.call(
                        "open_workspace",
                        json!({"path": path}),
                        REMOTE_TIMEOUT,
                        true,
                    )?;
                    let workspace = reply
                        .get("workspace")
                        .and_then(Value::as_str)
                        .unwrap_or(&path)
                        .to_owned();
                    Ok((workspace, worker.tree(&[])))
                }
            },
            move |state, index, (workspace, tree)| {
                if let Some(session) = state.app.settings_ui.remote.session_mut(index) {
                    session.workspace = Some(workspace.clone());
                    for item in &mut session.workspaces {
                        item.active = item.path == workspace;
                    }
                    session.expanded.clear();
                }
                if let Some(key) = state.remote_hosts().get(index).map(HostKey::of) {
                    let folder = workspace.clone();
                    state.edit_remote_store(|store| store.remember_folder(&key, folder));
                }
                state.settings_remote_apply_tree(index, tree);
                state.settings_note(crate::i18n::tr_with(
                    "korean.msg.opened_remotely",
                    &[("a1", &(short_path(&workspace)))],
                ));
            },
        );
    }

    /// Reload the flattened remote file tree (expanded folders included).
    pub fn settings_remote_refresh_tree(&mut self, index: usize) {
        let expanded = self
            .remote_session(index)
            .map(|session| session.expanded.clone())
            .unwrap_or_default();
        self.remote_run(
            index,
            None,
            REMOTE_ACTION_DEADLINE,
            move |worker| Ok(worker.tree(&expanded)),
            |state, index, tree| state.settings_remote_apply_tree(index, tree),
        );
    }

    /// Show a loaded tree, or the error that stopped loading it.
    fn settings_remote_apply_tree(&mut self, index: usize, tree: Result<Vec<RemoteEntry>, String>) {
        match tree {
            Ok(rows) => {
                if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
                    session.tree = rows;
                }
            }
            Err(err) => self.status = StatusMessage::error(err),
        }
    }

    /// Expand or collapse remote directory `path` in the file tree.
    pub fn settings_remote_toggle_dir(&mut self, index: usize, path: &str) {
        let is_dir = self
            .remote_session(index)
            .and_then(|session| session.tree.iter().find(|entry| entry.path == path))
            .is_some_and(|entry| entry.kind == "dir");
        if !is_dir {
            return;
        }
        if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
            if let Some(at) = session.expanded.iter().position(|item| item == path) {
                session.expanded.remove(at);
            } else {
                session.expanded.push(path.to_owned());
            }
        }
        if let Some(session) = self.app.settings_ui.remote.session_mut(index)
            && session.busy
        {
            session.refresh_pending = true;
        }
        self.settings_remote_refresh_tree(index);
    }

    /// Start `ssh -N -L 127.0.0.1:<local>:127.0.0.1:7341` to host `index`, for the companion on
    /// the remote loopback.
    pub fn settings_remote_start_forward(&mut self, index: usize) {
        let Some(host) = self.remote_target(index) else {
            return;
        };
        let program = self.app.settings_ui.remote.program();
        let env = self.askpass_env();
        let _ = self.app.settings_ui.remote.slot(index, &host, &program);
        let Some(local_port) = free_local_port() else {
            self.status = StatusMessage::error(crate::i18n::tr("state.msg.no_free_ssh_port"));
            return;
        };
        let args = forward_args(&host, local_port, REMOTE_COMPANION_PORT);
        if let Err(reason) = crate::admin::check_ssh(&program, &args) {
            self.status = StatusMessage::error(reason);
            return;
        }
        let child = match lumen_common::proc::command(lumen_common::host::program(&program))
            .args(&args)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) => {
                self.status = StatusMessage::error(crate::i18n::tr_args(
                    "state.msg.program_failed_to_run",
                    &[
                        ("program", crate::i18n::Arg::Str(&program)),
                        ("err", crate::i18n::Arg::Str(&err.to_string())),
                    ],
                ));
                return;
            }
        };
        if let Some(session) = self.app.settings_ui.remote.session_mut(index) {
            if let Some(old) = session.forward.take() {
                old.stop();
            }
            session.forward = Some(Forward {
                child,
                url: format!("http://127.0.0.1:{local_port}"),
            });
        }
        self.settings_note(crate::i18n::tr_with(
            "korean.msg.ssh_forward_http_127_0_0_1",
            &[
                ("local_port", &local_port),
                ("a1", &(host_address(&host.host))),
                ("a2", &REMOTE_COMPANION_PORT),
            ],
        ));
    }

    /// Stop the `-L` port forward of host `index`.
    pub fn settings_remote_stop_forward(&mut self, index: usize) {
        if let Some(session) = self.app.settings_ui.remote.session_mut(index)
            && let Some(forward) = session.forward.take()
        {
            forward.stop();
        }
    }

    /// Copy the forwarded address or the remote workspace path for host `index`.
    /// Focus the Add host fields from the Remote account section.
    pub fn settings_remote_focus_add(&mut self) {
        self.app.settings_ui.remote.set_editing(None);
        self.edit_pane_prefs(|p| p.remote_dialog_open = true);
        self.settings_set_text(crate::SettingsField::RemoteHost, "");
        self.settings_set_text(crate::SettingsField::RemoteLabel, "");
        self.settings_set_text(crate::SettingsField::RemotePort, "");
        self.settings_set_text(crate::SettingsField::RemoteIdentity, "");
        self.settings_set_text(crate::SettingsField::RemoteJump, "");
        self.settings_focus_field(crate::SettingsField::RemoteHost);
    }

    pub fn settings_remote_dialog_close(&mut self) {
        self.app.settings_ui.remote.set_editing(None);
        self.edit_pane_prefs(|p| p.remote_dialog_open = false);
        self.settings_blur();
    }

    pub fn settings_remote_copy_forward_url(&mut self, index: usize) {
        let url = self
            .remote_session(index)
            .and_then(|session| session.forward_url().map(str::to_owned));
        if let Some(url) = url {
            self.clipboard_set(&url);
            self.settings_note(crate::i18n::tr("korean.msg.forward_address_copied"));
        }
    }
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

#[cfg(test)]
mod tests;
