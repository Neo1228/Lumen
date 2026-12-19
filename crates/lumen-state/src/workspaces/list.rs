//! The sidebar's workspace list: every worktree of the repositories the user works in, scanned off
//! the UI thread, grouped by repository, sorted, filtered by the sidebar search and remembered
//! (collapsed groups, sleeping and archived worktrees).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::worktree_scan::{self, Evidence, WorktreeEntry};
use serde::{Deserialize, Serialize};

use super::pr::WorkspacePr;
use super::prefs::{self, Prefs};
use crate::State;
use crate::agents::RunState;
use crate::status::StatusMessage;

/// How often the list rescans while the app is open.
const SCAN_INTERVAL: Duration = Duration::from_secs(30);
/// Most repositories and worktrees per repository one scan reads.
const MAX_REPOS: usize = 12;
const MAX_ITEMS_PER_REPO: usize = 40;
/// Most paths one scan starts from (the workspace, recents and project members).
const MAX_START_PATHS: usize = 24;

/// How the list groups its rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    /// One group per repository.
    #[default]
    Repo,
    /// One flat list.
    None,
}

impl GroupBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Repo => "Group by repository",
            Self::None => "Flat list",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Repo => Self::None,
            Self::None => Self::Repo,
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
}

impl SortBy {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Sort: recent",
            Self::Name => "Sort: name",
            Self::Status => "Sort: status",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Status,
            Self::Status => Self::Recent,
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

    fn next(self) -> Self {
        match self {
            Self::Active => Self::Sleeping,
            Self::Sleeping => Self::Archived,
            Self::Archived => Self::Active,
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
}

#[derive(Debug, Default)]
pub(crate) struct ListState {
    pub(crate) prefs: Prefs,
    pub(crate) repos: Vec<ScanRepo>,
    job: Option<Job<Vec<ScanRepo>>>,
    last: Option<Instant>,
    refresh: bool,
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

/// A worktree row as the sidebar draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// Subagents running in this worktree.
    pub agents: usize,
    /// The main chat is mid-turn in this worktree.
    pub busy: bool,
    /// Unix seconds of the newest commit.
    pub last_commit: Option<u64>,
    /// Open pull/merge request on this branch, when the forge cache knows one.
    pub pr: Option<WorkspacePr>,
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
        let headers = if self.group_by == GroupBy::Repo {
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

/// Height of a repository header, a worktree card and the "N more" row, in px (the view draws
/// exactly these; the sidebar plan budgets with them).
pub const WORKSPACE_GROUP_H: f32 = 28.0;
pub const WORKSPACE_ROW_H: f32 = 46.0;
pub const WORKSPACE_NOTE_H: f32 = 28.0;
/// Height of the section header.
pub const WORKSPACE_HEADER_H: f32 = 36.0;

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
    /// Rows the budget left out.
    pub hidden: usize,
    /// A row of view chips (Active / Sleeping / Archived) sits under the header.
    pub filter_row: bool,
    /// Whole section height: header, filter row, lines and the trailing note row.
    pub height: f32,
}

impl WorkspaceSection {
    /// Children the section adds to the sidebar column (header, lines and the note row).
    pub fn children(&self) -> usize {
        1 + usize::from(self.filter_row)
            + self.lines.len()
            + usize::from(self.hidden > 0 || self.view.total == 0)
    }
}

fn scan(paths: &[PathBuf]) -> Vec<ScanRepo> {
    let mut repos: Vec<ScanRepo> = Vec::new();
    for path in paths {
        if repos.len() >= MAX_REPOS {
            break;
        }
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        if !canonical.is_dir()
            || repos
                .iter()
                .any(|repo| repo.items.iter().any(|item| item.entry.path == canonical))
        {
            continue;
        }
        let Ok(entries) = worktree_scan::list(&canonical) else {
            continue;
        };
        let Some(first) = entries.first() else {
            continue;
        };
        let root = std::fs::canonicalize(&first.path).unwrap_or_else(|_| first.path.clone());
        if repos.iter().any(|repo| repo.root == root) {
            continue;
        }
        let base = worktree_scan::default_base(&root);
        let items = entries
            .into_iter()
            .filter(|entry| !entry.bare)
            .take(MAX_ITEMS_PER_REPO)
            .map(|mut entry| {
                entry.path = std::fs::canonicalize(&entry.path).unwrap_or(entry.path);
                let evidence = if entry.prunable || !entry.path.is_dir() {
                    Evidence::default()
                } else {
                    worktree_scan::evidence(&entry.path, &base)
                };
                ScanItem { entry, evidence }
            })
            .collect();
        repos.push(ScanRepo { root, base, items });
    }
    repos
}

fn dir_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

impl State {
    /// Ask for a rescan at the next tick (a workspace changed, was created or removed).
    pub(crate) fn request_workspace_scan(&mut self) {
        self.nav.list.refresh = true;
    }

    /// Paths a scan starts from: the workspace, recent workspaces, project members and the
    /// repositories already known.
    fn scan_start_paths(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.cwd.clone()];
        paths.extend(self.recent_workspaces.iter().map(PathBuf::from));
        for project in &self.projects.projects {
            paths.extend(
                project
                    .members
                    .iter()
                    .map(|member| PathBuf::from(&member.path)),
            );
        }
        paths.extend(self.nav.list.repos.iter().map(|repo| repo.root.clone()));
        let mut seen = std::collections::HashSet::new();
        paths.retain(|path| seen.insert(path.clone()));
        paths.truncate(MAX_START_PATHS);
        paths
    }

    pub(super) fn poll_workspace_list(&mut self) -> bool {
        let mut changed = false;
        if let Some(job) = self.nav.list.job.take() {
            match job.poll() {
                JobPoll::Pending => self.nav.list.job = Some(job),
                JobPoll::Done(repos) => {
                    self.nav.list.repos = repos;
                    changed = true;
                    self.nav_list_rescanned();
                }
                JobPoll::Lost => {}
            }
        }
        let due = self.nav.list.refresh
            || self
                .nav
                .list
                .last
                .is_none_or(|at| at.elapsed() >= SCAN_INTERVAL);
        if self.nav.live && self.nav.list.job.is_none() && due {
            let paths = self.scan_start_paths();
            self.nav.list.refresh = false;
            self.nav.list.last = Some(Instant::now());
            self.nav.list.job = Some(Job::spawn(move || scan(&paths)));
        }
        changed
    }

    /// A scan landed: put what depends on it (the cleanup candidates) in step.
    fn nav_list_rescanned(&mut self) {
        self.cleanup_refresh_candidates();
    }

    pub(super) fn workspace_list_pending(&self) -> bool {
        self.nav.list.scanning()
    }

    pub(crate) fn save_nav_prefs(&mut self) {
        if let Err(err) = prefs::save(&self.nav.dir, &self.nav.list.prefs) {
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
        self.nav
            .list
            .repos
            .iter()
            .flat_map(|repo| repo.items.iter())
            .map(|item| item.entry.path.as_path())
            .filter(|path| self.cwd.starts_with(path))
            .max_by_key(|path| path.as_os_str().len())
    }

    fn running_agents_in(&self, path: &Path) -> usize {
        self.agents
            .iter()
            .filter(|run| run.status == RunState::Running)
            .filter(|run| {
                self.agent_workspaces
                    .get(&run.id)
                    .is_some_and(|ws| ws == path)
            })
            .count()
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
        let is_active = active == Some(path);
        let name = self
            .nav
            .list
            .prefs
            .titles
            .get(&key)
            .filter(|title| !title.is_empty())
            .cloned()
            .unwrap_or_else(|| dir_name(path));
        let status = self
            .workspace_meta
            .get(&key)
            .map(|meta| meta.status.clone())
            .unwrap_or_default();
        WorkspaceRowView {
            main,
            active: is_active,
            sleeping: self.nav.list.prefs.sleeping.contains(&key),
            archived: self.nav.list.prefs.archived.contains(&key),
            locked: item.entry.locked || self.windows.owner_of(path).is_some(),
            missing: item.entry.prunable,
            dirty: item.evidence.dirty,
            ahead: item.evidence.ahead.unwrap_or(0),
            behind: item.evidence.behind.unwrap_or(0),
            status,
            agents: self.running_agents_in(path),
            busy: is_active && self.busy(),
            last_commit: item.evidence.last_commit,
            pr: self
                .nav
                .pr
                .badge_for(&repo.root, item.entry.branch.as_deref().unwrap_or("")),
            branch: item.entry.branch.clone().unwrap_or_default(),
            name,
            path: key,
        }
    }

    /// The list as drawn: filtered by view and search, sorted, grouped.
    pub fn workspace_list_view(&self) -> WorkspaceListView {
        let prefs = &self.nav.list.prefs;
        let query = self.search.trim().to_lowercase();
        let active = self.active_worktree();
        let mut sleeping = 0usize;
        let mut archived = 0usize;
        let mut groups: Vec<WorkspaceGroupView> = Vec::new();
        for repo in &self.nav.list.repos {
            let mut rows: Vec<WorkspaceRowView> = Vec::new();
            for item in &repo.items {
                let row = self.row_view(repo, item, active);
                if row.archived {
                    archived += 1;
                } else if row.sleeping {
                    sleeping += 1;
                }
                let shown = match prefs.view {
                    ViewFilter::Active => !row.archived && !row.sleeping,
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
            sort_rows(&mut rows, prefs.sort);
            if rows.is_empty() {
                continue;
            }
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
        groups.sort_by_key(|group| group.name.to_lowercase());
        if prefs.group_by == GroupBy::None {
            groups = flatten(groups, prefs.sort);
        }
        let total = groups.iter().map(|group| group.total).sum();
        WorkspaceListView {
            groups,
            group_by: prefs.group_by,
            sort: prefs.sort,
            view: prefs.view,
            sleeping,
            archived,
            total,
            scanning: self.nav.list.scanning(),
        }
    }

    /// Section height budget for a sidebar column of `height` px.
    fn workspace_budget(height: f32) -> f32 {
        if height < 720.0 {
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
        let budget = Self::workspace_budget(height);
        let grouped = view.group_by == GroupBy::Repo;
        let mut lines = Vec::new();
        let mut used = 0.0_f32;
        let mut hidden = 0usize;
        for (gi, group) in view.groups.iter().enumerate() {
            let header = if grouped { WORKSPACE_GROUP_H } else { 0.0 };
            // A header with no room for even its first row is left out with its rows.
            let first = if group.rows.is_empty() {
                0.0
            } else {
                WORKSPACE_ROW_H
            };
            if used + header + first > budget && !lines.is_empty() {
                hidden += group.total;
                continue;
            }
            if grouped {
                lines.push(WorkspaceLine::Group(gi));
                used += header;
            }
            for ri in 0..group.rows.len() {
                if used + WORKSPACE_ROW_H > budget && lines.len() > usize::from(grouped) {
                    hidden += 1;
                    continue;
                }
                lines.push(WorkspaceLine::Row(gi, ri));
                used += WORKSPACE_ROW_H;
            }
        }
        let note = hidden > 0 || view.total == 0;
        let filter_row = view.sleeping + view.archived > 0 || view.view != ViewFilter::Active;
        let mut section_height = WORKSPACE_HEADER_H
            + lines
                .iter()
                .map(|line| match line {
                    WorkspaceLine::Group(_) => WORKSPACE_GROUP_H,
                    WorkspaceLine::Row(..) => WORKSPACE_ROW_H,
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
        let root = self.cwd.clone();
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
                items: vec![
                    item(root.clone(), "main", 0, Some(0), Some(0), true, 3_600),
                    item(
                        sibling("feature-login"),
                        "wt/feature-login",
                        3,
                        Some(2),
                        Some(0),
                        false,
                        7_200,
                    ),
                    item(
                        sibling("fix-sidebar"),
                        "wt/fix-sidebar",
                        0,
                        Some(1),
                        Some(0),
                        false,
                        600,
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
                        864_000,
                    ),
                ],
            },
            ScanRepo {
                root: atlas.clone(),
                base: "main".to_owned(),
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
        self.nav.list.prefs.sleeping.insert(sleeping);
        let status_key = sibling("feature-login").to_string_lossy().into_owned();
        self.workspace_meta.entry(status_key).or_default().status = "in-progress".to_owned();
        let working = sibling("fix-sidebar");
        let running: Vec<u32> = self
            .agents
            .iter()
            .filter(|run| run.status == RunState::Running)
            .map(|run| run.id)
            .collect();
        for id in running {
            self.agent_workspaces.insert(id, working.clone());
        }
        self.nav.list.repos = repos;
        self.nav.pr.seed(
            &root,
            &[lumen_integrations::forge::PrStatus {
                number: 42,
                title: "Login redirect".into(),
                state: "OPEN".into(),
                url: "https://example.test/pull/42".into(),
                head_ref: "wt/feature-login".into(),
                base_ref: "main".into(),
                mergeable: "MERGEABLE".into(),
                checks: "passing".into(),
            }],
        );
    }

    /// True once any repository was found: the sidebar draws the section only then.
    pub fn has_workspace_list(&self) -> bool {
        self.nav
            .list
            .repos
            .iter()
            .any(|repo| !repo.items.is_empty())
    }

    /// Switch to the worktree at `path` and put it back among the awake ones.
    pub fn open_workspace_row(&mut self, path: &str) {
        let target = PathBuf::from(path);
        self.nav.list.prefs.sleeping.remove(path);
        self.set_workspace(&target);
        self.request_workspace_scan();
        self.save_nav_prefs();
    }

    pub fn toggle_workspace_group(&mut self, root: &str) {
        let collapsed = &mut self.nav.list.prefs.collapsed;
        if !collapsed.remove(root) {
            collapsed.insert(root.to_owned());
        }
        self.save_nav_prefs();
    }

    /// Fold every repository group, or unfold them all when they all are folded.
    pub fn toggle_all_workspace_groups(&mut self) {
        let roots: Vec<String> = self
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.to_string_lossy().into_owned())
            .collect();
        let all_folded = roots
            .iter()
            .all(|root| self.nav.list.prefs.collapsed.contains(root));
        if all_folded {
            self.nav.list.prefs.collapsed.clear();
        } else {
            self.nav.list.prefs.collapsed.extend(roots);
        }
        self.save_nav_prefs();
    }

    pub fn toggle_workspace_group_by(&mut self) {
        let prefs = &mut self.nav.list.prefs;
        prefs.group_by = prefs.group_by.other();
        self.save_nav_prefs();
    }

    pub fn cycle_workspace_sort(&mut self) {
        let prefs = &mut self.nav.list.prefs;
        prefs.sort = prefs.sort.next();
        self.save_nav_prefs();
    }

    pub fn cycle_workspace_view(&mut self) {
        let prefs = &mut self.nav.list.prefs;
        prefs.view = prefs.view.next();
        self.save_nav_prefs();
    }

    /// Show the Active, Sleeping or Archived worktrees.
    pub fn set_workspace_view(&mut self, view: ViewFilter) {
        self.nav.list.prefs.view = view;
        self.save_nav_prefs();
    }

    /// Why the worktree at `path` may not sleep or be archived, if it may not.
    fn refuse_hiding(&self, path: &str) -> Option<&'static str> {
        let target = Path::new(path);
        let is_main = self.nav.list.repos.iter().any(|repo| repo.root == target);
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
        if self.nav.list.prefs.sleeping.remove(path) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_awake"));
        } else if let Some(reason) = self.refuse_hiding(path) {
            self.status = StatusMessage::info(crate::i18n::tr(reason));
            return;
        } else {
            self.nav.list.prefs.archived.remove(path);
            self.nav.list.prefs.sleeping.insert(path.to_owned());
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_sleeping"));
        }
        self.save_nav_prefs();
    }

    /// Archive the worktree (only the Archived view lists it), or restore it.
    pub fn toggle_workspace_archive(&mut self, path: &str) {
        if self.nav.list.prefs.archived.remove(path) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_restored"));
        } else if let Some(reason) = self.refuse_hiding(path) {
            self.status = StatusMessage::info(crate::i18n::tr(reason));
            return;
        } else {
            self.nav.list.prefs.sleeping.remove(path);
            self.nav.list.prefs.archived.insert(path.to_owned());
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.workspace_archived"));
        }
        self.save_nav_prefs();
    }

    /// Forget sleep and archive marks of worktrees that no longer exist.
    pub(super) fn prune_nav_marks(&mut self) {
        let known: std::collections::HashSet<String> = self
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
        let prefs = &mut self.nav.list.prefs;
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

fn sort_rows(rows: &mut [WorkspaceRowView], sort: SortBy) {
    rows.sort_by(|a, b| {
        let by_name = a.name.to_lowercase().cmp(&b.name.to_lowercase());
        match sort {
            SortBy::Name => by_name,
            SortBy::Recent => b.last_commit.cmp(&a.last_commit).then(by_name),
            SortBy::Status => b
                .agents
                .cmp(&a.agents)
                .then(b.busy.cmp(&a.busy))
                .then((b.dirty > 0).cmp(&(a.dirty > 0)))
                .then(by_name),
        }
    });
}

/// One header-less group holding every row (the flat list).
fn flatten(groups: Vec<WorkspaceGroupView>, sort: SortBy) -> Vec<WorkspaceGroupView> {
    let total = groups.iter().map(|group| group.total).sum();
    let mut rows: Vec<WorkspaceRowView> = groups.into_iter().flat_map(|group| group.rows).collect();
    sort_rows(&mut rows, sort);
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
