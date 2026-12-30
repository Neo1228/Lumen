//! History, stash, branch and pull-request data shown by the Source Control tab.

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
