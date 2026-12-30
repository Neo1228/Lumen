//! The sidebar's workspace list: every worktree of the repositories the user works in, scanned off
//! the UI thread, grouped by repository, sorted, filtered by the sidebar search and remembered
//! (collapsed groups, sleeping and archived worktrees).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::worktree_overlap::{self, Overlap};
use lumen_workspace::worktree_scan::{self, Evidence, WorktreeEntry};
use serde::{Deserialize, Serialize};

use super::pr::WorkspacePr;
use super::prefs::{self, Prefs, SidebarSection};
use crate::State;
use crate::agents::RunState;
use crate::approvals::PendingApproval;
use crate::status::StatusMessage;

mod actions;
mod group_sort;
mod reveal;
mod rows;
mod scan;
mod view;
use self::group_sort::{flatten, group_rows, repo_name, sort_rows};
pub(crate) use self::scan::mark_rank;
use self::scan::{dir_name, repo_hidden};

/// How often the list rescans while the app is open.
const SCAN_INTERVAL: Duration = Duration::from_secs(30);
/// Most repositories and worktrees per repository one scan reads. The sidebar list scrolls, so
/// the caps only bound the git work of one rescan.
const MAX_REPOS: usize = 32;
const MAX_ITEMS_PER_REPO: usize = 80;
/// Most paths one scan starts from (the workspace, known repositories, project members and
/// recents, in that order).
const MAX_START_PATHS: usize = 96;
/// Threads that read worktree evidence (git status and friends) side by side.
const EVIDENCE_THREADS: usize = 8;
/// Rows one press of the list's "N more" note moves the view down by.
const WORKSPACE_PAGE: usize = 4;
/// An agent CLI that printed nothing for this long sits at its prompt instead of working.
const CLI_QUIET: Duration = Duration::from_secs(4);

/// How the list groups its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    /// One group per repository.
    #[default]
    Repo,
    /// One flat list.
    None,
    /// Groups by the workspace checkpoint status.
    Status,
    /// Groups by the pull-request state on the branch.
    Pr,
}

impl GroupBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Repo => "Group by repository",
            Self::None => "Flat list",
            Self::Status => "Group by status",
            Self::Pr => "Group by pull request",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Repo => Self::None,
            Self::None => Self::Status,
            Self::Status => Self::Pr,
            Self::Pr => Self::Repo,
        }
    }
}

/// Row order inside a group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    /// Newest commit first.
    #[default]
    Recent,
    Name,
    /// Running agents first, then uncommitted work.
    Status,
    /// The order the user dragged workspaces into.
    Manual,
}

impl SortBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Sort: recent",
            Self::Name => "Sort: name",
            Self::Status => "Sort: status",
            Self::Manual => "Sort: manual",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Status,
            Self::Status => Self::Manual,
            Self::Manual => Self::Recent,
        }
    }
}

/// Which worktrees the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewFilter {
    #[default]
    Active,
    Sleeping,
    Archived,
}

impl ViewFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Sleeping => "Sleeping",
            Self::Archived => "Archived",
        }
    }
}

/// One worktree with what the scan learned about it.
#[derive(Clone, Debug)]
pub(crate) struct ScanItem {
    pub(crate) entry: WorktreeEntry,
    pub(crate) evidence: Evidence,
}

/// One repository: its main checkout, the branch new work starts from and its worktrees.
#[derive(Clone, Debug)]
pub(crate) struct ScanRepo {
    pub(crate) root: PathBuf,
    pub(crate) base: String,
    pub(crate) items: Vec<ScanItem>,
    /// Worktrees the Settings sources hide (the hidden inbox).
    pub(crate) hidden: Vec<WorktreeEntry>,
    /// False for a plain folder opened as a project: no branches, no worktrees.
    pub(crate) git: bool,
    pub(crate) extras: RepoExtras,
}

/// What the scan learned beyond git's worktree list.
#[derive(Clone, Debug, Default)]
pub(crate) struct RepoExtras {
    /// The trusted repository settings have a run script.
    pub(crate) runnable: bool,
    /// Worktrees changing the same files, by canonical path.
    pub(crate) overlaps: std::collections::BTreeMap<PathBuf, Vec<Overlap>>,
}

/// The other worktrees changing files this one changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowOverlap {
    /// Display names of the other worktrees.
    pub with: Vec<String>,
    /// The shared files.
    pub files: Vec<String>,
    /// Merging the committed work would conflict.
    pub conflicts: bool,
}

/// Work that finished in a workspace the user is not looking at: which agent finished (its glyph)
/// and when. The card turns bold with a done mark until the workspace is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UnreadMark {
    pub(crate) glyph: String,
    pub(crate) at: u64,
}

#[derive(Debug, Default)]
pub(crate) struct ListState {
    pub(crate) prefs: Prefs,
    pub(crate) repos: Vec<ScanRepo>,
    job: Option<Job<Vec<ScanRepo>>>,
    last: Option<Instant>,
    refresh: bool,
    /// Canonical workspace path to what finished there unseen.
    pub(crate) unread: std::collections::HashMap<String, UnreadMark>,
    /// Scenes: agents a headless run cannot start (other providers, CLIs), keyed by path.
    pub(crate) scene_marks: std::collections::HashMap<String, Vec<AgentMark>>,
    /// Subagent runs a scene shows as waiting without a real approval request.
    pub(crate) scene_waiting: std::collections::HashSet<u32>,
    /// Items (group headers and rows) the Projects list is scrolled past.
    pub(crate) scroll: usize,
    /// Rows the last drawn section left below its budget (`0` once the end is in view).
    last_hidden: std::cell::Cell<usize>,
    /// Lines the last drawn section showed.
    last_visible: std::cell::Cell<usize>,
    /// Worktree paths picked with Cmd/Ctrl- or Shift-click for a batch action.
    pub(super) selected: std::collections::BTreeSet<String>,
    /// The row the next Shift-click extends the selection from.
    pub(super) select_anchor: Option<String>,
    /// Shift and Cmd/Ctrl state of the press on a row, read by its click.
    pub(super) press_mods: Option<(bool, bool)>,
}

impl ListState {
    pub(crate) fn with_prefs(prefs: Prefs) -> Self {
        Self {
            prefs,
            ..Self::default()
        }
    }

    /// Scenes: forget a scan in flight so it cannot replace seeded data.
    pub(super) fn abandon_scan(&mut self) {
        self.job = None;
        self.refresh = false;
    }

    pub(crate) fn scanning(&self) -> bool {
        self.job.is_some()
    }
}

/// Scan facts about one workspace, for the Jump palette.
#[derive(Clone, Debug, Default)]
pub(crate) struct JumpWorkspaceFacts {
    pub(crate) known: bool,
    pub(crate) branch: String,
    pub(crate) repo: String,
    pub(crate) last_commit: Option<u64>,
    pub(crate) sleeping: bool,
    pub(crate) unread: bool,
}

/// A worktree row as the sidebar draws it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkspaceRowView {
    /// Canonical path; what activating the row opens.
    pub path: String,
    pub name: String,
    /// Branch name; empty while `HEAD` is detached.
    pub branch: String,
    pub main: bool,
    pub active: bool,
    pub sleeping: bool,
    pub archived: bool,
    pub locked: bool,
    /// The directory is gone (git still lists it until pruned).
    pub missing: bool,
    pub dirty: usize,
    pub ahead: usize,
    pub behind: usize,
    /// The workspace checkpoint status (`todo`, `in-progress`, ...); empty when none is set.
    pub status: String,
    /// What the workspace is doing, in a line (`lumen worktree set`); empty when none is set.
    pub comment: String,
    /// Subagents running in this worktree.
    pub agents: usize,
    /// The main chat is mid-turn in this worktree.
    pub busy: bool,
    /// Unix seconds of the newest commit.
    pub last_commit: Option<u64>,
    /// Open pull/merge request on this branch, when the forge cache knows one.
    pub pr: Option<WorkspacePr>,
    /// A tool call in this workspace waits for the user's approval.
    pub needs_you: bool,
    /// The agents in this workspace, the card's second line: glyph kind and state of each.
    pub marks: Vec<AgentMark>,
    /// Work finished here while the user was elsewhere: the title turns bold.
    pub unread: bool,
    /// Unix seconds of the newest activity: a commit, a finished agent or the open session.
    pub activity: Option<u64>,
    /// Pinned to the top of its list.
    pub pinned: bool,
    /// Notifications from this workspace are muted.
    pub muted: bool,
    /// Accent colour chosen in Edit Details (`#rrggbb`); empty when none.
    pub color: String,
    /// Notes written in Edit Details.
    pub notes: String,
    /// Path of the parent worktree (Parent & Children); empty when none.
    pub parent: String,
    /// Nesting level under parents: 0 for a top-level row.
    pub depth: usize,
    /// The repository has a trusted run script.
    pub runnable: bool,
    /// The run script is running here.
    pub running: bool,
    /// Other worktrees changing the same files.
    pub overlap: Option<RowOverlap>,
}

/// What one agent in a workspace is doing, as the card's status dot reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentMarkState {
    /// A turn or run is in flight (amber dot).
    Working,
    /// It waits for an approval or an answer (orange dot, "Needs you").
    Waiting,
    /// It finished or sits at its prompt (no dot).
    Done,
    /// The run failed (red dot).
    Failed,
}

/// One agent in a workspace card: which glyph to draw and what it is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentMark {
    /// `lumen` for the built-in agent, else the provider id (`anthropic`, `openai`, ...) or the
    /// CLI id (`claude`, `codex`, ...) the glyph is chosen from.
    pub glyph: String,
    pub state: AgentMarkState,
    /// Agents of the same glyph and state folded into this mark.
    pub count: usize,
}

/// One project of the list, for clients that draw their own.
pub(crate) struct ListedProject {
    pub(crate) name: String,
    pub(crate) root: String,
    /// (name, path) of each workspace.
    pub(crate) workspaces: Vec<(String, String)>,
}

/// One repository group of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceGroupView {
    pub root: String,
    pub name: String,
    pub collapsed: bool,
    /// Rows that match the filters, whether or not the group is folded.
    pub total: usize,
    /// The rows to draw (empty while folded).
    pub rows: Vec<WorkspaceRowView>,
}

/// Everything the sidebar needs to draw the workspace section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceListView {
    pub groups: Vec<WorkspaceGroupView>,
    pub group_by: GroupBy,
    pub sort: SortBy,
    pub view: ViewFilter,
    /// Sleeping and archived worktrees the current view hides or shows.
    pub sleeping: usize,
    pub archived: usize,
    /// Rows that match the filters.
    pub total: usize,
    pub scanning: bool,
}

impl WorkspaceListView {
    /// Lines the section takes: a header per group (when grouped) plus the unfolded rows.
    pub fn line_count(&self) -> usize {
        let headers = if self.group_by != GroupBy::None {
            self.groups.len()
        } else {
            0
        };
        headers
            + self
                .groups
                .iter()
                .map(|group| group.rows.len())
                .sum::<usize>()
    }
}

/// Slot of a repository header: the 28px row plus the 6px before its first card.
pub const WORKSPACE_GROUP_H: f32 = 34.0;
/// Gap under every card (and under the group header), drawn as the row's bottom padding.
pub const WORKSPACE_CARD_GAP: f32 = 6.0;
/// Pitch of the tallest card: 64px (two lines and a review icon) plus the gap.
pub const WORKSPACE_ROW_H: f32 = 70.0;
/// Card heights by content: title, agent line and review icon / title and agent line / title only.
pub const WORKSPACE_CARD_REVIEW_H: f32 = 64.0;
pub const WORKSPACE_CARD_AGENT_H: f32 = 56.0;
pub const WORKSPACE_CARD_SINGLE_H: f32 = 38.0;
pub const WORKSPACE_NOTE_H: f32 = 28.0;
/// Height of the section header band: 4px above, the 32px header and the 1px before the list.
pub const WORKSPACE_HEADER_H: f32 = 37.0;

/// Whether the card shows the second line (the agent marks and the review icon).
pub fn row_two_line(row: &WorkspaceRowView) -> bool {
    !row.marks.is_empty()
}

/// Drawn height of the card itself, without the gap under it.
pub fn card_height(row: &WorkspaceRowView) -> f32 {
    if !row_two_line(row) {
        WORKSPACE_CARD_SINGLE_H
    } else if row.pr.is_some() {
        WORKSPACE_CARD_REVIEW_H
    } else {
        WORKSPACE_CARD_AGENT_H
    }
}

/// Pitch of one card row: the card and the gap under it.
pub fn row_height(row: &WorkspaceRowView) -> f32 {
    card_height(row) + WORKSPACE_CARD_GAP
}

/// One drawn line of the section: a group header or a worktree card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceLine {
    Group(usize),
    Row(usize, usize),
}

/// The workspace section as the sidebar draws it at a given height: the list, the lines that fit
/// and the rows left out.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceSection {
    pub view: WorkspaceListView,
    pub lines: Vec<WorkspaceLine>,
    /// Rows the budget left out below the drawn lines.
    pub hidden: usize,
    /// Rows scrolled past above the drawn lines.
    pub above: usize,
    /// A row of view chips (Active / Sleeping / Archived) sits under the header.
    pub filter_row: bool,
    /// Whole section height: header, filter row, lines and the trailing note row.
    pub height: f32,
}

impl WorkspaceSection {
    /// Children the section adds to the sidebar column: one block holding everything.
    pub fn children(&self) -> usize {
        1
    }
}
