//! Bounded helper processes: a wall-clock limit, and the child is killed when the turn is
//! cancelled or the kill switch trips.

use std::io::Read;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(5);
/// Longest wait for a pipe to close after the helper itself has exited.
const DRAIN: Duration = Duration::from_millis(200);

pub(crate) struct Finished {
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            // A read error still leaves the bytes received so far.
            let _ = pipe.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn collect(reader: thread::JoinHandle<String>) -> String {
    let deadline = Instant::now() + DRAIN;
    while !reader.is_finished() && Instant::now() < deadline {
        thread::sleep(POLL);
    }
    if reader.is_finished() {
        reader.join().unwrap_or_default()
    } else {
        String::new()
    }
}

/// Run `command` to completion, asking `stopped` while it runs.
pub(crate) fn run_bounded(
    command: &mut Command,
    timeout: Duration,
    stopped: impl Fn() -> Option<String>,
) -> Result<Finished, String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to start: {err}"))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let failure = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Ok(Finished {
                    status,
                    stdout: collect(stdout),
                    stderr: collect(stderr),
                });
            }
            Ok(None) => {}
            Err(err) => break format!("wait failed: {err}"),
        }
        if let Some(reason) = stopped() {
            break reason;
        }
        if Instant::now() >= deadline {
            break format!("timed out after {} s", timeout.as_secs_f32());
        }
        thread::sleep(POLL);
    };
    // Both fail only when the child is already gone.
    let _ = child.kill();
    let _ = child.wait();
    Err(failure)
}
