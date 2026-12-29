//! Source Control panel state: the changed files of the
//! workspace's repository grouped by area, the commit box, the branch and its upstream, the
//! comparison base and the menus and confirmations the panel opens.
//!
//! Reads (`git status`, numstat, branch compare) run on a silent [`Job`] polled from `tick`;
//! every change to the repository goes through [`State::spawn_task`], so the status line says
//! what is running and what failed. Nothing here blocks the UI thread.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use lumen_core::jobs::Job;
use lumen_core::textfield::{Lines, TextField};

use super::conflict::ConflictView;
use super::diff::DiffView;
use super::notes::ReviewNotes;
use crate::State;

pub(crate) mod ai;
mod depth;
mod depth_read;
mod graph;
mod input;
pub(crate) mod ops;
mod poll;
mod presence;
pub(crate) mod read;
mod scene;
mod scope;
#[cfg(test)]
mod tests;

pub use depth::{
    BranchEdit, BranchInfo, CommitDetail, CommitRef, CommitRow, DepthConfirm, FailureKind,
    HistoryLoad, PrDialog, PrField, Recovery, RecoveryAction, RefKind, ScmDepth, ScmView,
    StashEntry,
};
pub use graph::{BottomPiece, GraphRow, LANE_COLORS, TopPiece};
pub use ops::{OperationKind, OperationStep, PrimaryKind, ScmAction, ScmMenuItem, ScmPrimary};
pub(crate) use read::git_text;
pub use scope::{ChangeScope, ScopeFiles};

/// How old a read may be and still be shown without reading again.
pub(crate) const REFRESH_EVERY: Duration = Duration::from_secs(3);
/// Shortest gap between two reads started by observed changes: a busy agent never makes the
/// panel read more often than it did on a timer, and the first change after quiet reads at once.
pub(crate) const EVENT_GAP: Duration = REFRESH_EVERY;
/// The visible, focused panel reads again this long after its last read even when nothing was
/// observed: a safety net for what the file watcher cannot see.
pub(crate) const REFRESH_FALLBACK: Duration = Duration::from_secs(15);
/// Files listed per area before the panel says there are too many changes to list.
pub(crate) const LIST_CAP: usize = 5000;
/// Height of one file row in the panel list.
pub const ROW_H: f32 = 24.0;
/// Height of one section header in the panel list.
pub const SECTION_H: f32 = 40.0;

/// A tab of the right inspector's activity bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    #[default]
    Files,
    /// Past agent CLI sessions of this workspace.
    Agents,
    SourceControl,
    Search,
    Notes,
    /// Panels contributed by plugins.
    Plugins,
}

impl InspectorTab {
    /// Stable name stored in the session store.
    pub fn key(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Agents => "agents",
            Self::SourceControl => "source-control",
            Self::Search => "search",
            Self::Notes => "notes",
            Self::Plugins => "plugins",
        }
    }

    /// Parse a stored name; unknown values fall back to the default tab.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "files" => Some(Self::Files),
            "agents" => Some(Self::Agents),
            "source-control" => Some(Self::SourceControl),
            "search" => Some(Self::Search),
            "notes" => Some(Self::Notes),
            "plugins" => Some(Self::Plugins),
            _ => None,
        }
    }
}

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
    pub operation: Option<&'static str>,
    pub entries: Vec<ScmEntry>,
    /// More changes exist than the panel lists.
    pub truncated: bool,
    /// What differs inside each changed submodule, by path.
    pub submodules: BTreeMap<String, SubmoduleState>,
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

/// Where the panel is in reading the repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ScmLoad {
    #[default]
    Idle,
    Loading,
    Ready,
    NotRepo,
    Failed(String),
}

/// A text field of the panel; the one named by the focused element's key takes typed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmField {
    Message,
    Note,
    Filter,
}

impl ScmField {
    pub const KEYS: [(&'static str, Self); 3] = [
        ("scm.field.message", Self::Message),
        ("scm.field.note", Self::Note),
        ("scm.field.filter", Self::Filter),
    ];

    pub fn key(self) -> &'static str {
        Self::KEYS
            .iter()
            .find(|(_, field)| *field == self)
            .map_or("scm.field", |(key, _)| key)
    }

    pub(crate) fn index(self) -> usize {
        match self {
            Self::Message => 0,
            Self::Note => 1,
            Self::Filter => 2,
        }
    }
}

/// The popover the panel has open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmMenu {
    /// The commit button's chevron: commit variants and remote actions.
    Commit,
    /// The comparison base picker.
    BaseRef,
    /// The change scope picker.
    Scope,
    /// The scope row's overflow: history, stashes, branches, base ref and refresh.
    Overflow,
}

/// The state a discard confirmation was asked about.
#[derive(Clone, Debug, Default)]
pub(crate) struct ConfirmSeen {
    /// Size and modification time of each file to discard.
    pub(crate) files: Vec<FileMark>,
    /// The lines of the hunk to discard, without its `@@` line.
    pub(crate) hunk: Option<String>,
}

pub(crate) type FileMark = Option<(u64, std::time::SystemTime)>;

/// A destructive action waiting for its second click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmConfirm {
    /// Discard these paths of an area (`Changes` restores them, `Untracked` deletes them).
    Discard { area: ScmArea, paths: Vec<String> },
    /// Discard one hunk of the open diff.
    DiscardHunk { hunk: usize },
}

/// How a notice under the commit box reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Error,
}

/// The last result of a change command, shown under the commit box until the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScmNotice {
    pub kind: NoticeKind,
    pub text: String,
}

/// A remote or commit command in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmBusy {
    Commit,
    Push,
    Pull,
    Sync,
    Fetch,
    Stage,
}

impl ScmBusy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Commit => "Committing…",
            Self::Push => "Pushing…",
            Self::Pull => "Pulling…",
            Self::Sync => "Syncing…",
            Self::Fetch => "Fetching…",
            Self::Stage => "Updating…",
        }
    }
}

pub(crate) struct RefreshJob {
    pub(crate) cwd: PathBuf,
    /// The read and how long it ran. Timed on the worker so that a late tick is not taken
    /// for a slow repository.
    pub(crate) job: Job<(Result<read::ScmRead, read::ScmReadError>, Duration)>,
}

pub(crate) struct RefsJob {
    pub(crate) cwd: PathBuf,
    pub(crate) job: Job<Vec<String>>,
}

/// Everything the Source Control panel and the diff viewer keep.
pub struct ScmState {
    pub(crate) tab: InspectorTab,
    probe: presence::RepoProbe,
    pub(crate) load: ScmLoad,
    pub(crate) snapshot: Option<ScmSnapshot>,
    pub(crate) compare: Option<BranchCompare>,
    /// Which changes the list shows.
    pub(crate) scope: ChangeScope,
    /// The files of the commit scope.
    pub(crate) scope_files: Option<ScopeFiles>,
    /// Files the user marked as viewed, with what the file looked like then.
    pub(crate) viewed: std::collections::HashMap<String, scope::ViewedStamp>,
    /// The workspace the snapshot describes.
    pub(crate) cwd: PathBuf,
    pub(crate) last_read: Option<Instant>,
    /// How long the last read took; the gaps between automatic reads grow with it.
    pub(crate) read_took: Duration,
    /// The repository or the work tree changed since the last read started.
    pub(crate) stale: bool,
    /// Refs moved outside the app: the lists read from them are read again when shown.
    pub(crate) refs_moved: bool,
    /// The window was focused on the last poll; a focus regain refreshes the panel.
    pub(crate) window_focused: bool,
    pub(crate) refresh: Option<RefreshJob>,
    pub(crate) refresh_wanted: bool,
    /// Scenes and tests hand the panel a snapshot; it never reads the repository itself then.
    pub(crate) pinned: bool,
    pub(crate) collapsed: HashSet<ScmArea>,
    pub(crate) message: TextField,
    pub(crate) note: TextField,
    pub(crate) filter: TextField,
    /// The scope row shows its filter input in place of the scope trigger.
    pub(crate) filter_open: bool,
    /// The commit box holds the message of the commit being amended.
    pub(crate) amending: bool,
    pub(crate) notice: Option<ScmNotice>,
    pub(crate) busy: Option<ScmBusy>,
    pub(crate) menu: Option<ScmMenu>,
    pub(crate) confirm: Option<ScmConfirm>,
    /// What the waiting confirmation was about to destroy, as it stood when it was asked.
    pub(crate) confirm_seen: ConfirmSeen,
    /// The base the user picked; otherwise the repository's default branch.
    pub(crate) base_pick: Option<String>,
    /// The base the last read resolved (the pick, or the default).
    pub(crate) base_default: Option<String>,
    pub(crate) refs: Vec<String>,
    pub(crate) refs_job: Option<RefsJob>,
    pub(crate) scroll: f32,
    /// Height of the list content and of its window, reported by the view each frame.
    pub(crate) extent: std::cell::Cell<(f32, f32)>,
    pub(crate) diff: Option<DiffView>,
    pub(crate) conflict: Option<ConflictView>,
    pub(crate) notes: ReviewNotes,
    pub(crate) ops: ops::OpQueue,
    /// The review notes shelf under the list is open.
    pub(crate) notes_open: bool,
    /// Files are listed as a directory tree instead of a flat list.
    pub(crate) tree_mode: bool,
    /// Collapsed directory rows of the tree view (`"{area:?}:{path}"`).
    pub(crate) collapsed_dirs: HashSet<String>,
    /// Rectangle of each text field in the inspector body, reported by the view each frame.
    pub(crate) field_rects: [std::cell::Cell<(f32, f32, f32, f32)>; 3],
    /// A commit-message request is waiting for the active agent's reply.
    /// A commit message is being drafted.
    pub(crate) ai_commit: bool,
    /// History, stashes, branches, bulk selection, the pull-request dialog and recovery.
    pub(crate) depth: ScmDepth,
}

impl std::fmt::Debug for ScmState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScmState")
            .field("tab", &self.tab)
            .field("load", &self.load)
            .field("entries", &self.snapshot.as_ref().map(|s| s.entries.len()))
            .finish_non_exhaustive()
    }
}

impl ScmState {
    pub fn load(&self) -> &ScmLoad {
        &self.load
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.load, ScmLoad::Idle | ScmLoad::Loading)
    }

    pub fn compare(&self) -> Option<&BranchCompare> {
        self.compare.as_ref()
    }

    pub fn notice(&self) -> Option<&ScmNotice> {
        self.notice.as_ref()
    }

    pub fn menu(&self) -> Option<ScmMenu> {
        self.menu
    }

    pub fn confirm(&self) -> Option<&ScmConfirm> {
        self.confirm.as_ref()
    }

    pub fn amending_flag(&self) -> bool {
        self.amending
    }

    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    pub fn notes(&self) -> &ReviewNotes {
        &self.notes
    }

    pub fn notes_open(&self) -> bool {
        self.notes_open
    }

    /// The user picked a base (rather than the repository's default).
    pub fn base_picked(&self) -> bool {
        self.base_pick.is_some()
    }

    pub fn refs_loading(&self) -> bool {
        self.refs_job.is_some()
    }

    pub fn busy(&self) -> Option<ScmBusy> {
        self.busy
    }

    /// Files are listed as a tree.
    pub fn tree_mode(&self) -> bool {
        self.tree_mode
    }

    /// A commit message is being drafted by the active agent.
    pub fn ai_commit_pending(&self) -> bool {
        self.ai_commit
    }
}

impl Default for ScmState {
    fn default() -> Self {
        Self {
            tab: InspectorTab::Files,
            probe: presence::RepoProbe::default(),
            load: ScmLoad::Idle,
            snapshot: None,
            compare: None,
            scope: ChangeScope::All,
            scope_files: None,
            viewed: std::collections::HashMap::new(),
            cwd: PathBuf::new(),
            last_read: None,
            read_took: Duration::ZERO,
            stale: false,
            refs_moved: false,
            window_focused: false,
            refresh: None,
            refresh_wanted: false,
            pinned: false,
            collapsed: HashSet::new(),
            message: TextField::new(Lines::Multi),
            note: TextField::new(Lines::Multi),
            filter: TextField::new(Lines::Single).with_limit(120),
            filter_open: false,
            amending: false,
            notice: None,
            busy: None,
            menu: None,
            confirm: None,
            confirm_seen: ConfirmSeen::default(),
            base_pick: None,
            base_default: None,
            refs: Vec::new(),
            refs_job: None,
            scroll: 0.0,
            extent: std::cell::Cell::new((0.0, 0.0)),
            diff: None,
            conflict: None,
            notes: ReviewNotes::default(),
            ops: ops::OpQueue::default(),
            notes_open: true,
            tree_mode: false,
            collapsed_dirs: HashSet::new(),
            field_rects: std::array::from_fn(|_| std::cell::Cell::new((0.0, 0.0, 0.0, 0.0))),
            ai_commit: false,
            depth: ScmDepth::default(),
        }
    }
}

/// One row of the panel list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmRow<'a> {
    Section {
        area: ScmArea,
        count: usize,
        collapsed: bool,
    },
    /// A directory of the tree view.
    Dir {
        area: ScmArea,
        path: String,
        depth: usize,
        collapsed: bool,
    },
    Entry {
        entry: &'a ScmEntry,
        depth: usize,
    },
    /// "N more files are not listed".
    More {
        area: ScmArea,
        hidden: usize,
    },
}

impl ScmRow<'_> {
    pub fn height(&self) -> f32 {
        match self {
            Self::Section { .. } => SECTION_H,
            Self::Entry { .. } | Self::More { .. } | Self::Dir { .. } => ROW_H,
        }
    }
}

impl State {
    /// The panel's state for the view.
    pub fn scm(&self) -> &ScmState {
        &self.scm
    }

    /// The depth views' state (history, stashes, branches, selection, dialogs).
    pub fn scm_depth(&self) -> &ScmDepth {
        &self.scm.depth
    }

    /// The tab of the right inspector that is showing. Source Control has no tab outside a
    /// repository: the files show there, and the chosen tab returns with a repository.
    pub fn inspector_tab(&self) -> InspectorTab {
        if self.scm.tab == InspectorTab::SourceControl && !self.workspace_has_repo() {
            InspectorTab::Files
        } else {
            self.scm.tab
        }
    }

    /// The workspace's repository as last read.
    pub fn scm_snapshot(&self) -> Option<&ScmSnapshot> {
        self.scm.snapshot.as_ref()
    }

    /// Show a tab of the right inspector (opening it when it is closed).
    pub fn set_inspector_tab(&mut self, tab: InspectorTab) {
        self.reveal_inspector();
        self.scm.menu = None;
        self.scm.confirm = None;
        // The checks panel covers the tabs' bodies; choosing a tab leaves it.
        self.close_forge_checks();
        if tab == InspectorTab::Agents {
            self.refresh_agent_sessions();
        }
        if self.scm.tab != tab {
            self.scm.tab = tab;
            self.scm.scroll = 0.0;
        }
        if tab == InspectorTab::SourceControl {
            self.scm_refresh();
            if !self.workspace_has_repo() {
                self.status = crate::status::StatusMessage::info(crate::i18n::tr("scm.not_repo"));
            }
        }
        self.save();
    }

    /// Cmd+Shift+G: show Source Control, or go back to the files when it already shows.
    pub fn toggle_source_control(&mut self) {
        let open = self.inspector_shown() && self.inspector_tab() == InspectorTab::SourceControl;
        if open {
            self.set_inspector_tab(InspectorTab::Files);
        } else {
            self.set_inspector_tab(InspectorTab::SourceControl);
        }
    }

    /// The visible rows of the panel list: sections with their files (collapsed ones without),
    /// flat or as a directory tree.
    pub fn scm_rows(&self) -> Vec<ScmRow<'_>> {
        let mut rows = Vec::new();
        let Some(snapshot) = self.scm.snapshot.as_ref() else {
            return rows;
        };
        let query = self.scm.filter.text().trim().to_lowercase();
        let mut areas = ScmArea::ALL;
        if self.settings_ui().workflow().source_control_group_order == "changes-first" {
            // Staged, Changes, Untracked becomes Changes, Untracked, Staged.
            areas[1..4].rotate_left(1);
        }
        for area in areas {
            if !scope::scope_area_visible(&self.scm.scope, area) {
                continue;
            }
            let mut entries: Vec<&ScmEntry> = if area == ScmArea::Branch {
                self.scm_branch_entries()
            } else {
                snapshot.entries.iter().filter(|e| e.area == area).collect()
            };
            if !query.is_empty() {
                entries.retain(|e| e.path.to_lowercase().contains(&query));
            }
            if entries.is_empty() {
                continue;
            }
            let collapsed = self.scm.collapsed.contains(&area);
            rows.push(ScmRow::Section {
                area,
                count: entries.len(),
                collapsed,
            });
            if collapsed {
                continue;
            }
            let total = entries.len();
            let shown = total.min(LIST_CAP);
            if self.scm.tree_mode {
                entries.truncate(shown);
                entries.sort_by(|a, b| a.path.cmp(&b.path));
                let mut node = DirNode::default();
                for entry in entries {
                    node.insert(entry);
                }
                self.push_tree_rows(&mut rows, area, &node, "", 0);
            } else {
                rows.extend(
                    entries
                        .iter()
                        .take(shown)
                        .map(|entry| ScmRow::Entry { entry, depth: 0 }),
                );
            }
            if total > shown {
                rows.push(ScmRow::More {
                    area,
                    hidden: total - shown,
                });
            }
        }
        rows
    }

    fn push_tree_rows<'a>(
        &'a self,
        out: &mut Vec<ScmRow<'a>>,
        area: ScmArea,
        node: &DirNode<'a>,
        prefix: &str,
        depth: usize,
    ) {
        for (name, child) in &node.dirs {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let key = format!("{area:?}:{path}");
            let collapsed = self.scm.collapsed_dirs.contains(&key);
            out.push(ScmRow::Dir {
                area,
                path: path.clone(),
                depth,
                collapsed,
            });
            if !collapsed {
                self.push_tree_rows(out, area, child, &path, depth + 1);
            }
        }
        for entry in node.files.iter().copied() {
            out.push(ScmRow::Entry { entry, depth });
        }
    }

    /// Collapse or expand a directory row of the tree view.
    pub fn scm_toggle_dir(&mut self, area: ScmArea, path: &str) {
        let key = format!("{area:?}:{path}");
        if !self.scm.collapsed_dirs.remove(&key) {
            self.scm.collapsed_dirs.insert(key);
        }
    }

    /// Switch the file list between the flat list and the directory tree.
    pub fn scm_toggle_tree(&mut self) {
        self.scm.tree_mode = !self.scm.tree_mode;
        self.scm.scroll = 0.0;
    }

    /// Whether the scope row shows its file filter input.
    pub fn scm_filter_open(&self) -> bool {
        self.scm.filter_open
    }

    /// Open the file filter input and focus it, or close it and clear the query.
    pub fn scm_toggle_filter(&mut self) {
        if self.scm.filter_open {
            self.scm.filter_open = false;
            self.scm.filter.set_text("");
            if self.scm_focused_field() == Some(ScmField::Filter) {
                self.composer.fields.kb_focus = None;
            }
        } else {
            self.scm.filter_open = true;
            self.scm.menu = None;
            self.scm_focus_field(ScmField::Filter);
        }
        self.scm.scroll = 0.0;
    }

    /// Clear the file filter query and close its input.
    pub fn scm_close_filter(&mut self) {
        self.scm.filter_open = false;
        self.scm.filter.set_text("");
        if self.scm_focused_field() == Some(ScmField::Filter) {
            self.composer.fields.kb_focus = None;
        }
        self.scm.scroll = 0.0;
    }

    /// The view reports the rectangle of a text field, relative to the inspector body.
    pub fn report_scm_field_rect(&self, field: ScmField, x: f32, y: f32, w: f32, h: f32) {
        if x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite() {
            self.scm.field_rects[field.index()].set((x, y, w, h));
        }
    }

    /// Rectangle of a text field in the inspector body, as last reported by the view.
    pub(crate) fn scm_field_rect(&self, field: ScmField) -> (f32, f32, f32, f32) {
        self.scm.field_rects[field.index()].get()
    }

    /// The base the comparison runs against: the pick, else the repository's default branch.
    pub fn scm_base(&self) -> Option<&str> {
        self.scm
            .base_pick
            .as_deref()
            .or(self.scm.base_default.as_deref())
    }

    /// Branches and remote branches the base picker offers (filtered by the picker's field).
    pub fn scm_refs(&self) -> Vec<&str> {
        let filter = self.scm.filter.text().trim().to_lowercase();
        self.scm
            .refs
            .iter()
            .map(String::as_str)
            .filter(|name| filter.is_empty() || name.to_lowercase().contains(&filter))
            .collect()
    }

    /// The view reports the list content height and the window it shows it in.
    pub fn report_scm_extent(&self, content_h: f32, view_h: f32) {
        if content_h.is_finite() && view_h.is_finite() && view_h > 0.0 {
            self.scm.extent.set((content_h, view_h));
        }
    }

    /// Scroll the panel list by a wheel delta.
    pub(crate) fn scm_wheel(&mut self, delta: f32) -> bool {
        // With the panes split, the diff pane takes its own wheel (`diff_pane_wheel`).
        if self.centre_diff_visible() && !self.dock().is_split() {
            return self.diff_pane_wheel(delta);
        }
        if !self.panel_has_inspector_focus() || self.preview.viewer.is_some() {
            return false;
        }
        if let Some(diff) = self.scm.diff.as_mut() {
            diff.scroll_by(-delta);
            return true;
        }
        if self.scm.depth.view != ScmView::Changes || self.scm.depth.pr.is_some() {
            self.scm_depth_scroll_by(delta);
            return true;
        }
        let (content, view) = self.scm.extent.get();
        let max = (content - view).max(0.0);
        self.scm.scroll = (self.scm.scroll - delta).clamp(0.0, max);
        true
    }

    /// The Source Control tab is the one the inspector shows.
    pub(crate) fn panel_has_inspector_focus(&self) -> bool {
        self.layout.inspector_open && self.inspector_tab() == InspectorTab::SourceControl
    }

    pub fn scm_toggle_section(&mut self, area: ScmArea) {
        if !self.scm.collapsed.remove(&area) {
            self.scm.collapsed.insert(area);
        }
    }

    pub fn scm_close_menu(&mut self) {
        let was_overflow = self.scm.menu == Some(ScmMenu::Overflow);
        self.scm.menu = None;
        if !was_overflow {
            self.scm.filter.set_text("");
        }
    }

    pub fn scm_dismiss_notice(&mut self) {
        self.scm.notice = None;
    }

    pub fn scm_toggle_notes_shelf(&mut self) {
        self.scm.notes_open = !self.scm.notes_open;
    }

    pub(crate) fn scm_root(&self) -> PathBuf {
        self.scm
            .snapshot
            .as_ref()
            .map_or_else(|| self.ws.cwd.clone(), |s| s.root.clone())
    }
}

/// Minimum timeout for a git command that may wait on the network.
const REMOTE_TIMEOUT_MIN: Duration = Duration::from_secs(120);

/// Git commands for the panel run with this bound (remote commands wait on the network).
pub(crate) fn remote_timeout(base: Duration) -> Duration {
    base.max(REMOTE_TIMEOUT_MIN)
}

/// A directory of the file tree: nested directories and the files directly in it.
#[derive(Default)]
struct DirNode<'a> {
    dirs: BTreeMap<String, DirNode<'a>>,
    files: Vec<&'a ScmEntry>,
}

impl<'a> DirNode<'a> {
    fn insert(&mut self, entry: &'a ScmEntry) {
        let mut parts = entry.path.split('/').peekable();
        let mut node = self;
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                node.files.push(entry);
                node.files.sort_by(|a, b| a.path.cmp(&b.path));
                return;
            }
            node = node.dirs.entry(part.to_owned()).or_default();
        }
    }
}
