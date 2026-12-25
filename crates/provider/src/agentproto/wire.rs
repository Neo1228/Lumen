//! Line-delimited JSON transport shared by the structured agent backends.
//!
//! One reader thread turns the agent's stdout into [`Inbox::Line`] items; approval helper
//! threads post [`Inbox::Answer`] into the same queue, so a protocol driver waits on one channel
//! and still notices cancellation, a crash or a user decision.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::types::{ApprovalDecision, ApprovalHook, ApprovalRequest, ProviderError};

/// Longest accepted protocol line; longer lines are dropped so a peer cannot grow memory.
const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
/// Stderr kept for crash reports.
const STDERR_KEEP: usize = 8 * 1024;
/// How long a crash report waits for the rest of stderr.
const STDERR_WAIT: Duration = Duration::from_millis(500);

/// One item a protocol driver waits for.
#[derive(Debug)]
pub(crate) enum Inbox {
    /// A complete line from the agent (not parsed).
    Line(String),
    /// The agent closed stdout.
    Eof,
    /// The approval hook answered request `token`.
    Answer {
        token: u64,
        decision: ApprovalDecision,
    },
}

/// Kills the agent's process tree when dropped, so a panic, a dropped turn or an early return
/// never leaves a CLI agent editing the workspace.
#[derive(Debug)]
struct ProcGuard {
    child: Option<Child>,
}

impl ProcGuard {
    fn reap(&mut self) {
        if let Some(mut child) = self.child.take() {
            crate::process::kill_child_tree(&mut child);
            let _ = child.wait();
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
    proc: Option<ProcGuard>,
    stderr: Arc<Mutex<String>>,
    stderr_thread: Option<std::thread::JoinHandle<()>>,
    /// Set once the reader reported end of input.
    eof: bool,
}

impl std::fmt::Debug for Wire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wire")
            .field("process", &self.proc.is_some())
            .field("eof", &self.eof)
            .finish_non_exhaustive()
    }
}

/// Read one `\n`-terminated line of at most `MAX_LINE_BYTES`; an oversized line is consumed and
/// reported as an empty string. `None` at end of input.
fn read_capped_line(reader: &mut impl BufRead) -> Option<String> {
    let mut buf: Vec<u8> = Vec::new();
    let mut overflow = false;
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
        return Some(String::new());
    }
    Some(
        String::from_utf8_lossy(&buf)
            .trim_end_matches(['\r', '\n'])
            .to_string(),
    )
}

fn spawn_reader(reader: impl Read + Send + 'static, tx: Sender<Inbox>) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        while let Some(line) = read_capped_line(&mut reader) {
            if tx.send(Inbox::Line(line)).is_err() {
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
        // The worktree's port block and project variables.
        lumen_common::proc::apply_cwd_env(&mut cmd);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let mut child = cmd.spawn().map_err(|source| ProviderError::Io {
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
        wire.proc = Some(ProcGuard { child: Some(child) });
        Ok(wire)
    }

    /// Wire over arbitrary streams (in-process fake agents in tests).
    pub(crate) fn from_streams(
        reader: impl Read + Send + 'static,
        writer: impl Write + Send + 'static,
    ) -> Self {
        let (tx, inbox) = mpsc::channel();
        spawn_reader(reader, tx.clone());
        Self {
            out: Box::new(writer),
            inbox,
            tx,
            proc: None,
            stderr: Arc::new(Mutex::new(String::new())),
            stderr_thread: None,
            eof: false,
        }
    }

    /// Write one JSON value as a line.
    pub(crate) fn send(&mut self, value: &Value) -> Result<(), ProviderError> {
        let mut line = value.to_string();
        line.push('\n');
        self.out
            .write_all(line.as_bytes())
            .and_then(|()| self.out.flush())
            .map_err(|source| ProviderError::Io {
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
    pub(crate) fn ask(&self, token: u64, hook: &ApprovalHook, request: ApprovalRequest) {
        let hook = Arc::clone(hook);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let decision = hook(request);
            let _ = tx.send(Inbox::Answer { token, decision });
        });
    }

    /// Close the agent's stdin so a one-shot agent can finish.
    pub(crate) fn close_input(&mut self) {
        self.out = Box::new(std::io::sink());
    }

    /// Kill the process tree now (idempotent).
    pub(crate) fn kill(&mut self) {
        if let Some(proc) = self.proc.as_mut() {
            proc.reap();
        }
    }

    /// Human-readable cause once the agent stopped: exit status and the stderr tail.
    pub(crate) fn exit_summary(&mut self, who: &str) -> String {
        let mut status_text = String::new();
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
        let mut cmd = Command::new("/bin/sh");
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
}
