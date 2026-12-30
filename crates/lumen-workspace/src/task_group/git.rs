//! Bounded git children and what git knows about a member's worktree.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use lumen_core::proc::{self, CaptureLimits, WaitOutcome};

use super::{Member, is_worktree};
use crate::worktree_scan;

/// Longest a commit or a push runs: both may run repository hooks or talk to a server.
pub(super) const WRITE_TIMEOUT: Duration = Duration::from_secs(120);

pub(super) fn rev(path: &Path, reference: &str) -> Option<String> {
    git(
        path,
        &["rev-parse", "--verify", "--quiet", reference],
        WRITE_TIMEOUT,
    )
    .ok()
    .map(|out| out.trim().to_owned())
    .filter(|out| !out.is_empty())
}

/// One bounded git child; stdout on success, else git's reason.
pub(super) fn git(path: &Path, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut command = proc::git_command();
    command
        .arg("-C")
        .arg(lumen_common::paths::simplified(path))
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        proc::spawn_group(&mut command).map_err(|error| format!("could not run git: {error}"))?;
    let captured = proc::capture(
        &mut child,
        CaptureLimits {
            timeout,
            max_bytes: 512 * 1024,
            grace: Duration::from_millis(500),
            timeout_grace: Duration::from_millis(500),
        },
    );
    let stdout = String::from_utf8_lossy(&captured.stdout).into_owned();
    match captured.outcome {
        WaitOutcome::Exited(status) if status.success() => Ok(stdout),
        WaitOutcome::Exited(_) => {
            let stderr = String::from_utf8_lossy(&captured.stderr);
            let reason = stderr
                .lines()
                .map(str::trim)
                .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
                .or_else(|| stderr.lines().map(str::trim).find(|line| !line.is_empty()))
                .or_else(|| stdout.lines().map(str::trim).find(|line| !line.is_empty()))
                .unwrap_or("git failed");
            Err(reason.to_owned())
        }
        _ => Err("git did not finish in time".to_owned()),
    }
}

/// Whether git lists a worktree at the member's path.
pub(super) fn registered_at(member: &Member) -> bool {
    worktree_scan::list(&member.repo)
        .is_ok_and(|entries| entries.iter().any(|entry| entry.path == member.path))
}

/// Whether git already has this member's worktree on its branch.
pub(super) fn registered(member: &Member) -> bool {
    let Ok(entries) = worktree_scan::list(&member.repo) else {
        return false;
    };
    let wanted = canonical(&member.path);
    entries.iter().any(|entry| {
        canonical(&entry.path) == wanted
            && entry.branch.as_deref() == Some(member.branch.as_str())
            && is_worktree(&entry.path)
    })
}

pub(super) fn canonical(path: &Path) -> PathBuf {
    lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether git lists the member's folder as a worktree of its repository.
pub(super) fn member_owns_folder(member: &Member) -> bool {
    let wanted = canonical(&member.path);
    worktree_scan::list(&member.repo)
        .is_ok_and(|entries| entries.iter().any(|entry| canonical(&entry.path) == wanted))
}
