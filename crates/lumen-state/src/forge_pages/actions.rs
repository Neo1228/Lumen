//! Forge page actions: opening pages, loading tasks and PRs, merge/comment and checks.

use lumen_core::tabs::TabKind;
#[cfg(any(test, feature = "test-support"))]
use lumen_integrations::forge::ForgeTask;
use lumen_integrations::forge::{
    CheckItem, ForgeCaps, MergeMethod, PrDetail, TaskKind, TrackerIssue, forge_for_cwd, is_tracker,
    tracker_comment, tracker_issue, tracker_move,
};

use super::model::{
    ChecksPanel, PrPage, TaskKindFilter, TaskSourceFilter, TaskStateFilter, TasksPage,
};
use super::tasks::fetch_tasks;
use crate::State;
use crate::status::StatusMessage;
use crate::types::{CenterTab, PickerKind};
use crate::workspaces::NavOverlay;

/// Detail, checks and host capabilities of one page load.
type PrPageRead = (PrDetail, Result<Vec<CheckItem>, String>, ForgeCaps);

impl State {
    pub fn forge_tasks(&self) -> &TasksPage {
        &self.forge.tasks
    }

    pub fn forge_pr(&self) -> &PrPage {
        &self.forge.pr
    }

    pub fn forge_checks(&self) -> &ChecksPanel {
        &self.forge.checks
    }

    pub(crate) fn open_forge_page(&mut self, tab: TabKind) {
        self.note_feature("forge");
        self.exit_edit_mode();
        self.picker = PickerKind::None;
        self.picker_query.clear();
        self.searching = false;
        if tab == TabKind::Tasks {
            self.close_context_menu();
            self.route_to_page(crate::PageKind::Tasks);
        } else {
            self.show_tab(tab);
            self.sync_open_tabs();
        }
        self.save();
    }

    /// `/tasks`: open the Tasks page, loading once on first open.
    pub fn open_tasks(&mut self) {
        self.open_forge_page(TabKind::Tasks);
        if !self.forge.tasks.loaded_once {
            self.apply_task_defaults();
            self.refresh_forge_tasks();
        }
    }

    pub fn handle_tasks_command(&mut self, rest: &str) {
        if rest.trim() == "refresh" {
            self.open_tasks();
            self.refresh_forge_tasks();
        } else {
            self.open_tasks();
        }
    }

    pub fn toggle_tasks(&mut self) {
        if self.center_tab() == CenterTab::Tasks {
            self.close_page();
        } else {
            self.open_tasks();
        }
    }

    /// Activate a visible task row: pull requests open the request page; issues report their link.
    pub fn activate_forge_task(&mut self, index: usize) {
        let Some(task) = self.forge.tasks.visible_tasks().into_iter().nth(index) else {
            return;
        };
        if task.kind == TaskKind::Issue && is_tracker(&task.source) && !task.id.is_empty() {
            self.open_forge_tracker_issue(&task.source, &task.id);
            return;
        }
        match task.kind {
            TaskKind::PullRequest => {
                if let Some(number) = task.number {
                    self.open_forge_pr(&number.to_string());
                } else {
                    self.open_forge_pr(&task.id);
                }
            }
            TaskKind::Issue if !task.url.is_empty() || task.number.is_some() => {
                let selector = task
                    .number
                    .map(|number| number.to_string())
                    .unwrap_or_else(|| task.id.clone());
                self.open_forge_issue(&selector);
            }
            TaskKind::Issue => {
                if task.url.is_empty() {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.arg0_arg1",
                        &[
                            (
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(task.id))),
                            ),
                            (
                                "arg1",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(task.title))),
                            ),
                        ],
                    ));
                } else {
                    self.status = StatusMessage::info(crate::i18n::tr_args(
                        "state.msg.arg0_arg1_arg2",
                        &[
                            (
                                "arg0",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(task.id))),
                            ),
                            (
                                "arg1",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(task.title))),
                            ),
                            (
                                "arg2",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&(task.url))),
                            ),
                        ],
                    ));
                }
            }
        }
    }

    /// Test hook: populate the Tasks page GitHub slot without invoking a CLI.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_forge_tasks(&mut self, items: Vec<ForgeTask>) {
        self.apply_task_defaults();
        self.forge.tasks.github.items = items;
        self.forge.tasks.github.error = None;
        self.forge.tasks.github.failed_repos.clear();
        self.forge.tasks.loaded_once = true;
        self.forge.tasks.loading = false;
        self.forge.tasks.pending = 0;
        self.forge.tasks.repo_total = 1;
    }

    /// Test hook: populate per-repository failures on the GitHub source.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_forge_task_failure(&mut self, label: &str, error: &str, total: usize) {
        let tasks = &mut self.forge.tasks;
        tasks.repo_total = total;
        tasks.github.failed_repos = vec![(label.to_owned(), error.to_owned())];
    }

    /// Test hook: populate the Projects tab with a list, views and an optional loaded table.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_forge_projects(
        &mut self,
        list: Vec<lumen_integrations::forge::ProjectSummary>,
        views: Vec<lumen_integrations::forge::ProjectViewSummary>,
        table: Option<lumen_integrations::forge::ProjectTable>,
    ) {
        self.forge.tasks.loaded_once = true;
        self.forge.tasks.loading = false;
        self.forge.tasks.projects_tab = true;
        let projects = &mut self.forge.tasks.projects;
        projects.loaded_once = true;
        projects.loading_list = false;
        projects.list_error = None;
        projects.list = list;
        projects.views = views;
        projects.table_loading = false;
        projects.table_error = None;
        if let Some(table) = table {
            let summary = lumen_integrations::forge::ProjectSummary {
                id: table.project_id.clone(),
                owner: table.owner.clone(),
                owner_type: table.owner_type,
                number: table.number,
                title: table.title.clone(),
                url: table.url.clone(),
            };
            projects.active_view = Some(table.view.id.clone());
            projects.active = Some(summary);
            projects.table = Some(table);
        } else {
            projects.active = None;
            projects.active_view = None;
            projects.table = None;
        }
    }

    /// Test hook: populate the open pull/merge request page.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_forge_pr(&mut self, detail: PrDetail, checks: Vec<CheckItem>) {
        self.forge.pr.selector = detail.pr.number.to_string();
        self.forge.pr.detail = Some(detail);
        self.forge.pr.caps = None;
        self.forge.pr.checks = checks;
        self.forge.pr.error = None;
        self.forge.pr.checks_error = None;
        self.forge.pr.loading = false;
        self.forge.pr.action = None;
        self.forge.pr.action_error = None;
        self.forge.pr.confirm_merge = false;
        self.show_tab(TabKind::PullRequest);
        self.sync_open_tabs();
    }

    /// Test hook: open the right-sidebar checks panel with fixed items.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_forge_checks(&mut self, selector: &str, items: Vec<CheckItem>) {
        self.forge.checks.open = true;
        self.forge.checks.selector = selector.to_owned();
        self.forge.checks.items = items;
        self.forge.checks.loading = false;
        self.forge.checks.error = None;
        self.forge.checks.can_log = false;
        self.forge.checks.log = None;
        self.inspector_open = true;
    }

    pub fn set_tasks_source(&mut self, source: TaskSourceFilter) {
        self.forge.tasks.source = source;
    }

    pub fn cycle_tasks_source(&mut self) {
        self.forge.tasks.source = self.forge.tasks.source.next();
    }

    pub fn set_tasks_kind(&mut self, kind: TaskKindFilter) {
        self.forge.tasks.kind = kind;
    }

    pub fn cycle_tasks_kind(&mut self) {
        self.forge.tasks.kind = self.forge.tasks.kind.next();
    }

    pub fn set_tasks_state_filter(&mut self, state: TaskStateFilter) {
        self.forge.tasks.state = state;
    }

    pub fn cycle_tasks_state(&mut self) {
        self.set_tasks_state_filter(self.forge.tasks.state.next());
    }

    /// Reload every task source off the UI thread. Stale results are ignored by generation.
    pub fn refresh_forge_tasks(&mut self) {
        let generation = self.forge.tasks.generation.wrapping_add(1);
        self.forge.tasks.generation = generation;
        self.forge.tasks.loaded_once = true;
        self.forge.tasks.loading = true;
        self.forge.tasks.scroll = 0.0;
        self.forge.tasks.page = 0;
        self.forge.tasks.pending = 4;
        let repos = self.task_selected_repos();
        self.forge.tasks.repo_total = repos.len();
        for source in ["github", "gitlab", "linear", "jira"] {
            let slot = self.forge.tasks.source_state_mut(source);
            slot.loading = true;
            slot.error = None;
            slot.failed_repos.clear();
        }
        let state_filter = self.tasks_fetch_state();
        for source in ["github", "gitlab", "linear", "jira"] {
            let repos = repos.clone();
            self.spawn_task(
                "forge tasks",
                move || fetch_tasks(&repos, source, state_filter),
                {
                    let source = source.to_owned();
                    move |s, result: super::tasks::TaskFetch| {
                        if s.forge.tasks.generation != generation {
                            return;
                        }
                        if let Some(login) = result.viewer_login.clone()
                            && !login.is_empty()
                        {
                            s.forge.tasks.viewer_login = Some(login);
                        }
                        let slot = s.forge.tasks.source_state_mut(&source);
                        slot.loading = false;
                        slot.items = result.items;
                        slot.failed_repos = result.failed;
                        slot.error = result.error;
                        s.forge.tasks.pending = s.forge.tasks.pending.saturating_sub(1);
                        if s.forge.tasks.pending == 0 {
                            s.forge.tasks.loading = false;
                        }
                    }
                },
            );
        }
    }

    /// Open the pull/merge request page and load description, comments and checks.
    pub fn open_forge_pr(&mut self, selector: &str) {
        let selector = selector.trim();
        if selector.is_empty() {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.usage_forge_pr_view_selector"));
            return;
        }
        if self.forge.pr.selector != selector
            || self.forge.pr.kind != TaskKind::PullRequest
            || !self.forge.pr.source.is_empty()
        {
            self.forge.pr = PrPage {
                kind: TaskKind::PullRequest,
                selector: selector.to_owned(),
                generation: self.forge.pr.generation,
                merge_method: self.default_merge_method(),
                ..PrPage::default()
            };
        }
        self.open_forge_page(TabKind::PullRequest);
        self.reload_forge_pr();
    }

    /// Open the issue page (description and comments) and load it.
    pub fn open_forge_issue(&mut self, selector: &str) {
        let selector = selector.trim();
        if selector.is_empty() {
            return;
        }
        if self.forge.pr.selector != selector
            || self.forge.pr.kind != TaskKind::Issue
            || !self.forge.pr.source.is_empty()
        {
            self.forge.pr = PrPage {
                kind: TaskKind::Issue,
                selector: selector.to_owned(),
                generation: self.forge.pr.generation,
                ..PrPage::default()
            };
        }
        self.open_forge_page(TabKind::PullRequest);
        self.reload_forge_pr();
    }

    /// Open the page of a Linear or Jira issue (`source` is `linear` or `jira`).
    pub fn open_forge_tracker_issue(&mut self, source: &str, key: &str) {
        let key = key.trim();
        if key.is_empty() || !is_tracker(source) {
            return;
        }
        if self.forge.pr.selector != key || self.forge.pr.source != source {
            self.forge.pr = PrPage {
                kind: TaskKind::Issue,
                selector: key.to_owned(),
                source: source.to_owned(),
                generation: self.forge.pr.generation,
                ..PrPage::default()
            };
        }
        self.open_forge_page(TabKind::PullRequest);
        self.reload_forge_pr();
    }

    /// Move the open tracker issue to workflow status `index` of its page.
    pub fn forge_tracker_move(&mut self, index: usize) {
        let page = &self.forge.pr;
        let (Some(target), false) = (page.moves.get(index).cloned(), page.action.is_some()) else {
            return;
        };
        let (source, key) = (page.source.clone(), page.selector.clone());
        self.forge.pr.action = Some(crate::i18n::tr_args(
            "git.forge.pr.moving",
            &[(
                "status",
                crate::i18n::Arg::Str(&crate::i18n::display_arg(&target.name)),
            )],
        ));
        self.forge.pr.action_error = None;
        let (task_source, task_key) = (source.clone(), key.clone());
        self.spawn_task(
            "forge tracker move",
            move || tracker_move(&task_source, &task_key, &target.id),
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != key || s.forge.pr.source != source {
                    return;
                }
                match result {
                    Ok(()) => {
                        s.forge.pr.action_error = None;
                        s.reload_forge_pr();
                    }
                    Err(err) => {
                        s.forge.pr.action_error = Some(crate::error_text::localize(&err));
                        s.status = StatusMessage::error(crate::i18n::tr_args(
                            "git.forge.pr.action_failed",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                }
            },
        );
    }

    /// Copy the open pull/merge request or issue link.
    pub fn copy_forge_link(&mut self) {
        if let Some(url) = self
            .forge
            .pr
            .detail
            .as_ref()
            .map(|detail| detail.pr.url.clone())
            .filter(|url| !url.is_empty())
        {
            self.copy_text(&url, "link");
        }
    }

    /// Open the pull/merge request or issue page in the browser.
    pub fn open_forge_link(&mut self) {
        let Some(url) = self
            .forge
            .pr
            .detail
            .as_ref()
            .map(|detail| detail.pr.url.clone())
            .filter(|url| !url.is_empty())
        else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.task_has_no_link"));
            return;
        };
        if !crate::os::open_in_browser(&url) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.task_has_no_link"));
        }
    }

    /// Open the pull request's Files view on the forge host (`<url>/files`).
    pub fn open_forge_pr_review(&mut self) {
        let Some(url) = self
            .forge
            .pr
            .detail
            .as_ref()
            .map(|detail| detail.pr.url.trim_end_matches('/').to_owned())
            .filter(|url| !url.is_empty())
        else {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.task_has_no_link"));
            return;
        };
        if !crate::os::open_in_browser(&format!("{url}/files")) {
            self.status = StatusMessage::info(crate::i18n::tr("state.msg.task_has_no_link"));
        }
    }

    /// Open the new-workspace dialog linked to the open pull request.
    pub fn start_workspace_from_pr(&mut self) {
        let Some(detail) = self.forge.pr.detail.as_ref() else {
            return;
        };
        let selector = if detail.pr.url.is_empty() {
            detail.pr.number.to_string()
        } else {
            detail.pr.url.clone()
        };
        self.open_new_workspace();
        if self.nav.overlay != NavOverlay::NewWorkspace {
            return;
        }
        self.nav.create.link.set_text(&selector);
        self.new_workspace_lookup_link();
    }

    /// Reload the open pull/merge request off the UI thread.
    pub fn reload_forge_pr(&mut self) {
        let selector = self.forge.pr.selector.trim().to_owned();
        if selector.is_empty() {
            return;
        }
        let generation = self.forge.pr.generation.wrapping_add(1);
        self.forge.pr.generation = generation;
        self.forge.pr.loading = true;
        self.forge.pr.error = None;
        self.forge.pr.checks_error = None;
        self.forge.pr.confirm_merge = false;
        self.forge.pr.files.load = super::PrLoad::Idle;
        self.forge.pr.draft = None;
        self.forge.pr.react_picker = None;
        self.forge.pr.reactions_loaded = false;
        if is_tracker(&self.forge.pr.source) {
            let source = self.forge.pr.source.clone();
            let key = selector.clone();
            self.spawn_task(
                "forge tracker issue",
                move || tracker_issue(&source, &key),
                move |s, result: Result<TrackerIssue, String>| {
                    if s.forge.pr.generation != generation {
                        return;
                    }
                    s.forge.pr.loading = false;
                    match result {
                        Ok(issue) => {
                            s.forge.pr.detail = Some(issue.detail);
                            s.forge.pr.moves = issue.moves;
                            s.forge.pr.error = None;
                        }
                        Err(err) => {
                            s.forge.pr.detail = None;
                            s.forge.pr.moves.clear();
                            s.forge.pr.error = Some(crate::error_text::localize(&err));
                        }
                    }
                },
            );
            return;
        }
        let cwd = self.cwd.clone();
        let kind = self.forge.pr.kind;
        self.spawn_task(
            "forge pr",
            move || {
                let forge = forge_for_cwd(&cwd)?;
                if kind == TaskKind::Issue {
                    let detail = forge.issue_detail(&cwd, &selector)?;
                    return Ok((detail, Ok(Vec::new()), forge.capabilities()));
                }
                let detail = forge.pr_detail(&cwd, &selector)?;
                let checks = forge.checks(&cwd, &selector);
                Ok((detail, checks, forge.capabilities()))
            },
            move |s, result: Result<PrPageRead, String>| {
                if s.forge.pr.generation != generation {
                    return;
                }
                s.forge.pr.loading = false;
                match result {
                    Ok((detail, checks, caps)) => {
                        s.forge.pr.caps = Some(caps);
                        s.forge.pr.detail = Some(detail);
                        s.forge.pr.error = None;
                        match checks {
                            Ok(items) => {
                                s.forge.pr.checks = items;
                                s.forge.pr.checks_error = None;
                            }
                            Err(err) => {
                                s.forge.pr.checks.clear();
                                s.forge.pr.checks_error = Some(crate::error_text::localize(&err));
                            }
                        }
                        s.load_pr_reactions();
                        if s.forge.pr.kind == TaskKind::PullRequest {
                            s.load_pr_threads();
                            if s.forge.pr.tab == super::PrTab::Files {
                                s.load_pr_files();
                            }
                        }
                    }
                    Err(err) => {
                        s.forge.pr.detail = None;
                        s.forge.pr.checks.clear();
                        s.forge.pr.error = Some(crate::error_text::localize(&err));
                    }
                }
            },
        );
    }

    /// First click arms the merge confirmation; the second click merges.
    pub fn confirm_forge_merge(&mut self) {
        if self.forge.pr.action.is_some() {
            return;
        }
        let Some(detail) = self.forge.pr.detail.as_ref() else {
            return;
        };
        if !self.forge.pr.confirm_merge {
            self.forge.pr.confirm_merge = true;
            self.forge.pr.action_error = None;
            self.status = StatusMessage::info(crate::i18n::tr_args(
                "state.msg.confirm_merge_of_arg0_click_merge_again",
                &[(
                    "arg0",
                    crate::i18n::Arg::Str(&crate::i18n::display_arg(&(detail.pr.number))),
                )],
            ));
            return;
        }
        self.forge.pr.confirm_merge = false;
        let selector = self.forge.pr.selector.clone();
        let method = self.forge.pr.merge_method;
        let number = detail.pr.number;
        self.forge.pr.action = Some(format!("Merging #{}…", number));
        self.forge.pr.action_error = None;
        let cwd = self.cwd.clone();
        let task_selector = selector.clone();
        self.spawn_task(
            "forge merge",
            move || -> Result<String, String> {
                let forge = forge_for_cwd(&cwd)?;
                forge.merge(&cwd, &task_selector, method)
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                match result {
                    Ok(text) => {
                        s.status = StatusMessage::info(text);
                        s.forge.pr.action_error = None;
                        s.reload_forge_pr();
                    }
                    Err(err) => {
                        s.forge.pr.action_error = Some(crate::error_text::localize(&err));
                        s.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.merge_failed_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                }
            },
        );
    }

    pub fn cancel_forge_merge(&mut self) {
        self.forge.pr.confirm_merge = false;
    }

    /// Switch the PR/MR page tab; each tab scrolls from its own top.
    pub fn set_forge_pr_tab(&mut self, tab: super::PrTab) {
        if self.forge.pr.tab != tab {
            self.forge.pr.tab = tab;
            self.forge.pr.scroll = 0.0;
            // The editors live on the Conversation tab; keys must not stay captured behind it.
            self.forge.pr.editor = None;
            self.forge.pr.react_picker = None;
            self.pr_tab_entered(tab);
        }
    }

    pub fn cycle_forge_merge_method(&mut self) {
        self.forge.pr.merge_method = match self.forge.pr.merge_method {
            MergeMethod::Merge => MergeMethod::Squash,
            MergeMethod::Squash => MergeMethod::Rebase,
            MergeMethod::Rebase => MergeMethod::Merge,
        };
    }

    /// Post a comment on the open pull/merge request (`/forge comment <text>`).
    pub fn forge_post_comment(&mut self, body: &str) {
        let body = body.trim();
        if body.is_empty() {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.usage_forge_comment_text"));
            return;
        }
        let selector = self.forge.pr.selector.trim().to_owned();
        if selector.is_empty() {
            self.status = StatusMessage::error(crate::i18n::tr(
                "state.msg.open_a_pull_request_first_forge_pr_view_selector_then_comment",
            ));
            return;
        }
        if self.forge.pr.action.is_some() {
            self.status = StatusMessage::info(crate::i18n::tr(
                "state.msg.a_forge_action_is_already_running",
            ));
            return;
        }
        self.forge.pr.action = Some("Posting comment…".to_owned());
        self.forge.pr.action_error = None;
        let body = body.to_owned();
        let cwd = self.cwd.clone();
        let task_selector = selector.clone();
        let is_issue = self.forge.pr.kind == TaskKind::Issue;
        let tracker = Some(self.forge.pr.source.clone()).filter(|s| is_tracker(s));
        self.spawn_task(
            "forge comment",
            move || -> Result<(), String> {
                if let Some(source) = tracker {
                    return tracker_comment(&source, &task_selector, &body);
                }
                let forge = forge_for_cwd(&cwd)?;
                if is_issue {
                    forge.issue_comment(&cwd, &task_selector, &body)
                } else {
                    forge.comment(&cwd, &task_selector, &body)
                }
            },
            move |s, result| {
                s.forge.pr.action = None;
                if s.forge.pr.selector != selector {
                    return;
                }
                match result {
                    Ok(()) => {
                        s.status = StatusMessage::info(crate::i18n::tr("state.msg.comment_posted"));
                        s.forge.pr.action_error = None;
                        s.reload_forge_pr();
                    }
                    Err(err) => {
                        s.forge.pr.action_error = Some(crate::error_text::localize(&err));
                        s.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.comment_failed_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                }
            },
        );
    }

    /// Open the right-sidebar checks panel for `selector` and load its checks.
    pub fn open_forge_checks(&mut self, selector: &str) {
        let selector = selector.trim();
        if selector.is_empty() {
            self.status =
                StatusMessage::info(crate::i18n::tr("state.msg.usage_forge_checks_selector"));
            return;
        }
        self.forge.checks.open = true;
        self.forge.checks.selector = selector.to_owned();
        self.inspector_open = true;
        self.load_forge_checks();
    }

    pub fn close_forge_checks(&mut self) {
        self.forge.checks.open = false;
    }

    pub fn refresh_forge_checks(&mut self) {
        if !self.forge.checks.selector.trim().is_empty() {
            self.load_forge_checks();
        }
    }

    pub(super) fn load_forge_checks(&mut self) {
        let selector = self.forge.checks.selector.trim().to_owned();
        if selector.is_empty() {
            return;
        }
        let generation = self.forge.checks.generation.wrapping_add(1);
        self.forge.checks.generation = generation;
        self.forge.checks.loading = true;
        self.forge.checks.error = None;
        self.forge.checks.log = None;
        let cwd = self.cwd.clone();
        self.spawn_task(
            "forge checks",
            move || -> Result<(Vec<CheckItem>, bool), String> {
                let forge = forge_for_cwd(&cwd)?;
                let items = forge.checks(&cwd, &selector)?;
                Ok((items, forge.capabilities().check_log))
            },
            move |s, result| {
                if s.forge.checks.generation != generation {
                    return;
                }
                s.forge.checks.loading = false;
                match result {
                    Ok((items, can_log)) => {
                        let count = items.len();
                        s.forge.checks.can_log = can_log;
                        s.forge.checks.items = items;
                        s.forge.checks.error = None;
                        s.status = StatusMessage::info(crate::i18n::tr_args(
                            "state.msg.checks_loaded_count",
                            &[(
                                "count",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&count)),
                            )],
                        ));
                    }
                    Err(err) => {
                        s.forge.checks.items.clear();
                        s.forge.checks.error = Some(crate::error_text::localize(&err));
                        s.status = StatusMessage::error(crate::i18n::tr_args(
                            "state.msg.checks_failed_err",
                            &[(
                                "err",
                                crate::i18n::Arg::Str(&crate::i18n::display_arg(&err)),
                            )],
                        ));
                    }
                }
            },
        );
    }

    // ---- scrolling ----
}
