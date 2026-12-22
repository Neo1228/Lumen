//! A session whose PTY lives in the terminal daemon: stand-ins for the PTY master, the shell
//! child and its reader and writer, all speaking the daemon protocol over one connection.
//!
//! The screen model stays in this process and is fed the daemon's output (the replay of the
//! screen first), so rendering, search and selection work as for a local shell.

// Only the Unix daemon client builds these sessions; the shared types still name them.
#![cfg_attr(not(unix), allow(dead_code))]

use std::io::{self, Read, Write};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Error as PtyError;
use portable_pty::{Child, ChildKiller, ExitStatus, MasterPty, PtySize};

use super::{ExitInfo, Parts, TerminalConfig, TerminalSession, lock};
use crate::daemon::proto::{self, AttachInfo, Frame, Request, Response};
use crate::daemon::{PersistTarget, Program};

/// How long [`Child::wait`] polls for the daemon's exit report before giving up.
const WAIT_LIMIT: Duration = Duration::from_secs(5);
/// How long an explicit close waits for the daemon to confirm.
const STOP_WAIT: Duration = Duration::from_secs(1);

/// One daemon connection as the session sees it.
pub(crate) struct RemoteLink {
    key: String,
    pid: u32,
    writer: Mutex<Box<dyn Write + Send>>,
    closer: Box<dyn Fn() + Send + Sync>,
    exit: Mutex<Option<ExitInfo>>,
    busy: AtomicBool,
    lost: AtomicBool,
}

impl std::fmt::Debug for RemoteLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteLink")
            .field("key", &self.key)
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

impl RemoteLink {
    pub(crate) fn new(
        key: String,
        pid: u32,
        writer: Box<dyn Write + Send>,
        closer: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            key,
            pid,
            writer: Mutex::new(writer),
            closer,
            exit: Mutex::new(None),
            busy: AtomicBool::new(false),
            lost: AtomicBool::new(false),
        }
    }

    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    pub(crate) fn busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    /// Tell the daemon to end the session (an explicit close) and wait, briefly, until it says
    /// so: a new shell under the same key must not find this one still in place.
    pub(crate) fn stop(&self) {
        if self
            .send(|out| proto::write_json(out, &Request::Stop))
            .is_err()
        {
            return;
        }
        let deadline = Instant::now() + STOP_WAIT;
        while self.exit_status().is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Drop the connection; the daemon keeps the session.
    pub(crate) fn close(&self) {
        (self.closer)();
    }

    fn resize(&self, rows: u16, cols: u16) -> io::Result<()> {
        self.send(|out| proto::write_json(out, &Request::Resize { rows, cols }))
    }

    fn send(&self, write: impl FnOnce(&mut dyn Write) -> io::Result<()>) -> io::Result<()> {
        let mut guard = lock(&self.writer);
        write(&mut **guard).inspect_err(|_| self.lost.store(true, Ordering::Release))
    }

    fn exit_status(&self) -> Option<ExitStatus> {
        let mut exit = lock(&self.exit);
        if exit.is_none() && self.lost.load(Ordering::Acquire) {
            *exit = Some(ExitInfo {
                code: 1,
                signal: Some("daemon connection lost".to_owned()),
            });
        }
        exit.as_ref().map(|info| match &info.signal {
            Some(signal) => ExitStatus::with_signal(signal),
            None => ExitStatus::with_exit_code(info.code),
        })
    }
}

/// Reads the daemon's output frames as the byte stream a PTY would give.
pub(crate) struct RemoteReader {
    input: Box<dyn Read + Send>,
    link: Arc<RemoteLink>,
    pending: Vec<u8>,
    pos: usize,
}

impl Read for RemoteReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if self.pos < self.pending.len() {
                let n = buf.len().min(self.pending.len() - self.pos);
                buf[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
                self.pos += n;
                return Ok(n);
            }
            let frame = match proto::read_frame(&mut self.input) {
                Ok(frame) => frame,
                Err(_) => {
                    self.link.lost.store(true, Ordering::Release);
                    return Ok(0);
                }
            };
            match frame {
                Frame::Output(bytes) => {
                    self.pending = bytes;
                    self.pos = 0;
                }
                Frame::Json(body) => match serde_json::from_slice::<Response>(&body) {
                    Ok(Response::Busy { busy }) => self.link.busy.store(busy, Ordering::Release),
                    Ok(Response::Exit { code, signal }) => {
                        *lock(&self.link.exit) = Some(ExitInfo { code, signal });
                        return Ok(0);
                    }
                    Ok(Response::Detached) => {
                        self.link.lost.store(true, Ordering::Release);
                        return Ok(0);
                    }
                    _ => {}
                },
                Frame::Input(_) => {}
            }
        }
    }
}

struct RemoteWriter(Arc<RemoteLink>);

impl Write for RemoteWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.send(|out| proto::write_bytes(out, true, buf))?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct RemoteMaster(Arc<RemoteLink>);

impl MasterPty for RemoteMaster {
    fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        self.0.resize(size.rows, size.cols).map_err(PtyError::from)
    }

    fn get_size(&self) -> Result<PtySize, PtyError> {
        Ok(PtySize::default())
    }

    fn try_clone_reader(&self) -> Result<Box<dyn Read + Send>, PtyError> {
        Err(PtyError::msg("the daemon owns the reader"))
    }

    fn take_writer(&self) -> Result<Box<dyn Write + Send>, PtyError> {
        Err(PtyError::msg("the daemon owns the writer"))
    }

    #[cfg(unix)]
    fn process_group_leader(&self) -> Option<i32> {
        None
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

#[derive(Debug)]
struct RemoteChild(Arc<RemoteLink>);

impl Child for RemoteChild {
    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Ok(self.0.exit_status())
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        let deadline = Instant::now() + WAIT_LIMIT;
        loop {
            if let Some(status) = self.0.exit_status() {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "session still running",
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn process_id(&self) -> Option<u32> {
        Some(self.0.pid)
    }

    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        None
    }
}

impl ChildKiller for RemoteChild {
    fn kill(&mut self) -> io::Result<()> {
        self.0.stop();
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(Self(Arc::clone(&self.0)))
    }
}

/// The PTY stand-ins over a daemon connection. `output` yields the daemon's frames (replay
/// first), `link` writes to the same connection.
pub(crate) fn remote_parts(
    link: Arc<RemoteLink>,
    output: Box<dyn Read + Send>,
    info: &AttachInfo,
) -> Parts {
    let reader = RemoteReader {
        input: output,
        link: Arc::clone(&link),
        pending: Vec::new(),
        pos: 0,
    };
    Parts {
        master: Box::new(RemoteMaster(Arc::clone(&link))),
        child: Box::new(RemoteChild(Arc::clone(&link))),
        reader: Box::new(reader),
        writer: Box::new(RemoteWriter(Arc::clone(&link))),
        remote: Some(link),
        title: info.title.clone(),
        cwd: info.cwd.clone(),
        #[cfg(unix)]
        deferred: None,
    }
}

impl TerminalSession {
    /// A session over a daemon connection, see [`remote_parts`].
    pub(crate) fn from_parts(
        parts: Parts,
        rows: u16,
        cols: u16,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        Self::assemble(parts, rows, cols, config)
    }

    /// Run `run` in the terminal daemon under `persist.key`, so it survives the app. When the
    /// daemon cannot take it (not unix, not startable, full) the shell runs locally instead and
    /// dies with the app, exactly as without a daemon.
    pub fn spawn_persistent(
        persist: &PersistTarget,
        run: &Program<'_>,
        config: TerminalConfig,
    ) -> Result<Self, String> {
        #[cfg(unix)]
        if let Ok(session) = crate::daemon::spawn_session(persist, run, config) {
            return Ok(session);
        }
        let _ = persist;
        Self::spawn_with_env_config(
            run.cwd,
            run.program,
            run.args,
            run.env,
            run.rows,
            run.cols,
            config,
        )
    }

    /// [`Self::spawn_persistent`] for the user's default shell.
    pub fn spawn_shell_persistent(
        persist: &PersistTarget,
        cwd: &Path,
        size: (u16, u16),
        env: &[(&str, &str)],
        config: TerminalConfig,
    ) -> Result<Self, String> {
        if cfg!(windows) {
            return Self::spawn_shell_with_env_config(cwd, size.0, size.1, env, config);
        }
        let choice = super::shell::default_shell();
        let args: &[&str] = if choice.login { &["-l"] } else { &[] };
        Self::spawn_persistent(
            persist,
            &Program {
                cwd,
                program: &choice.program,
                args,
                env,
                rows: size.0,
                cols: size.1,
            },
            config,
        )
    }

    /// Join the daemon session `persist.key` that an earlier run left behind; its screen and
    /// scrollback come back, and so do the shell and whatever it still runs.
    pub fn attach_persistent(
        persist: &PersistTarget,
        size: (u16, u16),
        config: TerminalConfig,
    ) -> Result<Self, String> {
        #[cfg(unix)]
        return crate::daemon::attach_session(persist, size.0, size.1, config);
        #[cfg(not(unix))]
        {
            let _ = (persist, size, config);
            Err("the terminal daemon needs a unix platform".to_owned())
        }
    }

    /// Key of the daemon session this terminal shows, `None` for a local shell.
    pub fn persistent_key(&self) -> Option<&str> {
        #[cfg(unix)]
        if let Some(slot) = &self.deferred {
            return slot.key();
        }
        self.remote.as_ref().map(|remote| remote.key())
    }
}
