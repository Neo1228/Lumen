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

/// What a scan needs from the settings: which sources of worktrees to show and Lumen's own
/// worktree folder.
struct ScanRules {
    /// Where trust grants for repository settings are kept.
    data_dir: PathBuf,
    visibility: lumen_workspace::worktree_sources::Visibility,
    managed_base: Option<PathBuf>,
    /// The workspace the app is in: always shown, whatever its source says.
    current: PathBuf,
    /// Plain folders opened as projects (`ListPrefs::folders`).
    folders: std::collections::BTreeSet<String>,
}

/// A folder without git, listed as a project of one workspace.
fn folder_project(root: PathBuf, rules: &ScanRules) -> Option<ScanRepo> {
    if !rules.folders.contains(root.to_string_lossy().as_ref()) {
        return None;
    }
    let entry = WorktreeEntry {
        path: root.clone(),
        head: String::new(),
        branch: None,
        detached: false,
        bare: false,
        locked: false,
        prunable: false,
    };
    Some(ScanRepo {
        root,
        base: String::new(),
        items: vec![ScanItem {
            entry,
            evidence: Evidence::default(),
        }],
        hidden: Vec::new(),
        git: false,
        extras: Default::default(),
    })
}

fn scan(paths: &[PathBuf], rules: &ScanRules) -> Vec<ScanRepo> {
    let mut repos: Vec<ScanRepo> = Vec::new();
    for path in paths {
        if repos.len() >= MAX_REPOS {
            break;
        }
        let canonical = lumen_common::paths::canonicalize(path).unwrap_or_else(|_| path.clone());
        if !canonical.is_dir()
            || repos
                .iter()
                .any(|repo| repo.items.iter().any(|item| item.entry.path == canonical))
        {
            continue;
        }
        let entries = worktree_scan::list(&canonical).unwrap_or_default();
        let Some(first) = entries.first() else {
            repos.extend(folder_project(canonical, rules));
            continue;
        };
        let root =
            lumen_common::paths::canonicalize(&first.path).unwrap_or_else(|_| first.path.clone());
        if repos.iter().any(|repo| repo.root == root) {
            continue;
        }
        let base = worktree_scan::default_base(&root);
        let (entries, hidden): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .filter(|entry| !entry.bare)
            .partition(|entry| {
                let path = lumen_common::paths::canonicalize(&entry.path)
                    .unwrap_or_else(|_| entry.path.clone());
                if path == rules.current {
                    return true;
                }
                let origin = rules
                    .visibility
                    .origin(&root, &path, rules.managed_base.as_deref());
                rules.visibility.shows(&origin)
            });
        // Past the cap the main checkout and the workspace the app is in stay; the rest keep
        // git's order.
        let mut entries: Vec<WorktreeEntry> = entries
            .into_iter()
            .map(|mut entry| {
                entry.path = lumen_common::paths::canonicalize(&entry.path).unwrap_or(entry.path);
                entry
            })
            .collect();
        if entries.len() > MAX_ITEMS_PER_REPO
            && let Some(at) = entries.iter().position(|entry| entry.path == rules.current)
            && at >= MAX_ITEMS_PER_REPO
        {
            let current = entries.remove(at);
            entries.insert(1.min(entries.len()), current);
        }
        entries.truncate(MAX_ITEMS_PER_REPO);
        let items = read_evidence(entries, &base);
        let extras = repo_extras(&root, &base, &items, &rules.data_dir);
        repos.push(ScanRepo {
            root,
            base,
            items,
            git: true,
            extras,
            hidden: hidden.into_iter().take(MAX_ITEMS_PER_REPO).collect(),
        });
    }
    repos
}

/// Sort key of a mark: waiting first, then working, failed and done.
fn mark_rank(state: AgentMarkState) -> u8 {
    match state {
        AgentMarkState::Waiting => 0,
        AgentMarkState::Working => 1,
        AgentMarkState::Failed => 2,
        AgentMarkState::Done => 3,
    }
}

/// Read the evidence of every worktree in `entries` on a few threads at once: each one costs
/// several git processes, and a long list would otherwise stretch one rescan.
fn read_evidence(entries: Vec<WorktreeEntry>, base: &str) -> Vec<ScanItem> {
    let read = |entry: &WorktreeEntry| {
        if entry.prunable || !entry.path.is_dir() {
            Evidence::default()
        } else {
            worktree_scan::evidence(&entry.path, base)
        }
    };
    let mut evidence: Vec<Evidence> = Vec::with_capacity(entries.len());
    let chunk = entries.len().div_ceil(EVIDENCE_THREADS).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = entries
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(read).collect::<Vec<_>>()))
            .collect();
        for (handle, part) in handles.into_iter().zip(entries.chunks(chunk)) {
            match handle.join() {
                Ok(found) => evidence.extend(found),
                Err(_) => evidence.extend(part.iter().map(|_| Evidence::default())),
            }
        }
    });
    entries
        .into_iter()
        .zip(evidence)
        .map(|(entry, evidence)| ScanItem { entry, evidence })
        .collect()
}

/// The run script and file overlaps of one repository, read on the scan thread.
fn repo_extras(root: &Path, base: &str, items: &[ScanItem], data_dir: &Path) -> RepoExtras {
    let paths: Vec<PathBuf> = items
        .iter()
        .filter(|item| !item.entry.prunable && item.entry.path.is_dir())
        .map(|item| item.entry.path.clone())
        .collect();
    RepoExtras {
        runnable: lumen_workspace::repo_config::load_trusted(data_dir, root)
            .is_some_and(|settings| !settings.run_script.is_empty()),
        overlaps: if paths.len() > 1 {
            worktree_overlap::overlaps(&paths, base)
        } else {
            Default::default()
        },
    }
}

fn dir_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Whether Settings hides `repo` from the sidebar. The saved key is the checkout the switch was
/// flipped in, which may be a linked worktree of the repository.
fn repo_hidden(hidden: &[String], repo: &ScanRepo) -> bool {
    hidden.iter().any(|key| {
        let key = Path::new(key);
        repo.root == key || repo.items.iter().any(|item| item.entry.path == key)
    })
}

impl State {
    /// Roots of the repositories the workspace scan found (main checkouts).
    pub(crate) fn scanned_repo_roots(&self) -> Vec<PathBuf> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.clone())
            .collect()
    }

    /// Ask for a rescan at the next tick (a workspace changed, was created or removed).
    pub(crate) fn request_workspace_scan(&mut self) {
        self.ws.nav.list.refresh = true;
    }

    /// Worktrees the Settings sources hid in the last scan, with their repository roots.
    pub(crate) fn hidden_worktree_entries(&self) -> Vec<(PathBuf, WorktreeEntry)> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| {
                repo.hidden
                    .iter()
                    .map(move |entry| (repo.root.clone(), entry.clone()))
            })
            .collect()
    }

    /// Paths a scan starts from: the workspace, recent workspaces, project members and the
    /// repositories already known.
    fn scan_start_paths(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.ws.cwd.clone()];
        // Repositories the list already shows come before recents, so a long recent list
        // cannot push a listed project out of the scan.
        paths.extend(self.ws.nav.list.repos.iter().map(|repo| repo.root.clone()));
        for project in &self.ws.projects.projects {
            paths.extend(
                project
                    .members
                    .iter()
                    .map(|member| PathBuf::from(&member.path)),
            );
        }
        paths.extend(self.ws.nav.list.prefs.folders.iter().map(PathBuf::from));
        paths.extend(self.ws.recent_workspaces.iter().map(PathBuf::from));
        let mut seen = std::collections::HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        paths.truncate(MAX_START_PATHS);
        paths
    }

    pub(super) fn poll_workspace_list(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = self.ws.nav.list.job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.list.job = Some(job),
                JobPoll::Done(mut repos) => {
                    if self.drop_removed_projects(&mut repos) {
                        self.save_nav_prefs();
                    }
                    self.ws.nav.list.repos = repos;
                    changed = true;
                    self.nav_list_rescanned();
                }
                JobPoll::Lost => {}
            }
        }
        let due = self.ws.nav.list.refresh
            || self
                .ws
                .nav
                .list
                .last
                .is_none_or(|at| at.elapsed() >= SCAN_INTERVAL);
        if self.ws.nav.live && self.ws.nav.list.job.is_none() && due {
            let paths = self.scan_start_paths();
            self.ws.nav.list.refresh = false;
            self.ws.nav.list.last = Some(Instant::now());
            let rules = ScanRules {
                visibility: self.worktree_visibility(),
                managed_base: self.managed_base(),
                current: lumen_common::paths::canonicalize(&self.ws.cwd)
                    .unwrap_or_else(|_| self.ws.cwd.clone()),
                folders: self.ws.nav.list.prefs.folders.clone(),
                data_dir: self.host.data_dir.clone(),
            };
            self.ws.nav.list.job = Some(Job::spawn(crate::i18n::inherit(move || {
                scan(&paths, &rules)
            })));
        }
        changed
    }

    /// A scan landed: put what depends on it (the cleanup candidates) in step.
    fn nav_list_rescanned(&mut self) {
        self.cleanup_refresh_candidates();
    }

    /// Whether any project is listed, whatever the current view or search hides.
    pub fn has_projects(&self) -> bool {
        !self.ws.nav.list.repos.is_empty()
    }

    pub(super) fn workspace_list_pending(&self) -> bool {
        self.ws.nav.list.scanning()
    }

    pub(crate) fn save_nav_prefs(&mut self) {
        if let Err(err) = prefs::save(&self.ws.nav.dir, &self.ws.nav.list.prefs) {
            self.status = StatusMessage::error(crate::i18n::tr_args(
                "state.msg.could_not_save_workspace_list_err",
                &[(
                    "err",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                )],
            ));
        }
    }

    /// The path `row` is in this list's sense of "the workspace the app is in".
    pub(super) fn active_worktree(&self) -> Option<&Path> {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| repo.items.iter())
            .map(|item| item.entry.path.as_path())
            .filter(|path| self.ws.cwd.starts_with(path))
            .max_by_key(|path| path.as_os_str().len())
    }

    /// Whether the sidebar has a row for `path`.
    pub(crate) fn lists_worktree(&self, path: &Path) -> bool {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| repo.items.iter().any(|item| item.entry.path == path))
    }

    /// Whether the chat turn's status and approvals belong to the card at `path`: its own
    /// folder, or the open card when no listed worktree matches (a seeded scene).
    pub(crate) fn turn_shown_on(&self, path: &Path, active: bool) -> bool {
        let mut listed = self
            .chat
            .turn
            .running()
            .map(|(_, run)| run.cwd.as_path())
            .filter(|at| self.lists_worktree(at))
            .peekable();
        if listed.peek().is_none() {
            active
        } else {
            listed.any(|at| at == path)
        }
    }

    /// Only the row of an asking turn's folder waits, not every row with a turn. A turn in a
    /// folder no row lists shows on the active row.
    fn turn_asks_on(
        &self,
        approvals: &[std::sync::Arc<PendingApproval>],
        path: &Path,
        active: bool,
    ) -> bool {
        approvals.iter().any(|item| {
            let cwd = self.approval_cwd(item);
            matches!(item.owner, crate::approvals::Owner::Turn(_))
                && if self.lists_worktree(&cwd) {
                    cwd == path
                } else {
                    active
                }
        })
    }

    pub(super) fn running_agents_in(&self, path: &Path) -> usize {
        self.fleet
            .agents
            .iter()
            .filter(|run| run.status == RunState::Running)
            .filter(|run| self.fleet.folder_of(run.id).is_some_and(|ws| ws == path))
            .count()
    }

    /// Whether the card at `path` has its run script running.
    fn row_running(&self, repo: &ScanRepo, path: &Path) -> bool {
        repo.extras.runnable && self.worktree_running(&path.to_string_lossy())
    }

    /// The warning of the card at `path` when other worktrees change its files.
    fn row_overlap(&self, repo: &ScanRepo, path: &Path) -> Option<RowOverlap> {
        let found = repo.extras.overlaps.get(path)?;
        let mut files: Vec<String> = found.iter().flat_map(|o| o.files.clone()).collect();
        files.sort();
        files.dedup();
        Some(RowOverlap {
            with: found
                .iter()
                .map(|o| {
                    self.ws
                        .nav
                        .list
                        .prefs
                        .titles
                        .get(o.with.to_string_lossy().as_ref())
                        .cloned()
                        .unwrap_or_else(|| dir_name(&o.with))
                })
                .collect(),
            files,
            conflicts: found.iter().any(|o| o.conflicts),
        })
    }

    pub(super) fn row_view(
        &self,
        repo: &ScanRepo,
        item: &ScanItem,
        active: Option<&Path>,
    ) -> WorkspaceRowView {
        let path = item.entry.path.as_path();
        let key = path.to_string_lossy().into_owned();
        let main = path == repo.root;
        let prefs = &self.ws.nav.list.prefs;
        let is_active = active == Some(path);
        let name = prefs
            .titles
            .get(&key)
            .filter(|title| !title.is_empty())
            .cloned()
            .unwrap_or_else(|| dir_name(path));
        let meta = self
            .ws
            .workspace_meta
            .get(&key)
            .cloned()
            .unwrap_or_default();
        let approvals = self.pending_approvals();
        let turn_here = self.turn_shown_on(path, is_active);
        let main_waiting = self.turn_asks_on(&approvals, path, is_active);
        let external_needs_you =
            self.agent_status_workspace_dot(&key) == Some(crate::DotState::NeedsYou);
        let needs_you = main_waiting
            || external_needs_you
            || approvals.iter().any(|a| {
                matches!(a.owner, crate::approvals::Owner::Agent(id) if self.fleet.folder_of(id) == Some(&item.entry.path))
            })
            || self.fleet.agents.iter().any(|run| {
                run.status == RunState::Running
                    && self.fleet.folder_of(run.id) == Some(&item.entry.path)
                    && self.agent_run_waiting(run.id)
            });
        let busy = turn_here && self.busy();
        let unread_mark = self.ws.nav.list.unread.get(&key).filter(|_| !is_active);
        let mut marks = self.workspace_marks(path, is_active, main_waiting, unread_mark);
        if let Some(seeded) = self.ws.nav.list.scene_marks.get(&key) {
            marks.extend(seeded.iter().cloned());
            marks.sort_by_key(|mark| mark_rank(mark.state));
        }
        let overlap = self.row_overlap(repo, &item.entry.path);
        let session_activity = if is_active {
            self.active_session()
                .map(|session| session.updated)
                .filter(|at| *at > 0)
        } else {
            None
        };
        let activity = [
            self.agent_activity(&key, &item.entry.path),
            item.evidence.last_commit,
            session_activity,
            unread_mark.map(|mark| mark.at),
        ]
        .into_iter()
        .flatten()
        .max();
        WorkspaceRowView {
            runnable: repo.extras.runnable,
            running: self.row_running(repo, path),
            overlap,
            main,
            active: is_active,
            sleeping: prefs.sleeping.contains(&key),
            archived: prefs.archived.contains(&key),
            locked: item.entry.locked || self.ws.windows.owner_of(path).is_some(),
            missing: item.entry.prunable,
            dirty: item.evidence.dirty,
            ahead: item.evidence.ahead.unwrap_or(0),
            behind: item.evidence.behind.unwrap_or(0),
            status: meta.status,
            comment: meta.comment,
            agents: self.running_agents_in(path),
            busy,
            last_commit: item.evidence.last_commit,
            pr: self
                .ws
                .nav
                .pr
                .badge_for(&repo.root, item.entry.branch.as_deref().unwrap_or("")),
            branch: if repo.git {
                item.entry.branch.clone().unwrap_or_default()
            } else {
                // Shown where the branch goes; it is a note, not a branch name.
                crate::i18n::tr("sidebar_home.workspace.no_git")
            },
            name,
            needs_you,
            marks,
            unread: unread_mark.is_some(),
            activity,
            pinned: prefs.pinned.contains(&key),
            muted: self.is_workspace_muted(path),
            color: prefs.colors.get(&key).cloned().unwrap_or_default(),
            notes: prefs.notes.get(&key).cloned().unwrap_or_default(),
            parent: prefs.parents.get(&key).cloned().unwrap_or_default(),
            depth: 0,
            path: key,
        }
    }

    /// When an agent last did something in a workspace that need not be the open one.
    fn agent_activity(&self, key: &str, path: &Path) -> Option<u64> {
        // Scenes seed their ages; "now" would reorder rows across a second boundary.
        if self.host.scene_fixed {
            return None;
        }
        if self.fleet.agents.iter().any(|run| {
            run.status == RunState::Running
                && self.fleet.folder_of(run.id).is_some_and(|at| at == path)
        }) {
            return Some(lumen_core::timeutil::now_secs());
        }
        self.agent_status_rows_for_workspace(key)
            .iter()
            .map(|row| row.evidence_observed_at / 1000)
            .max()
            .filter(|at| *at > 0)
    }

    /// CLIs still printing in the shells set aside with another workspace.
    fn parked_cli_marks(&self, path: &Path) -> Vec<(String, AgentMarkState)> {
        let parked = self
            .terms
            .parked_terminals
            .workspaces
            .get(&crate::persist::ws_key(path));
        let mut found = Vec::new();
        for pane in parked.into_iter().flat_map(|panes| panes.values()) {
            let shown = pane.session.iter().map(|s| (s, pane.agent.as_ref()));
            let stashed = pane
                .tabs
                .iter()
                .filter_map(|tab| Some((tab.session.as_ref()?, tab.agent.as_ref())));
            for (session, agent) in shown.chain(stashed) {
                if let Some(agent) = agent
                    && session.exit_info().is_none()
                    && session.quiet_for() < CLI_QUIET
                {
                    found.push((agent.agent.to_owned(), AgentMarkState::Working));
                }
            }
        }
        found
    }

    /// True while a built-in run waits for an approval decision.
    pub(crate) fn agent_run_waiting(&self, id: u32) -> bool {
        self.ws.nav.list.scene_waiting.contains(&id)
            || self
                .pending_approvals()
                .iter()
                .any(|approval| approval.owner == crate::approvals::Owner::Agent(id))
    }

    /// The agents the card shows on its second line, in a stable order: waiting first, then
    /// working, failed and done; agents with the same glyph and state fold into one mark.
    fn workspace_marks(
        &self,
        path: &Path,
        is_active: bool,
        main_waiting: bool,
        unread: Option<&UnreadMark>,
    ) -> Vec<AgentMark> {
        let mut found: Vec<(String, AgentMarkState)> = Vec::new();
        for run in &self.fleet.agents {
            if self.fleet.folder_of(run.id).map(PathBuf::as_path) != Some(path) {
                continue;
            }
            let state = match run.status {
                RunState::Running if self.agent_run_waiting(run.id) => AgentMarkState::Waiting,
                RunState::Running => AgentMarkState::Working,
                RunState::Done => AgentMarkState::Done,
                RunState::Failed => AgentMarkState::Failed,
                RunState::Cancelled => continue,
            };
            found.push(("lumen".to_owned(), state));
        }
        if is_active {
            if main_waiting {
                found.push((self.models.provider.clone(), AgentMarkState::Waiting));
            } else if self
                .chat
                .turn
                .running()
                .any(|(_, run)| run.cwd == self.ws.cwd)
            {
                found.push((self.models.provider.clone(), AgentMarkState::Working));
            }
            if let (Some(cli), Some(session)) = (
                self.fleet.agent_launch.running_cli(),
                self.terms.term.session.as_ref(),
            ) && self.terms.term.title.is_some()
                && session.exit_info().is_none()
            {
                let state = if session.quiet_for() < CLI_QUIET {
                    AgentMarkState::Working
                } else {
                    AgentMarkState::Done
                };
                found.push((cli.to_owned(), state));
            }
        }
        found.extend(self.parked_cli_marks(path));
        for row in self.agent_status_rows_for_workspace(&path.to_string_lossy()) {
            let Some(dot) = row.dot_state() else {
                continue;
            };
            let state = match dot {
                crate::DotState::NeedsYou => AgentMarkState::Waiting,
                crate::DotState::Working => AgentMarkState::Working,
                crate::DotState::Failed => AgentMarkState::Failed,
                crate::DotState::Done => AgentMarkState::Done,
            };
            found.push((row.agent_type().to_owned(), state));
        }
        if let Some(unread) = unread
            && !found.iter().any(|(glyph, _)| *glyph == unread.glyph)
        {
            found.push((unread.glyph.clone(), AgentMarkState::Done));
        }
        found.sort_by_key(|(_, state)| mark_rank(*state));
        let mut marks: Vec<AgentMark> = Vec::new();
        for (glyph, state) in found {
            if let Some(mark) = marks
                .iter_mut()
                .find(|mark| mark.glyph == glyph && mark.state == state)
            {
                mark.count += 1;
            } else {
                marks.push(AgentMark {
                    glyph,
                    state,
                    count: 1,
                });
            }
        }
        marks
    }

    /// Remember that `glyph`'s agent finished in `cwd` while the user was elsewhere; the card
    /// turns bold until the workspace is opened. Finishing in the open workspace leaves no mark.
    pub(crate) fn mark_workspace_unread(&mut self, cwd: &Path, glyph: &str) {
        let key = lumen_common::paths::canonicalize(cwd)
            .unwrap_or_else(|_| cwd.to_path_buf())
            .to_string_lossy()
            .into_owned();
        let here =
            lumen_common::paths::canonicalize(&self.ws.cwd).unwrap_or_else(|_| self.ws.cwd.clone());
        if here.to_string_lossy() == key {
            return;
        }
        self.ws.nav.list.unread.insert(
            key,
            UnreadMark {
                glyph: glyph.to_owned(),
                at: lumen_core::timeutil::now_secs(),
            },
        );
    }

    /// Workspaces with activity the user has not opened yet.
    pub(crate) fn unread_workspace_count(&self) -> usize {
        self.ws.nav.list.unread.len()
    }

    /// Opening a workspace reads what finished there.
    pub(crate) fn clear_workspace_unread(&mut self, path: &str) {
        self.ws.nav.list.unread.remove(path);
    }

    /// Each project the list holds, hidden ones left out: name, root and the (name, path) of
    /// its workspaces, whatever the list is filtered to.
    pub(crate) fn listed_projects(&self) -> Vec<ListedProject> {
        let hidden = &self.settings_ui().workflow().hidden_repositories;
        self.ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| !repo_hidden(hidden, repo))
            .map(|repo| ListedProject {
                name: repo_name(repo),
                root: repo.root.to_string_lossy().into_owned(),
                workspaces: repo
                    .items
                    .iter()
                    .map(|item| {
                        let entry = &item.entry;
                        let name = entry
                            .branch
                            .clone()
                            .unwrap_or_else(|| dir_name(&entry.path));
                        (name, entry.path.to_string_lossy().into_owned())
                    })
                    .collect(),
            })
            .collect()
    }

    /// The list as drawn: filtered by view and search, sorted, grouped.
    pub fn workspace_list_view(&self) -> WorkspaceListView {
        let prefs = &self.ws.nav.list.prefs;
        let query = self.chats.search.trim().to_lowercase();
        let active = self.active_worktree();
        let mut sleeping = 0usize;
        let mut archived = 0usize;
        let mut groups: Vec<WorkspaceGroupView> = Vec::new();
        let mut all_rows: Vec<WorkspaceRowView> = Vec::new();
        let hidden = &self.settings_ui().workflow().hidden_repositories;
        for repo in &self.ws.nav.list.repos {
            if repo_hidden(hidden, repo) {
                continue;
            }
            let mut rows: Vec<WorkspaceRowView> = Vec::new();
            for item in &repo.items {
                let row = self.row_view(repo, item, active);
                if row.archived {
                    archived += 1;
                } else if row.sleeping {
                    sleeping += 1;
                }
                let shown = match prefs.view {
                    ViewFilter::Active => !row.archived,
                    ViewFilter::Sleeping => row.sleeping && !row.archived,
                    ViewFilter::Archived => row.archived,
                };
                // The workspace the app is in is never hidden: the list must show where you are.
                if !(shown || row.active && prefs.view == ViewFilter::Active) {
                    continue;
                }
                if !query.is_empty()
                    && !row.name.to_lowercase().contains(&query)
                    && !row.branch.to_lowercase().contains(&query)
                    && !repo_name(repo).to_lowercase().contains(&query)
                {
                    continue;
                }
                rows.push(row);
            }
            sort_rows(&mut rows, prefs.sort, &prefs.order);
            if prefs.hide_children {
                rows.retain(|row| row.depth == 0 || row.active);
            }
            if rows.is_empty() {
                continue;
            }
            all_rows.extend(rows.iter().cloned());
            let root = repo.root.to_string_lossy().into_owned();
            let collapsed = prefs.group_by == GroupBy::Repo && prefs.collapsed.contains(&root);
            let total = rows.len();
            groups.push(WorkspaceGroupView {
                name: repo_name(repo),
                collapsed,
                total,
                rows: if collapsed { Vec::new() } else { rows },
                root,
            });
        }
        let active_root = self
            .active_worktree()
            .and_then(|path| {
                self.ws
                    .nav
                    .list
                    .repos
                    .iter()
                    .find(|repo| path.starts_with(&repo.root))
                    .map(|repo| repo.root.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        if prefs.project_order.is_empty() {
            groups.sort_by(|a, b| {
                (b.root == active_root)
                    .cmp(&(a.root == active_root))
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        } else {
            let rank = |root: &str| {
                prefs
                    .project_order
                    .iter()
                    .position(|stored| stored == root)
                    .unwrap_or(usize::MAX)
            };
            groups.sort_by(|a, b| {
                rank(&a.root)
                    .cmp(&rank(&b.root))
                    .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });
        }
        groups = match prefs.group_by {
            GroupBy::Repo => groups,
            GroupBy::None => flatten(groups, prefs.sort, &prefs.order),
            GroupBy::Status | GroupBy::Pr => {
                group_rows(all_rows, prefs.group_by, prefs.sort, prefs)
            }
        };
        let total = groups.iter().map(|group| group.total).sum();
        WorkspaceListView {
            groups,
            group_by: prefs.group_by,
            sort: prefs.sort,
            view: prefs.view,
            sleeping,
            archived,
            total,
            scanning: self.ws.nav.list.scanning(),
        }
    }

    /// Section height budget for a sidebar column of `height` px.
    fn workspace_budget(height: f32) -> f32 {
        if height < 480.0 {
            // A short window keeps the Sessions header on screen: one group and one row.
            WORKSPACE_ROW_H + WORKSPACE_GROUP_H
        } else if height < 720.0 {
            WORKSPACE_ROW_H * 2.0 + WORKSPACE_GROUP_H
        } else if height < 820.0 {
            WORKSPACE_ROW_H * 3.0 + WORKSPACE_GROUP_H * 2.0
        } else {
            WORKSPACE_ROW_H * 5.0 + WORKSPACE_GROUP_H * 3.0
        }
    }

    /// The workspace section for a sidebar `height` px tall; `None` until a repository is known.
    pub fn workspace_section(&self, height: f32) -> Option<WorkspaceSection> {
        if !self.has_workspace_list() {
            return None;
        }
        let view = self.workspace_list_view();
        if self.sidebar_section_collapsed(SidebarSection::Projects) {
            return Some(WorkspaceSection {
                view,
                lines: Vec::new(),
                hidden: 0,
                above: 0,
                filter_row: false,
                height: WORKSPACE_HEADER_H,
            });
        }
        let budget = Self::workspace_budget(height).min(self.workspace_room(height));
        let grouped = view.group_by != GroupBy::None;
        let header_items = usize::from(grouped);
        let total_items: usize = view
            .groups
            .iter()
            .map(|group| header_items + group.rows.len())
            .sum();
        // The list scrolls by items (a group header or a row); a group scrolled partway keeps
        // its header on screen.
        let scroll = self.ws.nav.list.scroll.min(total_items.saturating_sub(1));
        let mut lines = Vec::new();
        let mut used = 0.0_f32;
        let mut hidden = 0usize;
        let mut above = 0usize;
        let mut consumed = 0usize;
        for (gi, group) in view.groups.iter().enumerate() {
            let group_items = header_items + group.rows.len();
            if consumed + group_items <= scroll {
                consumed += group_items;
                above += group.rows.len();
                continue;
            }
            let skip_rows = scroll.saturating_sub(consumed).saturating_sub(header_items);
            consumed += group_items;
            above += skip_rows;
            let header = if grouped { WORKSPACE_GROUP_H } else { 0.0 };
            // A header with no room for even its first row is left out with its rows.
            let first = group.rows.get(skip_rows).map_or(0.0, row_height);
            if used + header + first > budget && !lines.is_empty() {
                hidden += group.total.saturating_sub(skip_rows);
                continue;
            }
            if grouped {
                lines.push(WorkspaceLine::Group(gi));
                used += header;
            }
            for (ri, row) in group.rows.iter().enumerate().skip(skip_rows) {
                let row_h = row_height(row);
                if used + row_h > budget && lines.len() > usize::from(grouped) {
                    hidden += 1;
                    continue;
                }
                lines.push(WorkspaceLine::Row(gi, ri));
                used += row_h;
            }
        }
        self.ws.nav.list.last_hidden.set(hidden);
        self.ws.nav.list.last_visible.set(lines.len());
        let note = hidden > 0 || above > 0 || view.total == 0;
        let filter_row = false;
        let mut section_height = WORKSPACE_HEADER_H
            + lines
                .iter()
                .map(|line| match *line {
                    WorkspaceLine::Group(_) => WORKSPACE_GROUP_H,
                    WorkspaceLine::Row(gi, ri) => view
                        .groups
                        .get(gi)
                        .and_then(|group| group.rows.get(ri))
                        .map_or(WORKSPACE_ROW_H, row_height),
                })
                .sum::<f32>();
        if note {
            section_height += WORKSPACE_NOTE_H;
        }
        if filter_row {
            section_height += WORKSPACE_NOTE_H;
        }
        Some(WorkspaceSection {
            view,
            lines,
            hidden,
            above,
            filter_row,
            height: section_height,
        })
    }

    /// Scenes: a fixed set of repositories and worktrees (no git involved). The workspace the
    /// app is in becomes the main checkout of the first repository.
    #[expect(
        clippy::too_many_lines,
        reason = "a fixed scene table reads best as one literal list"
    )]
    pub(super) fn seed_scene_list(&mut self) {
        let now = lumen_core::timeutil::now_secs();
        let root = self.ws.cwd.clone();
        let item = |path: PathBuf,
                    branch: &str,
                    dirty: usize,
                    ahead: Option<usize>,
                    behind: Option<usize>,
                    merged: bool,
                    age: u64| {
            ScanItem {
                entry: WorktreeEntry {
                    path,
                    branch: Some(branch.to_owned()),
                    ..WorktreeEntry::default()
                },
                evidence: Evidence {
                    dirty,
                    ahead,
                    behind,
                    merged,
                    last_commit: Some(now.saturating_sub(age)),
                    ..Evidence::default()
                },
            }
        };
        let sibling = |name: &str| {
            let base = root
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            root.parent()
                .unwrap_or(&root)
                .join(format!("{base}-{name}"))
        };
        let atlas = PathBuf::from("/work/atlas");
        let repos = vec![
            ScanRepo {
                root: root.clone(),
                base: "main".to_owned(),
                hidden: Vec::new(),
                git: true,
                extras: Default::default(),
                items: vec![
                    item(root.clone(), "main", 0, Some(0), Some(0), true, 3_600),
                    item(
                        sibling("feature-login"),
                        "wt/feature-login",
                        3,
                        Some(2),
                        Some(0),
                        false,
                        2_400,
                    ),
                    item(
                        sibling("fix-sidebar"),
                        "wt/fix-sidebar",
                        0,
                        Some(1),
                        Some(0),
                        false,
                        1_800,
                    ),
                    item(
                        sibling("review-pr-42"),
                        "wt/review-pr-42",
                        0,
                        Some(0),
                        Some(1),
                        true,
                        172_800,
                    ),
                    item(
                        sibling("old-experiment"),
                        "wt/old-experiment",
                        1,
                        None,
                        None,
                        false,
                        2_592_000,
                    ),
                    item(
                        sibling("docs-pass"),
                        "wt/docs-pass",
                        0,
                        Some(0),
                        Some(0),
                        true,
                        300,
                    ),
                ],
            },
            ScanRepo {
                root: atlas.clone(),
                base: "main".to_owned(),
                hidden: Vec::new(),
                git: true,
                extras: Default::default(),
                items: vec![
                    item(atlas.clone(), "main", 0, Some(0), Some(0), true, 90_000),
                    item(
                        atlas.with_file_name("atlas-metrics"),
                        "wt/metrics",
                        1,
                        Some(0),
                        Some(0),
                        false,
                        14_400,
                    ),
                ],
            },
        ];
        // One worktree sleeps and one has a checkpoint status, so the scene shows both.
        let sleeping = sibling("old-experiment").to_string_lossy().into_owned();
        self.ws.nav.list.prefs.sleeping.insert(sleeping);
        let status_key = sibling("feature-login").to_string_lossy().into_owned();
        let meta = self.ws.workspace_meta.entry(status_key).or_default();
        meta.status = "in-progress".to_owned();
        meta.comment = crate::i18n::tr("state.scene.checkpoint_comment");
        let working = sibling("fix-sidebar");
        let running: Vec<u32> = self
            .fleet
            .agents
            .iter()
            .filter(|run| run.status == RunState::Running)
            .map(|run| run.id)
            .collect();
        for id in running {
            self.fleet.bind_folder(id, working.clone());
        }
        // Marks no headless run can produce: other providers and CLIs, a failed run, and work
        // that finished unseen (the card turns bold).
        let mark = |glyph: &str, state, count| AgentMark {
            glyph: glyph.to_owned(),
            state,
            count,
        };
        let path_text = |path: &Path| path.to_string_lossy().into_owned();
        let now_secs = lumen_core::timeutil::now_secs();
        self.ws.nav.list.scene_marks.insert(
            path_text(&root),
            vec![mark("anthropic", AgentMarkState::Working, 1)],
        );
        self.ws.nav.list.scene_marks.insert(
            path_text(&sibling("review-pr-42")),
            vec![mark("openai", AgentMarkState::Done, 1)],
        );
        self.ws.nav.list.scene_marks.insert(
            path_text(&atlas.with_file_name("atlas-metrics")),
            vec![mark("gemini", AgentMarkState::Failed, 1)],
        );
        self.ws.nav.list.unread.insert(
            path_text(&sibling("feature-login")),
            UnreadMark {
                glyph: "anthropic".to_owned(),
                at: now_secs.saturating_sub(2_400),
            },
        );
        self.ws.nav.list.repos = repos;
        let pr = |number, title: &str, state: &str, head_ref: &str, checks: &str| {
            lumen_integrations::forge::PrStatus {
                number,
                title: title.to_owned(),
                state: state.to_owned(),
                url: format!("https://lumen.test/pull/{number}"),
                head_ref: head_ref.to_owned(),
                base_ref: "main".into(),
                mergeable: "MERGEABLE".into(),
                checks: checks.to_owned(),
            }
        };
        self.ws.nav.pr.seed(
            &root,
            &[
                pr(42, "Login redirect", "OPEN", "wt/feature-login", "passing"),
                pr(43, "Sidebar width", "DRAFT", "wt/fix-sidebar", "none"),
                pr(44, "Docs pass", "MERGED", "wt/docs-pass", "3 passed"),
            ],
        );
        self.ws.nav.pr.seed(
            &atlas,
            &[pr(
                45,
                "Metrics",
                "CLOSED",
                "wt/metrics",
                "1 failed, 1 pending",
            )],
        );
    }

    /// Every awake worktree path from the last sidebar scan (archived and sleeping skipped).
    pub(crate) fn awake_workspace_paths(&self) -> Vec<String> {
        let mut out = Vec::new();
        let hidden = &self.settings_ui().workflow().hidden_repositories;
        for repo in self
            .ws
            .nav
            .list
            .repos
            .iter()
            .filter(|r| !repo_hidden(hidden, r))
        {
            for item in &repo.items {
                let path = item.entry.path.to_string_lossy().into_owned();
                if self.ws.nav.list.prefs.archived.contains(&path)
                    || self.ws.nav.list.prefs.sleeping.contains(&path)
                {
                    continue;
                }
                out.push(path);
            }
        }
        out
    }

    /// True once any repository was found: the sidebar draws the section only then.
    pub fn has_workspace_list(&self) -> bool {
        self.ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| !repo.items.is_empty())
    }

    /// Switch to the worktree at `path` and put it back among the awake ones.
    pub fn open_workspace_row(&mut self, path: &str) {
        let target = PathBuf::from(path);
        self.ws.nav.list.prefs.sleeping.remove(path);
        self.clear_workspace_unread(path);
        self.set_workspace(&target);
        self.request_workspace_scan();
        self.save_nav_prefs();
    }

    pub fn toggle_workspace_group(&mut self, root: &str) {
        let collapsed = &mut self.ws.nav.list.prefs.collapsed;
        if !collapsed.remove(root) {
            collapsed.insert(root.to_owned());
        }
        self.save_nav_prefs();
    }

    /// Fold every repository group, or unfold them all when they all are folded.
    pub fn toggle_all_workspace_groups(&mut self) {
        let roots: Vec<String> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.to_string_lossy().into_owned())
            .collect();
        let all_folded = roots
            .iter()
            .all(|root| self.ws.nav.list.prefs.collapsed.contains(root));
        if all_folded {
            self.ws.nav.list.prefs.collapsed.clear();
        } else {
            self.ws.nav.list.prefs.collapsed.extend(roots);
        }
        self.save_nav_prefs();
    }

    /// Items (group headers and rows) of the Projects list, the unit its scroll counts in.
    fn workspace_scroll_items(&self) -> usize {
        let view = self.workspace_list_view();
        let header_items = usize::from(view.group_by != GroupBy::None);
        view.groups
            .iter()
            .map(|group| header_items + group.rows.len())
            .sum()
    }

    /// The list's "N more" note: page down, or back to the top once the end is in view.
    pub fn page_workspaces(&mut self) {
        let list = &self.ws.nav.list;
        let next = if list.last_hidden.get() == 0 {
            0
        } else {
            list.scroll.saturating_add(WORKSPACE_PAGE)
        };
        let last = self.workspace_scroll_items().saturating_sub(1);
        self.ws.nav.list.scroll = next.min(last);
    }

    /// Wheel over the Projects list: `delta` pixels, positive scrolls up. Scrolling down stops
    /// once the last row is in view.
    pub(crate) fn scroll_workspaces(&mut self, delta: f32) {
        if !delta.is_finite() || (delta < 0.0 && self.ws.nav.list.last_hidden.get() == 0) {
            return;
        }
        let last = self.workspace_scroll_items().saturating_sub(1);
        self.ws.nav.list.scroll = Self::step_offset(self.ws.nav.list.scroll, delta, 34.0, last);
    }

    pub fn toggle_workspace_group_by(&mut self) {
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.group_by = prefs.group_by.next();
        self.save_nav_prefs();
    }

    /// The workspace card being dragged and the card it is over, for the drop indicator.
    pub fn workspace_drag_paths(&self) -> (Option<&str>, Option<&str>) {
        match self.layout.drag.workspace() {
            Some(drag) => (Some(drag.path()), drag.over()),
            None => (None, None),
        }
    }

    /// The part of the target card the carried workspace card is over.
    pub fn workspace_drag_zone(&self) -> crate::drag::WorkspaceDropZone {
        self.layout
            .drag
            .workspace()
            .map_or(crate::drag::WorkspaceDropZone::Before, |drag| drag.zone())
    }

    /// Drop `dragged` on `target`: in front of it, behind it, or nested under it, by `zone`.
    /// A reorder also puts the card at the target's level (under the target's parent); a card
    /// never lands inside its own subtree.
    pub(crate) fn drop_workspace_row(
        &mut self,
        dragged: &str,
        target: &str,
        zone: crate::drag::WorkspaceDropZone,
    ) {
        use crate::drag::WorkspaceDropZone;
        if dragged == target {
            return;
        }
        if self
            .workspace_descendants(dragged)
            .iter()
            .any(|path| path == target)
        {
            self.status = StatusMessage::info(crate::i18n::tr("sidebar_home.msg.parent_cycle"));
            return;
        }
        match zone {
            WorkspaceDropZone::Nest => {
                let candidate = self
                    .workspace_parent_candidates(dragged)
                    .iter()
                    .any(|(path, _)| path == target);
                if !candidate {
                    self.status =
                        StatusMessage::info(crate::i18n::tr("sidebar_home.msg.nest_other_project"));
                    return;
                }
                self.nest_workspace(dragged, target);
            }
            WorkspaceDropZone::Before | WorkspaceDropZone::After => {
                let level = self.ws.nav.list.prefs.parents.get(target).cloned();
                // Only a card of the target's own project can join its level.
                let same_project = self
                    .workspace_parent_candidates(dragged)
                    .iter()
                    .any(|(path, _)| path == target);
                if !self.move_workspace_row_at(dragged, target, zone == WorkspaceDropZone::After) {
                    return;
                }
                if same_project {
                    let parents = &mut self.ws.nav.list.prefs.parents;
                    match level {
                        Some(parent) => {
                            parents.insert(dragged.to_owned(), parent);
                        }
                        None => {
                            parents.remove(dragged);
                        }
                    }
                    self.save_nav_prefs();
                }
            }
        }
    }

    /// Preview facts of the workspace card currently being dragged: (name, branch, pointer, count).
    pub fn workspace_drag_preview(&self) -> Option<(String, String, (f32, f32), usize)> {
        let crate::drag::Drag::Workspace(crate::drag::WorkspaceDrag::Moving { path, .. }) =
            &self.layout.drag
        else {
            return None;
        };
        let facts = self.jump_workspace_facts(path);
        let name = Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(path.as_str())
            .to_owned();
        let branch = if facts.branch.is_empty() {
            facts.repo
        } else {
            facts.branch
        };
        Some((name, branch, self.frame.pointer, 1))
    }

    /// Put `dragged` in front of (or, with `after`, behind) `target` in the manual order.
    fn move_workspace_row_at(&mut self, dragged: &str, target: &str, after: bool) -> bool {
        if dragged == target {
            return false;
        }
        let visible = self.workspace_list_view();
        let mut order: Vec<String> = visible
            .groups
            .into_iter()
            .flat_map(|group| group.rows)
            .map(|row| row.path)
            .collect();
        let Some(from) = order.iter().position(|path| path == dragged) else {
            return false;
        };
        order.remove(from);
        let Some(to) = order.iter().position(|path| path == target) else {
            return false;
        };
        order.insert(if after { to + 1 } else { to }, dragged.to_owned());
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.order = order;
        prefs.sort = SortBy::Manual;
        self.save_nav_prefs();
        true
    }

    pub fn cycle_workspace_sort(&mut self) {
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.sort = prefs.sort.next();
        self.save_nav_prefs();
    }

    /// Show the Active, Sleeping or Archived worktrees.
    pub fn set_workspace_view(&mut self, view: ViewFilter) {
        self.ws.nav.list.prefs.view = view;
        self.save_nav_prefs();
    }

    /// What the Jump palette shows for the workspace at `path`, from the last worktree scan:
    /// branch, repository folder name, newest commit time, sleeping and unread marks.
    pub(crate) fn jump_workspace_facts(&self, path: &str) -> JumpWorkspaceFacts {
        let mut facts = JumpWorkspaceFacts {
            sleeping: self.ws.nav.list.prefs.sleeping.contains(path),
            unread: self.ws.nav.list.unread.contains_key(path),
            ..JumpWorkspaceFacts::default()
        };
        for repo in &self.ws.nav.list.repos {
            if let Some(item) = repo
                .items
                .iter()
                .find(|item| item.entry.path.to_string_lossy() == path)
            {
                facts.known = true;
                facts.branch = item.entry.branch.clone().unwrap_or_default();
                facts.repo = repo
                    .root
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                facts.last_commit = item.evidence.last_commit;
                break;
            }
        }
        facts
    }

    /// Progress of the Onboarding checklist: how many of the eight "Getting started" milestones
    /// are done.
    pub fn checklist_progress(&self) -> (usize, usize) {
        self.setup_guide_progress()
    }

    /// Whether the Onboarding checklist row was hidden from the sidebar.
    pub fn checklist_hidden(&self) -> bool {
        self.ws.nav.list.prefs.checklist_hidden
    }

    /// Hide the Onboarding checklist row and remember the choice.
    pub fn hide_checklist(&mut self) {
        self.ws.nav.list.prefs.checklist_hidden = true;
        self.save_nav_prefs();
    }

    /// Open the Onboarding checklist: the "Getting started" dialog.
    pub fn open_checklist(&mut self) {
        self.open_setup_guide();
    }

    /// Whether a top-level sidebar section (Agents, Activity, Sessions) is folded.
    pub fn sidebar_section_collapsed(&self, section: SidebarSection) -> bool {
        self.ws
            .nav
            .list
            .prefs
            .collapsed_sections
            .contains(section.key())
    }

    /// Bring the workspace the app is in into view: show the Active list without a search
    /// filter, unfold its repository group and the Projects section, and open the sidebar.
    pub fn reveal_active_workspace(&mut self) {
        // The workspace list belongs to the chat route.
        self.close_page();
        self.chats.search.clear();
        self.chats.searching = false;
        self.chats.search_cache.borrow_mut().take();
        let reveal_path = self
            .active_worktree()
            .map(|path| path.to_string_lossy().into_owned());
        if let Some(path) = reveal_path {
            self.frame.workspace_reveal_serial = self.frame.workspace_reveal_serial.wrapping_add(1);
            self.frame.workspace_reveal = Some((
                path,
                self.store.clock.now(),
                self.frame.workspace_reveal_serial,
            ));
        }
        let root = self.active_worktree().and_then(|path| {
            self.ws
                .nav
                .list
                .repos
                .iter()
                .find(|repo| path.starts_with(&repo.root))
                .map(|repo| repo.root.to_string_lossy().into_owned())
        });
        let prefs = &mut self.ws.nav.list.prefs;
        prefs.view = ViewFilter::Active;
        prefs
            .collapsed_sections
            .remove(SidebarSection::Projects.key());
        if let Some(root) = root {
            prefs.collapsed.remove(&root);
        }
        self.save_nav_prefs();
        if !self.panels().sidebar_open {
            self.toggle_sidebar();
        }
    }

    /// Fold or unfold a top-level sidebar section and remember the choice.
    pub fn toggle_sidebar_section(&mut self, section: SidebarSection) {
        let folded = &mut self.ws.nav.list.prefs.collapsed_sections;
        if !folded.remove(section.key()) {
            folded.insert(section.key().to_owned());
        }
        self.save_nav_prefs();
    }

    /// Why the worktree at `path` may not sleep or be archived, if it may not.
    fn refuse_hiding(&self, path: &str) -> Option<&'static str> {
        let target = Path::new(path);
        let is_main = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| repo.root == target);
        if self.active_worktree() == Some(target) {
            Some("state.msg.switch_to_another_workspace_first")
        } else if is_main {
            Some("state.msg.the_main_checkout_stays_in_the_list")
        } else {
            None
        }
    }

    /// Put the worktree to sleep (dimmed, out of the default list), or wake it.
    pub fn toggle_workspace_sleep(&mut self, path: &str) {
        if self.ws.nav.list.prefs.sleeping.remove(path) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_awake"));
        } else if let Some(reason) = self.refuse_hiding(path) {
            self.status = StatusMessage::info(crate::i18n::tr(reason));
            return;
        } else {
            self.ws.nav.list.prefs.archived.remove(path);
            self.ws.nav.list.prefs.sleeping.insert(path.to_owned());
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_sleeping"));
        }
        self.save_nav_prefs();
    }

    /// Whether any of `paths` may go to sleep (none is the open workspace or a main checkout).
    pub(crate) fn can_sleep_any_of<'a>(&self, mut paths: impl Iterator<Item = &'a str>) -> bool {
        paths.any(|path| self.refuse_hiding(path).is_none())
    }

    /// Put the worktree and every worktree nested below it to sleep. The open workspace and
    /// main checkouts stay awake; the rest of the family sleeps.
    pub fn sleep_workspace_with_nested(&mut self, path: &str) {
        let mut family = self.workspace_descendants(path);
        family.push(path.to_owned());
        let mut slept = 0usize;
        for member in &family {
            if self.refuse_hiding(member).is_some()
                || self.ws.nav.list.prefs.sleeping.contains(member)
            {
                continue;
            }
            self.ws.nav.list.prefs.archived.remove(member);
            self.ws.nav.list.prefs.sleeping.insert(member.clone());
            slept += 1;
        }
        if slept == 0 {
            let reason = self
                .refuse_hiding(path)
                .unwrap_or("state.msg.workspace_sleeping");
            self.status = StatusMessage::info(crate::i18n::tr(reason));
            return;
        }
        self.status = StatusMessage::info(crate::i18n::tr_args(
            "sidebar_home.workspaces.slept_nested",
            &[("n", crate::i18n::Arg::Usize(slept))],
        ));
        self.save_nav_prefs();
    }

    /// Archive the worktree (only the Archived view lists it), or restore it.
    pub fn toggle_workspace_archive(&mut self, path: &str) {
        if self.ws.nav.list.prefs.archived.remove(path) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_restored"));
        } else if let Some(reason) = self.refuse_hiding(path) {
            self.status = StatusMessage::info(crate::i18n::tr(reason));
            return;
        } else {
            self.ws.nav.list.prefs.sleeping.remove(path);
            self.ws.nav.list.prefs.archived.insert(path.to_owned());
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_archived"));
        }
        self.save_nav_prefs();
    }

    /// Forget sleep and archive marks of worktrees that no longer exist.
    pub(super) fn prune_nav_marks(&mut self) {
        let known: std::collections::HashSet<String> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .flat_map(|repo| repo.items.iter())
            .map(|item| item.entry.path.to_string_lossy().into_owned())
            .collect();
        if known.is_empty() {
            return;
        }
        let prefs = &mut self.ws.nav.list.prefs;
        let before = prefs.sleeping.len() + prefs.archived.len() + prefs.titles.len();
        prefs.sleeping.retain(|path| known.contains(path));
        prefs.archived.retain(|path| known.contains(path));
        prefs.titles.retain(|path, _| known.contains(path));
        if prefs.sleeping.len() + prefs.archived.len() + prefs.titles.len() != before {
            self.save_nav_prefs();
        }
    }
}

fn repo_name(repo: &ScanRepo) -> String {
    dir_name(&repo.root)
}

fn sort_rows(rows: &mut [WorkspaceRowView], sort: SortBy, order: &[String]) {
    sort_flat(rows, sort, order);
    super::lineage::nest_rows(rows);
}

fn sort_flat(rows: &mut [WorkspaceRowView], sort: SortBy, order: &[String]) {
    rows.sort_by(|a, b| {
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        // Pinned worktrees stay on top whatever the sort.
        let pinned = b.pinned.cmp(&a.pinned);
        pinned.then_with(|| match sort {
            SortBy::Name => b.active.cmp(&a.active).then(by_name),
            SortBy::Recent => b
                .active
                .cmp(&a.active)
                .then(b.activity.cmp(&a.activity))
                .then(by_name),
            SortBy::Status => b
                .active
                .cmp(&a.active)
                .then(b.agents.cmp(&a.agents))
                .then(b.busy.cmp(&a.busy))
                .then((b.dirty > 0).cmp(&(a.dirty > 0)))
                .then(by_name),
            SortBy::Manual => {
                let rank = |path: &str| {
                    order
                        .iter()
                        .position(|stored| stored == path)
                        .unwrap_or(usize::MAX)
                };
                rank(&a.path).cmp(&rank(&b.path)).then(by_name)
            }
        })
    });
}

/// One header-less group holding every row (the flat list).
fn flatten(
    groups: Vec<WorkspaceGroupView>,
    sort: SortBy,
    order: &[String],
) -> Vec<WorkspaceGroupView> {
    let total = groups.iter().map(|group| group.total).sum();
    let mut rows: Vec<WorkspaceRowView> = groups.into_iter().flat_map(|group| group.rows).collect();
    sort_rows(&mut rows, sort, order);
    if rows.is_empty() {
        return Vec::new();
    }
    vec![WorkspaceGroupView {
        root: String::new(),
        name: String::new(),
        collapsed: false,
        total,
        rows,
    }]
}

/// Group key, group title and ordering rank for a row under the status or pull-request grouping.
fn row_group(row: &WorkspaceRowView, group_by: GroupBy) -> (String, String, u8) {
    match group_by {
        GroupBy::Status => match row.status.as_str() {
            "in-progress" | "doing" => ("status:in-progress".into(), "In progress".into(), 0),
            "in-review" => (
                "status:in-review".into(),
                crate::i18n::tr("korean.msg.in_review"),
                1,
            ),
            "blocked" | "failed" => ("status:blocked".into(), "Blocked".into(), 2),
            "completed" | "done" => ("status:completed".into(), "Completed".into(), 3),
            "todo" => ("status:todo".into(), "Todo".into(), 4),
            "" => (
                "status:none".into(),
                crate::i18n::tr("korean.msg.no_status"),
                5,
            ),
            other => (format!("status:{other}"), other.to_owned(), 6),
        },
        GroupBy::Pr => match row.pr.as_ref().map(WorkspacePr::state_label) {
            Some("open") => ("pr:open".into(), "Open".into(), 0),
            Some("draft") => ("pr:draft".into(), "Draft".into(), 1),
            Some("merged") => ("pr:merged".into(), "Merged".into(), 2),
            Some("closed") => ("pr:closed".into(), "Closed".into(), 3),
            _ => (
                "pr:none".into(),
                crate::i18n::tr("korean.msg.no_pull_request"),
                4,
            ),
        },
        GroupBy::Repo | GroupBy::None => (String::new(), String::new(), 0),
    }
}

/// Regroup a flat row list by status or pull-request state, preserving sort order inside groups.
fn group_rows(
    rows: Vec<WorkspaceRowView>,
    group_by: GroupBy,
    sort: SortBy,
    prefs: &Prefs,
) -> Vec<WorkspaceGroupView> {
    let mut keyed: Vec<(String, String, u8, Vec<WorkspaceRowView>)> = Vec::new();
    for row in rows {
        let (key, name, rank) = row_group(&row, group_by);
        if let Some(group) = keyed.iter_mut().find(|group| group.0 == key) {
            group.3.push(row);
        } else {
            keyed.push((key, name, rank, vec![row]));
        }
    }
    keyed.sort_by(|a, b| a.2.cmp(&b.2).then(a.1.cmp(&b.1)));
    keyed
        .into_iter()
        .map(|(key, name, _, mut rows)| {
            sort_rows(&mut rows, sort, &prefs.order);
            let collapsed = prefs.collapsed.contains(&key);
            let total = rows.len();
            WorkspaceGroupView {
                root: key,
                name,
                collapsed,
                total,
                rows: if collapsed { Vec::new() } else { rows },
            }
        })
        .collect()
}

impl State {
    /// Serial of the reveal highlight on `path` while its 1.5 s glow runs.
    pub fn workspace_reveal_serial(&self, path: &str) -> Option<u64> {
        self.frame
            .workspace_reveal
            .as_ref()
            .filter(|(shown, at, _)| shown == path && at.elapsed() < Duration::from_millis(1500))
            .map(|(_, _, serial)| *serial)
    }

    /// Serial of the editor reveal flash, when one has played.
    pub const fn editor_reveal_flash(&self) -> Option<u64> {
        self.frame.editor_reveal_flash
    }

    /// Serial of the last terminal pane focus (0 before the first fill).
    pub const fn terminal_focus_serial(&self) -> u64 {
        self.frame.pane_focus_serial
    }

    /// Expire the reveal highlight after its 1.5 s glow.
    pub(crate) fn poll_workspace_reveal(&mut self) -> bool {
        if self
            .frame
            .workspace_reveal
            .as_ref()
            .is_some_and(|(_, at, _)| at.elapsed() >= Duration::from_millis(1500))
        {
            self.frame.workspace_reveal = None;
            return true;
        }
        false
    }
}
