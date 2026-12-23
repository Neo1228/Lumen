//! The daemon process: socket setup, the session table, housekeeping and idle exit.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::{conn, socket_path};
use crate::terminal::TerminalSession;

/// Most sessions one daemon holds.
pub(super) const MAX_SESSIONS: usize = 64;

/// Timings of the daemon; the defaults are what ships.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ServerConfig {
    /// Exit after this long with no session and no connection.
    pub(crate) idle_exit: Duration,
    /// A live session nobody attached to for this long is ended.
    pub(crate) detached_ttl: Duration,
    /// A session whose shell exited is forgotten this long after its last client left.
    pub(crate) exited_keep: Duration,
    /// Housekeeping period.
    pub(crate) tick: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            idle_exit: Duration::from_secs(60),
            detached_ttl: Duration::from_secs(24 * 60 * 60),
            exited_keep: Duration::from_secs(10 * 60),
            tick: Duration::from_millis(250),
        }
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One shell held for clients.
pub(super) struct Session {
    pub(super) term: Mutex<TerminalSession>,
    /// Bumped by every attach; a stream whose number is stale was taken over.
    pub(super) generation: AtomicU64,
    pub(super) attached: AtomicBool,
    pub(super) stopped: AtomicBool,
    pub(super) detached_since: Mutex<Option<Instant>>,
}

impl Session {
    pub(super) fn new(term: TerminalSession) -> Self {
        Self {
            term: Mutex::new(term),
            generation: AtomicU64::new(0),
            attached: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            detached_since: Mutex::new(Some(Instant::now())),
        }
    }
}

/// State shared by the accept loop and the connection threads.
pub(super) struct Hub {
    pub(super) sessions: Mutex<HashMap<String, Arc<Session>>>,
    pub(super) token: String,
    pub(super) shutdown: AtomicBool,
    pub(super) retiring: AtomicBool,
    pub(super) connections: AtomicUsize,
    pub(super) config: ServerConfig,
}

impl Hub {
    pub(super) fn session_count(&self) -> usize {
        lock(&self.sessions).len()
    }

    /// End every session and ask the main loop to exit.
    pub(super) fn stop_all(&self) {
        self.shutdown.store(true, Ordering::Release);
        let sessions: Vec<Arc<Session>> = lock(&self.sessions).drain().map(|(_, s)| s).collect();
        for session in sessions {
            session.stopped.store(true, Ordering::Release);
            lock(&session.term).kill();
        }
    }

    /// Advance every session, end the ones that are done and return how many remain.
    fn sweep(&self) -> usize {
        let mut doomed = Vec::new();
        let remaining = {
            let mut map = lock(&self.sessions);
            map.retain(|_, session| {
                {
                    let mut term = lock(&session.term);
                    term.poll();
                }
                let exited = lock(&session.term).exited;
                let attached = session.attached.load(Ordering::Acquire);
                let idle = lock(&session.detached_since).map(|at| at.elapsed());
                let limit = if exited {
                    self.config.exited_keep
                } else {
                    self.config.detached_ttl
                };
                let end = session.stopped.load(Ordering::Acquire)
                    || (!attached && idle.is_some_and(|idle| idle >= limit));
                if end {
                    doomed.push(Arc::clone(session));
                }
                !end
            });
            map.len()
        };
        // Killing waits (bounded) for the shell to go; never under the table lock.
        for session in doomed {
            lock(&session.term).kill();
        }
        remaining
    }
}

/// 192 random bits as hex, from the OS.
fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 24];
    File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(|err| format!("cannot read randomness: {err}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    fs::rename(&tmp, path)
}

/// Run the daemon in the foreground until it idles out, is shut down or retires. Returns at
/// once when another daemon already holds the lock.
pub fn run(data_dir: &Path) -> Result<(), String> {
    run_with(data_dir, ServerConfig::default())
}

/// Serve connections until the hub shuts down.
fn accept(hub: &Arc<Hub>, listener: &UnixListener) {
    loop {
        let accepted = listener.accept();
        if hub.shutdown.load(Ordering::Acquire) {
            return;
        }
        match accepted {
            Ok((stream, _)) => {
                let hub = Arc::clone(hub);
                let spawned = thread::Builder::new()
                    .name("lumen-ptyd-conn".into())
                    .spawn(move || conn::serve(&hub, stream));
                drop(spawned);
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

pub(crate) fn run_with(data_dir: &Path, config: ServerConfig) -> Result<(), String> {
    let dir = data_dir.join("ptyd");
    fs::create_dir_all(&dir).map_err(|err| format!("cannot create {}: {err}", dir.display()))?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
        .map_err(|err| format!("cannot protect {}: {err}", dir.display()))?;
    let socket = socket_path(data_dir);
    // sockaddr_un is short (104 bytes on macOS): a longer path cannot be bound.
    if socket.as_os_str().len() >= 100 {
        return Err(format!("socket path too long: {}", socket.display()));
    }
    let lock_file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("lock"))
        .map_err(|err| format!("cannot open the daemon lock: {err}"))?;
    match lock_file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(err)) => return Err(format!("cannot lock the daemon: {err}")),
    }
    let token = new_token()?;
    write_private(&dir.join("token"), &token)
        .map_err(|err| format!("cannot write the daemon token: {err}"))?;
    // The lock proves no daemon runs: whatever socket is left is stale.
    let _ = fs::remove_file(&socket);
    let listener =
        UnixListener::bind(&socket).map_err(|err| format!("cannot bind the socket: {err}"))?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))
        .map_err(|err| format!("cannot protect the socket: {err}"))?;
    let hub = Arc::new(Hub {
        sessions: Mutex::new(HashMap::new()),
        token,
        shutdown: AtomicBool::new(false),
        retiring: AtomicBool::new(false),
        connections: AtomicUsize::new(0),
        config,
    });
    // Accepting blocks on its own thread, so an idle daemon wakes only to sweep.
    let accepting = Arc::clone(&hub);
    let acceptor = thread::Builder::new()
        .name("lumen-ptyd-accept".into())
        .spawn(move || accept(&accepting, &listener))
        .map_err(|err| format!("cannot start the accept thread: {err}"))?;
    let mut idle_since = Instant::now();
    while !hub.shutdown.load(Ordering::Acquire) {
        thread::sleep(hub.config.tick);
        let sessions = hub.sweep();
        if sessions > 0 || hub.connections.load(Ordering::Acquire) > 0 {
            idle_since = Instant::now();
        }
        let retired = hub.retiring.load(Ordering::Acquire) && sessions == 0;
        if retired || idle_since.elapsed() >= hub.config.idle_exit {
            break;
        }
    }
    // Leaving always takes the shells along: nothing may outlive its daemon.
    hub.stop_all();
    // A last connection wakes the accept thread, which then drops the listener.
    if UnixStream::connect(&socket).is_ok() {
        let _ = acceptor.join();
    }
    let _ = fs::remove_file(&socket);
    let _ = fs::remove_file(dir.join("token"));
    drop(lock_file);
    Ok(())
}
