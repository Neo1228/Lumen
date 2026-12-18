//! Forge page state: task filters, tasks page, pull-request page and checks panel.

use lumen_integrations::forge::{CheckItem, ForgeTask, MergeMethod, PrDetail, TaskKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TaskSourceFilter {
    #[default]
    All,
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

    pub(super) fn matches(self, kind: TaskKind) -> bool {
        match self {
            Self::All => true,
            Self::Issues => kind == TaskKind::Issue,
            Self::PullRequests => kind == TaskKind::PullRequest,
        }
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

/// Loaded rows and error for one task source.
#[derive(Clone, Debug, Default)]
pub struct TaskSourceState {
    pub items: Vec<ForgeTask>,
    pub error: Option<String>,
    pub loading: bool,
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
    pub loaded_once: bool,
    pub loading: bool,
    pub(crate) scroll: f32,
    pub(super) generation: u64,
    pub(super) pending: usize,
}

impl TasksPage {
    /// Current vertical scroll offset in pixels.
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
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

    /// Items passing the source, kind and state filters, in source order.
    pub fn visible_tasks(&self) -> Vec<ForgeTask> {
        let mut out = Vec::new();
        for source in ["github", "gitlab", "linear", "jira"] {
            let state = self.source_state(source);
            for item in &state.items {
                if !self.source.matches(&item.source) || !self.kind.matches(item.kind) {
                    continue;
                }
                if self.state == TaskStateFilter::Open && !is_open_state(&item.state) {
                    continue;
                }
                out.push(item.clone());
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

/// State that is not open in Linear/Jira/GitHub should still show in the Open view when a
/// workflow names it oddly; only clearly finished states are hidden client-side.
fn is_open_state(state: &str) -> bool {
    !matches!(
        state.trim().to_ascii_lowercase().as_str(),
        "closed" | "merged" | "done" | "completed" | "canceled" | "cancelled" | "resolved"
    )
}

/// PR/MR page state.
#[derive(Clone, Debug)]
pub struct PrPage {
    pub selector: String,
    pub detail: Option<PrDetail>,
    pub checks: Vec<CheckItem>,
    pub checks_error: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    pub confirm_merge: bool,
    pub merge_method: MergeMethod,
    pub action: Option<String>,
    pub action_error: Option<String>,
    pub(crate) scroll: f32,
    pub(super) generation: u64,
}

impl Default for PrPage {
    fn default() -> Self {
        Self {
            selector: String::new(),
            detail: None,
            checks: Vec::new(),
            checks_error: None,
            loading: false,
            error: None,
            confirm_merge: false,
            merge_method: MergeMethod::Merge,
            action: None,
            action_error: None,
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
        if let Some(detail) = &self.detail {
            format!("PR #{}", detail.pr.number)
        } else if !self.selector.is_empty() {
            format!("PR {}", self.selector)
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
}

/// All forge page state owned by [`State`].
#[derive(Clone, Debug, Default)]
pub(crate) struct ForgeUi {
    pub tasks: TasksPage,
    pub pr: PrPage,
    pub checks: ChecksPanel,
}
