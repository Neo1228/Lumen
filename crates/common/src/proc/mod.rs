//! Bounded child-process helpers: capped pipe reads, process-group spawn,
//! deadline waits and tree kill.

#[cfg(windows)]
mod job;
pub mod login_env;
mod shell_env;
mod tree;

#[cfg(windows)]
pub use job::{Containment, contain};
pub use login_env::command;
pub use shell_env::{
    IMPORTED_VARS, common_install_dirs, launch_environment, merge_path, parse_env_dump,
    probe_shell_env, shell_environment,
};
#[cfg(unix)]
pub use tree::kill_groups;
pub use tree::kill_process_tree;

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::{PoisonError, RwLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Read `reader` to EOF keeping at most `cap` bytes; the flag reports that
/// bytes were dropped. The pipe is always drained so the child never blocks.
pub fn read_bounded<R: Read>(mut reader: R, cap: usize) -> (Vec<u8>, bool) {
    let mut bytes = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let room = cap.saturating_sub(bytes.len());
                let take = n.min(room);
                if take > 0 {
                    bytes.extend_from_slice(&chunk[..take]);
                }
                if take < n {
                    truncated = true;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (bytes, truncated)
}

/// The user's home directory: `HOME`, else `USERPROFILE` (Windows sets only the
/// latter). Empty values count as unset.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    crate::host::home_dir()
}

/// File names that can start `program`, in lookup order. On Windows the
/// runnable extensions come before the bare name: npm installs an unrunnable
/// `sh` script named `claude` beside `claude.cmd`.
#[must_use]
pub fn executable_names(program: &str, windows: bool) -> Vec<String> {
    let has_extension = Path::new(program)
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| {
            ["exe", "cmd", "bat", "com"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        });
    if !windows || has_extension {
        return vec![program.to_owned()];
    }
    let mut names: Vec<String> = ["exe", "cmd", "bat", "com"]
        .iter()
        .map(|ext| format!("{program}.{ext}"))
        .collect();
    names.push(program.to_owned());
    names
}

/// First runnable `program` in the directories of `path_var`, without a shell.
#[must_use]
pub fn find_on_path(program: &str, path_var: &OsStr) -> Option<PathBuf> {
    let names = executable_names(program, cfg!(windows));
    std::env::split_paths(path_var)
        .filter(|dir| !dir.as_os_str().is_empty())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| {
            let Ok(meta) = std::fs::metadata(candidate) else {
                return false;
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                meta.is_file() && meta.permissions().mode() & 0o111 != 0
            }
            #[cfg(not(unix))]
            {
                meta.is_file()
            }
        })
}

/// The path to hand `Command::new` for a user-configured `program`. Windows
/// only appends `.exe` to a bare name, so `npx` and other `.cmd` shims need
/// the `PATH` lookup here; elsewhere the name is returned unchanged.
#[must_use]
pub fn resolve_program(program: &str) -> PathBuf {
    if cfg!(windows)
        && !program.contains(['/', '\\'])
        && let Some(found) = login_env::var_os("PATH").and_then(|dirs| find_on_path(program, &dirs))
    {
        return found;
    }
    PathBuf::from(program)
}

/// `/bin/sh <unix_flag> script`, or `cmd /D /S /C "script"` on Windows. The
/// Windows script is passed verbatim: `cmd` does not parse the backslash
/// escaping `Command::arg` applies to quotes.
#[must_use]
pub fn script_command(unix_flag: &str, script: &str) -> Command {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let _ = unix_flag;
        let mut command = command("cmd");
        // `/S` strips exactly the outer quote pair and keeps the rest.
        command.raw_arg(format!("/D /S /C \"{script}\""));
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = command("/bin/sh");
        command.arg(unix_flag).arg(script);
        command
    };
    // A login shell reads the startup files in the home folder.
    crate::host::isolate(&mut command);
    command
}

/// A command that runs `script` through the platform shell (`/bin/sh -lc`, or
/// `cmd /C` on Windows). On Unix it leads its own process group so
/// [`kill_tree`] can take the whole tree down. Stdio is left to the caller.
#[must_use]
pub fn shell_command(script: &str) -> Command {
    #[cfg_attr(
        not(unix),
        allow(unused_mut, reason = "only unix adds the process group")
    )]
    let mut command = script_command("-lc", script);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// Spawn `command` as the leader of a new process group (Unix) so
/// [`kill_tree`] can take down its descendants too.
pub fn spawn_group(command: &mut Command) -> std::io::Result<Child> {
    crate::host::isolate(command);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn()
}

/// Kill the child and everything it started: descendants, orphans re-parented to init and
/// jobs that left its process group (Unix, from a `ps` snapshot; see [`kill_process_tree`]), or
/// the whole tree via `taskkill /T` (Windows).
pub fn kill_tree(child: &mut Child) {
    match child.try_wait() {
        // Still running (so its pid cannot have been recycled): take the whole tree.
        Ok(None) => kill_process_tree(child.id(), None),
        // Already gone: only members left in its group can remain.
        #[cfg(unix)]
        _ => kill_groups(&[i32::try_from(child.id()).unwrap_or(0)]),
        #[cfg(not(unix))]
        _ => {}
    }
    let _ = child.kill();
}

/// How [`wait_bounded`] ended.
#[derive(Debug)]
#[must_use = "ignoring a timeout or failure hides that the child was killed"]
pub enum WaitOutcome {
    /// The child exited by itself with this status.
    Exited(ExitStatus),
    /// Deadline passed; the tree was killed and the child reaped.
    TimedOut,
    /// `try_wait` failed; the tree was killed and the child reaped.
    Failed(std::io::Error),
}

/// Poll `child` every 5 ms until it exits or `limit` elapses.
pub fn wait_bounded(child: &mut Child, limit: Duration) -> WaitOutcome {
    let deadline = Instant::now()
        .checked_add(limit)
        .unwrap_or_else(Instant::now);
    wait_until(child, &mut || Instant::now() >= deadline)
}

/// [`wait_bounded`] with the deadline supplied as a predicate, polled every 5 ms: the child is killed
/// and reaped the first time `expired` returns true. A test passes a condition on the child's own
/// progress (a file it touched) instead of racing a wall-clock timeout against shell start-up.
pub fn wait_until(child: &mut Child, expired: &mut dyn FnMut() -> bool) -> WaitOutcome {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return WaitOutcome::Exited(status),
            Ok(None) => {
                if expired() {
                    kill_tree(child);
                    let _ = child.wait();
                    return WaitOutcome::TimedOut;
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(err) => {
                kill_tree(child);
                let _ = child.wait();
                return WaitOutcome::Failed(err);
            }
        }
    }
}

/// Bounds for [`capture`].
#[derive(Clone, Copy, Debug)]
pub struct CaptureLimits {
    /// Wall-clock limit for the child to exit.
    pub timeout: Duration,
    /// Per-stream byte cap; the rest of each pipe is drained and dropped.
    pub max_bytes: usize,
    /// How long to wait for a reader thread after a normal exit.
    pub grace: Duration,
    /// How long to wait for a reader thread after the tree was killed.
    pub timeout_grace: Duration,
}

type CwdEnv = Box<dyn Fn(&Path) -> Vec<(String, String)> + Send + Sync>;

static CWD_ENV: RwLock<Option<CwdEnv>> = RwLock::new(None);

/// Install the variables agent processes get for their working directory (the app does this at
/// startup: the worktree's port block and the project variables). Replaces an earlier source.
pub fn install_cwd_env(source: impl Fn(&Path) -> Vec<(String, String)> + Send + Sync + 'static) {
    *CWD_ENV.write().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(source));
}

/// Add the installed variables for `command`'s working directory; nothing without one. Call it
/// after any `env_clear`.
pub fn apply_cwd_env(command: &mut Command) {
    let source = CWD_ENV.read().unwrap_or_else(PoisonError::into_inner);
    let Some(source) = source.as_ref() else {
        return;
    };
    let Some(dir) = command.get_current_dir().map(Path::to_path_buf) else {
        return;
    };
    command.envs(source(&dir));
}

/// Credentials Lumen puts into the processes it starts: a terminal's status-hook token and the
/// password-prompt channel of its `ssh`. A copy inherited from an outer Lumen is stale, so no
/// child gets one it was not handed.
pub const INJECTED_SECRET_VARS: [&str; 2] = ["LUMEN_AGENT_HOOK_TOKEN", "LUMEN_ASKPASS"];

/// Credentials only Lumen itself reads. An agent CLI has no use for them. `LUMEN_IPC_TOKEN` is not
/// one: the `lumen` command an agent runs signs in with it, and without it would use the
/// unrestricted token on disk.
pub const APP_SECRET_VARS: [&str; 2] = ["LUMEN_REMOTE_PASSWORD", "LUMEN_GITEA_TOKEN"];

/// Keep Lumen's own credentials out of an agent process. Everything else it inherits stays, the
/// provider keys and tokens of the user's environment included, as does a variable `command` was
/// explicitly given.
pub fn withhold_lumen_secrets(command: &mut Command) {
    for name in INJECTED_SECRET_VARS.into_iter().chain(APP_SECRET_VARS) {
        let given = command
            .get_envs()
            .any(|(key, value)| key == name && value.is_some());
        if !given {
            command.env_remove(name);
        }
    }
}

/// Result of [`capture`].
#[derive(Debug)]
#[must_use = "the captured output and outcome are the point of the call"]
pub struct Captured {
    /// How the wait ended.
    pub outcome: WaitOutcome,
    /// Standard output, at most [`CaptureLimits::max_bytes`] bytes.
    pub stdout: Vec<u8>,
    /// Standard error, at most [`CaptureLimits::max_bytes`] bytes.
    pub stderr: Vec<u8>,
    /// Bytes of `stdout` were dropped by the cap.
    pub stdout_truncated: bool,
    /// Bytes of `stderr` were dropped by the cap.
    pub stderr_truncated: bool,
    /// A reader thread did not finish within its grace period (a descendant kept the pipe
    /// open), so the output above may be cut short.
    pub incomplete: bool,
}

fn spawn_reader<R>(pipe: Option<R>, cap: usize) -> mpsc::Receiver<(Vec<u8>, bool)>
where
    R: Read + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    match pipe {
        Some(pipe) => {
            thread::spawn(move || {
                let _ = tx.send(read_bounded(pipe, cap));
            });
        }
        None => {
            let _ = tx.send((Vec::new(), false));
        }
    }
    rx
}

/// Drain the child's piped stdout/stderr on helper threads (so a full pipe
/// cannot stall the child), wait at most `limits.timeout` ([`wait_bounded`]
/// semantics) and collect the output. A grandchild that keeps a pipe open
/// cannot hang the caller: each reader is awaited for the grace period only.
pub fn capture(child: &mut Child, limits: CaptureLimits) -> Captured {
    let deadline = Instant::now()
        .checked_add(limits.timeout)
        .unwrap_or_else(Instant::now);
    capture_until(child, limits, &mut || Instant::now() >= deadline)
}

/// [`capture`] with the deadline supplied as a predicate (see [`wait_until`]); `limits.timeout` is
/// not read.
pub fn capture_until(
    child: &mut Child,
    limits: CaptureLimits,
    expired: &mut dyn FnMut() -> bool,
) -> Captured {
    let stdout_rx = spawn_reader(child.stdout.take(), limits.max_bytes);
    let stderr_rx = spawn_reader(child.stderr.take(), limits.max_bytes);
    let outcome = wait_until(child, expired);
    let grace = if matches!(outcome, WaitOutcome::Exited(_)) {
        limits.grace
    } else {
        limits.timeout_grace
    };
    let stdout_read = stdout_rx.recv_timeout(grace);
    let stderr_read = stderr_rx.recv_timeout(grace);
    let incomplete = stdout_read.is_err() || stderr_read.is_err();
    let (stdout, stdout_truncated) = stdout_read.unwrap_or_default();
    let (stderr, stderr_truncated) = stderr_read.unwrap_or_default();
    Captured {
        outcome,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
        incomplete,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lookup_prefers_runnable_extensions() {
        assert_eq!(
            executable_names("claude", true),
            [
                "claude.exe",
                "claude.cmd",
                "claude.bat",
                "claude.com",
                "claude"
            ]
        );
        assert_eq!(executable_names("ssh.EXE", true), ["ssh.EXE"]);
        assert_eq!(executable_names("claude", false), ["claude"]);
    }

    #[cfg(windows)]
    #[test]
    fn cmd_receives_quotes_verbatim() {
        let out = shell_command(r#"echo "a b" & echo c"#)
            .output()
            .expect("cmd runs");
        let text = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            text.lines().next().map(str::trim),
            Some(r#""a b""#),
            "{text}"
        );
    }

    #[test]
    fn read_bounded_caps_and_flags_truncation() {
        let (bytes, truncated) = read_bounded(&b"abcdef"[..], 4);
        assert_eq!(bytes, b"abcd");
        assert!(truncated);
        let (bytes, truncated) = read_bounded(&b"ab"[..], 4);
        assert_eq!(bytes, b"ab");
        assert!(!truncated);
    }

    #[cfg(unix)]
    #[test]
    fn wait_bounded_times_out_and_reaps() {
        let mut command = command("sleep");
        command.arg("30");
        let Ok(mut child) = spawn_group(&mut command) else {
            return;
        };
        let outcome = wait_bounded(&mut child, Duration::from_millis(50));
        assert!(matches!(outcome, WaitOutcome::TimedOut));
    }

    #[cfg(unix)]
    fn sh(script: &str) -> Child {
        use std::process::Stdio;
        let mut command = command("/bin/sh");
        command
            .args(["-c", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        spawn_group(&mut command).expect("spawn sh")
    }

    #[cfg(unix)]
    const LIMITS: CaptureLimits = CaptureLimits {
        timeout: Duration::from_secs(60),
        max_bytes: 16,
        grace: Duration::from_millis(500),
        timeout_grace: Duration::from_millis(50),
    };

    #[cfg(unix)]
    #[test]
    fn capture_collects_both_streams_and_caps() {
        let mut child = sh("printf 0123456789abcdefXYZ; printf err >&2; exit 3");
        let out = capture(&mut child, LIMITS);
        match out.outcome {
            WaitOutcome::Exited(status) => assert_eq!(status.code(), Some(3)),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(out.stdout, b"0123456789abcdef");
        assert!(out.stdout_truncated);
        assert_eq!(out.stderr, b"err");
        assert!(!out.stderr_truncated);
        assert!(!out.incomplete);
    }

    #[cfg(unix)]
    #[test]
    fn capture_times_out_kills_tree_and_keeps_partial_output() {
        // Ten minutes of sleep: returning at all proves the deadline fires and kills the tree.
        let ready =
            std::env::temp_dir().join(format!("lumen-capture-ready-{}", std::process::id()));
        let _ = std::fs::remove_file(&ready);
        let mut child = sh(&format!(
            "printf partial; : > '{}'; sleep 600 & wait",
            ready.display()
        ));
        // The deadline is "the shell has printed": no wall-clock race with its start-up.
        let out = capture_until(&mut child, LIMITS, &mut || ready.exists());
        let _ = std::fs::remove_file(&ready);
        assert!(matches!(out.outcome, WaitOutcome::TimedOut));
        assert_eq!(out.stdout, b"partial");
    }

    /// `kill -0`: zombies count as alive, so callers reap first.
    #[cfg(unix)]
    fn alive(pid: i32) -> bool {
        use std::process::Stdio;
        command("kill")
            .args(["-0", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    /// Pids the shell script printed, one per line, once `count` have appeared.
    #[cfg(unix)]
    fn printed_pids(child: &mut Child, count: usize) -> Vec<i32> {
        use std::io::{BufRead, BufReader};
        let Some(stdout) = child.stdout.take() else {
            return Vec::new();
        };
        BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| line.trim().parse().ok())
            .take(count)
            .collect()
    }

    #[cfg(unix)]
    fn assert_all_die(pids: &[i32]) {
        crate::testutil::wait_for(
            &format!("processes {pids:?} to die after kill_tree"),
            || !pids.iter().any(|&pid| alive(pid)),
        );
    }

    #[cfg(unix)]
    #[test]
    fn kill_tree_kills_a_job_that_left_the_process_group() {
        // `set -m` gives the background job its own group: `kill -KILL -pgid` of the shell's
        // group cannot reach it, the ps snapshot can.
        let mut child = sh("set -m; sleep 981 & echo $!; sleep 982 & echo $!; wait");
        let pids = printed_pids(&mut child, 2);
        assert_eq!(pids.len(), 2);
        assert!(pids.iter().all(|&pid| alive(pid)));
        kill_tree(&mut child);
        let _ = child.wait();
        assert_all_die(&pids);
    }
}

#[cfg(test)]
mod cwd_env_tests {
    use super::*;

    #[test]
    fn agents_get_no_lumen_credentials_but_keep_provider_keys() {
        let mut command = command("agent");
        command
            .env("ANTHROPIC_API_KEY", "user-key")
            .env("LUMEN_GITEA_TOKEN", "given-on-purpose");
        withhold_lumen_secrets(&mut command);
        let changes: Vec<_> = command.get_envs().collect();
        let removed = |name: &str| changes.contains(&(OsStr::new(name), None));
        for name in [
            "LUMEN_AGENT_HOOK_TOKEN",
            "LUMEN_ASKPASS",
            "LUMEN_REMOTE_PASSWORD",
        ] {
            assert!(removed(name), "{name}");
        }
        assert!(!removed("LUMEN_GITEA_TOKEN"), "explicitly given");
        for name in [
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "LUMEN_IPC_TOKEN",
            "PATH",
        ] {
            assert!(!removed(name), "{name} is the user's");
        }
    }

    #[test]
    fn installed_variables_follow_the_working_directory() {
        let marked = std::env::temp_dir().join("lumen-cwd-env-marker");
        let wanted = marked.clone();
        install_cwd_env(move |dir| {
            if dir == wanted {
                vec![("LUMEN_PORT".to_owned(), "20010".to_owned())]
            } else {
                Vec::new()
            }
        });
        let value = |command: &Command| {
            command
                .get_envs()
                .find(|(name, _)| *name == "LUMEN_PORT")
                .and_then(|(_, value)| value.map(OsStr::to_owned))
        };
        let mut inside = command("agent");
        inside.current_dir(&marked).env_clear();
        apply_cwd_env(&mut inside);
        assert_eq!(value(&inside), Some("20010".into()));
        let mut elsewhere = command("agent");
        apply_cwd_env(&mut elsewhere);
        assert_eq!(value(&elsewhere), None);
    }
}
