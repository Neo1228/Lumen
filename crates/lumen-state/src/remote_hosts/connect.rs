//! SSH command lines and the connect handshake.

use super::*;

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
pub(crate) fn can_multiplex(control_dir: &Path) -> bool {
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

pub(crate) fn command_missing(stderr: &str) -> bool {
    stderr.contains("lumen: command not found")
        || stderr.contains("lumen: not found")
        || stderr.contains("Unknown command: lumen")
}

/// Everything needed to start an `ssh` process to one host from a worker thread.
#[derive(Clone)]
pub(crate) struct RemoteConnect {
    pub program: String,
    pub(crate) control_dir: PathBuf,
    pub(crate) config: RemoteHost,
    /// The address, for messages.
    pub host: String,
    /// Askpass variables, when there is a window to ask in.
    pub env: Vec<(String, String)>,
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

/// Wait before reconnect attempt `attempts + 1`: 2 s doubling up to a minute.
pub(crate) fn backoff(attempts: u32) -> Duration {
    Duration::from_secs((2_u64 << attempts.min(5)).min(60))
}

/// A failure that retrying cannot fix: the key or the login was refused.
pub(crate) fn permanent_ssh_error(error: &str, host: &RemoteHost) -> bool {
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
pub(crate) const TAILSCALE_SSH_DENIED: &str = "tailnet policy does not permit you";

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
    pub(crate) fn greeting_timeout(&self) -> Duration {
        if self.env.is_empty() {
            REMOTE_TIMEOUT
        } else {
            askpass::ASKPASS_WAIT
        }
    }

    /// Start a stdio session and greet it, retrying with the usual install folders on `PATH`.
    pub(crate) fn greet(&self) -> Result<(RemoteLink, Value), String> {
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
