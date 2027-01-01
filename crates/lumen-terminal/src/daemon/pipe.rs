//! Agent sessions of the daemon: a child with piped standard streams, its lines kept in a
//! bounded, sequenced log, and the one client that holds it.
//!
//! The daemon is only a pipe. It never reads what a line says and never answers the agent: a
//! request the agent makes while no client is attached waits in the log for the next one.
//!
//! The log drops only lines a client already received, oldest first, and never the pinned start
//! of the conversation. When it is full of lines nobody received yet, the agent's output is not
//! read, so the agent waits. A session nobody holds is ended once it has been quiet for the idle
//! limit; its log stays until the detached limit, so a finished answer is still collected.

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::proto::{
    self, Frame, LineKind, MAX_LINE, MAX_NOTE, PipeInfo, PipeSpec, Request, Response,
};
use super::server::{Hub, MAX_SESSIONS, lock};
use super::transport::{self, Stream};

const STDERR_KEEP: usize = 8 * 1024;
/// Input a client may have queued for an agent that does not read it.
const MAX_QUEUED_INPUT: usize = 16 << 20;
/// What a logged line costs besides its bytes.
const ENTRY_COST: usize = 64;
const POLL: Duration = Duration::from_millis(100);
/// How long after the agent ended its exit is reported although something holds its output open.
const EXIT_GRACE: Duration = Duration::from_secs(2);
/// How long a client that left may keep the session for the lines it sent last.
const LAST_LINES: Duration = Duration::from_secs(1);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone)]
struct Entry {
    seq: u64,
    kind: LineKind,
    bytes: Arc<[u8]>,
}

impl Entry {
    fn cost(&self) -> usize {
        self.bytes.len() + ENTRY_COST
    }
}

struct Log {
    pinned: Vec<Entry>,
    rest: VecDeque<Entry>,
    size: usize,
    next: u64,
    /// Lines below this were written to a client, so they may be dropped.
    delivered: u64,
    truncated: bool,
    /// Kept for the client.
    note: Option<String>,
    stderr: String,
    eof: bool,
    /// The same for its standard error.
    errors_eof: bool,
    exit: Option<(Option<i32>, Instant)>,
    detached_since: Instant,
    active: Instant,
}

impl Log {
    fn new() -> Self {
        Self {
            pinned: Vec::new(),
            rest: VecDeque::new(),
            size: 0,
            next: 0,
            delivered: 0,
            truncated: false,
            note: None,
            stderr: String::new(),
            eof: false,
            errors_eof: false,
            exit: None,
            detached_since: Instant::now(),
            active: Instant::now(),
        }
    }

    /// Drop delivered lines, oldest first, until `need` more bytes fit in `cap`.
    fn evict(&mut self, need: usize, cap: usize) {
        while self.size + need > cap
            && self
                .rest
                .front()
                .is_some_and(|entry| entry.seq < self.delivered)
        {
            if let Some(old) = self.rest.pop_front() {
                self.size = self.size.saturating_sub(old.cost());
                self.truncated = true;
            }
        }
    }

    fn append(&mut self, kind: LineKind, bytes: &[u8]) {
        let entry = Entry {
            seq: self.next,
            kind,
            bytes: bytes.into(),
        };
        self.next += 1;
        self.size += entry.cost();
        self.rest.push_back(entry);
        self.active = Instant::now();
    }

    /// The oldest kept line numbered `cursor` or later.
    fn at_or_after(&self, cursor: u64) -> Option<Entry> {
        let pinned = self.pinned.partition_point(|entry| entry.seq < cursor);
        self.pinned.get(pinned).cloned().or_else(|| {
            let rest = self.rest.partition_point(|entry| entry.seq < cursor);
            self.rest.get(rest).cloned()
        })
    }

    fn pin(&mut self, cap: usize) {
        let pinned: usize = self.pinned.iter().map(Entry::cost).sum();
        let added: usize = self.rest.iter().map(Entry::cost).sum();
        // A start that fills the log is not worth keeping whole.
        if pinned + added <= cap / 2 {
            self.pinned.extend(self.rest.drain(..));
        }
    }

    /// The exit code, once everything the agent wrote is in the log.
    fn ended(&self) -> Option<Option<i32>> {
        self.exit
            .filter(|(_, at)| (self.eof && self.errors_eof) || at.elapsed() >= EXIT_GRACE)
            .map(|(code, _)| code)
    }
}

/// What the threads of one session share.
struct Shared {
    log: Mutex<Log>,
    changed: Condvar,
    cap: usize,
    stopped: AtomicBool,
    /// Bytes of input not yet written to the agent.
    queued: AtomicUsize,
}

impl Shared {
    /// Log a line of the agent, waiting while the log is full of lines nobody received.
    fn push_output(&self, kind: LineKind, bytes: &[u8]) {
        let need = bytes.len() + ENTRY_COST;
        let mut log = lock(&self.log);
        loop {
            log.evict(need, self.cap);
            if log.size + need <= self.cap
                || log.rest.is_empty()
                || self.stopped.load(Ordering::Acquire)
            {
                break;
            }
            log = self
                .changed
                .wait_timeout(log, POLL)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        log.append(kind, bytes);
        drop(log);
        self.changed.notify_all();
    }

    /// Log a line of the client as it arrives: before the agent can answer it, and before the
    /// next client can ask for the history. It never waits for room: the agent may be waiting
    /// for this very line.
    fn log_input(&self, line: &[u8]) {
        let mut log = lock(&self.log);
        log.evict(line.len() + ENTRY_COST, self.cap);
        log.append(LineKind::Client, line);
        drop(log);
        self.changed.notify_all();
    }
}

/// One agent held for clients.
pub(super) struct PipeSession {
    pid: u32,
    child: Mutex<Child>,
    shared: Arc<Shared>,
    /// The single-writer lease: set while a client holds the session.
    held: AtomicBool,
    input: Sender<Vec<u8>>,
}

impl PipeSession {
    fn spawn(spec: &PipeSpec, cap: usize) -> Result<Arc<Self>, String> {
        let mut command = lumen_core::proc::command(&spec.program);
        command
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .env_clear()
            .envs(spec.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        // The daemon has no console: without this every console program would open a window.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        let mut child = command
            .spawn()
            .map_err(|err| format!("cannot start the agent: {err}"))?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            end(&mut child);
            return Err("the agent's streams were not piped".to_owned());
        };
        let shared = Arc::new(Shared {
            log: Mutex::new(Log::new()),
            changed: Condvar::new(),
            cap,
            stopped: AtomicBool::new(false),
            queued: AtomicUsize::new(0),
        });
        let (input, queued) = mpsc::channel();
        let threads = start_threads(&shared, stdin, stdout, stderr, queued);
        if let Err(err) = threads {
            end(&mut child);
            return Err(format!("cannot serve the agent: {err}"));
        }
        Ok(Arc::new(Self {
            pid: child.id(),
            child: Mutex::new(child),
            shared,
            held: AtomicBool::new(true),
            input,
        }))
    }

    /// End the agent and everything it started; the log stays.
    fn end_agent(&self) {
        end(&mut lock(&self.child));
        self.reap();
    }

    /// End the session for good.
    pub(super) fn kill(&self) {
        self.shared.stopped.store(true, Ordering::Release);
        self.shared.changed.notify_all();
        self.end_agent();
    }

    /// Record the exit of an agent that ended.
    fn reap(&self) {
        if lock(&self.shared.log).exit.is_some() {
            return;
        }
        let status = lock(&self.child).try_wait();
        let Ok(Some(status)) = status else {
            return;
        };
        // What it left behind would hold its output open.
        #[cfg(unix)]
        if let Ok(group) = i32::try_from(self.pid) {
            lumen_core::proc::kill_groups(&[group]);
        }
        lock(&self.shared.log).exit = Some((status.code(), Instant::now()));
        self.shared.changed.notify_all();
    }

    fn info(&self, key: &str) -> PipeInfo {
        PipeInfo {
            key: key.to_owned(),
            exited: lock(&self.shared.log).exit.is_some(),
            attached: self.held.load(Ordering::Acquire),
        }
    }
}

fn end(child: &mut Child) {
    lumen_core::proc::kill_tree(child);
    let _ = child.wait();
}

fn start_threads(
    shared: &Arc<Shared>,
    stdin: ChildStdin,
    stdout: impl Read + Send + 'static,
    stderr: impl Read + Send + 'static,
    input: Receiver<Vec<u8>>,
) -> std::io::Result<()> {
    let named = |name: &str| thread::Builder::new().name(name.to_owned());
    let reader = Arc::clone(shared);
    named("lumen-ptyd-agent-out").spawn(move || read_output(&reader, stdout))?;
    let errors = Arc::clone(shared);
    named("lumen-ptyd-agent-err").spawn(move || read_errors(&errors, stderr))?;
    let writer = Arc::clone(shared);
    named("lumen-ptyd-agent-in").spawn(move || write_input(&writer, stdin, &input))?;
    Ok(())
}

/// Read one line of at most [`MAX_LINE`] bytes, without its end: `Err(size)` for a longer one.
fn read_line(reader: &mut impl BufRead) -> Option<Result<Vec<u8>, usize>> {
    let mut line = Vec::new();
    let mut size = 0usize;
    loop {
        let available = match reader.fill_buf() {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        if available.is_empty() {
            if size == 0 {
                return None;
            }
            break;
        }
        let end = available.iter().position(|byte| *byte == b'\n');
        let take = end.map_or(available.len(), |at| at + 1);
        let body = end.unwrap_or(available.len());
        size = size.saturating_add(body);
        if size <= MAX_LINE {
            line.extend_from_slice(&available[..body]);
        } else {
            line = Vec::new();
        }
        reader.consume(take);
        if end.is_some() {
            break;
        }
    }
    Some(if size <= MAX_LINE {
        Ok(line)
    } else {
        Err(size)
    })
}

fn read_output(shared: &Shared, stdout: impl Read) {
    let mut reader = BufReader::new(stdout);
    while let Some(line) = read_line(&mut reader) {
        match line {
            Ok(line) => shared.push_output(LineKind::Agent, &line),
            Err(size) => shared.push_output(LineKind::Oversized, size.to_string().as_bytes()),
        }
    }
    lock(&shared.log).eof = true;
    shared.changed.notify_all();
}

fn read_errors(shared: &Shared, stderr: impl Read) {
    let mut reader = BufReader::new(stderr);
    while let Some(line) = read_line(&mut reader) {
        let Ok(line) = line else {
            continue;
        };
        let mut log = lock(&shared.log);
        log.stderr.push_str(&String::from_utf8_lossy(&line));
        log.stderr.push('\n');
        if log.stderr.len() > STDERR_KEEP {
            let cut = log.stderr.len() - STDERR_KEEP;
            let cut = (cut..log.stderr.len())
                .find(|at| log.stderr.is_char_boundary(*at))
                .unwrap_or(log.stderr.len());
            log.stderr.drain(..cut);
        }
    }
    lock(&shared.log).errors_eof = true;
    shared.changed.notify_all();
}

/// Write the client's lines to the agent, which may be slow to read them.
fn write_input(shared: &Shared, mut stdin: ChildStdin, input: &Receiver<Vec<u8>>) {
    for mut line in input {
        let len = line.len();
        line.push(b'\n');
        // An agent that ended takes nothing; its exit is reported by the output side.
        let _ = stdin.write_all(&line).and_then(|()| stdin.flush());
        shared.queued.fetch_sub(len, Ordering::AcqRel);
    }
}

/// Every agent session, by key.
pub(super) type Pipes = HashMap<String, Arc<PipeSession>>;

/// Start the agent of `spec`, replacing a session of the same key nobody holds.
pub(super) fn start(hub: &Hub, spec: &PipeSpec) -> Result<Arc<PipeSession>, String> {
    if hub.retiring.load(Ordering::Acquire) {
        return Err("the daemon is retiring".to_owned());
    }
    let in_use = |session: &Arc<PipeSession>| session.held.load(Ordering::Acquire);
    {
        let map = lock(&hub.pipes);
        match map.get(&spec.key) {
            Some(existing) if in_use(existing) => {
                return Err(format!("session {} is in use", spec.key));
            }
            None if map.len() >= MAX_SESSIONS => return Err("too many sessions".to_owned()),
            _ => {}
        }
    }
    let session = PipeSession::spawn(spec, hub.config.pipe_log_bytes)?;
    let replaced = {
        let mut map = lock(&hub.pipes);
        if map.get(&spec.key).is_some_and(in_use) {
            drop(map);
            session.kill();
            return Err(format!("session {} is in use", spec.key));
        }
        map.insert(spec.key.clone(), Arc::clone(&session))
    };
    if let Some(old) = replaced {
        old.kill();
    }
    Ok(session)
}

/// Take the lease of the session `key`.
pub(super) fn claim(hub: &Hub, key: &str) -> Result<Arc<PipeSession>, String> {
    let session = lock(&hub.pipes)
        .get(key)
        .cloned()
        .ok_or_else(|| format!("no session {key}"))?;
    if session.held.swap(true, Ordering::AcqRel) {
        return Err(format!("session {key} is in use"));
    }
    Ok(session)
}

/// End the session `key`, if there is one.
pub(super) fn kill(hub: &Hub, key: &str) {
    let found = lock(&hub.pipes).remove(key);
    if let Some(session) = found {
        session.kill();
    }
}

fn forget(hub: &Hub, key: &str, session: &Arc<PipeSession>) {
    let mut map = lock(&hub.pipes);
    if map
        .get(key)
        .is_some_and(|current| Arc::ptr_eq(current, session))
    {
        map.remove(key);
    }
}

pub(super) fn list(hub: &Hub) -> Vec<PipeInfo> {
    let mut out: Vec<PipeInfo> = lock(&hub.pipes)
        .iter()
        .map(|(key, session)| session.info(key))
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// Reap ended agents, end quiet ones and drop sessions nobody collected. Returns how many
/// remain.
pub(super) fn sweep(hub: &Hub) -> usize {
    let sessions: Vec<(String, Arc<PipeSession>)> = lock(&hub.pipes)
        .iter()
        .map(|(key, session)| (key.clone(), Arc::clone(session)))
        .collect();
    for (key, session) in sessions {
        session.reap();
        if session.held.load(Ordering::Acquire) {
            continue;
        }
        let (running, detached, quiet) = {
            let log = lock(&session.shared.log);
            (
                log.exit.is_none(),
                log.detached_since.elapsed(),
                log.active.max(log.detached_since).elapsed(),
            )
        };
        if detached >= hub.config.detached_ttl || session.shared.stopped.load(Ordering::Acquire) {
            forget(hub, &key, &session);
            session.kill();
        } else if running && quiet >= hub.config.pipe_idle {
            session.end_agent();
        }
    }
    lock(&hub.pipes).len()
}

/// Stream a claimed session to its client until either side ends, then give up the lease.
pub(super) fn serve(hub: &Hub, key: &str, session: &Arc<PipeSession>, mut out: Stream) {
    let (joined, live_from) = {
        let log = lock(&session.shared.log);
        let joined = Response::PipeAttached {
            pid: session.pid,
            note: log.note.clone(),
            truncated: log.truncated,
        };
        (joined, log.next)
    };
    let closed = Arc::new(AtomicBool::new(false));
    let read_half = proto::write_json(&mut out, &joined)
        .is_ok()
        .then(|| out.try_clone().ok())
        .flatten();
    let worker = read_half.map(|read_half| {
        let session = Arc::clone(session);
        let closed = Arc::clone(&closed);
        thread::Builder::new()
            .name("lumen-ptyd-agent-client".into())
            .spawn(move || read_client(&session, read_half, &closed))
    });
    if matches!(worker, Some(Ok(_))) {
        pump(hub, session, live_from, &mut out, &closed);
    }
    if session.shared.stopped.load(Ordering::Acquire) {
        forget(hub, key, session);
    } else if matches!(worker, Some(Ok(_))) && !hub.shutdown.load(Ordering::Acquire) {
        // What the client sent before it left is still being read.
        let left = Instant::now();
        while !closed.load(Ordering::Acquire) && left.elapsed() < LAST_LINES {
            thread::sleep(Duration::from_millis(5));
        }
    }
    lock(&session.shared.log).detached_since = Instant::now();
    session.held.store(false, Ordering::Release);
    transport::close(&out);
}

/// Apply what the client sends: lines for the agent, pin, note and the stop request.
fn read_client(session: &PipeSession, mut stream: Stream, closed: &AtomicBool) {
    let shared = &session.shared;
    // A line cut off by a client that left is never written.
    let mut line = Vec::new();
    'frames: loop {
        match proto::read_frame(&mut stream) {
            Ok(Frame::Input(bytes)) => {
                for part in bytes.split_inclusive(|byte| *byte == b'\n') {
                    let Some(body) = part.strip_suffix(b"\n") else {
                        line.extend_from_slice(part);
                        continue;
                    };
                    line.extend_from_slice(body);
                    let len = line.len();
                    if shared.queued.fetch_add(len, Ordering::AcqRel) + len > MAX_QUEUED_INPUT {
                        break 'frames;
                    }
                    shared.log_input(&line);
                    if session.input.send(std::mem::take(&mut line)).is_err() {
                        break 'frames;
                    }
                }
                if line.len() > MAX_LINE {
                    break;
                }
            }
            Ok(Frame::Json(body)) => match serde_json::from_slice::<Request>(&body) {
                Ok(Request::PipePin) => lock(&shared.log).pin(shared.cap),
                Ok(Request::PipeNote { note }) if note.len() <= MAX_NOTE => {
                    lock(&shared.log).note = Some(note);
                }
                Ok(Request::Stop) => {
                    session.kill();
                    break;
                }
                _ => {}
            },
            Ok(Frame::Output(_) | Frame::Line(_)) => {}
            Err(_) => break,
        }
    }
    closed.store(true, Ordering::Release);
    shared.changed.notify_all();
}

/// Send the history, then the agent's lines as they come, then its exit.
fn pump(hub: &Hub, session: &PipeSession, live_from: u64, out: &mut Stream, closed: &AtomicBool) {
    enum Step {
        Line(Entry),
        Exit(Option<i32>, String),
        Wait,
    }
    let shared = &session.shared;
    let mut cursor = 0u64;
    let mut live = false;
    let mut reported = false;
    loop {
        if hub.shutdown.load(Ordering::Acquire) {
            return;
        }
        if shared.stopped.load(Ordering::Acquire) {
            let _ = proto::write_json(
                out,
                &Response::PipeExit {
                    code: None,
                    stderr: String::new(),
                },
            );
            return;
        }
        if closed.load(Ordering::Acquire) {
            return;
        }
        let step = {
            let log = lock(&shared.log);
            match log.at_or_after(cursor) {
                Some(entry) => Step::Line(entry),
                None => match log.ended() {
                    Some(code) if !reported => Step::Exit(code, log.stderr.clone()),
                    _ => Step::Wait,
                },
            }
        };
        if !live && !matches!(&step, Step::Line(entry) if entry.seq < live_from) {
            if proto::write_json(out, &Response::PipeLive).is_err() {
                return;
            }
            live = true;
        }
        match step {
            Step::Line(entry) => {
                // Live, a client's own lines are not sent back to it.
                if !(live && entry.kind == LineKind::Client)
                    && proto::write_line(out, entry.kind, &entry.bytes).is_err()
                {
                    return;
                }
                cursor = entry.seq + 1;
                {
                    let mut log = lock(&shared.log);
                    log.delivered = log.delivered.max(cursor);
                }
                shared.changed.notify_all();
            }
            Step::Exit(code, stderr) => {
                if proto::write_json(out, &Response::PipeExit { code, stderr }).is_err() {
                    return;
                }
                reported = true;
            }
            Step::Wait => {
                let log = lock(&shared.log);
                if log.at_or_after(cursor).is_none() {
                    drop(
                        shared
                            .changed
                            .wait_timeout(log, POLL)
                            .unwrap_or_else(std::sync::PoisonError::into_inner),
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_waits_for_what_the_agent_wrote_to_stderr() {
        let mut log = Log::new();
        log.eof = true;
        log.exit = Some((Some(3), Instant::now()));
        assert_eq!(log.ended(), None, "its errors are still being read");
        log.errors_eof = true;
        assert_eq!(log.ended(), Some(Some(3)));
    }
}
