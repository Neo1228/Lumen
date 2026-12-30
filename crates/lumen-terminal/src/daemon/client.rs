//! The app side of the daemon: connect (starting the daemon when none runs), spawn or attach
//! a session, and the small management calls behind `lumen terminal-daemon`.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::proto::{
    self, AttachInfo, MIN_PROTO_VERSION, PROTO_VERSION, Request, Response, SessionInfo, SpawnSpec,
};
use super::transport::{self, Stream};
use super::{DaemonStatus, Launch, PersistTarget, Program, socket_path};
use crate::terminal::remote::{RemoteLink, remote_parts};
use crate::terminal::{Parts, TerminalConfig, TerminalSession};

/// How long the handshake and one-shot calls may take.
const CALL_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a freshly started daemon has to open its socket.
const START_WAIT: Duration = Duration::from_secs(4);

/// Why a connection failed: the daemon is absent (start one) or it refused us (do not retry).
pub(super) enum Failure {
    Absent(String),
    Refused(String),
}

impl Failure {
    pub(super) fn message(self) -> String {
        match self {
            Self::Absent(text) | Self::Refused(text) => text,
        }
    }
}

/// An authenticated connection and what the daemon said about itself.
pub(super) struct Connected {
    pub(super) stream: Stream,
    pid: u32,
    build: String,
    pub(super) protocol: u32,
}

pub(super) fn connect(data_dir: &Path) -> Result<Connected, Failure> {
    // The endpoint is checked before the token is read, let alone sent.
    let mut stream = transport::connect(data_dir).map_err(Failure::Absent)?;
    let token = fs::read_to_string(data_dir.join("ptyd").join("token"))
        .map_err(|err| Failure::Absent(format!("no daemon token: {err}")))?;
    let refused = |err: std::io::Error| Failure::Refused(format!("daemon handshake failed: {err}"));
    stream
        .set_read_timeout(Some(CALL_TIMEOUT))
        .map_err(refused)?;
    stream
        .set_write_timeout(Some(CALL_TIMEOUT))
        .map_err(refused)?;
    proto::write_json(
        &mut stream,
        &Request::Hello {
            proto: PROTO_VERSION,
            build: env!("CARGO_PKG_VERSION").to_owned(),
            token: token.trim().to_owned(),
        },
    )
    .map_err(refused)?;
    match proto::read_json::<Response>(&mut stream).map_err(refused)? {
        Response::Hello {
            proto: protocol,
            build,
            pid,
            ..
        } => {
            if !(MIN_PROTO_VERSION..=PROTO_VERSION).contains(&protocol) {
                // Let an idle daemon of another protocol go; a busy one finishes its sessions.
                let _ = proto::write_json(&mut stream, &Request::Retire);
                return Err(Failure::Refused(format!(
                    "daemon speaks protocol {protocol}, this app speaks {PROTO_VERSION}"
                )));
            }
            Ok(Connected {
                stream,
                pid,
                build,
                protocol,
            })
        }
        Response::Err { message } => Err(Failure::Refused(message)),
        _ => Err(Failure::Refused("unexpected daemon reply".to_owned())),
    }
}

/// The command that starts the daemon, if this process may start one.
fn launch_command(target: &PersistTarget) -> Option<Launch> {
    if let Some(launch) = &target.launch {
        return Some(launch.clone());
    }
    let exe = std::env::current_exe().ok()?;
    // Only the desktop binary knows `terminal-daemon run`; a test or tool binary must never
    // re-run itself.
    (exe.file_stem()?.to_str()? == "lumen").then(|| Launch {
        program: exe,
        args: vec!["terminal-daemon".to_owned(), "run".to_owned()],
    })
}

/// Start the daemon detached from this process (own process group, no terminal).
fn start_daemon(data_dir: &Path, launch: &Launch) -> Result<(), String> {
    let program = launch.program.clone();
    #[cfg(windows)]
    let program = if std::env::current_exe().is_ok_and(|exe| exe == program) {
        transport::private_copy(&program, data_dir)
            .map_err(|err| format!("cannot start the terminal daemon: {err}"))?
    } else {
        program
    };
    let mut command = lumen_core::proc::command(program);
    // The daemon outlives the app and needs none of its credentials: each shell and agent it
    // runs is sent its own environment.
    lumen_core::proc::helper_environment(&mut command);
    command
        .args(&launch.args)
        .env("LUMEN_HOME", data_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = transport::start_detached(&mut command)
        .map_err(|err| format!("cannot start the terminal daemon: {err}"))?;
    // Reap it when it exits so it never lingers as a zombie of the app.
    let _ = thread::Builder::new()
        .name("lumen-ptyd-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

pub(super) fn ensure(target: &PersistTarget) -> Result<Connected, String> {
    match connect(&target.data_dir) {
        Ok(connected) => return Ok(connected),
        Err(Failure::Refused(text)) => return Err(text),
        Err(Failure::Absent(text)) => {
            let launch = launch_command(target).ok_or(text)?;
            start_daemon(&target.data_dir, &launch)?;
        }
    }
    let deadline = Instant::now() + START_WAIT;
    loop {
        match connect(&target.data_dir) {
            Ok(connected) => return Ok(connected),
            Err(Failure::Refused(text)) => return Err(text),
            Err(Failure::Absent(text)) => {
                if Instant::now() >= deadline {
                    return Err(format!("the terminal daemon did not start: {text}"));
                }
                thread::sleep(Duration::from_millis(40));
            }
        }
    }
}

/// Turn a connection that was told `Attached` into the pieces of a session.
fn into_parts(stream: Stream, key: &str, info: &AttachInfo) -> Result<Parts, String> {
    let io = |err: std::io::Error| format!("daemon connection failed: {err}");
    stream.set_read_timeout(None).map_err(io)?;
    let writer = stream.try_clone().map_err(io)?;
    let closer = stream.try_clone().map_err(io)?;
    let link = Arc::new(RemoteLink::new(
        key.to_owned(),
        info.pid,
        Box::new(writer),
        Box::new(move || transport::close(&closer)),
    ));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    Ok(remote_parts(link, Box::new(stream), info))
}

fn expect_attached(stream: &mut Stream) -> Result<AttachInfo, String> {
    match proto::read_json::<Response>(stream).map_err(|err| format!("daemon: {err}"))? {
        Response::Attached(info) => Ok(info),
        Response::Err { message } => Err(message),
        _ => Err("unexpected daemon reply".to_owned()),
    }
}

/// Start `run` in a new daemon session under `target.key`.
pub(crate) fn spawn_session(
    target: &PersistTarget,
    run: &Program<'_>,
    config: TerminalConfig,
) -> Result<TerminalSession, String> {
    let parts = spawn_parts(target, run, config)?;
    TerminalSession::from_parts(parts, run.rows, run.cols, config)
}

/// Variables of a new daemon shell: the Unicode ones, and the rest as the system holds them.
type ShellVars = (Vec<(String, String)>, Vec<(OsString, OsString)>);

/// The environment of a new daemon shell: the app's (not the daemon's, which has only what the
/// daemon itself needs), plus what the caller adds. Lumen's own credentials stay behind, as in a
/// local pane; what the caller adds comes after, so a session gets the hook token it was handed.
pub(super) fn session_env(
    app: impl Iterator<Item = (OsString, OsString)>,
    added: &[(&str, &str)],
) -> ShellVars {
    let mut vars = Vec::new();
    let mut raw = Vec::new();
    for (key, value) in app {
        // Windows keeps per-drive folders in variables that start with `=`.
        if key.as_encoded_bytes().starts_with(b"=")
            || lumen_core::proc::INJECTED_SECRET_VARS
                .into_iter()
                .chain(lumen_core::proc::APP_SECRET_VARS)
                .any(|own| key == own)
        {
            continue;
        }
        match (key.to_str(), value.to_str()) {
            (Some(key), Some(value)) => vars.push((key.to_owned(), value.to_owned())),
            _ => raw.push((key, value)),
        }
    }
    vars.extend(
        added
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
    );
    (vars, raw)
}

/// [`spawn_session`] without assembling the session.
pub(crate) fn spawn_parts(
    target: &PersistTarget,
    run: &Program<'_>,
    config: TerminalConfig,
) -> Result<Parts, String> {
    let app = lumen_core::proc::login_env::vars_os();
    spawn_parts_from(target, run, config, app)
}

/// [`spawn_parts`] with `app` as the app's environment.
pub(super) fn spawn_parts_from(
    target: &PersistTarget,
    run: &Program<'_>,
    config: TerminalConfig,
    app: impl Iterator<Item = (OsString, OsString)>,
) -> Result<Parts, String> {
    let mut connected = ensure(target)?;
    let (vars, raw_env) = session_env(app, run.env);
    let spec = SpawnSpec {
        key: target.key.clone(),
        cwd: run.cwd.to_string_lossy().into_owned(),
        program: run.program.to_owned(),
        args: run.args.iter().map(|arg| (*arg).to_owned()).collect(),
        env: vars,
        raw_env,
        rows: run.rows,
        cols: run.cols,
        scrollback: config.scrollback,
        replace: target.replace,
    };
    proto::write_json(&mut connected.stream, &Request::Spawn(spec))
        .map_err(|err| format!("daemon: {err}"))?;
    let info = expect_attached(&mut connected.stream)?;
    into_parts(connected.stream, &target.key, &info)
}

/// Join the running session `target.key`; its screen and scrollback arrive as a replay.
pub(crate) fn attach_session(
    target: &PersistTarget,
    rows: u16,
    cols: u16,
    config: TerminalConfig,
) -> Result<TerminalSession, String> {
    let parts = attach_parts(target, rows, cols)?;
    TerminalSession::from_parts(parts, rows, cols, config)
}

/// [`attach_session`] without assembling the session.
pub(crate) fn attach_parts(target: &PersistTarget, rows: u16, cols: u16) -> Result<Parts, String> {
    // Reattaching never starts a daemon: a missing one means the sessions are gone.
    let mut connected = connect(&target.data_dir).map_err(Failure::message)?;
    proto::write_json(
        &mut connected.stream,
        &Request::Attach {
            key: target.key.clone(),
            rows,
            cols,
        },
    )
    .map_err(|err| format!("daemon: {err}"))?;
    let info = expect_attached(&mut connected.stream)?;
    into_parts(connected.stream, &target.key, &info)
}

pub(super) fn call(stream: &mut Stream, request: &Request) -> Result<Response, String> {
    proto::write_json(stream, request).map_err(|err| format!("daemon: {err}"))?;
    proto::read_json::<Response>(stream).map_err(|err| format!("daemon: {err}"))
}

/// Set to `1` on Windows to keep shells in the daemon.
const WINDOWS_OPT_IN: &str = "LUMEN_WINDOWS_TERMINAL_DAEMON";

/// Whether a session could live in a daemon at all: one is there, or this binary can start it.
/// Cheap enough for the window thread.
///
/// On Windows it is opt-in until CI has proven the named-pipe daemon: a fault there would
/// leave every terminal without output, which the local fallback cannot notice.
pub fn available(data_dir: &Path) -> bool {
    if cfg!(windows)
        && lumen_core::proc::login_env::var_os(WINDOWS_OPT_IN).is_none_or(|value| value != "1")
    {
        return false;
    }
    socket_path(data_dir).exists()
        || launch_command(&PersistTarget {
            data_dir: data_dir.to_path_buf(),
            key: String::new(),
            launch: None,
            replace: false,
        })
        .is_some()
}

/// What the running daemon for `data_dir` reports (it is never started by this call).
pub fn status(data_dir: &Path) -> Result<DaemonStatus, String> {
    let mut connected = connect(data_dir).map_err(Failure::message)?;
    let sessions: Vec<SessionInfo> = match call(&mut connected.stream, &Request::List)? {
        Response::Sessions { sessions } => sessions,
        _ => Vec::new(),
    };
    Ok(DaemonStatus {
        pid: connected.pid,
        build: connected.build,
        protocol: connected.protocol,
        socket: socket_path(data_dir),
        sessions,
    })
}

/// End one session of the running daemon.
pub fn kill_session(data_dir: &Path, key: &str) -> Result<(), String> {
    let mut connected = connect(data_dir).map_err(Failure::message)?;
    match call(
        &mut connected.stream,
        &Request::Kill {
            key: key.to_owned(),
        },
    )? {
        Response::Ok => Ok(()),
        Response::Err { message } => Err(message),
        _ => Err("unexpected daemon reply".to_owned()),
    }
}

/// Stop every session and the daemon, and wait (briefly) until its socket is gone.
pub fn shutdown(data_dir: &Path) -> Result<(), String> {
    let mut connected = connect(data_dir).map_err(Failure::message)?;
    let _ = call(&mut connected.stream, &Request::Shutdown)?;
    let socket = socket_path(data_dir);
    let deadline = Instant::now() + START_WAIT;
    while socket.exists() {
        if Instant::now() >= deadline {
            return Err("the terminal daemon did not stop".to_owned());
        }
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}
