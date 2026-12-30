//! What a member's worktree holds now.

use super::git::{WRITE_TIMEOUT, git};
use super::{Member, is_worktree};
use crate::worktree_scan::{self, Evidence};

/// Changed files listed per repository.
const MAX_FILES: usize = 200;

/// One changed file: git's two status letters and the path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileState {
    pub code: String,
    pub path: String,
}

/// What a member's worktree holds now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The worktree folder is there.
    pub exists: bool,
    pub evidence: Evidence,
    /// The first changed files.
    pub files: Vec<FileState>,
    /// Commits on the branch since the task created it.
    pub commits: usize,
}

/// Read a member's worktree (blocking git calls).
#[must_use]
pub fn inspect(member: &Member) -> Status {
    if !member.ready() || !is_worktree(&member.path) {
        return Status::default();
    }
    let files = git(
        &member.path,
        &[
            "-c",
            "core.quotepath=false",
            "status",
            "--porcelain",
            "-uall",
        ],
        WRITE_TIMEOUT,
    )
    .map(|out| {
        out.lines()
            .filter_map(|line| {
                Some(FileState {
                    code: line.get(..2)?.trim().to_owned(),
                    path: line.get(3..)?.to_owned(),
                })
            })
            .take(MAX_FILES)
            .collect()
    })
    .unwrap_or_default();
    let commits = (!member.start.is_empty())
        .then(|| {
            let range = format!("{}..HEAD", member.start);
            git(
                &member.path,
                &["rev-list", "--count", &range],
                WRITE_TIMEOUT,
            )
            .ok()?
            .trim()
            .parse()
            .ok()
        })
        .flatten()
        .unwrap_or_default();
    Status {
        exists: true,
        evidence: worktree_scan::evidence(&member.path, &member.base),
        files,
        commits,
    }
}
