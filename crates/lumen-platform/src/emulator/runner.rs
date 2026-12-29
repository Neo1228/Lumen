//! Running `adb`, `xcrun` and the SDK `emulator`, bounded in time and output.

use std::io;
use std::process::Stdio;
use std::time::Duration;

use lumen_common::proc::{CaptureLimits, WaitOutcome, capture, spawn_group};

/// Output cap per stream. A logcat dump or a UI tree is the largest thing read.
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

/// What a finished tool printed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunOutput {
    /// Exit code; `None` when the tool was killed by a signal or by the time limit.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

impl RunOutput {
    /// Exited with status 0.
    #[must_use]
    pub const fn ok(&self) -> bool {
        matches!(self.code, Some(0))
    }

    /// Stderr when it has text, else stdout: the part worth quoting in an error.
    #[must_use]
    pub fn message(&self) -> String {
        let text = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        text.trim().to_owned()
    }
}

/// Starts external tools. The production implementation is [`SystemRunner`]; tests script one.
pub trait Runner: Send + Sync + std::fmt::Debug {
    /// Run `program` to completion, or kill it after `timeout`. An `Err` means it could not
    /// start (usually: not installed).
    fn run(&self, program: &str, args: &[String], timeout: Duration) -> io::Result<RunOutput>;

    /// Start `program` and leave it running (an emulator window that outlives the command).
    fn spawn_detached(&self, program: &str, args: &[String]) -> io::Result<()>;
}

/// Runs tools as real child processes.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &str, args: &[String], timeout: Duration) -> io::Result<RunOutput> {
        let mut command = lumen_common::proc::command(lumen_common::host::program(program));
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn_group(&mut command)?;
        let captured = capture(
            &mut child,
            CaptureLimits {
                timeout,
                max_bytes: MAX_OUTPUT,
                grace: Duration::from_secs(2),
                timeout_grace: Duration::from_millis(500),
            },
        );
        let (code, timed_out) = match captured.outcome {
            WaitOutcome::Exited(status) => (status.code(), false),
            WaitOutcome::TimedOut => (None, true),
            WaitOutcome::Failed(err) => return Err(err),
        };
        Ok(RunOutput {
            code,
            stdout: String::from_utf8_lossy(&captured.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&captured.stderr).into_owned(),
            timed_out,
        })
    }

    fn spawn_detached(&self, program: &str, args: &[String]) -> io::Result<()> {
        let mut command = lumen_common::proc::command(lumen_common::host::program(program));
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Own process group: Ctrl-C in the terminal that ran the command must not stop it.
        let child = spawn_group(&mut command)?;
        drop(child);
        Ok(())
    }
}
