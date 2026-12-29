//! Git depth for the Source Control tab: the History view with its commit graph and commit
//! detail, the stash list, the branch picker, bulk selection, the pull-request dialog and the
//! recovery notice after a failed push or pull. This file holds the panel's state; the data types are
//! `lumen_git::scm::history`, the commands live in `ops/` and the reads in `history_read.rs`.

use std::collections::BTreeSet;

use lumen_core::jobs::Job;

use lumen_git::scm::history::{
    BranchEdit, BranchInfo, CommitDetail, CommitRow, DepthConfirm, HistoryLoad, PrDialog, Recovery,
    ScmView, StashEntry,
};

/// One read the depth views started.
pub(crate) enum DepthRead {
    History(Result<Vec<CommitRow>, String>),
    Detail(String, Result<CommitDetail, String>),
    Stashes(Result<Vec<StashEntry>, String>),
    Branches(Result<Vec<BranchInfo>, String>),
    PrFacts(Result<(Vec<String>, Vec<String>), String>),
    Scope(
        super::scope::ChangeScope,
        Result<super::scope::ScopeRead, String>,
    ),
}

pub(crate) struct DepthJob {
    pub(crate) cwd: std::path::PathBuf,
    pub(crate) job: Job<DepthRead>,
}

/// Everything the depth views keep.
#[derive(Default)]
pub struct ScmDepth {
    pub(crate) view: ScmView,
    /// Selected rows: `"{area:?}\t{path}"`.
    pub(crate) selection: BTreeSet<String>,
    /// Row the last plain or toggling click landed on (shift-click extends from it).
    pub(crate) anchor: Option<String>,
    pub(crate) commits: Vec<CommitRow>,
    pub(crate) history_load: HistoryLoad,
    /// Commits read; grows by a page per "Load more".
    pub(crate) history_limit: usize,
    pub(crate) history_more: bool,
    /// The graph shows every branch, remote and tag; otherwise only what `HEAD` reaches.
    pub(crate) history_current_only: bool,
    pub(crate) selected_commit: Option<String>,
    pub(crate) detail: Option<CommitDetail>,
    pub(crate) stashes: Vec<StashEntry>,
    pub(crate) stashes_load: HistoryLoad,
    pub(crate) branches: Vec<BranchInfo>,
    pub(crate) branches_load: HistoryLoad,
    pub(crate) branch_edit: Option<BranchEdit>,
    /// The commit a branch being created starts at; `HEAD` when `None`.
    pub(crate) branch_start: Option<String>,
    pub(crate) confirm: Option<DepthConfirm>,
    /// The commit the waiting confirmation is about (stash, branch tip or `HEAD`).
    pub(crate) confirm_id: Option<String>,
    /// File marks of the selection a discard was asked about.
    pub(crate) confirm_files: Vec<crate::git::scm::FileMark>,
    pub(crate) pr: Option<PrDialog>,
    pub(crate) recovery: Option<Recovery>,
    pub(crate) jobs: Vec<DepthJob>,
    pub(crate) scroll: f32,
    /// Shift and Cmd/Ctrl state of the last press, and when it happened.
    pub(crate) press_mods: Option<(bool, bool, std::time::Instant)>,
    /// List scroll to come back to after closing a commit.
    pub(crate) saved_scroll: f32,
    /// Seconds since the epoch the relative times are measured from (scenes pin it).
    pub(crate) now: Option<i64>,
    pub(crate) extent: std::cell::Cell<(f32, f32)>,
}

impl std::fmt::Debug for ScmDepth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScmDepth")
            .field("view", &self.view)
            .field("commits", &self.commits.len())
            .finish_non_exhaustive()
    }
}

impl ScmDepth {
    pub fn view(&self) -> ScmView {
        self.view
    }
    /// Lane columns the graph of the loaded commits needs.
    pub fn graph_columns(&self) -> usize {
        lumen_git::scm::graph::columns(self.commits.iter().map(|c| &c.graph))
    }
    pub fn commits(&self) -> &[CommitRow] {
        &self.commits
    }
    pub fn history_load(&self) -> &HistoryLoad {
        &self.history_load
    }
    pub fn history_current_only(&self) -> bool {
        self.history_current_only
    }
    pub fn history_more(&self) -> bool {
        self.history_more
    }
    pub fn selected_commit(&self) -> Option<&str> {
        self.selected_commit.as_deref()
    }
    pub fn detail(&self) -> Option<&CommitDetail> {
        self.detail.as_ref()
    }
    pub fn stashes(&self) -> &[StashEntry] {
        &self.stashes
    }
    pub fn stashes_load(&self) -> &HistoryLoad {
        &self.stashes_load
    }
    pub fn branches(&self) -> &[BranchInfo] {
        &self.branches
    }
    pub fn branches_load(&self) -> &HistoryLoad {
        &self.branches_load
    }
    pub fn branch_edit(&self) -> Option<&BranchEdit> {
        self.branch_edit.as_ref()
    }
    pub fn confirm(&self) -> Option<&DepthConfirm> {
        self.confirm.as_ref()
    }
    pub fn pr(&self) -> Option<&PrDialog> {
        self.pr.as_ref()
    }
    pub fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }
    pub fn selection_len(&self) -> usize {
        self.selection.len()
    }
    pub fn scroll(&self) -> f32 {
        self.scroll
    }
    /// Now, for relative times: the wall clock unless a scene pinned it.
    pub fn now_secs(&self) -> i64 {
        self.now.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        })
    }
}
