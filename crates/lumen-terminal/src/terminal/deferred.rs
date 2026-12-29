//! A session that returns at once and reaches the terminal daemon on its own reader thread.
//!
//! Every daemon call can block for seconds (starting the daemon, a hung one), so none of them
//! may run on the window thread. The session's PTY pieces are stand-ins over a shared slot: the
//! first read asks the daemon to join or start the shell (or starts it locally when the daemon
//! cannot), installs the real pieces and streams from them. Input and size changes made in the
//! meantime are kept and applied then.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use anyhow::Error as PtyError;
use portable_pty::{Child, ChildKiller, ExitStatus, MasterPty, PtySize};

use super::remote::RemoteLink;
use super::{Parts, TerminalConfig, TerminalSession, clamp_grid, local_parts, lock, pty_size};
use crate::daemon::{self, Launch, PersistTarget, Program, SessionInfo};

/// What a deferred session asks of the daemon.
#[derive(Clone, Debug)]
pub struct DeferredOpen {
    pub data_dir: PathBuf,
    /// The pane's own key. Further tabs use it with a suffix.
    pub base: String,
    /// Key a new shell takes unless the daemon already holds it for someone else.
    pub key: String,
    /// Suffix that makes `base` unique when `key` turns out to be taken.
    pub unique: String,
    /// Take over the session under `key`.
    pub replace: bool,
    /// Join a detached session of the pane before starting a new one.
    pub join: bool,
    /// Key of a session from before keys carried the workspace, when it belongs here.
    pub legacy: Option<String>,
    /// Keys other tabs of this process already show.
    pub held: Vec<String>,
    /// The shell to start; `None` only joins.
    pub run: Option<DeferredRun>,
    /// How to start the daemon (tests); `None` uses this binary.
    pub launch: Option<Launch>,
}

/// An owned [`Program`].
#[derive(Clone, Debug)]
pub struct DeferredRun {
    pub cwd: PathBuf,
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl DeferredRun {
    pub fn new(cwd: &Path, program: &str, args: &[&str], env: &[(&str, &str)]) -> Self {
        Self {
            cwd: cwd.to_path_buf(),
            program: program.to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            env: env
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }
}

#[derive(Default)]
struct State {
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
    writer: Option<Box<dyn Write + Send>>,
    remote: Option<Arc<RemoteLink>>,
    size: Option<(u16, u16)>,
    title: Option<String>,
    cwd: Option<String>,
    /// Detached sessions of the pane beyond the one joined.
    siblings: Vec<String>,
    ready: bool,
    failed: bool,
    /// The app closed the pane before the daemon answered: detach.
    abandoned: bool,
    /// The app ended the shell before the daemon answered.
    killed: bool,
}

pub(super) struct Slot {
    state: Mutex<State>,
    changed: Condvar,
    provisional: String,
    /// Set once resolved; `None` inside means the shell runs locally or not at all.
    key: OnceLock<Option<String>>,
    pub(super) is_remote: AtomicBool,
}

impl std::fmt::Debug for Slot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Slot")
            .field("key", &self.key())
            .finish_non_exhaustive()
    }
}

impl Slot {
    pub(super) fn key(&self) -> Option<&str> {
        match self.key.get() {
            Some(key) => key.as_deref(),
            None => Some(&self.provisional),
        }
    }

    pub(super) fn remote(&self) -> Option<Arc<RemoteLink>> {
        lock(&self.state).remote.clone()
    }

    pub(super) fn pending(&self) -> bool {
        let state = lock(&self.state);
        !state.ready && !state.failed
    }

    pub(super) fn failed(&self) -> bool {
        lock(&self.state).failed
    }

    pub(super) fn siblings(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.state).siblings)
    }

    pub(super) fn meta(&self) -> (Option<String>, Option<String>) {
        let mut state = lock(&self.state);
        (state.title.take(), state.cwd.take())
    }

    /// True when the session is still pending, so the request was recorded for later.
    pub(super) fn kill_pending(&self) -> bool {
        let mut state = lock(&self.state);
        state.killed = true;
        !state.ready
    }

    pub(super) fn abandon(&self) {
        lock(&self.state).abandoned = true;
        self.changed.notify_all();
    }

    fn fail(&self) {
        let _ = self.key.set(None);
        lock(&self.state).failed = true;
        self.changed.notify_all();
    }

    fn install(&self, parts: Parts, siblings: Vec<String>) -> Box<dyn Read + Send> {
        let Parts {
            master,
            mut child,
            reader,
            writer,
            remote,
            title,
            cwd,
            ..
        } = parts;
        let _ = self
            .key
            .set(remote.as_ref().map(|link| link.key().to_owned()));
        self.is_remote.store(remote.is_some(), Ordering::Release);
        let (killed, abandoned) = {
            let mut state = lock(&self.state);
            if let Some((rows, cols)) = state.size.take() {
                let _ = master.resize(pty_size(rows, cols));
            }
            (state.killed, state.abandoned)
        };
        match &remote {
            Some(link) if killed => link.stop(),
            Some(link) if abandoned => link.close(),
            None if killed || abandoned => {
                let _ = child.kill();
            }
            _ => {}
        }
        let mut state = lock(&self.state);
        state.master = Some(master);
        state.child = Some(child);
        state.writer = Some(writer);
        state.remote = remote;
        state.title = title;
        state.cwd = cwd;
        state.siblings = siblings;
        state.ready = true;
        drop(state);
        self.changed.notify_all();
        reader
    }
}

fn live(sessions: &[SessionInfo], key: &str) -> bool {
    sessions.iter().any(|info| info.key == key && !info.exited)
}

/// Detached sessions of the pane, the base key first.
fn joinable(open: &DeferredOpen, sessions: &[SessionInfo]) -> Vec<String> {
    let free =
        |info: &&SessionInfo| !info.attached && !info.exited && !open.held.contains(&info.key);
    let keys: Vec<String> = sessions
        .iter()
        .filter(free)
        .filter(|info| {
            info.key
                .strip_prefix(&open.base)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .map(|info| info.key.clone())
        .collect();
    if !keys.is_empty() {
        return keys;
    }
    sessions
        .iter()
        .filter(free)
        .filter(|info| open.legacy.as_deref() == Some(info.key.as_str()))
        .map(|info| info.key.clone())
        .collect()
}

/// The whole blocking conversation with the daemon.
fn resolve(
    open: &DeferredOpen,
    rows: u16,
    cols: u16,
    config: TerminalConfig,
) -> Result<(Parts, Vec<String>), String> {
    let target = |key: String, replace: bool| PersistTarget {
        data_dir: open.data_dir.clone(),
        key,
        launch: open.launch.clone(),
        replace,
    };
    let sessions = daemon::status(&open.data_dir)
        .map(|report| report.sessions)
        .unwrap_or_default();
    if open.join {
        let mut keys = joinable(open, &sessions).into_iter();
        for key in keys.by_ref() {
            if let Ok(parts) = daemon::attach_parts(&target(key, false), rows, cols) {
                return Ok((parts, keys.collect()));
            }
        }
    }
    let Some(run) = &open.run else {
        return Err("the terminal is no longer running".to_owned());
    };
    let args: Vec<&str> = run.args.iter().map(String::as_str).collect();
    let env: Vec<(&str, &str)> = run
        .env
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    // Spawning over a detached live session would end a shell of an earlier run.
    let key = if !open.replace && live(&sessions, &open.key) {
        format!("{}.{}", open.base, open.unique)
    } else {
        open.key.clone()
    };
    let program = Program {
        cwd: &run.cwd,
        program: &run.program,
        args: &args,
        env: &env,
        rows,
        cols,
    };
    match daemon::spawn_parts(&target(key, open.replace), &program, config) {
        Ok(parts) => Ok((parts, Vec::new())),
        Err(_) => local_parts(&run.cwd, &run.program, &args, &[], &env, rows, cols)
            .map(|parts| (parts, Vec::new())),
    }
}

struct DeferredReader {
    slot: Arc<Slot>,
    open: Option<(DeferredOpen, u16, u16, TerminalConfig)>,
    inner: Option<Box<dyn Read + Send>>,
    /// Failure text not yet delivered.
    message: Vec<u8>,
}

impl Read for DeferredReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some((open, rows, cols, config)) = self.open.take() {
            match resolve(&open, rows, cols, config) {
                Ok((parts, siblings)) => {
                    self.inner = Some(self.slot.install(parts, siblings));
                }
                Err(err) => {
                    self.message = format!("{err}\r\n").into_bytes();
                    self.slot.fail();
                }
            }
        }
        if let Some(inner) = self.inner.as_mut() {
            return inner.read(buf);
        }
        let n = buf.len().min(self.message.len());
        buf[..n].copy_from_slice(&self.message[..n]);
        self.message.drain(..n);
        Ok(n)
    }
}

struct DeferredWriter(Arc<Slot>);

impl Write for DeferredWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut state = lock(&self.0.state);
        while !state.ready {
            if state.failed || state.abandoned {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "no terminal"));
            }
            state = self
                .0
                .changed
                .wait_timeout(state, Duration::from_millis(100))
                .map_or_else(|poisoned| poisoned.into_inner().0, |waited| waited.0);
        }
        let Some(mut writer) = state.writer.take() else {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "no terminal"));
        };
        // Written without the lock: a full PTY must not stall the window thread.
        drop(state);
        let result = writer.write_all(buf).and_then(|()| writer.flush());
        lock(&self.0.state).writer = Some(writer);
        result.map(|()| buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct DeferredMaster(Arc<Slot>);

impl MasterPty for DeferredMaster {
    fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        let mut state = lock(&self.0.state);
        match &state.master {
            Some(master) => master.resize(size),
            None => {
                state.size = Some((size.rows, size.cols));
                Ok(())
            }
        }
    }

    fn get_size(&self) -> Result<PtySize, PtyError> {
        Ok(PtySize::default())
    }

    fn try_clone_reader(&self) -> Result<Box<dyn Read + Send>, PtyError> {
        Err(PtyError::msg("the session owns the reader"))
    }

    fn take_writer(&self) -> Result<Box<dyn Write + Send>, PtyError> {
        Err(PtyError::msg("the session owns the writer"))
    }

    #[cfg(unix)]
    fn process_group_leader(&self) -> Option<i32> {
        lock(&self.0.state)
            .master
            .as_ref()
            .and_then(|master| master.process_group_leader())
    }

    #[cfg(unix)]
    fn as_raw_fd(&self) -> Option<portable_pty::unix::RawFd> {
        None
    }

    #[cfg(unix)]
    fn tty_name(&self) -> Option<PathBuf> {
        None
    }
}

struct DeferredChild(Arc<Slot>);

impl std::fmt::Debug for DeferredChild {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl Child for DeferredChild {
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        let mut state = lock(&self.0.state);
        if state.failed {
            return Ok(Some(ExitStatus::with_exit_code(1)));
        }
        state
            .child
            .as_mut()
            .map_or(Ok(None), |child| child.try_wait())
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn process_id(&self) -> Option<u32> {
        lock(&self.0.state)
            .child
            .as_ref()
            .and_then(|child| child.process_id())
    }

    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        None
    }
}

impl ChildKiller for DeferredChild {
    fn kill(&mut self) -> io::Result<()> {
        let mut state = lock(&self.0.state);
        state.killed = true;
        state.child.as_mut().map_or(Ok(()), |child| child.kill())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(Self(Arc::clone(&self.0)))
    }
}

impl TerminalSession {
    /// A terminal in the daemon that does not block the caller, see the module documentation.
    pub fn open_deferred(
        open: DeferredOpen,
        size: (u16, u16),
        config: TerminalConfig,
    ) -> Result<Self, String> {
        let (rows, cols) = clamp_grid(size.0, size.1);
        if let Some(run) = &open.run
            && !run.cwd.is_dir()
        {
            return Err(format!(
                "working directory not found: {}",
                run.cwd.display()
            ));
        }
        let slot = Arc::new(Slot {
            state: Mutex::default(),
            changed: Condvar::new(),
            provisional: open.key.clone(),
            key: OnceLock::new(),
            is_remote: AtomicBool::new(false),
        });
        Self::assemble(
            Parts {
                master: Box::new(DeferredMaster(Arc::clone(&slot))),
                child: Box::new(DeferredChild(Arc::clone(&slot))),
                reader: Box::new(DeferredReader {
                    slot: Arc::clone(&slot),
                    open: Some((open, rows, cols, config)),
                    inner: None,
                    message: Vec::new(),
                }),
                writer: Box::new(DeferredWriter(Arc::clone(&slot))),
                remote: None,
                title: None,
                cwd: None,
                deferred: Some(slot),
            },
            rows,
            cols,
            config,
        )
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    fn settle(session: &mut TerminalSession, done: impl Fn(&TerminalSession) -> bool) {
        lumen_common::testutil::wait_for("the session to settle", || {
            if done(session) {
                return true;
            }
            session.poll();
            false
        });
    }

    fn open(dir: &Path, run: Option<DeferredRun>) -> TerminalSession {
        let plan = DeferredOpen {
            data_dir: dir.to_path_buf(),
            base: "key".into(),
            key: "key".into(),
            unique: "1".into(),
            replace: false,
            join: run.is_none(),
            legacy: None,
            held: Vec::new(),
            run,
            launch: None,
        };
        TerminalSession::open_deferred(plan, (10, 40), TerminalConfig::default())
            .expect("deferred session")
    }

    #[cfg(windows)]
    #[test]
    fn without_a_daemon_the_program_runs_locally() {
        let dir = std::env::temp_dir().join(format!("lumen-deferred-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let run = DeferredRun::new(&dir, "cmd.exe", &["/d", "/c", "echo got-local"], &[]);
        let mut session = open(&dir, Some(run));
        settle(&mut session, |session| {
            session.transcript(20).join("\n").contains("got-local")
        });
        assert_eq!(session.persistent_key(), None);

        let mut gone = open(&dir, None);
        settle(&mut gone, TerminalSession::failed_to_start);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn without_a_daemon_the_shell_runs_locally_and_keeps_early_input() {
        let dir = std::env::temp_dir().join(format!("lumen-deferred-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let run = DeferredRun::new(&dir, "/bin/sh", &["-c", "read line; echo got-$line"], &[]);
        let mut session = open(&dir, Some(run));
        session.write(b"early\n");
        settle(&mut session, |session| {
            session.transcript(20).join("\n").contains("got-early")
        });
        assert_eq!(session.persistent_key(), None);

        let mut gone = open(&dir, None);
        settle(&mut gone, TerminalSession::failed_to_start);
        let _ = std::fs::remove_dir_all(dir);
    }
}
