//! Repository state as `git status` and the branch compare describe it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub mod graph;
pub mod history;
mod nested;
pub mod operation;
mod read;

pub use operation::Operation;
pub use read::*;

/// Files listed per area before the panel says there are too many changes to list.
pub const LIST_CAP: usize = 5000;
/// The sections of the panel list, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScmArea {
    Conflicts,
    Staged,
    Changes,
    Untracked,
    /// Files committed on this branch since the comparison base.
    Branch,
}

impl ScmArea {
    pub const ALL: [Self; 5] = [
        Self::Conflicts,
        Self::Staged,
        Self::Changes,
        Self::Untracked,
        Self::Branch,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Conflicts => "Conflicts",
            Self::Staged => "Staged",
            Self::Changes => "Changes",
            Self::Untracked => "Untracked",
            Self::Branch => "Committed on Branch",
        }
    }
}

/// What happened to a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
    Conflict,
}

impl ScmKind {
    /// The status letter.
    pub fn letter(self) -> char {
        match self {
            Self::Modified => 'M',
            Self::Added => 'A',
            Self::Deleted => 'D',
            Self::Renamed => 'R',
            Self::Copied => 'C',
            Self::TypeChanged => 'T',
            Self::Untracked => 'U',
            Self::Conflict => '!',
        }
    }
}

/// One file in one section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScmEntry {
    pub path: String,
    /// The previous path of a rename or copy.
    pub old_path: Option<String>,
    pub area: ScmArea,
    pub kind: ScmKind,
    /// Lines added and removed; `None` for untracked and binary files.
    pub counts: Option<(u32, u32)>,
    /// What a conflict is ("Both modified"), for conflict rows.
    pub conflict: Option<&'static str>,
}

/// The repository as `git status` and the branch compare last described it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScmSnapshot {
    /// Top of the working tree: every change command runs here, whatever the workspace subdirectory.
    pub root: PathBuf,
    /// The branch `HEAD` is on; `None` when detached.
    pub branch: Option<String>,
    /// Short object name of `HEAD` (empty before the first commit).
    pub head: String,
    pub detached: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// The repository has at least one commit.
    pub has_commits: bool,
    /// The remote a new branch is published to.
    pub remote: Option<String>,
    /// A merge, rebase, cherry-pick or revert stopped in the middle.
    pub operation: Option<Operation>,
    pub entries: Vec<ScmEntry>,
    /// More changes exist than the panel lists.
    pub truncated: bool,
    /// What differs inside each changed submodule, by path.
    pub submodules: BTreeMap<String, SubmoduleState>,
    /// Changed files the repository has a filter for that did not run for this reading: what is
    /// shown of them is the file as it lies on the disk, not what git would store.
    pub unfiltered: BTreeSet<String>,
    /// Files that are not listed because only content their filter removes was added. An action
    /// on everything must leave them alone: git has no copy of that content.
    pub held_by_filter: BTreeSet<String>,
}

/// The `S<c><m><u>` field of a porcelain status line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubmoduleState {
    /// The checked-out commit is not the recorded one.
    pub commit_changed: bool,
    /// Tracked files inside it are modified.
    pub modified: bool,
    /// It holds untracked files.
    pub untracked: bool,
}

impl ScmSnapshot {
    pub fn count(&self, area: ScmArea) -> usize {
        self.entries.iter().filter(|e| e.area == area).count()
    }
}

/// Files committed on this branch since the comparison base.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BranchCompare {
    pub base: String,
    /// Commits on `HEAD` the base does not have.
    pub ahead: u32,
    /// Commits on the base `HEAD` does not have.
    pub behind: u32,
    pub entries: Vec<ScmEntry>,
    /// Why the comparison failed (the base does not resolve).
    pub error: Option<String>,
}
