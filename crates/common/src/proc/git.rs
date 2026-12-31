//! Git children: which ambient variables they never see, and one bounded way to run them.

use std::process::{Command, Stdio};
use std::time::Instant;

use super::{CaptureLimits, Captured, TERM_GRACE, ask_unreaped_group, capture_until, spawn_group};

/// Ambient git variables that would point a child at a repository other than the workspace's own.
pub const LOCATION_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    "GIT_PREFIX",
    "GIT_QUARANTINE_PATH",
];

/// Remove the ambient git location variables from `command` so it reads the repository in its
/// own working directory.
pub fn clear_location_env(command: &mut Command) {
    for name in LOCATION_ENV {
        command.env_remove(name);
    }
    crate::host::bound_git(command);
}

/// Run `command`, built by [`git_command`](super::git_command) or
/// [`engine_git`](super::engine_git), feeding it `input` and never letting it prompt. The child
/// and what it started are killed after `limits.timeout`, or once `cancelled` says so; both end as
/// [`WaitOutcome::TimedOut`](super::WaitOutcome::TimedOut). `limits.max_bytes` caps each stream.
///
/// # Errors
/// Git could not be started.
pub fn run_git_bounded(
    command: &mut Command,
    input: Stdio,
    limits: CaptureLimits,
    mut cancelled: impl FnMut() -> bool,
) -> std::io::Result<Captured> {
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_group(command)?;
    let now = Instant::now();
    // A limit too far off to name is no limit.
    let deadline = now.checked_add(limits.timeout);
    let group = child.id();
    let mut expired = || {
        if !cancelled() && deadline.is_none_or(|at| Instant::now() < at) {
            return false;
        }
        // Asked to end first: git removes its lock files and half-made folders itself. This is
        // asked only while the child is not reaped, so the number is its own. What stays is
        // killed by the caller.
        let _ = ask_unreaped_group(group, TERM_GRACE);
        true
    };
    Ok(capture_until(&mut child, limits, &mut expired))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::proc::{WaitOutcome, git_command};
    use std::time::Duration;

    const LIMITS: CaptureLimits = CaptureLimits {
        timeout: Duration::from_secs(30),
        max_bytes: 8,
        grace: Duration::from_secs(5),
        timeout_grace: Duration::from_secs(1),
    };

    #[test]
    fn input_is_fed_output_is_capped_and_a_cancel_kills() {
        let dir = crate::testutil::TestDir::new("run-git");
        let file = dir.join("in");
        std::fs::write(&file, "0123456789").unwrap();
        let mut hash = git_command();
        hash.args(["hash-object", "--stdin"]);
        let input = Stdio::from(std::fs::File::open(&file).unwrap());
        let done = run_git_bounded(&mut hash, input, LIMITS, || false).unwrap();
        assert!(matches!(done.outcome, WaitOutcome::Exited(status) if status.success()));
        assert_eq!((done.stdout.len(), done.stdout_truncated), (8, true));

        let mut wait = git_command();
        wait.args(["-c", "alias.wait=!sleep 30", "wait"]);
        let started = Instant::now();
        let done = run_git_bounded(&mut wait, Stdio::null(), LIMITS, || true).unwrap();
        assert!(matches!(done.outcome, WaitOutcome::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_cancelled_command_is_asked_to_leave_before_it_is_killed() {
        let dir = crate::testutil::TestDir::new("run-git-asked");
        let (ready, asked) = (dir.join("ready"), dir.join("asked"));
        // Stands in for git, which takes back what it was making when it is asked to leave.
        let mut stand_in = crate::proc::command("/bin/sh");
        stand_in.args([
            "-c",
            "trap ': > \"$1\"; exit 0' TERM; : > \"$0\"; while :; do sleep 0.05; done",
        ]);
        stand_in.arg(&ready).arg(&asked);
        let done = run_git_bounded(&mut stand_in, Stdio::null(), LIMITS, || ready.exists());
        assert!(matches!(done.unwrap().outcome, WaitOutcome::TimedOut));
        assert!(asked.exists(), "killed without being asked");
    }
}
