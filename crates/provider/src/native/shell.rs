use crate::config::truncate_bytes;
use crate::native::defs::arg_str;
use crate::native::fs_tools::ToolOutcome;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Most combined stdout/stderr characters shown for one run_command call.
const COMMAND_OUTPUT_LIMIT: usize = 8192;
/// Most bytes read per stream from a command the user's own tools run (git reads for the
/// panels); long histories and diffs must not be cut at the model-facing limit.
const USER_OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
/// Wall-clock limit for one run_command call without its own `timeout_secs`.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest limit a model may ask for.
const COMMAND_TIMEOUT_MAX_SECS: u64 = 600;
/// Extra bytes read beyond [`COMMAND_OUTPUT_LIMIT`] so truncation can be detected.
const READ_LIMIT_SLACK: usize = 4096;
/// Delay before the pump re-checks child exit.
const WAIT_POLL: Duration = Duration::from_millis(15);
/// How long to wait for a pipe reader after the child tree is killed.
const READER_GRACE: Duration = Duration::from_millis(500);
/// How long the pipe readers get to deliver their output.
const READER_RECV: Duration = Duration::from_millis(700);

static ACTIVE_READERS: AtomicUsize = AtomicUsize::new(0);

struct ReaderGuard;

impl Drop for ReaderGuard {
    fn drop(&mut self) {
        ACTIVE_READERS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn spawn_reader(work: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    ACTIVE_READERS.fetch_add(1, Ordering::SeqCst);
    thread::spawn(move || {
        let _guard = ReaderGuard;
        work();
    })
}

fn join_within(handle: JoinHandle<()>, grace: Duration) {
    let deadline = Instant::now() + grace;
    while !handle.is_finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

#[cfg(test)]
#[cfg(unix)]
pub(crate) fn active_readers() -> usize {
    ACTIVE_READERS.load(Ordering::SeqCst)
}

pub(super) fn tool_run_command(root: &Path, args: &Value) -> ToolOutcome {
    let Some(command) = arg_str(args, "command").filter(|c| !c.trim().is_empty()) else {
        return ToolOutcome::Error("run_command requires a non-empty command".to_string());
    };
    let mut cmd = lumen_common::proc::script_command("-c", command);
    let timeout = args
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .map_or(COMMAND_TIMEOUT, |secs| {
            Duration::from_secs(secs.clamp(1, COMMAND_TIMEOUT_MAX_SECS))
        });
    match run_command_bounded(&mut cmd, root, timeout) {
        Ok((code, stdout, stderr)) => {
            let mut combined = String::new();
            if !stdout.is_empty() {
                combined.push_str(&stdout);
            }
            if !stderr.is_empty() {
                if !combined.is_empty() && !combined.ends_with('\n') {
                    combined.push('\n');
                }
                combined.push_str(&stderr);
            }
            let code_label = code
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal/timeout".to_string());
            let body = truncate_bytes(&combined, COMMAND_OUTPUT_LIMIT);
            let text = format!("exit code: {code_label}\n{body}");
            if code == Some(0) {
                ToolOutcome::Done(text)
            } else {
                ToolOutcome::Error(text)
            }
        }
        Err(err) => ToolOutcome::Error(err),
    }
}

pub fn run_shell_bounded(
    root: &Path,
    command: &str,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    if root.as_os_str().is_empty() {
        return Err("working directory is empty".to_string());
    }
    let root = lumen_common::paths::canonicalize(root)
        .map_err(|err| format!("could not resolve cwd: {err}"))?;
    let mut cmd = lumen_common::proc::script_command("-c", command);
    run_command_bounded(&mut cmd, &root, timeout)
}

/// Run an explicit user-requested command with inherited environment (needed
/// for git/gh credentials and SSH agent). Model tool calls still use the
/// scrubbed [`run_shell_bounded`] path.
pub fn run_user_shell_bounded(
    root: &Path,
    command: &str,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    if root.as_os_str().is_empty() {
        return Err("working directory is empty".to_string());
    }
    let root = lumen_common::paths::canonicalize(root)
        .map_err(|err| format!("could not resolve cwd: {err}"))?;
    let mut cmd = lumen_common::proc::script_command("-c", command);
    cmd.current_dir(&root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("TERM", "dumb");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    spawn_and_wait_command(&mut cmd, timeout, USER_OUTPUT_LIMIT)
}

/// An empty per-process directory (mode 0700) that stands in for `$HOME` of model-run commands.
fn scratch_home() -> PathBuf {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("lumen-command-home-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
        dir
    })
    .clone()
}

fn run_command_bounded(
    cmd: &mut Command,
    root: &Path,
    timeout: Duration,
) -> Result<(Option<i32>, String, String), String> {
    cmd.current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .env(
            "PATH",
            std::env::var_os("PATH")
                .unwrap_or_else(|| std::ffi::OsString::from("/usr/bin:/bin:/usr/sbin:/sbin")),
        )
        // Not the workspace: a login `.profile`/`.gitconfig` planted in a repository must not be read.
        .env("HOME", scratch_home())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LANG", "C.UTF-8")
        .env("TERM", "dumb");
    // Windows: `cmd` and most programs fail to start without these.
    #[cfg(windows)]
    {
        for name in [
            "SystemRoot",
            "SystemDrive",
            "ComSpec",
            "PATHEXT",
            "TEMP",
            "TMP",
        ] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        cmd.env("USERPROFILE", scratch_home());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    spawn_and_wait_command(cmd, timeout, COMMAND_OUTPUT_LIMIT + READ_LIMIT_SLACK)
}

fn spawn_and_wait_command(
    cmd: &mut Command,
    timeout: Duration,
    read_limit: usize,
) -> Result<(Option<i32>, String, String), String> {
    // After any `env_clear`: the worktree's port block and project variables.
    lumen_common::proc::apply_cwd_env(cmd);
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("run_command failed to spawn: {err}"))?;
    let pid = child.id();
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("run_command stdout not piped".to_string());
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("run_command stderr not piped".to_string());
    };
    let (out_tx, out_rx) = mpsc::channel();
    let (err_tx, err_rx) = mpsc::channel();
    let out_handle = spawn_reader(move || {
        let _ = out_tx.send(crate::process::read_capped(stdout, read_limit));
    });
    let err_handle = spawn_reader(move || {
        let _ = err_tx.send(crate::process::read_capped(stderr, read_limit));
    });
    let deadline = Instant::now() + timeout;
    let cancel = super::cancel::current();
    let mut status = None;
    let mut wait_error = None;
    loop {
        match child.try_wait() {
            Ok(Some(done)) => {
                status = Some(done);
                break;
            }
            Ok(None) => {}
            Err(err) => {
                wait_error = Some(format!("run_command wait failed: {err}"));
                break;
            }
        }
        if Instant::now() >= deadline
            || cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            break;
        }
        thread::sleep(WAIT_POLL);
    }
    if wait_error.is_some() || status.is_none() {
        crate::process::kill_child_tree(&mut child);
        let _ = child.wait();
    }
    crate::process::kill_process_group(pid);
    let stdout = out_rx.recv_timeout(READER_RECV).unwrap_or_default();
    let stderr = err_rx.recv_timeout(READER_RECV).unwrap_or_default();
    drop(out_rx);
    drop(err_rx);
    join_within(out_handle, READER_GRACE);
    join_within(err_handle, READER_GRACE);
    if let Some(err) = wait_error {
        return Err(err);
    }
    Ok((status.and_then(|done| done.code()), stdout, stderr))
}
