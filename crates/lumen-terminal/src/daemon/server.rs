//! The daemon process: socket setup, the session table, housekeeping and idle exit.

use std::collections::HashMap;
use std::fs::{self, OpenOptions, TryLockError};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::proto::PROTO_VERSION;
use super::transport::Stream;
use super::{conn, pipe, socket_path, transport};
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
    /// An agent nobody holds is ended after this long without a line.
    pub(crate) pipe_idle: Duration,
    /// Most bytes of one agent session's log.
    pub(crate) pipe_log_bytes: usize,
    /// Newest protocol it speaks: the build's own, lower only to stand in for a daemon
    /// started before an update.
    pub(crate) protocol: u32,
    /// A shell's client that does not read for this long is treated as gone.
    pub(crate) write_timeout: Duration,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            idle_exit: Duration::from_secs(60),
            detached_ttl: Duration::from_secs(24 * 60 * 60),
            exited_keep: Duration::from_secs(10 * 60),
            tick: Duration::from_millis(250),
            pipe_idle: Duration::from_secs(2 * 60 * 60),
            pipe_log_bytes: 16 << 20,
            protocol: PROTO_VERSION,
            write_timeout: Duration::from_secs(10),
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
    /// The stream of the newest attach, so the next one can end it.
    pub(super) client: Mutex<Option<Stream>>,
    pub(super) attached: AtomicBool,
    pub(super) stopped: AtomicBool,
    pub(super) detached_since: Mutex<Option<Instant>>,
}

impl Session {
    pub(super) fn new(term: TerminalSession) -> Self {
        Self {
            term: Mutex::new(term),
            generation: AtomicU64::new(0),
            client: Mutex::new(None),
            attached: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            detached_since: Mutex::new(Some(Instant::now())),
        }
    }
}

/// State shared by the accept loop and the connection threads.
pub(super) struct Hub {
    pub(super) sessions: Mutex<HashMap<String, Arc<Session>>>,
    pub(super) pipes: Mutex<pipe::Pipes>,
    pub(super) token: String,
    pub(super) shutdown: AtomicBool,
    pub(super) retiring: AtomicBool,
    pub(super) connections: AtomicUsize,
    pub(super) config: ServerConfig,
}

impl Hub {
    /// The sessions as they are now, to be looked at without holding the table.
    pub(super) fn held_sessions(&self) -> Vec<(String, Arc<Session>)> {
        lock(&self.sessions)
            .iter()
            .map(|(key, session)| (key.clone(), Arc::clone(session)))
            .collect()
    }

    pub(super) fn session_count(&self) -> usize {
        lock(&self.sessions).len() + lock(&self.pipes).len()
    }

    /// End every session and ask the main loop to exit.
    pub(super) fn stop_all(&self) {
        self.shutdown.store(true, Ordering::Release);
        let sessions: Vec<Arc<Session>> = lock(&self.sessions).drain().map(|(_, s)| s).collect();
        for session in sessions {
            session.stopped.store(true, Ordering::Release);
            lock(&session.term).kill();
        }
        let agents: Vec<_> = lock(&self.pipes).drain().map(|(_, s)| s).collect();
        for agent in agents {
            agent.kill();
        }
    }

    /// Advance every session, end the ones that are done and return how many remain.
    pub(super) fn sweep(&self) -> usize {
        let mut doomed = Vec::new();
        // A terminal can be busy for seconds (it is being killed, or floods), and every new
        // connection reads this table: no terminal is waited for while it is held.
        for (key, session) in self.held_sessions() {
            let exited = {
                let mut term = lock(&session.term);
                term.poll();
                term.exited
            };
            let mut map = lock(&self.sessions);
            let attached = session.attached.load(Ordering::Acquire);
            let idle = lock(&session.detached_since).map(|at| at.elapsed());
            let limit = if exited {
                self.config.exited_keep
            } else {
                self.config.detached_ttl
            };
            let end = session.stopped.load(Ordering::Acquire)
                || (!attached && idle.is_some_and(|idle| idle >= limit));
            // A successor may have taken the key since the list was read.
            if end
                && map
                    .get(&key)
                    .is_some_and(|held| Arc::ptr_eq(held, &session))
            {
                map.remove(&key);
                doomed.push(Arc::clone(&session));
            }
        }
        let remaining = lock(&self.sessions).len();
        // Killing waits (bounded) for the shell to go; never under the table lock.
        for session in doomed {
            lock(&session.term).kill();
        }
        remaining
    }
}

/// Run the daemon in the foreground until it idles out, is shut down or retires. Returns at
/// once when another daemon already holds the lock.
pub fn run(data_dir: &Path) -> Result<(), String> {
    run_with(data_dir, ServerConfig::default())
}

/// Serve connections until the hub shuts down.
fn accept(hub: &Arc<Hub>, mut listener: transport::Listener) {
    loop {
        let accepted = listener.accept();
        if hub.shutdown.load(Ordering::Acquire) {
            return;
        }
        match accepted {
            Ok(stream) => {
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
    transport::protect_dir(&dir)
        .map_err(|err| format!("cannot protect {}: {err}", dir.display()))?;
    let socket = socket_path(data_dir);
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let lock_file = options
        .open(dir.join("lock"))
        .map_err(|err| format!("cannot open the daemon lock: {err}"))?;
    // A client probing for a daemon holds the lock for an instant: try again before
    // concluding that another daemon runs.
    let mut attempts = 0;
    loop {
        match lock_file.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) if attempts < 20 => {
                attempts += 1;
                thread::sleep(Duration::from_millis(5));
            }
            Err(TryLockError::WouldBlock) => return Ok(()),
            Err(TryLockError::Error(err)) => return Err(format!("cannot lock the daemon: {err}")),
        }
    }
    let token = transport::new_token()?;
    transport::write_private(&dir.join("token"), &token)
        .map_err(|err| format!("cannot write the daemon token: {err}"))?;
    let listener = transport::Listener::bind(data_dir)?;
    let hub = Arc::new(Hub {
        sessions: Mutex::new(HashMap::new()),
        pipes: Mutex::new(HashMap::new()),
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
        .spawn(move || accept(&accepting, listener))
        .map_err(|err| format!("cannot start the accept thread: {err}"))?;
    let mut idle_since = Instant::now();
    while !hub.shutdown.load(Ordering::Acquire) {
        thread::sleep(hub.config.tick);
        let sessions = hub.sweep() + pipe::sweep(&hub);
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
    if transport::wake(data_dir) {
        let _ = acceptor.join();
    }
    let _ = fs::remove_file(&socket);
    let _ = fs::remove_file(dir.join("token"));
    drop(lock_file);
    Ok(())
}
