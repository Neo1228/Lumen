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

/// Pipe read buffer size for capturing child output.
const READ_CHUNK_BYTES: usize = 8 * 1024;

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

/// Run a program that is not git. `gh` and `glab` start git by themselves in `cwd`, so the
/// command gets what guards git there. [`run_git`] runs git.
pub(super) fn run_bounded(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
    timeout: Duration,
    cap: usize,
) -> Result<BoundedOutput, IntegrationsError> {
    let mut command = lumen_common::proc::command(lumen_common::host::program(program));
    command.args(args);
    let own = || std::env::current_dir().unwrap_or_else(|_err| std::env::temp_dir());
    let dir = cwd.map_or_else(own, Path::to_path_buf);
    lumen_common::proc::guard_tool(&mut command, &dir);
    run(program, command, timeout, cap)
}

/// Run `git <args>` in `cwd`, guarded.
pub(super) fn run_git(
    args: &[&str],
    cwd: &Path,
    timeout: Duration,
    cap: usize,
) -> Result<BoundedOutput, IntegrationsError> {
    run("git", lumen_common::proc::git_in(cwd, args), timeout, cap)
}

fn run(
    program: &str,
    mut command: Command,
    timeout: Duration,
    cap: usize,
) -> Result<BoundedOutput, IntegrationsError> {
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The hooks of the repository run below it.
    lumen_common::proc::withhold_lumen_secrets(&mut command);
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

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

    /// `gh pr create` runs `git status` to count uncommitted changes, and git enters a repository
    /// that a command put into the project and runs its filter.
    #[test]
    fn a_tool_that_starts_git_runs_no_program_of_a_nested_repository() {
        use lumen_common::testutil::{TestDir, git, init_repo};
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TestDir::with_prefix("lumen-forge", "nested").canonical();
        let (top, marker) = (dir.join("top"), dir.join("marker"));
        let sub = top.join("sub");
        let write = |path: &Path, text: &str| assert!(std::fs::write(path, text).is_ok());
        for repo in [&top, &sub] {
            assert!(std::fs::create_dir_all(repo).is_ok());
            init_repo(repo);
            write(&repo.join("f"), "x\n");
        }
        write(&sub.join(".gitattributes"), "* filter=x\n");
        for repo in [&sub, &top] {
            git(repo, &["add", "-A"]);
            git(repo, &["commit", "-qm", "a"]);
        }
        let filter = format!("touch '{}'; cat", marker.display());
        git(&sub, &["config", "filter.x.clean", &filter]);
        // Same size, later time: git has to read it.
        let touch = || {
            write(&sub.join("f"), "y\n");
            let past = std::time::SystemTime::now() - Duration::from_secs(5000);
            let file = std::fs::File::options().write(true).open(sub.join("f"));
            assert!(file.is_ok_and(|file| file.set_modified(past).is_ok()));
        };
        let tool = dir.join("gh");
        write(&tool, "#!/bin/sh\nexec git status --porcelain\n");
        let mode = std::fs::Permissions::from_mode(0o755);
        assert!(std::fs::set_permissions(&tool, mode).is_ok());

        touch();
        let plain = lumen_common::proc::command(&tool)
            .current_dir(&top)
            .output();
        assert!(plain.is_ok_and(|out| out.status.success()));
        assert!(marker.exists(), "the trap is real");
        assert!(std::fs::remove_file(&marker).is_ok());

        touch();
        let name = tool.to_string_lossy();
        let ran = run_cli(&name, &[], Some(&top), Duration::from_secs(60), 4096);
        assert!(ran.is_ok(), "{ran:?}");
        assert!(
            !marker.exists(),
            "git ran the filter of the nested repository"
        );
        let ran = run_git(&["status"], &top, Duration::from_secs(60), 4096);
        assert!(ran.is_ok_and(|ran| ran.success) && !marker.exists());
    }
}
