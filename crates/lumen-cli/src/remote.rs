//! SSH remote companion mode for Lumen.
//!
//! Runs a headless Lumen session over SSH so phones/tablets (Termius, Blink,
//! ConnectBot, …) can prompt agents, inspect files/diffs and approve tools.

use crate::error::CliError;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use lumen_provider::ApprovalDecision;

mod sanitize;
mod stdio;
use lumen_core::session::RoleKind;
use lumen_remote::{
    RemoteChannel, RemoteConfig, ensure_host_key, ensure_password_file, load_authorized_keys,
};
use lumen_state::State;
use sanitize::{plain, plain_line};

/// Loopback host the SSH REPL listens on unless `--bind` says otherwise.
const DEFAULT_REMOTE_HOST: &str = "127.0.0.1";
/// Loopback port the SSH REPL listens on unless `--bind` says otherwise.
const DEFAULT_REMOTE_PORT: u16 = 2222;
/// Environment variable overriding the generated SSH login password.
const REMOTE_PASSWORD_ENV: &str = "LUMEN_REMOTE_PASSWORD";
/// File in the data directory holding the persistent SSH host key.
const HOST_KEY_FILE: &str = "ssh_host_ed25519_key";
/// File in the data directory listing authorized public keys.
const AUTHORIZED_KEYS_FILE: &str = "authorized_keys";
/// File in the data directory holding the generated login password.
const PASSWORD_FILE: &str = "remote_password";
/// Longest input line accepted from an SSH client, in bytes.
const MAX_LINE_BYTES: usize = 16_000;

/// Parsed `lumen remote` command line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RemoteCommand {
    Help,
    Serve {
        bind: String,
        workspace: Option<PathBuf>,
        /// Print the generated login password (off by default: logs and scrollback keep it).
        show_password: bool,
    },
    /// JSON-over-stdio transport for an SSH workspace connection (`ssh host -- lumen remote --stdio`).
    Stdio {
        workspace: Option<PathBuf>,
        data_dir: Option<PathBuf>,
    },
}

/// Parse `lumen remote [--bind ADDR] [--workspace DIR]`; an `Err` is a usage error (exit 2).
pub(crate) fn parse_cli(args: &[String]) -> Result<RemoteCommand, CliError> {
    let mut bind = default_remote_bind();
    let mut workspace: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut show_password = false;
    let mut stdio = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--show-password" => show_password = true,
            "--stdio" => stdio = true,
            "--data-dir" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err("--data-dir requires a directory".to_owned().into());
                };
                data_dir = Some(PathBuf::from(value));
            }
            "--bind" | "-b" => {
                index += 1;
                bind = args
                    .get(index)
                    .cloned()
                    .ok_or_else(|| "--bind requires an address".to_owned())?;
                if std::net::ToSocketAddrs::to_socket_addrs(&bind).is_err() {
                    return Err(
                        format!("invalid --bind address '{bind}', expected host:port").into(),
                    );
                }
            }
            "--workspace" | "-w" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err("--workspace requires a directory".to_owned().into());
                };
                workspace = Some(PathBuf::from(value));
            }
            "--help" | "-h" => return Ok(RemoteCommand::Help),
            other => return Err(format!("unknown remote argument: {other}").into()),
        }
        index += 1;
    }
    if let Some(dir) = &workspace
        && !dir.is_dir()
    {
        return Err(format!("workspace is not a directory: {}", dir.display()).into());
    }
    if stdio {
        if show_password {
            return Err("--stdio cannot be combined with --show-password".into());
        }
        if bind != default_remote_bind() {
            return Err("--stdio cannot be combined with --bind".into());
        }
        return Ok(RemoteCommand::Stdio {
            workspace,
            data_dir,
        });
    }
    Ok(RemoteCommand::Serve {
        bind,
        workspace,
        show_password,
    })
}

/// Entry point for `lumen remote`; runtime failures only (arguments were checked by `parse_cli`).
pub(crate) fn run_cli(command: RemoteCommand) -> Result<(), CliError> {
    match command {
        RemoteCommand::Help => {
            println!(
                "Usage: lumen remote [--bind {}] [--workspace DIR] [--show-password]",
                default_remote_bind()
            );
            println!(
                "  Serves an SSH session REPL for mobile and server use, sharing the Lumen data dir"
            );
            println!(
                "  Auth: authorized_keys or the generated remote_password file in the data dir"
            );
            println!(
                "  --stdio: serve the JSON line protocol on stdin/stdout for an SSH workspace connection"
            );
            println!("           (run over ssh; no listener, no password, ssh_config host keys)");
            println!("  --data-dir DIR: data directory for --stdio (default: the Lumen data dir)");
            Ok(())
        }
        RemoteCommand::Serve {
            bind,
            workspace,
            show_password,
        } => serve(bind, workspace, show_password),
        RemoteCommand::Stdio {
            workspace,
            data_dir,
        } => {
            let data_dir = data_dir.unwrap_or_else(lumen_state::default_data_dir);
            let stdin = std::io::BufReader::new(std::io::stdin());
            let stdout = std::io::stdout();
            stdio::serve_blocking(stdin, stdout.lock(), &data_dir, workspace)
                .map_err(|err| err.into())
        }
    }
}

fn serve(bind: String, workspace: Option<PathBuf>, show_password: bool) -> Result<(), CliError> {
    let data_dir = lumen_state::default_data_dir();
    fs::create_dir_all(&data_dir).map_err(|err| format!("could not create data dir: {err}"))?;
    let host_key_path = data_dir.join(HOST_KEY_FILE);
    let authorized_keys_path = data_dir.join(AUTHORIZED_KEYS_FILE);
    ensure_host_key(&host_key_path).map_err(|err| err.to_string())?;
    let authorized = load_authorized_keys(&authorized_keys_path).map_err(|err| err.to_string())?;
    let password = match lumen_common::proc::login_env::var(REMOTE_PASSWORD_ENV) {
        Ok(value) if !value.trim().is_empty() => value.trim().to_owned(),
        _ => ensure_password_file(&data_dir.join(PASSWORD_FILE)).map_err(|err| err.to_string())?,
    };
    let workspace = workspace
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let workspace = lumen_core::paths::canonicalize(&workspace).unwrap_or(workspace);

    println!("Lumen remote SSH server");
    println!("  bind:           {bind}");
    if let Some(ip) = local_ip()
        && let Some(port) = bind.rsplit_once(':').map(|(_, p)| p)
    {
        println!("  LAN address:    ssh -p {port} lumen@{ip}");
    }
    println!("  workspace:      {}", workspace.display());
    println!("  data dir:       {}", data_dir.display());
    println!(
        "  authorized:     {} at {}",
        lumen_provider::count_noun(authorized.len(), "key", "keys"),
        authorized_keys_path.display()
    );
    if show_password {
        println!(
            "  password:       {password}  (stored in {})",
            data_dir.join(PASSWORD_FILE).display()
        );
    } else {
        // Terminal scrollback, screen recordings and CI logs keep what is printed here.
        println!(
            "  password:       stored in {} (not shown; pass --show-password once to print it)",
            data_dir.join(PASSWORD_FILE).display()
        );
    }
    if !is_loopback(&bind) {
        println!(
            "  warning:        {bind} is reachable from the network. SSH encrypts the session, but a \
             password can be guessed: prefer keys in the authorized_keys file above."
        );
    }
    println!("  iOS/Android:    use any SSH client (Termius, Blink, ConnectBot) with user 'lumen'");
    println!(
        "  One-line:       ssh -p {} lumen@{}",
        port_from_bind(&bind).unwrap_or(DEFAULT_REMOTE_PORT),
        local_ip().unwrap_or_else(|| "127.0.0.1".into())
    );
    println!("  Tip: press Ctrl-C to stop/clear, /approve or /deny for tool approvals.");

    let config = RemoteConfig {
        bind,
        host_key_path,
        authorized_keys_path,
        password: Some(password),
    };
    // `serve_blocking` never returns on its own: on SIGTERM/SIGINT/SIGHUP the sessions get a moment
    // to leave their loops (which flushes each session's state), then the process ends.
    lumen_core::shutdown::install();
    let _ = std::thread::Builder::new()
        .name("lumen-remote-shutdown".to_owned())
        .spawn(|| {
            while !lumen_core::shutdown::requested() {
                std::thread::sleep(Duration::from_millis(100));
            }
            std::thread::sleep(Duration::from_millis(1500));
            std::process::exit(0);
        });
    Ok(lumen_remote::serve_blocking(config, move |channel| {
        let data_dir = data_dir.clone();
        let workspace = workspace.clone();
        std::thread::spawn(move || {
            if channel.stdio {
                if let Err(err) = stdio::serve_channel(channel, &data_dir, workspace) {
                    eprintln!("lumen remote: {err}");
                }
            } else {
                repl_loop(channel, data_dir, workspace);
            }
        });
    })
    .map_err(|err| err.to_string())?)
}

/// Does `bind` (`host:port`) listen on the loopback interface only?
fn is_loopback(bind: &str) -> bool {
    let host = bind.rsplit_once(':').map_or(bind, |(host, _)| host);
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

fn default_remote_bind() -> String {
    format!("{DEFAULT_REMOTE_HOST}:{DEFAULT_REMOTE_PORT}")
}

fn port_from_bind(bind: &str) -> Option<u16> {
    bind.rsplit_once(':').and_then(|(_, p)| p.parse().ok())
}

fn local_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    socket.local_addr().ok().map(|addr| addr.ip().to_string())
}

/// Slash commands a remote client may run; the others are refused (see `handle_line`).
const REMOTE_COMMANDS: &[&str] = &[
    "/new",
    "/sessions",
    "/open",
    "/diff",
    "/git",
    "/spawn",
    "/agents",
    "/approvals",
    "/keepawake",
];

/// What a remote line (already trimmed, not a quit/stop/approval word) is.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// An allowed slash command for the app.
    Command,
    /// A `!shell` line or a slash command remote clients may not run, with the reason.
    Refused(&'static str),
    /// Plain text for the model.
    Prompt,
}

/// Decide what `trimmed` is. The composer behind `State::submit_text` runs `!shell` lines and
/// every slash command (`/run`, `/rm`, `/cd`, ...), so anything outside [`REMOTE_COMMANDS`]
/// that looks like a command is refused here rather than forwarded.
fn route(trimmed: &str) -> Route {
    if lumen_core::text::is_slash_command(trimmed) {
        let mut words = trimmed.split_whitespace();
        let word = words.next().unwrap_or("");
        if word == "/approvals"
            && words.next().is_some_and(|mode| {
                matches!(mode.to_ascii_lowercase().as_str(), "auto" | "on" | "allow")
            })
        {
            return Route::Refused(
                "turning approvals off from a remote session is not allowed; change it on the desktop",
            );
        }
        if REMOTE_COMMANDS.contains(&word) {
            return Route::Command;
        }
    }
    match crate::prompt::command_like(trimmed) {
        Some(reason) => Route::Refused(reason),
        None => Route::Prompt,
    }
}

/// Longest the REPL waits for input while a turn, agent or background task is running: output
/// and approvals are polled this often.
const BUSY_POLL: Duration = Duration::from_millis(50);
/// Longest it waits when nothing is running: only the debounced save needs a tick.
const IDLE_POLL: Duration = Duration::from_millis(500);

/// How long to block on the SSH input channel before the next `tick`: a keystroke wakes the loop
/// at once, so an idle connection costs two wakeups a second instead of twenty.
fn input_wait(state: &State) -> Duration {
    if state.busy() || state.has_pending_io() || state.active_agents() > 0 {
        BUSY_POLL
    } else {
        IDLE_POLL
    }
}

/// Raw SSH input as text: ANSI escape sequences are dropped (arrows, CSI, OSC) so they never pollute
/// the line editor, and UTF-8 split across packets is reassembled. State survives between chunks, so a
/// sequence split across SSH packets is still ignored.
#[derive(Debug, Default)]
struct InputDecoder {
    utf8_pending: Vec<u8>,
    /// 0 outside a sequence, 1 after ESC, 2 CSI, 3 SS3, 4 OSC, 5 ESC inside an OSC.
    escape_state: u8,
}

impl InputDecoder {
    /// The text pieces `bytes` completes, in order.
    fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut pieces = Vec::new();
        for &byte in bytes {
            if self.escape_state != 0 || byte == 0x1b {
                self.escape_state = match (self.escape_state, byte) {
                    (0, _) => 1,
                    (1, b'[') => 2,
                    (1, b'O') => 3,
                    (1, b']') => 4,
                    (1, b'\x1b') => 1,
                    (1, _) => 0,
                    (2, byte) if (0x40..=0x7e).contains(&byte) => 0,
                    (2, b'\x1b') => 1,
                    (2, _) => 2,
                    (3, _) => 0,
                    (4, 0x07) => 0,
                    (4, 0x1b) => 5,
                    (4, _) => 4,
                    (5, b'\\') => 0,
                    (5, 0x1b) => 5,
                    (5, _) => 4,
                    _ => 0,
                };
                continue;
            }
            self.utf8_pending.push(byte);
            self.drain_complete(&mut pieces);
        }
        pieces
    }

    /// Move every complete character out of `utf8_pending`; keep an incomplete tail for the next byte.
    fn drain_complete(&mut self, pieces: &mut Vec<String>) {
        loop {
            match std::str::from_utf8(&self.utf8_pending) {
                Ok(text) => {
                    pieces.push(text.to_owned());
                    self.utf8_pending.clear();
                    return;
                }
                Err(err) => {
                    let valid = err.valid_up_to();
                    if valid > 0 {
                        pieces.push(
                            String::from_utf8_lossy(&self.utf8_pending[..valid]).into_owned(),
                        );
                        self.utf8_pending.drain(..valid);
                    } else if let Some(invalid) = err.error_len() {
                        self.utf8_pending.drain(..invalid);
                    } else {
                        if self.utf8_pending.len() > 4 {
                            self.utf8_pending.clear();
                        }
                        return;
                    }
                }
            }
        }
    }
}

/// Why a typed yes does not allow request `id`; `without_viewing` when it was `/approve unseen`.
fn not_approved(state: &State, id: u64, without_viewing: bool) -> Option<String> {
    if state.approval_cut_short(id) {
        return Some("Not approved: it cannot be shown in full. Type /deny".to_owned());
    }
    let unseen = state.approval_unseen(id);
    (!without_viewing && !unseen.is_empty()).then(|| {
        format!(
            "Not approved: {} cannot be shown. Type /approve unseen or /deny",
            plain_line(&unseen.join(", "))
        )
    })
}

/// One SSH connection's REPL: its own `State` plus what it has already printed to the client.
struct Repl {
    state: State,
    channel: RemoteChannel,
    /// The line being typed.
    line: String,
    skip_lf: bool,
    session_id: String,
    /// Bytes of each message of the active session already sent to the client.
    printed_lens: Vec<usize>,
    was_busy: bool,
    /// The request whose words were last printed in full: the only one `/approve` answers.
    printed: Option<u64>,
    last_viewer: Option<(String, String, usize)>,
    last_agent_status: Vec<(u32, String)>,
    /// Exactly one prompt is shown per idle moment: raised by anything that ends a line or a turn and
    /// lowered when the prompt is printed (see `show_prompt_when_idle`).
    needs_prompt: bool,
}

impl Repl {
    fn new(channel: RemoteChannel, data_dir: PathBuf, workspace: &Path) -> Self {
        let mut state = State::headless_with_data_dir(data_dir);
        // Each SSH connection owns its sessions only: it must not consume the desktop's CLI
        // queue or automations, and must not overwrite desktop settings when it saves.
        state.set_external_polling(false);
        state.set_session_only_writer(true);
        // This terminal echoes what is typed.
        state.refuse_secrets(
            "a secret cannot be typed in the SSH terminal; it has to be set on that machine",
        );
        if workspace.is_dir() {
            let workspace = lumen_core::paths::canonicalize(workspace)
                .unwrap_or_else(|_| workspace.to_path_buf());
            state.set_headless_workspace(workspace);
        }
        let session_id = state
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        let printed_lens = state
            .active_session()
            .map(|session| session.messages.iter().map(|msg| msg.text.len()).collect())
            .unwrap_or_default();
        let was_busy = state.is_active();
        Self {
            state,
            channel,
            line: String::new(),
            skip_lf: false,
            session_id,
            printed_lens,
            was_busy,
            printed: None,
            last_viewer: None,
            last_agent_status: Vec::new(),
            needs_prompt: true,
        }
    }

    fn send(&self, text: &str) {
        send(&self.channel, text);
    }

    fn greet(&mut self) {
        self.send("\x1b[1;36mLumen remote\x1b[0m over SSH. Type a prompt or /help.\r\n");
        self.send(
            "Commands: /help · /stop · /new · /sessions · /open <path> · /diff · /git · /spawn · /approve · /deny · /quit\r\n",
        );
        self.show_prompt_when_idle();
    }

    /// Print `lumen> ` once, when it was asked for and nothing is running or waiting on the user.
    fn show_prompt_when_idle(&mut self) {
        if self.needs_prompt
            && !self.state.busy()
            && !self.state.has_pending_io()
            && self.state.pending_approvals().is_empty()
        {
            self.send("lumen> ");
            self.needs_prompt = false;
        }
    }

    /// Run one step of the app and show what it produced.
    fn settle(&mut self) {
        self.state.tick();
        self.show_output();
        self.was_busy = self.state.busy() || self.state.has_pending_io();
    }

    fn show_output(&mut self) {
        self.drain_messages();
        self.maybe_print_viewer();
    }

    /// Everything that happens between keystrokes: app tick, new output, agent and approval notices,
    /// the "ready" line and the prompt.
    fn poll(&mut self) {
        self.state.tick();
        self.show_output();
        self.announce_agents();
        self.announce_approvals();
        let busy = self.state.busy() || self.state.has_pending_io();
        if self.was_busy && !busy {
            self.send(&format!(
                "\r\n\x1b[2m[ready · {}]\x1b[0m\r\n",
                plain_line(&self.state.usage_line())
            ));
            self.was_busy = false;
            self.needs_prompt = true;
        } else if busy {
            self.was_busy = true;
        }
        self.show_prompt_when_idle();
    }

    fn announce_agents(&mut self) {
        for run in self.state.agents() {
            let status = run.status.label().to_owned();
            let previous = self
                .last_agent_status
                .iter()
                .find(|(id, _)| *id == run.id)
                .map(|(_, status)| status.as_str());
            if previous == Some(status.as_str()) {
                continue;
            }
            if let Some(slot) = self
                .last_agent_status
                .iter_mut()
                .find(|(id, _)| *id == run.id)
            {
                slot.1 = status;
            } else {
                self.last_agent_status.push((run.id, status));
            }
            if run.status != lumen_state::RunState::Running {
                send(
                    &self.channel,
                    &format!(
                        "\r\n\x1b[1;36m[agent #{} {}]\x1b[0m {}\r\n{}",
                        run.id,
                        run.status.label(),
                        plain_line(&run.title),
                        plain(&run.output).replace('\n', "\r\n")
                    ),
                );
            }
        }
    }

    fn announce_approvals(&mut self) {
        let approvals = self.state.pending_approvals();
        let first = approvals.first().map(|item| item.id);
        if first == self.printed {
            return;
        }
        self.printed = first;
        let Some(item) = approvals.first() else {
            return;
        };
        // Everything it would run or write, hidden characters shown: nothing is stripped that
        // could be part of what gets approved.
        let mut words = lumen_core::visible::reveal(&item.detail).into_owned();
        if let Some(diff) = item.diff() {
            words.push('\n');
            words.push_str(&lumen_core::visible::reveal(
                &lumen_state::approval_reading::approval_preview_text(diff),
            ));
        }
        let answers = if self.state.approval_cut_short(item.id) {
            "it cannot be shown in full: type /deny"
        } else if !self.state.approval_unseen(item.id).is_empty() {
            "some of it cannot be shown: type /approve unseen or /deny"
        } else {
            "type /approve or /deny"
        };
        self.send(&format!(
            "\r\n\x1b[1;33m[approval] {}\x1b[0m\r\n{}\r\n\x1b[1;33m{answers}\x1b[0m\r\n",
            plain_line(&item.tool),
            words.replace('\r', "").replace('\n', "\r\n")
        ));
    }

    /// Edit the line with `text`; `false` ends the session.
    fn process_text(&mut self, text: &str) -> bool {
        for ch in text.chars() {
            if self.skip_lf && ch == '\n' {
                self.skip_lf = false;
                continue;
            }
            self.skip_lf = false;
            match ch {
                '\r' | '\n' => {
                    self.skip_lf = ch == '\r';
                    self.send("\r\n");
                    let submitted = std::mem::take(&mut self.line);
                    if !self.handle_line(&submitted) {
                        return false;
                    }
                    self.needs_prompt = true;
                }
                '\u{7f}' | '\u{8}' => {
                    if self.line.pop().is_some() {
                        self.send("\x08 \x08");
                    }
                }
                '\u{3}' => {
                    if self.state.is_active() {
                        self.state.stop();
                        self.send("^C stopped\r\n");
                    } else {
                        self.line.clear();
                        self.send("^C\r\n");
                        self.needs_prompt = true;
                    }
                    self.printed_lens.clear();
                }
                '\u{4}' => {
                    if self.line.is_empty() {
                        return false;
                    }
                }
                ch if !ch.is_control() && self.line.len() < MAX_LINE_BYTES => {
                    self.line.push(ch);
                    let mut buf = [0u8; 4];
                    self.send(ch.encode_utf8(&mut buf));
                }
                _ => {}
            }
        }
        true
    }

    /// Act on one submitted line; `false` ends the session.
    fn handle_line(&mut self, line: &str) -> bool {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return true;
        }
        let pending = self.state.pending_approvals();
        if !pending.is_empty() {
            if matches!(trimmed, "/quit" | "/exit" | "/logout") {
                self.send("Bye.\r\n");
                return false;
            }
            if trimmed == "/stop" {
                self.state.stop();
                self.printed = None;
                self.send("Stopped.\r\n");
                return true;
            }
            let word = trimmed.to_ascii_lowercase();
            let without_viewing = word == "/approve unseen";
            let decision = match word.as_str() {
                "/approve" | "/approve y" | "/approve unseen" | "y" | "yes" | "/y" => {
                    Some(ApprovalDecision::Approve)
                }
                "/deny" | "/deny n" | "n" | "no" | "/n" => Some(ApprovalDecision::Deny),
                _ => None,
            };
            if let Some(decision) = decision {
                if let Some(item) = pending.first() {
                    // A yes answers only words that were printed here, all of them.
                    if decision.is_approved() {
                        if self.printed != Some(item.id) {
                            self.announce_approvals();
                            return true;
                        }
                        if let Some(why) = not_approved(&self.state, item.id, without_viewing) {
                            self.send(&format!("{why}\r\n"));
                            return true;
                        }
                    }
                    self.state
                        .decide_approval_from(item.id, decision.clone(), "remote");
                    self.send(&format!(
                        "[approval] {} #{}\r\n",
                        decision_word(&decision),
                        item.id
                    ));
                }
                return true;
            }
            self.send("Approval pending: type /approve or /deny\r\n");
            return true;
        }
        match trimmed {
            "/quit" | "/exit" | "/logout" => {
                self.send("Bye.\r\n");
                return false;
            }
            "/stop" => {
                self.state.stop();
                return true;
            }
            "/help" => {
                self.send(
                    "Remote commands:\r\n  /new · /sessions · /open <path> · /diff [staged] · /git status|stage|commit|push|pr\r\n  /spawn <role> <prompt> · /agents · /approvals auto|ask|deny · /keepawake off|busy|always\r\n  /approve · /deny · /stop · /quit\r\n  Anything else is sent to the Lumen agent in the active session.\r\n",
                );
                return true;
            }
            "/approve" | "/deny" | "/y" | "/n" => {
                self.send("No pending approval.\r\n");
                return true;
            }
            _ => {}
        }
        match route(trimmed) {
            Route::Command => {
                self.state.handle_command(trimmed);
                self.settle();
                return true;
            }
            Route::Refused(reason) => {
                self.send(&format!("Not available remotely: {reason}. Try /help\r\n"));
                return true;
            }
            Route::Prompt => {}
        }
        if !self.state.busy() {
            self.state.send_prompt_text(line);
        } else {
            self.send("Busy — wait, /stop, or /approve\r\n");
        }
        self.settle();
        true
    }

    fn drain_messages(&mut self) {
        let current_id = self
            .state
            .active_session()
            .map(|session| session.id.clone())
            .unwrap_or_default();
        if current_id != self.session_id {
            self.session_id = current_id;
            if let Some(session) = self.state.active_session() {
                self.printed_lens.clear();
                self.printed_lens.resize(session.messages.len(), 0);
                for (index, msg) in session.messages.iter().enumerate().rev().take(4).rev() {
                    if msg.role == RoleKind::User {
                        send(
                            &self.channel,
                            &format!("\x1b[2m> {}\x1b[0m\r\n", plain_line(&msg.text)),
                        );
                    } else {
                        send(
                            &self.channel,
                            &format!("{}\r\n", plain(&msg.text).replace('\n', "\r\n")),
                        );
                    }
                    if let Some(slot) = self.printed_lens.get_mut(index) {
                        *slot = msg.text.len();
                    }
                }
            }
        }
        let Some(session) = self.state.active_session() else {
            return;
        };
        if self.printed_lens.len() > session.messages.len() {
            self.printed_lens.clear();
        }
        if self.printed_lens.len() < session.messages.len() {
            self.printed_lens.resize(session.messages.len(), 0);
        }
        for (index, msg) in session.messages.iter().enumerate() {
            let Some(printed) = self.printed_lens.get_mut(index) else {
                continue;
            };
            if msg.role == RoleKind::User {
                *printed = msg.text.len();
                continue;
            }
            if msg.text.len() > *printed {
                let suffix = msg
                    .text
                    .get(*printed..)
                    .map(str::to_owned)
                    .unwrap_or_else(|| msg.text.clone());
                *printed = msg.text.len();
                send(&self.channel, &terminal_text(msg.role, &suffix));
            }
        }
    }

    fn maybe_print_viewer(&mut self) {
        let Some(viewer) = self.state.inspector().viewer else {
            return;
        };
        let signature = viewer.remote_signature();
        if self.last_viewer.as_ref() == Some(&signature) {
            return;
        }
        self.last_viewer = Some(signature);
        for chunk in viewer.remote_chunks() {
            send(&self.channel, &plain(&chunk).replace('\n', "\r\n"));
        }
    }
}

fn repl_loop(channel: RemoteChannel, data_dir: PathBuf, workspace: PathBuf) {
    let mut repl = Repl::new(channel, data_dir, &workspace);
    let mut decoder = InputDecoder::default();
    repl.greet();
    loop {
        match repl.channel.input.recv_timeout(input_wait(&repl.state)) {
            Ok(chunk) => {
                for text in decoder.feed(&chunk) {
                    if !repl.process_text(&text) {
                        return;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if lumen_core::shutdown::requested() {
            break;
        }
        repl.poll();
    }
}

fn decision_word(decision: &ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Approve => "approved",
        ApprovalDecision::ApproveAlways => "approved (always)",
        ApprovalDecision::Deny | ApprovalDecision::DenyWith(_) => "denied",
        ApprovalDecision::Answers(_) => "answered",
        ApprovalDecision::ApproveHunks(_) => "approved (selected hunks)",
    }
}

/// `text` for the SSH terminal: CRLF line ends, and a closing line end after a message that
/// arrives whole (system notes such as the `/sessions` list), so the next `lumen>` prompt starts
/// on its own line. Streamed assistant text carries its own line ends.
fn terminal_text(role: RoleKind, text: &str) -> String {
    let mut out = plain(text).replace('\n', "\r\n");
    if role == RoleKind::System && !out.ends_with('\n') {
        out.push_str("\r\n");
    }
    out
}

fn send(channel: &RemoteChannel, text: &str) {
    // Bounded: parks this REPL thread while the client is slow instead of queueing without limit.
    let _ = channel.output.blocking_send(text.as_bytes().to_vec());
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod default_bind_tests {
    use super::*;

    #[test]
    fn default_remote_bind_spells_the_shared_port() {
        let bind = default_remote_bind();
        assert_eq!(bind, format!("{DEFAULT_REMOTE_HOST}:{DEFAULT_REMOTE_PORT}"));
        assert_eq!(port_from_bind(&bind), Some(DEFAULT_REMOTE_PORT));
    }
}

#[cfg(test)]
mod unseen_tests {
    use super::*;

    #[test]
    fn a_yes_over_ssh_does_not_allow_what_cannot_be_shown_unless_it_says_so() {
        let dir = lumen_common::testutil::TestDir::with_prefix("lumen-remote-repl", "unseen");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        assert!(state.apply_scene("approval-binary"));
        let id = state.pending_approvals()[0].id;
        let why = not_approved(&state, id, false).expect("refused");
        assert!(why.contains("lumen-mark.png"), "{why}");
        assert_eq!(not_approved(&state, id, true), None);
    }
}
