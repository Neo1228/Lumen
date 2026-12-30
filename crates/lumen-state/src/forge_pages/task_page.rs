//! Tasks page interactions: tabs, the search box and Filters popover, opening an item and
//! starting a workspace from it.

use crate::forge_pages::ForgeUi;
use lumen_input::KeyInput;
use lumen_integrations::forge::{ForgeTask, TaskKind};

use super::model::{TaskKindFilter, TaskStateFilter};
use crate::State;
use crate::status::StatusMessage;
use crate::types::CenterTab;
use crate::workspaces::NavOverlay;
use lumen_integrations::forge::query::{QueryState, TaskQuery, preset_query};

/// Longest search text kept, in characters.
const MAX_QUERY_CHARS: usize = 200;

/// A short workspace name from a task: `id-title-words`, lowercase, dash separated.
pub(crate) fn workspace_seed(task: &ForgeTask) -> String {
    seed_name(&format!(
        "{} {}",
        task.id.trim_start_matches('#'),
        task.title
    ))
}

/// The first six words of `text`, lowercase and dash separated.
pub(crate) fn seed_name(text: &str) -> String {
    let words: String = text
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect();
    words
        .split_whitespace()
        .take(6)
        .collect::<Vec<_>>()
        .join("-")
}

impl State {
    /// Switch the page to the pull request or issue tab; the query returns to that tab's preset.
    pub fn set_tasks_tab(&mut self, kind: TaskKind) {
        let tasks = &mut self.forge.tasks;
        tasks.projects_tab = false;
        tasks.kind = match kind {
            TaskKind::PullRequest => TaskKindFilter::PullRequests,
            TaskKind::Issue => TaskKindFilter::Issues,
        };
        tasks.query = preset_query(kind).to_owned();
        tasks.query_draft = None;
        tasks.scroll = 0.0;
        tasks.page = 0;
        tasks.state = TaskStateFilter::Open;
        self.tasks_query_changed();
    }

    /// Show the Projects tab (GitHub Projects v2), loading accessible projects on first open.
    pub fn open_tasks_projects(&mut self) {
        let tasks = &mut self.forge.tasks;
        tasks.projects_tab = true;
        tasks.query_draft = None;
        tasks.filters_open = false;
        tasks.scope_open = false;
        tasks.start_menu = None;
        tasks.scroll = 0.0;
        self.ensure_projects_loaded();
    }

    /// Choose the source the page lists (GitHub, GitLab, Linear or Jira).
    pub fn set_tasks_provider(&mut self, source: super::model::TaskSourceFilter) {
        self.forge.set_tasks_provider(source)
    }

    /// Put the cursor in the search box.
    pub fn tasks_query_focus(&mut self) {
        self.forge.tasks_query_focus()
    }

    /// Apply the typed query.
    pub fn tasks_query_commit(&mut self) {
        if let Some(text) = self.forge.tasks.query_draft.take() {
            self.forge.tasks.query = text.trim().to_owned();
            self.forge.tasks.scroll = 0.0;
            self.forge.tasks.page = 0;
            self.tasks_query_changed();
        }
    }

    /// Empty the search box and return to the tab's preset.
    pub fn tasks_query_clear(&mut self) {
        let kind = self.forge.tasks.tab_kind();
        self.forge.tasks.query = preset_query(kind).to_owned();
        self.forge.tasks.query_draft = None;
        self.forge.tasks.scroll = 0.0;
        self.forge.tasks.page = 0;
        self.tasks_query_changed();
    }

    /// Replace the applied query (the Filters popover edits it as qualifiers).
    fn tasks_apply_query(&mut self, query: &TaskQuery) {
        self.forge.tasks.query = query.serialize();
        self.forge.tasks.query_draft = None;
        self.forge.tasks.scroll = 0.0;
        self.forge.tasks.page = 0;
        self.tasks_query_changed();
    }

    /// The query changed: keep the tab and state in step and reload when the fetch state moved.
    fn tasks_query_changed(&mut self) {
        self.forge.tasks.page = 0;
        let before = self.forge.tasks.state.api_state();
        let parsed = self.forge.tasks.parsed_query();
        if let Some(scope) = parsed.scope {
            self.forge.tasks.kind = match scope {
                TaskKind::PullRequest => TaskKindFilter::PullRequests,
                TaskKind::Issue => TaskKindFilter::Issues,
            };
        }
        if let Some(state) = parsed.state {
            self.forge.tasks.state = if state == QueryState::Open {
                TaskStateFilter::Open
            } else {
                TaskStateFilter::All
            };
        }
        if self.forge.tasks.loaded_once && self.forge.tasks.state.api_state() != before {
            self.refresh_forge_tasks();
        }
    }

    /// Open or close the Filters popover.
    pub fn toggle_tasks_filters(&mut self) {
        self.forge.toggle_tasks_filters()
    }

    /// Open or close the repository scope menu.
    pub fn toggle_tasks_scope(&mut self) {
        self.forge.toggle_tasks_scope()
    }

    pub fn close_tasks_scope(&mut self) {
        self.forge.close_tasks_scope()
    }

    /// Show rows from every known repository again.
    pub fn tasks_scope_all(&mut self) {
        self.forge.tasks.scope_open = false;
        if self.forge.tasks.repo_filter.is_some() {
            self.forge.tasks.repo_filter = None;
            self.forge.tasks.page = 0;
            self.refresh_forge_tasks();
        }
    }

    /// Include or exclude repository `path` from the scope.
    pub fn tasks_scope_toggle(&mut self, path: &str) {
        let all: Vec<String> = self
            .task_repos()
            .into_iter()
            .map(|repo| repo.path)
            .collect();
        let mut selected: Vec<String> = match &self.forge.tasks.repo_filter {
            None => all.clone(),
            Some(list) => list.clone(),
        };
        if let Some(at) = selected.iter().position(|known| known == path) {
            selected.remove(at);
        } else {
            selected.push(path.to_owned());
        }
        let ordered: Vec<String> = all
            .iter()
            .filter(|known| selected.iter().any(|path| path == *known))
            .cloned()
            .collect();
        self.forge.tasks.repo_filter = if ordered.len() == all.len() {
            None
        } else {
            Some(ordered)
        };
        self.forge.tasks.page = 0;
        self.refresh_forge_tasks();
    }

    /// Pagination: show page `page` of the visible list.
    pub fn tasks_goto_page(&mut self, page: usize) {
        self.forge.tasks_goto_page(page)
    }

    pub fn tasks_next_page(&mut self) {
        self.forge.tasks_next_page()
    }

    pub fn tasks_prev_page(&mut self) {
        self.forge.tasks_prev_page()
    }

    /// The header's external-link button: open the selected repository (or the project view).
    pub fn open_tasks_external(&mut self) {
        if self.forge.tasks.projects_tab {
            if let Some(table) = &self.forge.tasks.projects.table {
                let base = table.url.trim_end_matches('/').to_owned();
                let url = if table.view.number > 0 {
                    format!("{base}/views/{}", table.view.number)
                } else {
                    base
                };
                if !url.is_empty() {
                    crate::os::open_in_browser(&url);
                }
            }
            return;
        }
        let repos = self.task_selected_repos();
        if repos.len() == 1
            && !repos[0].web_url.is_empty()
            && !crate::os::open_in_browser(&repos[0].web_url)
        {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.task_has_no_link"));
        }
    }

    pub fn close_tasks_filters(&mut self) {
        self.forge.close_tasks_filters()
    }

    /// Toggle an `author`, `assignee`, `label` or `review-requested` qualifier.
    pub fn tasks_filter_toggle(&mut self, key: &str, value: &str) {
        let mut query = self.forge.tasks.parsed_query();
        query.toggle(key, value);
        self.tasks_apply_query(&query);
    }

    /// Set the state qualifier (`None` removes it).
    pub fn tasks_filter_state(&mut self, state: Option<QueryState>) {
        let mut query = self.forge.tasks.parsed_query();
        query.state = state;
        self.tasks_apply_query(&query);
    }

    /// Set the draft qualifier (`None` removes it).
    pub fn tasks_filter_draft(&mut self, draft: Option<bool>) {
        let mut query = self.forge.tasks.parsed_query();
        query.draft = draft;
        self.tasks_apply_query(&query);
    }

    /// Typing in the search box. True when the key was ours.
    pub(crate) fn tasks_key(&mut self, key: &KeyInput) -> bool {
        if self.center_tab() != CenterTab::Tasks {
            return false;
        }
        if self.forge.tasks.projects_tab && self.projects_key(key) {
            return true;
        }
        if self.forge.tasks.projects_tab {
            return false;
        }
        if self.forge.tasks.query_draft.is_none() {
            if matches!(key, KeyInput::Escape) && self.forge.tasks.filters_open {
                self.forge.tasks.filters_open = false;
                return true;
            }
            if matches!(key, KeyInput::Escape) && self.forge.tasks.scope_open {
                self.forge.tasks.scope_open = false;
                return true;
            }
            return false;
        }
        match key {
            KeyInput::Text(text) => {
                let clean: String = text.chars().filter(|ch| !ch.is_control()).collect();
                if let Some(draft) = self.forge.tasks.query_draft.as_mut()
                    && draft.chars().count() + clean.chars().count() <= MAX_QUERY_CHARS
                {
                    draft.push_str(&clean);
                }
                true
            }
            KeyInput::Backspace => {
                if let Some(draft) = self.forge.tasks.query_draft.as_mut() {
                    draft.pop();
                }
                true
            }
            KeyInput::Enter | KeyInput::Newline => {
                self.tasks_query_commit();
                true
            }
            KeyInput::Escape => {
                self.forge.tasks_query_cancel();
                true
            }
            _ => false,
        }
    }

    /// The New button: back to the chat with `/forge create-issue ` ready to complete.
    pub fn begin_new_issue(&mut self) {
        self.close_page();
        self.composer.draft = "/forge create-issue ".to_owned();
        self.composer.caret_to_end();
        self.focus_composer();
        self.set_focus(crate::types::FocusArea::Chat);
        self.status = StatusMessage::info(lumen_i18n::tr("state.msg.task_new_issue_hint"));
    }

    /// Open the More menu of row `index`, or close it when it is the open one.
    pub fn forge_tasks_toggle_menu(&mut self, index: usize) {
        self.forge.forge_tasks_toggle_menu(index)
    }

    pub fn forge_tasks_close_menu(&mut self) {
        self.forge.forge_tasks_close_menu()
    }

    /// Open a task's link in the system browser.
    pub fn open_task_in_browser(&mut self, index: usize) {
        let Some(task) = self.forge.task_at(index) else {
            return;
        };
        if task.url.is_empty() {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.task_has_no_link"));
            return;
        }
        if !crate::os::open_in_browser(&task.url) {
            self.status = StatusMessage::info(lumen_i18n::tr("state.msg.task_has_no_link"));
        }
    }

    /// Copy a task's link.
    pub fn copy_task_link(&mut self, index: usize) {
        if let Some(task) = self.forge.task_at(index)
            && !task.url.is_empty()
        {
            self.copy_text(&task.url, "link");
        }
    }

    /// Start a workspace from a task: the new-workspace dialog opens with the issue or pull
    /// request linked (GitHub, GitLab), or with the task named and quoted as the first prompt
    /// (Linear, Jira).
    pub fn start_workspace_from_task(&mut self, index: usize) {
        let Some(task) = self.forge.task_at(index) else {
            return;
        };
        self.forge.tasks.start_menu = None;
        self.open_new_workspace();
        if self.ws.nav.overlay != NavOverlay::NewWorkspace {
            return;
        }
        match task.source.as_str() {
            "github" | "gitlab" => {
                let selector = if task.url.is_empty() {
                    task.number
                        .map(|n| n.to_string())
                        .unwrap_or(task.id.clone())
                } else {
                    task.url.clone()
                };
                self.ws.nav.create.link.set_text(&selector);
                self.new_workspace_lookup_link();
            }
            _ => {
                let seed = workspace_seed(&task);
                let prompt = if task.url.is_empty() {
                    format!("{} {}", task.id, task.title)
                } else {
                    format!("{} {}\n{}", task.id, task.title, task.url)
                };
                self.seed_tracker_workspace(&task.source, &task.id, &seed, &task.url, prompt, true);
            }
        }
    }

    /// Open the task a Jump palette row pointed at, matching its stored URL or id back to the
    /// visible list so the chosen pull request or issue is selected rather than the bare page.
    pub fn open_jump_task(&mut self, selector: &str) {
        let index = self.forge.tasks.visible_tasks().iter().position(|task| {
            !selector.is_empty()
                && (task.url == selector
                    || task.id == selector
                    || task
                        .number
                        .is_some_and(|number| number.to_string() == selector))
        });
        self.open_tasks();
        if let Some(index) = index {
            self.open_forge_task(index);
        } else if selector.starts_with("http://") || selector.starts_with("https://") {
            let _ = crate::os::open_in_browser(selector);
        }
    }

    /// Open a task: pull requests and issues share the detail page; the page loads the right one.
    pub fn open_forge_task(&mut self, index: usize) {
        let Some(task) = self.forge.task_at(index) else {
            return;
        };
        let selector = task
            .number
            .map(|n| n.to_string())
            .unwrap_or_else(|| task.id.clone());
        if matches!(task.source.as_str(), "linear" | "jira") {
            self.open_tracker_issue(&task.source, &selector);
            return;
        }
        match task.kind {
            TaskKind::PullRequest => self.open_forge_pr(&selector),
            TaskKind::Issue => self.open_forge_issue(&selector),
        }
    }
}

pub(crate) use lumen_common::civil::parse_iso8601;

impl State {
    /// The Updated column of a task: "3 hours ago" from its timestamp (empty when unknown).
    pub fn task_updated_label(&self, task: &ForgeTask) -> String {
        let Some(then) = parse_iso8601(&task.updated_at) else {
            return String::new();
        };
        lumen_i18n::relative_time(self.lang(), then, self.forge.tasks.now() as i64)
    }
}

impl ForgeUi {
    /// The state word the next fetch asks the forge for: `all` when the query names a finished
    /// state (or any), else the page's own Open/All setting.
    pub(crate) fn tasks_fetch_state(&self) -> &'static str {
        match self.tasks.parsed_query().state {
            Some(QueryState::Closed | QueryState::Merged | QueryState::Any) => "all",
            Some(QueryState::Open) => "open",
            None => self.tasks.state.api_state(),
        }
    }

    /// Choose the source the page lists (GitHub, GitLab, Linear or Jira).
    pub(crate) fn set_tasks_provider(&mut self, source: super::model::TaskSourceFilter) {
        let tasks = &mut self.tasks;
        tasks.source = source;
        tasks.scroll = 0.0;
        tasks.page = 0;
        if tasks.projects_tab && !matches!(source, super::model::TaskSourceFilter::GitHub) {
            tasks.projects_tab = false;
        }
        // Linear and Jira hold issues only.
        if matches!(
            source,
            super::model::TaskSourceFilter::Linear | super::model::TaskSourceFilter::Jira
        ) && tasks.tab_kind() == TaskKind::PullRequest
        {
            tasks.kind = TaskKindFilter::Issues;
            tasks.query = preset_query(TaskKind::Issue).to_owned();
        }
    }

    /// Put the cursor in the search box.
    pub(crate) fn tasks_query_focus(&mut self) {
        let text = if self.tasks.query.trim().is_empty() {
            self.tasks.parsed_query().serialize()
        } else {
            self.tasks.query.clone()
        };
        self.tasks.query_draft = Some(text);
        self.tasks.filters_open = false;
        self.tasks.scope_open = false;
    }

    /// Leave the search box without applying.
    pub(crate) fn tasks_query_cancel(&mut self) {
        self.tasks.query_draft = None;
    }

    /// Open or close the Filters popover.
    pub(crate) fn toggle_tasks_filters(&mut self) {
        self.tasks.filters_open = !self.tasks.filters_open;
        self.tasks.query_draft = None;
        self.tasks.scope_open = false;
    }

    /// Open or close the repository scope menu.
    pub(crate) fn toggle_tasks_scope(&mut self) {
        self.tasks.scope_open = !self.tasks.scope_open;
        self.tasks.filters_open = false;
        self.tasks.query_draft = None;
    }

    pub(crate) fn close_tasks_scope(&mut self) {
        self.tasks.scope_open = false;
    }

    /// Pagination: show page `page` of the visible list.
    pub(crate) fn tasks_goto_page(&mut self, page: usize) {
        let pages = self.tasks.page_count();
        let next = page.min(pages.saturating_sub(1));
        if next != self.tasks.page {
            self.tasks.page = next;
            self.tasks.scroll = 0.0;
        }
    }

    pub(crate) fn tasks_next_page(&mut self) {
        self.tasks_goto_page(self.tasks.page + 1);
    }

    pub(crate) fn tasks_prev_page(&mut self) {
        self.tasks_goto_page(self.tasks.page.saturating_sub(1));
    }

    pub(crate) fn close_tasks_filters(&mut self) {
        self.tasks.filters_open = false;
    }

    /// Open the More menu of row `index`, or close it when it is the open one.
    pub(crate) fn forge_tasks_toggle_menu(&mut self, index: usize) {
        let tasks = &mut self.tasks;
        tasks.start_menu = if tasks.start_menu == Some(index) {
            None
        } else {
            Some(index)
        };
        tasks.filters_open = false;
    }

    pub(crate) fn forge_tasks_close_menu(&mut self) {
        self.tasks.start_menu = None;
    }

    /// The visible row at `index`.
    fn task_at(&self, index: usize) -> Option<ForgeTask> {
        self.tasks.visible_tasks().into_iter().nth(index)
    }
}
