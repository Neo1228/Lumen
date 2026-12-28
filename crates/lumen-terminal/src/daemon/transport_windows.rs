//! The daemon's endpoint on Windows: a named pipe with a random name that only the data
//! folder records.
//!
//! Who may reach what:
//!
//! * The endpoint file, the token and the lock lie in the user's data folder, so its access
//!   rules keep other users from reading the pipe name or the token.
//! * A client connects only while the daemon holds its lock, so a name left behind by a
//!   crashed daemon is never answered by a program that took it over.
//! * Remote clients are refused, and nothing is sent before the token was shown. The pipe
//!   keeps Windows' default access list, which lets other local users open it for reading;
//!   they receive nothing and are dropped by the handshake timeout.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::runtime::Runtime;

use super::bridge::Bridge;
use super::socket_path;

pub(crate) type Stream = Bridge;

/// Creation flags of the daemon process.
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
/// `ERROR_PIPE_BUSY`, and how long to wait for a free instance.
const PIPE_BUSY: i32 = 231;
const BUSY_WAIT: Duration = Duration::from_millis(500);

/// One worker drives every pipe of this process; `None` when it cannot start.
static RUNTIME: LazyLock<Option<Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .thread_name("lumen-ptyd-io")
        .enable_all()
        .build()
        .ok()
});

fn runtime() -> Result<&'static Runtime, String> {
    RUNTIME
        .as_ref()
        .ok_or_else(|| "cannot start the pipe runtime".to_owned())
}

pub(crate) fn close(stream: &Stream) {
    stream.close();
}

/// Whether a daemon holds the lock of `data_dir`.
pub(crate) fn running(data_dir: &Path) -> bool {
    let Ok(lock) = File::open(data_dir.join("ptyd").join("lock")) else {
        return false;
    };
    matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock))
}

fn pipe_name(data_dir: &Path) -> Result<String, String> {
    fs::read_to_string(socket_path(data_dir))
        .map(|name| name.trim().to_owned())
        .map_err(|err| format!("no daemon endpoint: {err}"))
}

pub(crate) fn connect(data_dir: &Path) -> Result<Stream, String> {
    if !socket_path(data_dir).is_file() || !running(data_dir) {
        return Err("no daemon is running".to_owned());
    }
    let name = pipe_name(data_dir)?;
    let runtime = runtime()?;
    let _entered = runtime.enter();
    let deadline = Instant::now() + BUSY_WAIT;
    let pipe = loop {
        match ClientOptions::new().open(&name) {
            Ok(pipe) => break pipe,
            // Between two accepts no instance is free for a moment.
            Err(err) if err.raw_os_error() == Some(PIPE_BUSY) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => return Err(format!("cannot reach the daemon: {err}")),
        }
    };
    Ok(Bridge::new(runtime.handle().clone(), pipe))
}

/// Start the daemon without a console, out of this process's group and, where the job allows
/// it, out of the job that would end it together with the app.
pub(super) fn start_detached(command: &mut Command) -> io::Result<Child> {
    let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    command
        .creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .or_else(|_| command.creation_flags(flags).spawn())
}

/// A copy of the running program for the daemon to run from, so that an update can replace
/// the program while shells are still held.
pub(super) fn private_copy(program: &Path, data_dir: &Path) -> io::Result<PathBuf> {
    let dir = data_dir.join("ptyd");
    fs::create_dir_all(&dir)?;
    let length = fs::metadata(program)?.len();
    let copy = dir.join(format!(
        "lumen-ptyd-{}-{length}.exe",
        env!("CARGO_PKG_VERSION")
    ));
    if fs::metadata(&copy).is_ok_and(|meta| meta.len() == length) {
        return Ok(copy);
    }
    // Copies of earlier versions; one still running cannot be removed and stays.
    for entry in fs::read_dir(&dir)?.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("lumen-ptyd-") {
            let _ = fs::remove_file(entry.path());
        }
    }
    let staged = dir.join(format!("copy-{}.tmp", std::process::id()));
    fs::copy(program, &staged)?;
    fs::rename(&staged, &copy)?;
    Ok(copy)
}

/// The folder inherits the access rules of the user's data folder.
pub(super) fn protect_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// 192 random bits as hex.
pub(super) fn new_token() -> Result<String, String> {
    let bytes: [u8; 24] = rand::random();
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub(super) fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}

pub(super) struct Listener {
    name: Arc<str>,
    /// The instance the next client connects to.
    next: Option<NamedPipeServer>,
}

fn instance(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    ServerOptions::new()
        .first_pipe_instance(first)
        .reject_remote_clients(true)
        .create(name)
}

impl Listener {
    /// Create the pipe and record its name. The caller holds the daemon lock.
    pub(super) fn bind(data_dir: &Path) -> Result<Self, String> {
        let name = format!(r"\\.\pipe\lumen-ptyd-{}", new_token()?);
        let _entered = runtime()?.enter();
        let next = instance(&name, true).map_err(|err| format!("cannot create the pipe: {err}"))?;
        write_private(&socket_path(data_dir), &name)
            .map_err(|err| format!("cannot record the pipe name: {err}"))?;
        Ok(Self {
            name: name.into(),
            next: Some(next),
        })
    }

    pub(super) fn accept(&mut self) -> io::Result<Stream> {
        let runtime = runtime().map_err(io::Error::other)?;
        let _entered = runtime.enter();
        let server = match self.next.take() {
            Some(server) => server,
            None => instance(&self.name, false)?,
        };
        runtime.block_on(server.connect())?;
        // Ready the following instance before serving, so a second client finds the pipe.
        self.next = instance(&self.name, false).ok();
        Ok(Bridge::new(runtime.handle().clone(), server))
    }
}

pub(super) fn wake(data_dir: &Path) -> bool {
    // Not `connect`: the daemon asks itself, while it still holds its own lock.
    let (Ok(name), Ok(runtime)) = (pipe_name(data_dir), runtime()) else {
        return false;
    };
    let _entered = runtime.enter();
    ClientOptions::new().open(&name).is_ok()
}

pub(super) fn set_blocking(_stream: &Stream) -> io::Result<()> {
    Ok(())
}
