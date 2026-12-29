use crate::native::command_sandbox;
use crate::native::defs::arg_str;
use crate::native::fs_tools::ToolOutcome;
use crate::native::user_input::{Exposed, Patterns, Scrubber};
use lumen_common::sandbox::Level;
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Most combined stdout/stderr characters shown for one run_command call.
const COMMAND_OUTPUT_LIMIT: usize = 8192;
/// Most bytes read per stream from a command the user's own tools run (git reads for the
/// panels); long histories and diffs must not be cut at the model-facing limit.
const USER_OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
/// Most bytes per stream kept of a model's command, for the saved full output.
const SAVED_OUTPUT_LIMIT: usize = 2 * 1024 * 1024;
/// Most characters of stderr shown when stdout also has much to say.
const STDERR_SHARE: usize = COMMAND_OUTPUT_LIMIT / 2;
/// Saved outputs one process keeps; older ones are removed.
const SAVED_OUTPUTS: usize = 20;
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

/// How a command came to an end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandEnd {
    Exit(i32),
    /// Killed by a signal from outside.
    Signal,
    TimedOut(Duration),
    Cancelled,
}

impl CommandEnd {
    fn code(self) -> Option<i32> {
        match self {
            Self::Exit(code) => Some(code),
            Self::Signal | Self::TimedOut(_) | Self::Cancelled => None,
        }
    }

    fn label(self) -> String {
        match self {
            Self::Exit(code) => code.to_string(),
            Self::Signal => "none (killed by a signal)".to_string(),
            Self::TimedOut(limit) => format!(
                "none (timed out after {} s; a longer timeout_secs may let it finish)",
                limit.as_secs()
            ),
            Self::Cancelled => "none (cancelled by the user)".to_string(),
        }
    }
}

/// The end of a command and what it printed up to then.
struct Captured {
    end: CommandEnd,
    stdout: String,
    stderr: String,
}

/// Added to a stream whose pipe a surviving process still holds: more may have followed.
const PIPE_HELD_NOTE: &str = "[output may be incomplete: a background process kept the pipe open]";

/// What one pipe delivered, with the turn's secrets masked before anything is kept.
struct Sink {
    ends: crate::process::Ends,
    patterns: Option<Arc<Patterns>>,
    scrubber: Scrubber,
}

impl Sink {
    fn push(&mut self, chunk: &[u8]) {
        match &self.patterns {
            Some(patterns) => {
                let clean = self.scrubber.push(patterns, chunk);
                self.ends.push(&clean);
            }
            None => self.ends.push(chunk),
        }
    }

    fn text(&mut self) -> String {
        let held = self.scrubber.finish();
        self.ends.push(&held);
        self.ends.text()
    }
}

/// One pipe read on its own thread. What arrived stays readable even if the pipe never closes.
struct PipeReader {
    sink: Arc<Mutex<Sink>>,
    closed: mpsc::Receiver<()>,
    handle: JoinHandle<()>,
}

impl PipeReader {
    fn start(
        mut pipe: impl Read + Send + 'static,
        limit: usize,
        patterns: Option<Arc<Patterns>>,
    ) -> Self {
        let sink = Arc::new(Mutex::new(Sink {
            ends: crate::process::Ends::new(limit),
            patterns,
            scrubber: Scrubber::default(),
        }));
        let writer = Arc::clone(&sink);
        let (done, closed) = mpsc::channel();
        let handle = spawn_reader(move || {
            let mut chunk = [0u8; 4096];
            while let Ok(read) = pipe.read(&mut chunk) {
                if read == 0 {
                    break;
                }
                writer
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(&chunk[..read]);
            }
            let _ = done.send(());
        });
        Self {
            sink,
            closed,
            handle,
        }
    }

    fn finish(self) -> String {
        let closed = self.closed.recv_timeout(READER_RECV).is_ok();
        let mut text = self
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .text();
        join_within(self.handle, READER_GRACE);
        if !closed {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(PIPE_HELD_NOTE);
        }
        text
    }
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

/// Where this process saves the full output of long commands.
fn saved_dir() -> PathBuf {
    std::env::temp_dir().join(format!("lumen-command-output-{}", std::process::id()))
}

/// `path` when it names a saved command output of this process.
pub(super) fn saved_output(path: &str) -> Option<PathBuf> {
    let dir = lumen_common::paths::canonicalize(saved_dir()).ok()?;
    let target = lumen_common::paths::canonicalize(Path::new(path)).ok()?;
    (target.parent() == Some(dir.as_path())).then_some(target)
}

fn save_output(stdout: &str, stderr: &str) -> Option<PathBuf> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = saved_dir();
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&dir).ok()?;
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    if let Some(old) = number.checked_sub(SAVED_OUTPUTS) {
        let _ = fs::remove_file(dir.join(format!("{old}.log")));
    }
    let path = dir.join(format!("{number}.log"));
    fs::write(&path, format!("{stdout}\n--- stderr ---\n{stderr}")).ok()?;
    Some(path)
}

/// Head and tail of each stream, so a large stdout cannot hide the errors. Longer output is
/// saved whole and its path named.
fn bounded_output(stdout: &str, stderr: &str) -> String {
    let (out_len, err_len) = (stdout.chars().count(), stderr.chars().count());
    let err_share = err_len.min(STDERR_SHARE.max(COMMAND_OUTPUT_LIMIT.saturating_sub(out_len)));
    let mut body = super::context::head_tail(stdout, COMMAND_OUTPUT_LIMIT - err_share);
    if !stderr.is_empty() {
        if !body.is_empty() && !body.ends_with('\n') {
            body.push('\n');
        }
        body.push_str(&super::context::head_tail(stderr, err_share));
    }
    if out_len + err_len > COMMAND_OUTPUT_LIMIT
        && let Some(path) = save_output(stdout, stderr)
    {
        body.push_str(&format!("\n[full output: read_file {}]", path.display()));
    }
    body
}

pub(super) fn tool_run_command(root: &Path, args: &Value) -> ToolOutcome {
    let Some(command) = arg_str(args, "command").filter(|c| !c.trim().is_empty()) else {
        return ToolOutcome::Error("run_command requires a non-empty command".to_string());
    };
    let timeout = args
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .map_or(COMMAND_TIMEOUT, |secs| {
            Duration::from_secs(secs.clamp(1, COMMAND_TIMEOUT_MAX_SECS))
        });
    // What the user typed for this command; its files are wiped when `exposed` drops.
    let exposed = match Exposed::new(&super::user_input::current().take_pending()) {
        Ok(exposed) => exposed,
        Err(err) => return ToolOutcome::Error(err),
    };
    let level = command_sandbox::level();
    // Approval has already happened: a call that asks for the network reaches here only after
    // a person agreed to it.
    let network = command_sandbox::asks_for_network(args);
    let (mut cmd, tmpdir) = if level == Level::Off {
        (lumen_common::proc::script_command("-c", command), None)
    } else {
        let shared = [scratch_home(), saved_dir()];
        for dir in &shared {
            let _ = fs::create_dir_all(dir);
        }
        let script = [OsString::from("-c"), OsString::from(command)];
        let confined = command_sandbox::confined(
            root,
            "/bin/sh".as_ref(),
            &script,
            level,
            network,
            &shared,
            exposed.folder().as_deref(),
        );
        match confined {
            Ok((cmd, tmpdir)) => (cmd, Some(tmpdir)),
            Err(err) => return ToolOutcome::Error(err),
        }
    };
    match run_command_bounded(
        &mut cmd,
        root,
        timeout,
        SAVED_OUTPUT_LIMIT,
        &exposed,
        tmpdir.as_deref(),
    ) {
        Ok(captured) => {
            let body = bounded_output(&captured.stdout, &captured.stderr);
            let mut text = format!("exit code: {}\n{body}", captured.end.label());
            if captured.end == CommandEnd::Exit(0) {
                ToolOutcome::Done(text)
            } else {
                if let Some(note) = command_sandbox::failure_note(level, network) {
                    if !text.ends_with('\n') {
                        text.push('\n');
                    }
                    text.push_str(note);
                }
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
    run_command_bounded(
        &mut cmd,
        &root,
        timeout,
        COMMAND_OUTPUT_LIMIT + READ_LIMIT_SLACK,
        &Exposed::default(),
        None,
    )
    .map(|captured| (captured.end.code(), captured.stdout, captured.stderr))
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
    spawn_and_wait_command(&mut cmd, timeout, USER_OUTPUT_LIMIT, &Exposed::default())
        .map(|captured| (captured.end.code(), captured.stdout, captured.stderr))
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
    read_limit: usize,
    exposed: &Exposed,
    tmpdir: Option<&Path>,
) -> Result<Captured, String> {
    cmd.current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .env(
            "PATH",
            lumen_common::proc::login_env::var_os("PATH")
                .unwrap_or_else(|| OsString::from("/usr/bin:/bin:/usr/sbin:/sbin")),
        )
        // Not the workspace: a login `.profile`/`.gitconfig` planted in a repository must not be read.
        .env("HOME", scratch_home())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LANG", "C.UTF-8")
        .env("TERM", "dumb");
    if let Some(tmpdir) = tmpdir {
        cmd.env("TMPDIR", tmpdir);
    }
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
            if let Some(value) = lumen_common::proc::login_env::var_os(name) {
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
    spawn_and_wait_command(cmd, timeout, read_limit, exposed)
}

fn spawn_and_wait_command(
    cmd: &mut Command,
    timeout: Duration,
    read_limit: usize,
    exposed: &Exposed,
) -> Result<Captured, String> {
    // After any `env_clear`: the worktree's port block and project variables.
    lumen_common::proc::apply_cwd_env(cmd);
    // Last, so no project variable replaces what the user just typed.
    cmd.envs(exposed.env.iter().map(|(name, value)| (name, value)));
    // Masked while it is read: the saved full output must never hold a secret either.
    let patterns = super::user_input::current().patterns();
    let mut child = cmd
        .spawn()
        .map_err(|err| format!("run_command failed to spawn: {err}"))?;
    let pid = child.id();
    // Windows has no process group to kill: a job ends what the command leaves behind.
    #[cfg(windows)]
    let job = lumen_common::proc::contain(&child);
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
    let out = PipeReader::start(stdout, read_limit, patterns.clone());
    let err = PipeReader::start(stderr, read_limit, patterns);
    let deadline = Instant::now() + timeout;
    let cancel = super::cancel::current();
    let mut wait_error = None;
    let end = loop {
        match child.try_wait() {
            Ok(Some(done)) => break done.code().map_or(CommandEnd::Signal, CommandEnd::Exit),
            Ok(None) => {}
            Err(err) => {
                wait_error = Some(format!("run_command wait failed: {err}"));
                break CommandEnd::Signal;
            }
        }
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Relaxed))
        {
            break CommandEnd::Cancelled;
        }
        if Instant::now() >= deadline {
            break CommandEnd::TimedOut(timeout);
        }
        thread::sleep(WAIT_POLL);
    };
    if wait_error.is_some() || matches!(end, CommandEnd::Cancelled | CommandEnd::TimedOut(_)) {
        crate::process::kill_child_tree(&mut child);
        let _ = child.wait();
    }
    crate::process::kill_process_group(pid);
    #[cfg(windows)]
    drop(job);
    let stdout = out.finish();
    let stderr = err.finish();
    if let Some(err) = wait_error {
        return Err(err);
    }
    Ok(Captured {
        end,
        stdout,
        stderr,
    })
}

#[cfg(test)]
#[cfg(unix)]
mod end_tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    fn run(command: &str, timeout_secs: u64) -> String {
        let dir = TestDir::with_prefix("lumen-shell-end", "end");
        let args = serde_json::json!({"command": command, "timeout_secs": timeout_secs});
        match tool_run_command(&dir, &args) {
            ToolOutcome::Done(text) | ToolOutcome::Error(text) | ToolOutcome::Denied(text) => text,
        }
    }

    #[test]
    fn a_timeout_a_signal_and_an_exit_read_differently() {
        let text = run("printf partial; sleep 30", 1);
        assert!(text.contains("timed out after 1 s"), "{text}");
        assert!(text.contains("partial"), "{text}");
        let text = run("kill -TERM $$", 10);
        assert!(text.contains("killed by a signal"), "{text}");
        assert!(run("exit 7", 10).starts_with("exit code: 7"));
    }

    #[test]
    fn output_survives_a_pipe_that_stays_open() {
        // The reader never sees end of input while this end of the pipe is held.
        let mut child = lumen_common::proc::command("sh")
            .args(["-c", "printf early; exec sleep 30"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn");
        let reader = PipeReader::start(child.stdout.take().expect("stdout"), 100, None);
        // A loaded machine may start the shell later than `finish` waits for a closing pipe.
        let started = Instant::now();
        while !reader
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .text()
            .contains("early")
        {
            assert!(started.elapsed() < Duration::from_secs(60), "no output");
            thread::sleep(WAIT_POLL);
        }
        let text = reader.finish();
        let _ = child.kill();
        let _ = child.wait();
        assert!(text.starts_with("early\n"), "{text:?}");
        assert!(text.ends_with(PIPE_HELD_NOTE), "{text:?}");
    }
}
