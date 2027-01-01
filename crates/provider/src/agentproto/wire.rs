//! Line-delimited JSON transport shared by the structured agent backends.
//!
//! One reader thread turns the agent's stdout into [`Inbox::Line`] items; approval helper
//! threads post [`Inbox::Answer`] into the same queue, so a protocol driver waits on one channel
//! and still notices cancellation, a crash or a user decision. The agent is a child of the app or
//! is held by a host ([`super::hosted`]) that outlives it.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;

use super::hosted::{HostedAgent, HostedControl, HostedEvent};
use crate::types::{ApprovalDecision, ApprovalHook, ApprovalRequest, ProviderError, Withdrawal};

/// Longest accepted protocol line; longer lines are dropped so a peer cannot grow memory.
const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
/// Stderr kept for crash reports.
const STDERR_KEEP: usize = 8 * 1024;
/// Agent output the inbox holds before the reader stops reading, so the pipe stalls the agent.
/// Lines are never dropped: the protocols wait for requests and responses.
const INBOX_BYTES: usize = 32 * 1024 * 1024;
/// What one queued line costs besides its text, so a flood of empty lines is bounded too.
const LINE_OVERHEAD: usize = 64;
/// How long a crash report waits for the rest of stderr.
const STDERR_WAIT: Duration = Duration::from_millis(500);

/// One item a protocol driver waits for.
#[derive(Debug)]
pub(crate) enum Inbox {
    /// A complete line from the agent (not parsed).
    Line(String),
    /// A line past [`MAX_LINE_BYTES`] was consumed and dropped. It may have been a request or a
    /// response the protocol waits for, so the driver must fail the turn.
    Oversized { bytes: usize },
    /// The agent closed stdout.
    Eof,
    /// The approval hook answered request `token`.
    Answer {
        token: u64,
        decision: ApprovalDecision,
    },
}

/// The byte budget shared by the thread that fills the inbox and the driver that empties it.
/// Approval answers bypass it, so a helper thread never blocks.
#[derive(Debug)]
struct Gate {
    limit: usize,
    state: Mutex<GateState>,
    room: Condvar,
}

#[derive(Debug, Default)]
struct GateState {
    queued: usize,
    /// The driver is writing to the agent: the reader must keep draining, or an agent blocked on
    /// its own output never reads the input the driver is blocked on.
    writing: bool,
    /// Nobody will take another item.
    closed: bool,
}

impl Gate {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            limit,
            state: Mutex::default(),
            room: Condvar::new(),
        })
    }

    fn state(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait for room and take `cost` of it. A line larger than the whole budget goes through
    /// once the inbox is empty. False when the wire is gone.
    fn admit(&self, cost: usize) -> bool {
        let mut state = self
            .room
            .wait_while(self.state(), |state| {
                !state.closed
                    && !state.writing
                    && state.queued > 0
                    && state.queued.saturating_add(cost) > self.limit
            })
            .unwrap_or_else(PoisonError::into_inner);
        state.queued = state.queued.saturating_add(cost);
        !state.closed
    }

    fn release(&self, cost: usize) {
        let mut state = self.state();
        state.queued = state.queued.saturating_sub(cost);
        drop(state);
        self.room.notify_all();
    }

    fn set_writing(&self, writing: bool) {
        self.state().writing = writing;
        self.room.notify_all();
    }

    fn close(&self) {
        self.state().closed = true;
        self.room.notify_all();
    }
}

/// What `item` weighs against the inbox budget.
fn cost(item: &Inbox) -> usize {
    match item {
        Inbox::Line(line) => line.len() + LINE_OVERHEAD,
        Inbox::Oversized { .. } => LINE_OVERHEAD,
        Inbox::Eof | Inbox::Answer { .. } => 0,
    }
}

/// Kills the agent's process tree when dropped, so a panic, a dropped turn or an early return
/// never leaves a CLI agent editing the workspace.
#[derive(Debug)]
struct ProcGuard {
    child: Option<Child>,
    /// Until the child is reaped, its turn can end it.
    listed: Option<lumen_common::proc::turn_env::Listed>,
}

impl ProcGuard {
    fn reap(&mut self) {
        if let Some(mut child) = self.child.take() {
            crate::process::kill_child_tree(&mut child);
            let _ = child.wait();
            // Its number may be another process's from here on.
            drop(self.listed.take());
        }
    }
}

impl Drop for ProcGuard {
    fn drop(&mut self) {
        self.reap();
    }
}

/// An open connection to one agent: a writer, an inbox and (for real agents) the child process.
pub(crate) struct Wire {
    out: Box<dyn Write + Send>,
    inbox: Receiver<Inbox>,
    tx: Sender<Inbox>,
    gate: Arc<Gate>,
    proc: Option<ProcGuard>,
    /// The writing side of a hosted agent, which takes the place of `out`.
    hosted: Option<Box<dyn HostedControl>>,
    /// How a hosted agent ended.
    hosted_exit: Arc<Mutex<Option<Option<i32>>>>,
    stderr: Arc<Mutex<String>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    /// Set once the reader reported end of input.
    eof: bool,
    /// Approval requests still out, so they can be taken back.
    asked: Vec<(u64, Withdrawal)>,
}

/// Takes back every open approval request: the turn that asked is over. A hosted agent that was
/// not ended goes on.
impl Drop for Wire {
    fn drop(&mut self) {
        self.gate.close();
        for (_, withdrawal) in &self.asked {
            withdrawal.withdraw();
        }
        if let Some(hosted) = self.hosted.as_mut() {
            hosted.close();
        }
    }
}

/// The error for a dropped [`Inbox::Oversized`] line.
pub(crate) fn oversized(bytes: usize) -> ProviderError {
    ProviderError::Parse(format!(
        "agent message of {bytes} bytes exceeds the {} MiB limit",
        MAX_LINE_BYTES / (1024 * 1024)
    ))
}

/// One line of agent output.
#[derive(Debug)]
enum Line {
    Text(String),
    Oversized { bytes: usize },
}

impl std::fmt::Debug for Wire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wire")
            .field("process", &self.proc.is_some())
            .field("hosted", &self.hosted.is_some())
            .field("eof", &self.eof)
            .finish_non_exhaustive()
    }
}

/// Read one `\n`-terminated line of at most `MAX_LINE_BYTES`; an oversized line is consumed and
/// reported with its size. `None` at end of input.
fn read_capped_line(reader: &mut impl BufRead) -> Option<Line> {
    let mut buf: Vec<u8> = Vec::new();
    let mut overflow = false;
    let mut bytes = 0usize;
    loop {
        let available = match reader.fill_buf() {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        if available.is_empty() {
            if buf.is_empty() && !overflow {
                return None;
            }
            break;
        }
        let (take, done) = match available.iter().position(|b| *b == b'\n') {
            Some(index) => (index + 1, true),
            None => (available.len(), false),
        };
        bytes = bytes.saturating_add(take);
        if !overflow {
            if buf.len() + take > MAX_LINE_BYTES {
                overflow = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&available[..take]);
            }
        }
        reader.consume(take);
        if done {
            break;
        }
    }
    if overflow {
        return Some(Line::Oversized { bytes });
    }
    Some(Line::Text(
        String::from_utf8_lossy(&buf)
            .trim_end_matches(['\r', '\n'])
            .to_string(),
    ))
}

fn spawn_reader(reader: impl Read + Send + 'static, tx: Sender<Inbox>, gate: Arc<Gate>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        while let Some(line) = read_capped_line(&mut reader) {
            let item = match line {
                Line::Text(text) => Inbox::Line(text),
                Line::Oversized { bytes } => Inbox::Oversized { bytes },
            };
            if !gate.admit(cost(&item)) || tx.send(item).is_err() {
                return;
            }
        }
        let _ = tx.send(Inbox::Eof);
    });
}

fn spawn_stderr(
    reader: impl Read + Send + 'static,
    sink: Arc<Mutex<String>>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        while let Some(line) = read_capped_line(&mut reader) {
            let Line::Text(line) = line else {
                continue;
            };
            if let Ok(mut text) = sink.lock() {
                text.push_str(&line);
                text.push('\n');
                if text.len() > STDERR_KEEP {
                    let cut = text.len() - STDERR_KEEP;
                    let boundary = (cut..text.len())
                        .find(|index| text.is_char_boundary(*index))
                        .unwrap_or(text.len());
                    text.drain(..boundary);
                }
            }
        }
    })
}

impl Wire {
    /// Start `cmd` with piped stdio in its own process group.
    pub(crate) fn spawn(mut cmd: Command) -> Result<Self, ProviderError> {
        crate::process::require_confinement()?;
        // The worktree's port block and project variables.
        lumen_common::proc::apply_cwd_env(&mut cmd);
        lumen_common::proc::withhold_lumen_secrets(&mut cmd);
        lumen_common::proc::turn_env::apply(&mut cmd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let (mut child, listed) =
            lumen_common::proc::turn_env::spawn(&mut cmd).map_err(|source| ProviderError::Io {
                context: "failed to spawn agent process",
                source,
            })?;
        let (stdin, stdout, stderr) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(stdin), Some(stdout), Some(stderr)) = (stdin, stdout, stderr) else {
            crate::process::kill_child_tree(&mut child);
            let _ = child.wait();
            return Err(ProviderError::Other(
                "agent process stdio was not piped".to_string(),
            ));
        };
        let mut wire = Self::from_streams(stdout, stdin);
        wire.stderr_thread = Some(spawn_stderr(stderr, Arc::clone(&wire.stderr)));
        wire.proc = Some(ProcGuard {
            child: Some(child),
            listed: Some(listed),
        });
        Ok(wire)
    }

    /// Wire over arbitrary streams (in-process fake agents in tests).
    pub(crate) fn from_streams(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
    ) -> Self {
        Self::bounded(reader, writer, INBOX_BYTES)
    }

    fn bounded(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
        limit: usize,
    ) -> Self {
        let (tx, inbox) = mpsc::channel();
        let gate = Gate::new(limit);
        spawn_reader(reader, tx.clone(), Arc::clone(&gate));
        Self::from_parts(Box::new(writer), inbox, tx, gate)
    }

    /// Wire over a joined hosted agent, and what both sides had said to it before.
    pub(crate) fn hosted(agent: HostedAgent) -> Result<(Self, Vec<HostedEvent>), ProviderError> {
        let HostedAgent {
            mut events,
            mut control,
            ..
        } = agent;
        let mut history = Vec::new();
        loop {
            match events() {
                Some(HostedEvent::Live) => break,
                Some(event) => history.push(event),
                None => {
                    control.close();
                    return Err(ProviderError::Other(
                        "the agent's host closed the connection".to_owned(),
                    ));
                }
            }
        }
        let (tx, inbox) = mpsc::channel();
        let gate = Gate::new(INBOX_BYTES);
        let mut wire = Self::from_parts(
            Box::new(std::io::sink()),
            inbox,
            tx.clone(),
            Arc::clone(&gate),
        );
        wire.hosted = Some(control);
        let exit = Arc::clone(&wire.hosted_exit);
        let stderr = Arc::clone(&wire.stderr);
        std::thread::spawn(move || {
            while let Some(event) = events() {
                let item = match event {
                    HostedEvent::Agent(line) => Inbox::Line(line),
                    HostedEvent::Oversized { bytes } => Inbox::Oversized { bytes },
                    HostedEvent::Exit { code, stderr: tail } => {
                        if let Ok(mut text) = stderr.lock() {
                            *text = tail;
                        }
                        if let Ok(mut status) = exit.lock() {
                            *status = Some(code);
                        }
                        break;
                    }
                    HostedEvent::Client(_) | HostedEvent::Live => continue,
                };
                if !gate.admit(cost(&item)) || tx.send(item).is_err() {
                    return;
                }
            }
            let _ = tx.send(Inbox::Eof);
        });
        Ok((wire, history))
    }

    fn from_parts(
        out: Box<dyn Write + Send>,
        inbox: Receiver<Inbox>,
        tx: Sender<Inbox>,
        gate: Arc<Gate>,
    ) -> Self {
        Self {
            out,
            inbox,
            tx,
            gate,
            proc: None,
            hosted: None,
            hosted_exit: Arc::default(),
            stderr: Arc::new(Mutex::new(String::new())),
            stderr_thread: None,
            eof: false,
            asked: Vec::new(),
        }
    }

    /// Whether a host holds the agent.
    pub(crate) fn is_hosted(&self) -> bool {
        self.hosted.is_some()
    }

    /// Ask the host to keep everything said so far.
    pub(crate) fn pin(&mut self) {
        if let Some(hosted) = self.hosted.as_mut() {
            hosted.pin();
        }
    }

    /// Leave a hosted agent running and stop listening to it.
    pub(crate) fn leave(&mut self) {
        if let Some(mut hosted) = self.hosted.take() {
            hosted.close();
        }
    }

    /// Write one JSON value as a line.
    pub(crate) fn send(&mut self, value: &Value) -> Result<(), ProviderError> {
        let mut line = value.to_string();
        line.push('\n');
        let out: &mut dyn Write = match self.hosted.as_mut() {
            Some(hosted) => hosted,
            None => &mut self.out,
        };
        self.gate.set_writing(true);
        let written = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        self.gate.set_writing(false);
        written.map_err(|source| ProviderError::Io {
            context: "failed to write to agent",
            source,
        })
    }

    /// Wait up to `timeout` for the next inbox item. A closed channel reads as [`Inbox::Eof`].
    pub(crate) fn recv(&mut self, timeout: Duration) -> Option<Inbox> {
        if self.eof {
            return Some(Inbox::Eof);
        }
        match self.inbox.recv_timeout(timeout) {
            Ok(item) => {
                self.gate.release(cost(&item));
                if matches!(item, Inbox::Eof) {
                    self.eof = true;
                }
                Some(item)
            }
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => {
                self.eof = true;
                Some(Inbox::Eof)
            }
        }
    }

    /// Run `hook` for `request` on a helper thread and post the result as [`Inbox::Answer`].
    /// The driver keeps pumping (cancel, crash) while the user decides.
    pub(crate) fn ask(&mut self, token: u64, hook: &ApprovalHook, mut request: ApprovalRequest) {
        let withdrawal = Withdrawal::default();
        request.context.withdrawn = Some(withdrawal.clone());
        self.asked.push((token, withdrawal));
        let hook = Arc::clone(hook);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let decision = hook(request);
            let _ = tx.send(Inbox::Answer { token, decision });
        });
    }

    /// The agent no longer waits for request `token`: tell the hook to drop its prompt.
    pub(crate) fn withdraw(&mut self, token: u64) {
        self.asked.retain(|(asked, withdrawal)| {
            if *asked == token {
                withdrawal.withdraw();
            }
            *asked != token
        });
    }

    /// Close the agent's stdin so a one-shot agent can finish.
    pub(crate) fn close_input(&mut self) {
        self.out = Box::new(std::io::sink());
    }

    /// Kill the process tree now (idempotent).
    pub(crate) fn kill(&mut self) {
        if let Some(hosted) = self.hosted.as_mut() {
            hosted.stop();
        }
        if let Some(proc) = self.proc.as_mut() {
            proc.reap();
        }
    }

    /// Human-readable cause once the agent stopped: exit status and the stderr tail.
    pub(crate) fn exit_summary(&mut self, who: &str) -> String {
        let mut status_text = match self.hosted_exit.lock().ok().and_then(|status| *status) {
            Some(Some(code)) => format!(" (exit status {code})"),
            Some(None) => " (terminated by signal)".to_string(),
            None => String::new(),
        };
        if let Some(child) = self.proc.as_mut().and_then(|proc| proc.child.as_mut()) {
            // Give the OS a moment to publish the status after stdout closed.
            for _ in 0..10 {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        status_text = match status.code() {
                            Some(code) => format!(" (exit status {code})"),
                            None => " (terminated by signal)".to_string(),
                        };
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    Err(_) => break,
                }
            }
        }
        if let Some(handle) = self.stderr_thread.take() {
            // A process the agent left behind can hold stderr open: do not wait for it.
            let deadline = std::time::Instant::now() + STDERR_WAIT;
            while !handle.is_finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
        let tail = self
            .stderr
            .lock()
            .map(|text| text.trim().to_string())
            .unwrap_or_default();
        if tail.is_empty() {
            format!("{who} exited unexpectedly{status_text}")
        } else {
            format!(
                "{who} exited unexpectedly{status_text}: {}",
                crate::config::truncate_bytes(&tail, 1_200)
            )
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_crash_report_does_not_wait_for_a_stderr_a_descendant_holds_open() {
        let mut cmd = lumen_common::proc::command("/bin/sh");
        // The descendant leaves the group's shell but keeps the pipe for a while.
        cmd.args([
            "-c",
            "sleep 20 >/dev/null </dev/null & echo boom >&2; exit 3",
        ]);
        let mut wire = Wire::spawn(cmd).expect("spawn");
        while !matches!(wire.recv(Duration::from_secs(5)), Some(Inbox::Eof)) {}
        let started = std::time::Instant::now();
        let summary = wire.exit_summary("agent");
        assert!(started.elapsed() < Duration::from_secs(10), "{summary}");
        assert!(summary.contains("boom"), "{summary}");
    }

    #[test]
    fn a_line_past_the_limit_is_reported_with_its_size_instead_of_as_nothing() {
        let mut data = vec![b'x'; MAX_LINE_BYTES + 10];
        data.extend_from_slice(b"\nnext\n");
        let mut reader = BufReader::new(&data[..]);
        assert!(matches!(
            read_capped_line(&mut reader),
            Some(Line::Oversized { bytes }) if bytes == MAX_LINE_BYTES + 11
        ));
        assert!(matches!(read_capped_line(&mut reader), Some(Line::Text(text)) if text == "next"));
        assert!(oversized(MAX_LINE_BYTES + 11).to_string().contains("8 MiB"));
    }

    /// A reader that counts the bytes taken from it and tells when it is dropped.
    struct Flood {
        data: std::io::Cursor<Vec<u8>>,
        taken: Arc<std::sync::atomic::AtomicUsize>,
        _gone: Sender<()>,
    }

    impl Read for Flood {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.data.read(buf)?;
            self.taken
                .fetch_add(read, std::sync::atomic::Ordering::SeqCst);
            Ok(read)
        }
    }

    #[test]
    fn a_flood_stalls_at_the_budget_arrives_whole_and_is_abandoned_on_drop() {
        const LINES: usize = 20_000;
        const LIMIT: usize = 4 * 1024;
        let flood = || {
            let taken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (gone_tx, gone) = mpsc::channel();
            let data: String = (0..LINES).map(|n| format!("{n:09}\n")).collect();
            let reader = Flood {
                data: std::io::Cursor::new(data.into_bytes()),
                taken: Arc::clone(&taken),
                _gone: gone_tx,
            };
            (Wire::bounded(reader, std::io::sink(), LIMIT), taken, gone)
        };
        let (mut wire, taken, _gone) = flood();
        std::thread::sleep(Duration::from_millis(200));
        // The budget plus what the buffered reader took ahead.
        let held = taken.load(std::sync::atomic::Ordering::SeqCst);
        assert!(held <= LIMIT + 16 * 1024, "{held}");
        for n in 0..LINES {
            let line = format!("{n:09}");
            assert!(
                matches!(wire.recv(Duration::from_secs(5)), Some(Inbox::Line(got)) if got == line)
            );
        }
        assert!(matches!(
            wire.recv(Duration::from_secs(5)),
            Some(Inbox::Eof)
        ));

        let (wire, _taken, gone) = flood();
        std::thread::sleep(Duration::from_millis(50));
        drop(wire);
        assert_eq!(
            gone.recv_timeout(Duration::from_secs(5)),
            Err(RecvTimeoutError::Disconnected),
            "the blocked reader thread ends"
        );
    }

    /// An agent that reads its input only after its output was taken.
    struct WaitsForReader(Receiver<()>);

    impl Write for WaitsForReader {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            match self.0.recv_timeout(Duration::from_secs(5)) {
                Err(RecvTimeoutError::Disconnected) => Ok(buf.len()),
                _ => Err(std::io::ErrorKind::TimedOut.into()),
            }
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn writing_to_the_agent_lifts_the_budget_so_neither_side_deadlocks() {
        let (gone_tx, gone) = mpsc::channel();
        let reader = Flood {
            data: std::io::Cursor::new("0123456789\n".repeat(20_000).into_bytes()),
            taken: Arc::default(),
            _gone: gone_tx,
        };
        // The write returns once the reader thread has taken every line and dropped its input.
        let mut wire = Wire::bounded(reader, WaitsForReader(gone), 1024);
        wire.send(&Value::Null).expect("the write is not blocked");
    }

    #[test]
    fn a_withdrawn_or_abandoned_ask_is_marked_for_the_hook() {
        let (marks_tx, marks_rx) = mpsc::channel();
        let hook: ApprovalHook = Arc::new(move |request: ApprovalRequest| {
            let _ = marks_tx.send(request.context.withdrawn);
            ApprovalDecision::Deny
        });
        let mut wire = Wire::from_streams(std::io::empty(), std::io::sink());
        let ask = |wire: &mut Wire, token| {
            wire.ask(token, &hook, ApprovalRequest::tool("run_command", "ls"));
            marks_rx
                .recv_timeout(Duration::from_secs(5))
                .ok()
                .flatten()
                .expect("a mark")
        };
        let first = ask(&mut wire, 1);
        let second = ask(&mut wire, 2);
        wire.withdraw(1);
        assert!(first.is_withdrawn() && !second.is_withdrawn());
        drop(wire);
        assert!(second.is_withdrawn());
    }
}
