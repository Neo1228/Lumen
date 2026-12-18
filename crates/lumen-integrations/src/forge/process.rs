//! Bounded subprocess runner: timeout, output caps, process-group kill.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use lumen_core::jobs::join_within;
use lumen_core::proc::{WaitOutcome, spawn_group, wait_bounded};

use crate::error::IntegrationsError;

/// How long to wait for more captured output once the child has exited. A
/// background grandchild may keep the pipe open indefinitely.
const CAPTURE_IDLE: Duration = Duration::from_millis(250);
/// How long to join a pipe-reader thread after its process group is gone.
const CAPTURE_JOIN: Duration = Duration::from_millis(250);

#[cfg(test)]
static CAPTURE_THREADS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
struct CaptureThreadGuard;

#[cfg(test)]
impl Drop for CaptureThreadGuard {
    fn drop(&mut self) {
        CAPTURE_THREADS.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
#[cfg(unix)]
fn capture_threads() -> usize {
    CAPTURE_THREADS.load(std::sync::atomic::Ordering::SeqCst)
}

/// Pipe read buffer size for capturing child output.
const READ_CHUNK_BYTES: usize = 8 * 1024;

/// Remove ambient git-location variables and non-interactive prompts from a command.
fn clean_env(command: &mut Command) {
    lumen_core::git::clear_location_env(command);
    command.env("GIT_TERMINAL_PROMPT", "0");
}

pub(super) struct BoundedOutput {
    pub exit_code: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
    pub truncated: bool,
}

/// A piece of captured output; `truncated` marks that bytes were dropped.
struct Chunk {
    data: Vec<u8>,
    truncated: bool,
}

pub(super) fn run_bounded(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
    timeout: Duration,
    cap: usize,
) -> Result<BoundedOutput, IntegrationsError> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    clean_env(&mut command);
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    let mut child = spawn_group(&mut command)
        .map_err(|err| IntegrationsError::Command(format!("failed to spawn {program}: {err}")))?;
    let pid = child.id();
    let stdout_capture = child.stdout.take().map(|out| capture(out, cap));
    let stderr_capture = child.stderr.take().map(|err| capture(err, cap));

    let (status, timed_out) = match wait_bounded(&mut child, timeout) {
        WaitOutcome::Exited(status) => (Some(status), false),
        WaitOutcome::TimedOut => (None, true),
        WaitOutcome::Failed(_) => (None, false),
    };
    // A background job in the same process group can hold the pipes open past the child's exit;
    // kill the group so the readers reach EOF and the helper threads join.
    #[cfg(unix)]
    if let Ok(pgid) = i32::try_from(pid) {
        lumen_core::proc::kill_groups(&[pgid]);
    }
    #[cfg(not(unix))]
    let _ = pid;
    let (stdout, stdout_truncated) = collect(stdout_capture);
    let (stderr, stderr_truncated) = collect(stderr_capture);
    Ok(BoundedOutput {
        exit_code: status.and_then(|status| status.code()),
        success: status.is_some_and(|status| status.success()),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        timed_out,
        truncated: stdout_truncated || stderr_truncated,
    })
}

/// Run a forge CLI with a deadline, output cap and cleaned environment; stdout on success.
pub(super) fn run_cli(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
    timeout: Duration,
    cap: usize,
) -> Result<String, IntegrationsError> {
    if let Some(dir) = cwd
        && !dir.is_dir()
    {
        return Err(IntegrationsError::Command(format!(
            "working directory not found: {}",
            dir.display()
        )));
    }
    let out = run_bounded(program, args, cwd, timeout, cap)?;
    if out.timed_out {
        return Err(IntegrationsError::Command(format!(
            "{program} timed out after {}s",
            timeout.as_secs()
        )));
    }
    if out.truncated {
        return Err(IntegrationsError::Command(format!(
            "{program} output exceeded {} KiB",
            cap / 1024
        )));
    }
    if out.success {
        return Ok(out.stdout);
    }
    let detail = [out.stderr.trim(), out.stdout.trim()]
        .into_iter()
        .find(|text| !text.is_empty())
        .unwrap_or("no error output");
    let code = out
        .exit_code
        .map_or_else(|| "?".to_owned(), |code| code.to_string());
    Err(IntegrationsError::Command(format!(
        "{program} failed (exit {code}): {detail}"
    )))
}

/// Stream `reader` into a channel, keeping at most `cap` bytes. The pipe is
/// drained to EOF so the child never blocks on a full pipe.
struct Capture {
    rx: mpsc::Receiver<Chunk>,
    handle: thread::JoinHandle<()>,
}

fn capture<R: Read + Send + 'static>(mut reader: R, cap: usize) -> Capture {
    let (sender, receiver) = mpsc::channel();
    #[cfg(test)]
    CAPTURE_THREADS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let handle = thread::spawn(move || {
        #[cfg(test)]
        let _guard = CaptureThreadGuard;
        let mut total = 0usize;
        let mut dropped = false;
        let mut buf = [0u8; READ_CHUNK_BYTES];
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => n,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            let take = cap.saturating_sub(total).min(n);
            total += take;
            let first_drop = take < n && !dropped;
            dropped |= take < n;
            if (take > 0 || first_drop)
                && sender
                    .send(Chunk {
                        data: buf[..take].to_vec(),
                        truncated: first_drop,
                    })
                    .is_err()
            {
                return;
            }
        }
    });
    Capture {
        rx: receiver,
        handle,
    }
}

/// Gather chunks until the stream ends or goes quiet for [`CAPTURE_IDLE`], then join the reader.
fn collect(capture: Option<Capture>) -> (Vec<u8>, bool) {
    let mut bytes = Vec::new();
    let mut truncated = false;
    if let Some(Capture { rx, handle }) = capture {
        while let Ok(chunk) = rx.recv_timeout(CAPTURE_IDLE) {
            bytes.extend_from_slice(&chunk.data);
            truncated |= chunk.truncated;
        }
        drop(rx);
        let _ = join_within(handle, CAPTURE_JOIN);
    }
    (bytes, truncated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_helper_reports_missing_command() {
        let result = run_bounded(
            "definitely-not-a-real-binary-lumen",
            &[],
            None,
            Duration::from_millis(500),
            1024,
        );
        let err = result.err().map(|err| err.to_string()).unwrap_or_default();
        assert!(
            err.starts_with("failed to spawn definitely-not-a-real-binary-lumen: "),
            "{err}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bounded_helper_returns_when_background_child_holds_pipe() {
        // The background child lives for ten minutes and the timeout is generous: the helper must return
        // at the shell's exit, not by running into the timeout.
        let out = run_bounded(
            "/bin/sh",
            &["-c", "printf 'visible\\n'; (sleep 600) &"],
            None,
            Duration::from_secs(60),
            1024,
        );
        assert!(out.is_ok(), "shell should spawn");
        if let Ok(captured) = out {
            assert!(
                captured.stdout.contains("visible"),
                "stdout={:?}",
                captured.stdout
            );
            assert!(
                !captured.timed_out,
                "background child kept capture open until the timeout"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn bounded_helper_caps_output_and_times_out() {
        let out = run_bounded(
            "/bin/sh",
            &["-c", "printf 'abcdefghij'"],
            None,
            Duration::from_secs(60),
            4,
        );
        assert!(out.is_ok(), "shell should spawn");
        let Ok(captured) = out else {
            return;
        };
        assert!(captured.success);
        assert!(captured.truncated);
        assert_eq!(captured.stdout, "abcd");

        // Ten minutes of sleep against a 150 ms timeout: returning at all proves the timeout fires.
        let out = run_bounded(
            "/bin/sh",
            &["-c", "sleep 600"],
            None,
            Duration::from_millis(150),
            1024,
        );
        assert!(out.is_ok(), "shell should spawn");
        let Ok(captured) = out else {
            return;
        };
        assert!(captured.timed_out);
        assert!(!captured.success);
    }

    #[cfg(unix)]
    #[test]
    fn bounded_helper_reports_exit_code_stderr_and_exact_cap() {
        let out = run_bounded(
            "/bin/sh",
            &["-c", "printf 'abcd'; printf 'oops' >&2; exit 3"],
            None,
            Duration::from_secs(60),
            4,
        );
        let Ok(captured) = out else {
            panic!("shell should spawn");
        };
        assert_eq!(captured.exit_code, Some(3));
        assert!(!captured.success && !captured.timed_out);
        assert_eq!(captured.stdout, "abcd");
        assert_eq!(captured.stderr, "oops");
        assert!(
            !captured.truncated,
            "output exactly at the cap is not truncated"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bounded_helper_runs_in_the_requested_directory() {
        let dir = std::env::temp_dir();
        let out = run_bounded("/bin/pwd", &[], Some(&dir), Duration::from_secs(5), 4096);
        let Ok(captured) = out else {
            panic!("pwd should spawn");
        };
        let reported = std::fs::canonicalize(captured.stdout.trim()).ok();
        assert_eq!(reported, std::fs::canonicalize(&dir).ok());
    }

    #[test]
    fn shared_cli_runner_reports_missing_cwd_and_cleans_git_env() {
        let missing = temp_missing_dir();
        let err = run_cli(
            "definitely-not-a-real-binary-lumen",
            &[],
            Some(&missing),
            Duration::from_millis(100),
            1024,
        )
        .unwrap_err();
        assert!(
            err.to_string().starts_with("working directory not found: "),
            "{err}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn shared_cli_runner_reports_timeout_and_cap_with_program_name() {
        let err = run_cli(
            "/bin/sh",
            &["-c", "sleep 600"],
            None,
            Duration::from_millis(150),
            1024,
        )
        .unwrap_err();
        assert!(err.to_string().contains("timed out after"), "{err}");

        let err = run_cli(
            "/bin/sh",
            &["-c", "printf 'abcdef'"],
            None,
            Duration::from_secs(5),
            4,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "/bin/sh output exceeded 0 KiB");

        let out = run_cli(
            "/bin/sh",
            &["-c", "printf '%s' \"$GIT_DIR|$GIT_TERMINAL_PROMPT\""],
            None,
            Duration::from_secs(5),
            1024,
        );
        assert_eq!(out.as_deref(), Ok("|0"));
    }

    #[test]
    fn shared_cli_runner_reports_failure_detail() {
        let err = run_cli(
            "/bin/sh",
            &["-c", "printf 'oops' >&2; exit 3"],
            None,
            Duration::from_secs(5),
            1024,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "/bin/sh failed (exit 3): oops");
    }

    fn temp_missing_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "lumen-missing-dir-{}-{}",
            std::process::id(),
            "forge-cli"
        ))
    }

    #[cfg(unix)]
    #[test]
    fn background_child_holding_the_pipe_is_killed_and_capture_threads_join() {
        let dir = std::env::temp_dir().join(format!(
            "lumen-forge-bg-{}-{}",
            std::process::id(),
            lumen_core::timeutil::now_secs()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let pidfile = dir.join("bg.pid");
        let script = format!(
            "sleep 600 & echo $! > '{}'; printf 'visible\\n'",
            pidfile.display()
        );
        let out = run_bounded(
            "/bin/sh",
            &["-c", &script],
            None,
            Duration::from_secs(60),
            1024,
        );
        let Ok(captured) = out else {
            panic!("shell should spawn");
        };
        assert!(
            captured.stdout.contains("visible"),
            "stdout={:?}",
            captured.stdout
        );
        assert!(!captured.timed_out);
        let pid = std::fs::read_to_string(&pidfile)
            .unwrap_or_default()
            .trim()
            .to_owned();
        assert!(!pid.is_empty(), "background pid missing");
        let alive = || {
            Command::new("kill")
                .args(["-0", &pid])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        };
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while alive() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            !alive(),
            "background child {pid} survived the bounded helper"
        );
        assert_eq!(
            capture_threads(),
            0,
            "pipe reader threads outlived the call"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
