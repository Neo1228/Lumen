//! Forge page state: task filters, tasks page, pull-request page and checks panel.

use std::collections::BTreeSet;

use lumen_integrations::forge::{
    CheckItem, ForgeCaps, ForgeTask, MergeMethod, PrDetail, PrFile, ProjectRow, ProjectSummary,
    ProjectTable, ProjectViewSummary, Reaction, ReviewThread, TaskKind, TrackerMove,
};

use crate::git::{DiffLayout, DiffView};

use super::edit::{AiPrPending, PrEditor, ReactSpot};
use super::query::{QueryState, TaskQuery, parse_task_query};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskSourceFilter {
    All,
    #[default]
    GitHub,
    GitLab,
    Linear,
    Jira,
}

impl TaskSourceFilter {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::GitHub,
        Self::GitLab,
        Self::Linear,
        Self::Jira,
    ];

    /// The providers the page's source switch shows, in order.
    pub const PROVIDERS: [Self; 4] = [Self::GitHub, Self::GitLab, Self::Linear, Self::Jira];

    /// The row `source` word this filter lets through (`None` for all).
    pub fn id(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::GitHub => Some("github"),
            Self::GitLab => Some("gitlab"),
            Self::Linear => Some("linear"),
            Self::Jira => Some("jira"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::GitHub => "GitHub",
            Self::GitLab => "GitLab",
            Self::Linear => "Linear",
            Self::Jira => "Jira",
        }
    }

    pub(super) fn next(self) -> Self {
        let index = Self::ALL.iter().position(|item| *item == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    pub(super) fn matches(self, source: &str) -> bool {
        match self {
            Self::All => true,
            Self::GitHub => source.eq_ignore_ascii_case("github"),
            Self::GitLab => source.eq_ignore_ascii_case("gitlab"),
            Self::Linear => source.eq_ignore_ascii_case("linear"),
            Self::Jira => source.eq_ignore_ascii_case("jira"),
        }
    }
}

/// Issues only, pull requests only, or both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskKindFilter {
    #[default]
    All,
    Issues,
    PullRequests,
}

impl TaskKindFilter {
    pub const ALL: [Self; 3] = [Self::All, Self::Issues, Self::PullRequests];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All types",
            Self::Issues => "Issues",
            Self::PullRequests => "PRs",
        }
    }

    pub(super) fn next(self) -> Self {
        let index = Self::ALL.iter().position(|item| *item == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
}

/// Fetch open items only, or every state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskStateFilter {
    #[default]
    Open,
    All,
}

impl TaskStateFilter {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::All => "All states",
        }
    }

    pub(super) fn next(self) -> Self {
        match self {
            Self::Open => Self::All,
            Self::All => Self::Open,
        }
    }

    pub(super) fn api_state(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::All => "all",
        }
    }
}

/// A repository the Tasks page can read: canonical path, display label and web URL.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskRepo {
    pub path: String,
    pub label: String,
    pub web_url: String,
}

/// Loaded rows and error for one task source.
#[derive(Clone, Debug, Default)]
pub struct TaskSourceState {
    pub items: Vec<ForgeTask>,
    pub error: Option<String>,
    pub loading: bool,
    /// Per-repository failures during a multi-repo fetch: (repository label, error).
    pub failed_repos: Vec<(String, String)>,
}

/// Which text field of the Projects pane owns the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectInputFocus {
    #[default]
    None,
    PickerSearch,
    Paste,
    Cell,
    Filter,
}

/// A project table cell being edited: `draft` is present for text/number/date fields; select and
/// iteration cells show their option list instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectCellEdit {
    pub item_id: String,
    pub field_id: String,
    pub draft: Option<String>,
}

/// GitHub Projects v2 pane state.
#[derive(Clone, Debug)]
pub struct ProjectsPage {
    pub loaded_once: bool,
    pub loading_list: bool,
    pub list_error: Option<String>,
    pub list: Vec<ProjectSummary>,
    pub picker_open: bool,
    pub picker_query: String,
    pub paste_input: String,
    pub paste_error: Option<String>,
    pub resolving: bool,
    pub active: Option<ProjectSummary>,
    pub views: Vec<ProjectViewSummary>,
    pub active_view: Option<String>,
    pub table_loading: bool,
    pub table_error: Option<String>,
    pub table: Option<ProjectTable>,
    pub edit: Option<ProjectCellEdit>,
    pub input_focus: ProjectInputFocus,
    pub pending_mutation: bool,
    pub mutation_error: Option<String>,
    /// Local filter over the loaded rows (title / number / repository).
    pub search: String,
    pub list_generation: u64,
    pub table_generation: u64,
}

impl Default for ProjectsPage {
    fn default() -> Self {
        Self {
            loaded_once: false,
            loading_list: false,
            list_error: None,
            list: Vec::new(),
            picker_open: false,
            picker_query: String::new(),
            paste_input: String::new(),
            paste_error: None,
            resolving: false,
            active: None,
            views: Vec::new(),
            active_view: None,
            table_loading: false,
            table_error: None,
            table: None,
            edit: None,
            input_focus: ProjectInputFocus::None,
            pending_mutation: false,
            mutation_error: None,
            search: String::new(),
            list_generation: 0,
            table_generation: 0,
        }
    }
}

impl ProjectsPage {
    /// Rows of the active table passing the local filter.
    pub fn visible_rows(&self) -> Vec<ProjectRow> {
        let Some(table) = &self.table else {
            return Vec::new();
        };
        let query = self.search.trim().to_lowercase();
        if query.is_empty() {
            return table.rows.clone();
        }
        table
            .rows
            .iter()
            .filter(|row| {
                row.title.to_lowercase().contains(&query)
                    || row.repository.to_lowercase().contains(&query)
                    || row.number.is_some_and(|n| n.to_string().contains(&query))
            })
            .cloned()
            .collect()
    }

    pub fn active_view_summary(&self) -> Option<&ProjectViewSummary> {
        let id = self.active_view.as_deref()?;
        self.views.iter().find(|view| view.id == id)
    }
}

/// Tasks page state.
#[derive(Clone, Debug, Default)]
pub struct TasksPage {
    pub github: TaskSourceState,
    pub gitlab: TaskSourceState,
    pub linear: TaskSourceState,
    pub jira: TaskSourceState,
    pub source: TaskSourceFilter,
    pub kind: TaskKindFilter,
    pub state: TaskStateFilter,
    /// The applied search query (`is:pr is:open author:mira`).
    pub query: String,
    /// The text being typed in the search box, while it has focus.
    pub query_draft: Option<String>,
    /// The Filters popover is open.
    pub filters_open: bool,
    /// Rows the user opened a start menu for (index into the visible list).
    pub start_menu: Option<usize>,
    pub loaded_once: bool,
    pub loading: bool,
    /// The Projects tab is showing instead of the PR/Issue list.
    pub projects_tab: bool,
    /// GitHub Projects v2 pane state.
    pub projects: ProjectsPage,
    /// Repositories the list is limited to (`None`: every known repository). Paths are canonical
    /// strings; changing the selection reloads the rows.
    pub repo_filter: Option<Vec<String>>,
    /// The repository scope menu is open.
    pub scope_open: bool,
    /// Login of the authenticated GitHub viewer, resolving `@me` query qualifiers.
    pub viewer_login: Option<String>,
    /// Zero-based page of the visible list.
    pub page: usize,
    /// Number of repositories the last refresh probed.
    pub repo_total: usize,
    /// Scenes pin the clock the Updated column reads against.
    pub(crate) clock: Option<u64>,
    pub(crate) scroll: f32,
    pub(super) generation: u64,
    pub(super) pending: usize,
}

impl TasksPage {
    /// Rows shown per page of the Tasks list.
    pub const PAGE_SIZE: usize = 30;

    /// Current vertical scroll offset in pixels.
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    /// Unix seconds the Updated column counts from.
    pub fn now(&self) -> u64 {
        self.clock.unwrap_or_else(lumen_core::timeutil::now_secs)
    }

    pub(super) fn source_state(&self, source: &str) -> &TaskSourceState {
        match source {
            "github" => &self.github,
            "gitlab" => &self.gitlab,
            "linear" => &self.linear,
            _ => &self.jira,
        }
    }

    pub(super) fn source_state_mut(&mut self, source: &str) -> &mut TaskSourceState {
        match source {
            "github" => &mut self.github,
            "gitlab" => &mut self.gitlab,
            "linear" => &mut self.linear,
            _ => &mut self.jira,
        }
    }

    /// The parsed applied query. An empty query reads from the kind and state filters, so the
    /// settings defaults and the slash commands keep working before the box is used.
    pub fn parsed_query(&self) -> TaskQuery {
        if !self.query.trim().is_empty() {
            return parse_task_query(&self.query);
        }
        TaskQuery {
            scope: match self.kind {
                TaskKindFilter::All => None,
                TaskKindFilter::Issues => Some(TaskKind::Issue),
                TaskKindFilter::PullRequests => Some(TaskKind::PullRequest),
            },
            state: Some(match self.state {
                TaskStateFilter::Open => QueryState::Open,
                TaskStateFilter::All => QueryState::Any,
            }),
            ..TaskQuery::default()
        }
    }

    /// The tab the page shows: pull requests unless the query or the kind asks for issues.
    pub fn tab_kind(&self) -> TaskKind {
        self.parsed_query().scope.unwrap_or(match self.kind {
            TaskKindFilter::Issues => TaskKind::Issue,
            _ => TaskKind::PullRequest,
        })
    }

    /// Items passing the source filter and the applied query. Newest updated first; ties keep
    /// source order.
    pub fn visible_tasks(&self) -> Vec<ForgeTask> {
        let query = self.parsed_query();
        let default_open = self.state == TaskStateFilter::Open;
        let viewer = self.viewer_login.as_deref();
        let mut out = Vec::new();
        for source in ["github", "gitlab", "linear", "jira"] {
            let state = self.source_state(source);
            for item in &state.items {
                if !self.source.matches(&item.source)
                    || !query.matches_with_viewer(item, default_open, viewer)
                {
                    continue;
                }
                out.push(item.clone());
            }
        }
        out.sort_by(|a, b| {
            let left = super::task_page::parse_iso8601(&a.updated_at).unwrap_or(0);
            let right = super::task_page::parse_iso8601(&b.updated_at).unwrap_or(0);
            right.cmp(&left)
        });
        out
    }

    /// Number of pages the visible list fills (at least one).
    pub fn page_count(&self) -> usize {
        let len = self.visible_tasks().len();
        len.div_ceil(Self::PAGE_SIZE).max(1)
    }

    /// Start (inclusive) and end (exclusive) row indices of the current page.
    pub fn page_bounds(&self, total: usize) -> (usize, usize) {
        let pages = total.div_ceil(Self::PAGE_SIZE).max(1);
        let page = self.page.min(pages - 1);
        let start = page * Self::PAGE_SIZE;
        let end = (start + Self::PAGE_SIZE).min(total);
        (start, end)
    }

    /// Failed/attempted repository counts for the amber partial-failure row.
    pub fn failure_summary(&self) -> Option<(usize, usize)> {
        let mut labels: Vec<String> = Vec::new();
        let mut global_failed = 0usize;
        for id in ["github", "gitlab"] {
            if !self.source.matches(id) {
                continue;
            }
            let state = self.source_state(id);
            for (label, _) in &state.failed_repos {
                if !labels.contains(label) {
                    labels.push(label.clone());
                }
            }
            if state.failed_repos.is_empty() && state.error.is_some() && self.repo_total > 0 {
                global_failed = global_failed.max(self.repo_total);
            }
        }
        let count = labels.len().max(global_failed);
        if count == 0 {
            None
        } else {
            let total = self.repo_total.max(count);
            Some((count.min(total), total))
        }
    }

    /// Every loaded row of the active source and tab, before the query: the pool the Filters
    /// popover draws its author, assignee and label choices from.
    pub fn pool(&self) -> Vec<ForgeTask> {
        let kind = self.tab_kind();
        let mut out = Vec::new();
        for source in ["github", "gitlab", "linear", "jira"] {
            for item in &self.source_state(source).items {
                if self.source.matches(&item.source) && item.kind == kind {
                    out.push(item.clone());
                }
            }
        }
        out
    }

    /// `(source name, detail)` of each failed source the page is showing.
    pub fn source_errors(&self) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        for (name, id, state) in [
            ("GitHub", "github", &self.github),
            ("GitLab", "gitlab", &self.gitlab),
            ("Linear", "linear", &self.linear),
            ("Jira", "jira", &self.jira),
        ] {
            if let Some(error) = &state.error
                && self.source.matches(id)
            {
                out.push((name, error.clone()));
            }
        }
        out
    }

    /// Per-source failure lines for the banner, `source: detail`.
    pub fn errors(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (name, state) in [
            ("GitHub", &self.github),
            ("GitLab", &self.gitlab),
            ("Linear", &self.linear),
            ("Jira", &self.jira),
        ] {
            if let Some(error) = &state.error {
                out.push(format!("{name}: {error}"));
            }
        }
        out
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }
}

/// The tab of the PR/MR page: the description with its comments, or the checks list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrTab {
    #[default]
    Conversation,
    Files,
    Checks,
}

/// Where a lazily loaded part of the page is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum PrLoad {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

/// The diff of one file, laid out by the diff viewer's model. Cloning lays it out again from its
/// patch, so the page state stays `Clone`.
#[derive(Debug)]
pub struct PrDiff(pub DiffView);

impl Clone for PrDiff {
    fn clone(&self) -> Self {
        Self(DiffView::from_patch(
            &self.0.path,
            self.0.old_path.as_deref(),
            self.0.source.clone(),
            self.0.layout,
            self.0.raw_patch().to_owned(),
        ))
    }
}

/// One file row of the Files tab.
#[derive(Clone, Debug)]
pub struct PrFileView {
    pub file: PrFile,
    /// Built when the file is first expanded.
    pub diff: Option<PrDiff>,
    pub expanded: bool,
}

/// The Files tab.
#[derive(Clone, Debug, Default)]
pub struct PrFilesState {
    pub load: PrLoad,
    pub files: Vec<PrFileView>,
    /// Paths the viewer marked viewed (kept per request across sessions).
    pub viewed: BTreeSet<String>,
    pub layout: DiffLayout,
    /// Key of the request in the viewed store (`host/owner/repo#number`).
    pub key: String,
    /// File tree filter query.
    pub query: String,
    /// The filter input has keyboard focus.
    pub filter_focus: bool,
    /// The file tree panel is hidden.
    pub tree_collapsed: bool,
    /// Collapsed directories of the file tree (`"src/panel"`).
    pub collapsed_dirs: BTreeSet<String>,
}

impl PrFilesState {
    pub fn totals(&self) -> (u32, u32) {
        self.files.iter().fold((0, 0), |(a, d), f| {
            (a + f.file.additions, d + f.file.deletions)
        })
    }
}

/// What a typed reply or comment is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrDraftTarget {
    /// A reply in the review thread with this id.
    Thread(String),
    /// A comment on a whole file.
    File(String),
}

/// A reply or file comment being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrDraft {
    pub target: PrDraftTarget,
    pub text: String,
}

/// PR/MR page state.
#[derive(Clone, Debug)]
pub struct PrPage {
    pub tab: PrTab,
    /// Pull request or issue: the page shows description and comments for both, merge and checks
    /// for pull requests only.
    pub kind: TaskKind,
    pub selector: String,
    /// `linear` or `jira` when the page shows a tracker issue; empty for the code host.
    pub source: String,
    /// Workflow statuses a tracker issue can move to.
    pub moves: Vec<TrackerMove>,
    pub detail: Option<PrDetail>,
    /// What the host of `detail` can do; unset until a page load answers.
    pub caps: Option<ForgeCaps>,
    pub checks: Vec<CheckItem>,
    pub checks_error: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub confirm_merge: bool,
    pub merge_method: MergeMethod,
    pub action: Option<String>,
    pub action_error: Option<String>,
    pub files: PrFilesState,
    pub threads: Vec<ReviewThread>,
    pub threads_load: PrLoad,
    /// Thread ids opened or closed against their default (resolved threads start collapsed).
    pub thread_toggled: BTreeSet<String>,
    pub draft: Option<PrDraft>,
    /// The open editor of the description, labels, assignees or reviewers.
    pub editor: Option<PrEditor>,
    /// Where the reaction picker is open.
    pub react_picker: Option<ReactSpot>,
    /// Reactions of the description (the comments carry their own).
    pub body_reactions: Vec<Reaction>,
    /// The last reactions read from the host, by web address.
    pub(crate) reactions: Vec<(String, Vec<Reaction>)>,
    /// Whether `reactions` holds a read of the open page (so an empty list means none).
    pub(crate) reactions_loaded: bool,
    /// The agent turn drafting a title and description.
    pub(crate) ai: Option<AiPrPending>,
    pub(crate) scroll: f32,
    pub(super) generation: u64,
}

impl Default for PrPage {
    fn default() -> Self {
        Self {
            tab: PrTab::Conversation,
            kind: TaskKind::PullRequest,
            selector: String::new(),
            source: String::new(),
            moves: Vec::new(),
            detail: None,
            caps: None,
            checks: Vec::new(),
            checks_error: None,
            loading: false,
            error: None,
            confirm_merge: false,
            merge_method: MergeMethod::Merge,
            action: None,
            action_error: None,
            files: PrFilesState::default(),
            threads: Vec::new(),
            threads_load: PrLoad::Idle,
            thread_toggled: BTreeSet::new(),
            draft: None,
            editor: None,
            react_picker: None,
            body_reactions: Vec::new(),
            reactions: Vec::new(),
            reactions_loaded: false,
            ai: None,
            scroll: 0.0,
            generation: 0,
        }
    }
}

impl PrPage {
    /// Current vertical scroll offset in pixels.
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    pub fn is_busy(&self) -> bool {
        self.action.is_some()
    }

    pub fn title(&self) -> String {
        let word = if self.kind == TaskKind::Issue {
            "Issue"
        } else {
            "PR"
        };
        if let Some(detail) = &self.detail {
            format!("{word} #{}", detail.pr.number)
        } else if !self.selector.is_empty() {
            format!("{word} {}", self.selector)
        } else if self.kind == TaskKind::Issue {
            "Issue".to_owned()
        } else {
            "Pull request".to_owned()
        }
    }
}

/// Right-sidebar checks panel state.
#[derive(Clone, Debug, Default)]
pub struct ChecksPanel {
    pub open: bool,
    pub selector: String,
    pub items: Vec<CheckItem>,
    pub loading: bool,
    pub error: Option<String>,
    pub(super) generation: u64,
    /// Whether the host serves the CI log behind a check.
    pub can_log: bool,
    /// The log shown in place of the list.
    pub log: Option<CheckLog>,
    pub(super) log_generation: u64,
}

/// Tail of the CI log behind one check.
#[derive(Clone, Debug, Default)]
pub struct CheckLog {
    pub name: String,
    pub url: String,
    pub loading: bool,
    pub lines: Vec<String>,
    pub error: Option<String>,
    /// Lines scrolled up from the end.
    pub back: usize,
}

/// All forge page state owned by [`State`].
#[derive(Clone, Debug, Default)]
pub(crate) struct ForgeUi {
    pub tasks: TasksPage,
    pub pr: PrPage,
    pub checks: ChecksPanel,
}
