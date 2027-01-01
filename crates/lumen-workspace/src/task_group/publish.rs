//! Committing and pushing a member's work.

use super::git::{WRITE_TIMEOUT, git};
use super::{Member, is_worktree};

/// Stage everything and commit it; `false` when there is nothing to commit.
///
/// # Errors
///
/// Returns git's reason (a failing hook, a conflict, a missing identity).
pub fn commit_all(member: &Member, message: &str) -> Result<bool, String> {
    if !is_worktree(&member.path) {
        return Err("the worktree is missing".to_owned());
    }
    if message.trim().is_empty() {
        return Err("enter a commit message".to_owned());
    }
    if git(&member.path, &["status", "--porcelain"], WRITE_TIMEOUT)?
        .trim()
        .is_empty()
    {
        return Ok(false);
    }
    git(&member.path, &["add", "-A"], WRITE_TIMEOUT)?;
    // The status is read without the filters of the repository: a change that one of them takes
    // out is none once the files are staged.
    let staged = ["diff", "--cached", "--name-only"];
    if git(&member.path, &staged, WRITE_TIMEOUT)?.trim().is_empty() {
        return Ok(false);
    }
    git(&member.path, &["commit", "-m", message], WRITE_TIMEOUT)?;
    Ok(true)
}

/// The remote a member publishes to, when its repository has one.
#[must_use]
pub(crate) fn push_remote(member: &Member) -> Option<String> {
    let remotes = git(&member.path, &["remote"], WRITE_TIMEOUT).ok()?;
    let mut names = remotes
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let first = names.next()?.to_owned();
    Some(if remotes.lines().any(|name| name.trim() == "origin") {
        "origin".to_owned()
    } else {
        first
    })
}

/// Push the member's branch, setting its upstream on the first push.
///
/// # Errors
///
/// Returns git's reason, or that there is no remote.
pub fn push(member: &Member) -> Result<(), String> {
    if !is_worktree(&member.path) {
        return Err("the worktree is missing".to_owned());
    }
    let upstream = git(
        &member.path,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
        WRITE_TIMEOUT,
    );
    let remote = push_remote(member).ok_or_else(|| "this repository has no remote".to_owned())?;
    let tracks_own =
        upstream.is_ok_and(|name| name.trim() == format!("{remote}/{}", member.branch));
    let args: Vec<&str> = if tracks_own {
        vec!["push"]
    } else {
        vec!["push", "--set-upstream", &remote, "HEAD"]
    };
    git(&member.path, &args, WRITE_TIMEOUT).map(|_| ())
}
