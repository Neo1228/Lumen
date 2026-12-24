//! Git depth for the Source Control tab: the History view with its commit graph and commit
//! detail, the stash list, the branch picker, bulk selection, the pull-request dialog and the
//! recovery notice after a failed push or pull. This file holds the data; the commands live in
//! `ops/` and the reads in `depth_read.rs`.

use std::collections::BTreeSet;

use lumen_core::jobs::Job;

use super::ScmEntry;
use super::graph::GraphRow;

/// The sub-view of the Source Control tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScmView {
    /// Changed files and the commit box.
    #[default]
    Changes,
    /// Recent commits with the graph.
    History,
    /// Saved stashes.
    Stashes,
    /// Local and remote branches.
    Branches,
}

impl ScmView {
    pub const ALL: [Self; 4] = [Self::Changes, Self::History, Self::Stashes, Self::Branches];

    pub fn key(self) -> &'static str {
        match self {
            Self::Changes => "changes",
            Self::History => "history",
            Self::Stashes => "stashes",
            Self::Branches => "branches",
        }
    }
}

/// What a ref label on a commit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    /// `HEAD -> branch`, or a detached `HEAD`.
    Head,
    Branch,
    Remote,
    Tag,
}

/// A branch, remote branch or tag pointing at a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRef {
    pub name: String,
    pub kind: RefKind,
}

/// One commit of the History view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRow {
    pub id: String,
    pub parents: Vec<String>,
    pub author: String,
    /// Seconds since the epoch.
    pub time: i64,
    pub refs: Vec<CommitRef>,
    pub subject: String,
    pub graph: GraphRow,
}

impl CommitRow {
    pub fn short(&self) -> &str {
        self.id.get(..7).unwrap_or(&self.id)
    }
}

/// The recent commits and where reading them stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HistoryLoad {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// What opening a commit shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDetail {
    pub id: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    /// Full message (subject, blank line, body).
    pub message: String,
    pub files: Vec<ScmEntry>,
    pub load: HistoryLoad,
}

/// A saved stash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StashEntry {
    pub index: usize,
    /// The stash commit; the index moves when another stash is made.
    pub id: String,
    /// Branch the stash was made on.
    pub branch: String,
    pub message: String,
    pub time: i64,
}

impl StashEntry {
    /// `stash@{n}`.
    pub fn name(&self) -> String {
        format!("stash@{{{}}}", self.index)
    }
}

/// A branch of the picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchInfo {
    pub name: String,
    /// The commit at the tip.
    pub id: String,
    pub current: bool,
    pub remote: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub subject: String,
    pub time: i64,
}

/// What the branch name field creates or renames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BranchEdit {
    Create,
    Rename(String),
}

/// A destructive or history-rewriting action waiting for its second click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepthConfirm {
    DropStash(usize),
    DeleteBranch {
        name: String,
        force: bool,
    },
    UndoCommit,
    DiscardSelection,
    /// `merge --abort` / `rebase --abort`: hand resolutions are lost.
    AbortOperation,
    /// `rebase --skip`: the stopped commit is dropped.
    SkipCommit,
}

/// A text input of the pull-request dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrField {
    Title,
    Body,
    Reviewers,
}

/// The pull-request dialog. The title and reviewers share one single-line text field of the
/// panel (`active` says which one it holds); the body has the multi-line one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrDialog {
    pub title: String,
    pub reviewers: String,
    pub draft: bool,
    pub active: PrField,
    /// The base branch the request targets.
    pub base: String,
    /// The base branch list is open.
    pub base_open: bool,
    /// Commits and files the generated description summarises.
    pub commits: Vec<String>,
    pub files: Vec<String>,
    /// The commits and files were read, so an empty list means there are none.
    pub loaded: bool,
    /// Creating it is running.
    pub busy: bool,
    pub error: Option<String>,
    /// URL of the created request.
    pub created: Option<String>,
    /// Draft state of the dialog's fields has been generated at least once.
    pub generated: bool,
    /// An agent is writing the title and description: `None` while the diff is read, then the
    /// session and message of the turn.
    pub drafting: Option<Option<(String, usize)>>,
}

/// Why a push or pull failed, as far as the text git printed tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// The remote has commits this branch lacks.
    Diverged,
    /// The branch has no upstream yet.
    NoUpstream,
    /// Credentials were refused or are missing.
    Auth,
    /// The pull stopped on conflicts.
    Conflict,
    /// Local changes would be overwritten.
    DirtyTree,
    /// Network or remote unreachable.
    Network,
    Other,
}

/// What the user can do after a failed push or pull.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryAction {
    Pull,
    Publish,
    ForcePush,
    OpenConflicts,
    Stash,
    Retry,
    FixWithAi,
}

/// The notice under the commit box after a failed remote command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub operation: &'static str,
    pub kind: FailureKind,
    pub output: String,
    pub actions: Vec<RecoveryAction>,
}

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
        super::graph::columns(self.commits.iter().map(|c| &c.graph))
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
