//! A task across several projects as the app shows it: the saved groups, the grouped view with
//! each repository's changes, and commit, push, pull request and removal for all of them. The
//! worktrees themselves are handled by [`lumen_workspace::task_group`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::TextField;
use lumen_input::KeyInput;
use lumen_integrations::forge::PrCreate;
use lumen_workspace::task_group::{self, Member, MemberState, Removal, Status, TaskGroup, Unsaved};

use super::FieldView;
use super::dialog::{NavOverlay, edit_field, field};
use crate::State;
use crate::status::StatusMessage;
use lumen_i18n::{Arg, tr, tr_args};

/// Most tasks the sidebar lists.
const SIDEBAR_TASKS: usize = 5;
/// Changed files a repository row lists before summing up the rest.
const FILES_SHOWN: usize = 4;
/// How long a push before a pull request and the request itself may take.
const PR_TIMEOUT: Duration = Duration::from_secs(120);

/// What one action did to one repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskNote {
    pub text: String,
    pub ok: bool,
}

/// One repository of the grouped view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskMemberView {
    pub label: String,
    pub branch: String,
    /// The worktree folder, with `~`.
    pub path: String,
    /// State and counts, ready to show.
    pub summary: String,
    /// The summary reports a problem.
    pub failed: bool,
    pub ready: bool,
    /// `(git status letters, path)`.
    pub files: Vec<(String, String)>,
    /// Changed files beyond `files`.
    pub more: usize,
    pub changes: usize,
    pub commits: usize,
    /// The workspace on screen is this worktree.
    pub current: bool,
    pub note: Option<TaskNote>,
}

/// The removal the view is asking about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskConfirmView {
    /// Removing deletes work that exists nowhere else.
    pub destructive: bool,
    pub lines: Vec<String>,
}

/// The grouped view of one task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskGroupView {
    pub name: String,
    pub members: Vec<TaskMemberView>,
    /// Every repository has its worktree.
    pub complete: bool,
    pub message: FieldView,
    /// The running action.
    pub busy: Option<String>,
    pub error: Option<String>,
    pub confirm: Option<TaskConfirmView>,
}

/// A task's row in the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRowView {
    pub name: String,
    pub repos: usize,
    pub complete: bool,
    /// The workspace on screen belongs to this task.
    pub current: bool,
}

/// An action of the grouped view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskAction {
    Refresh,
    Commit,
    Push,
    PullRequest,
    /// Create the worktrees still missing.
    Resume,
}

#[derive(Debug, Default)]
struct Outcome {
    statuses: Vec<Status>,
    notes: BTreeMap<String, TaskNote>,
    error: Option<String>,
    /// Set by a removal check: the view asks before removing.
    check: Option<Vec<Unsaved>>,
    removal: Option<Removal>,
}

#[derive(Debug, Default)]
pub(crate) struct TaskState {
    groups: Vec<TaskGroup>,
    open: Option<String>,
    statuses: Vec<Status>,
    pub(crate) message: TextField,
    /// Commit messages typed for the tasks not on screen.
    drafts: BTreeMap<String, String>,
    job: Option<(String, Job<Outcome>)>,
    notes: BTreeMap<String, TaskNote>,
    confirm: Option<Vec<Unsaved>>,
    error: Option<String>,
}

impl TaskState {
    pub(super) fn load(data_dir: &Path) -> Self {
        Self {
            groups: task_group::load(data_dir),
            message: field(""),
            ..Self::default()
        }
    }
}

impl State {
    pub(crate) fn reload_task_groups(&mut self) {
        self.ws.nav.tasks.groups = task_group::load(&self.host.data_dir);
    }

    /// The saved tasks, newest last.
    #[must_use]
    pub fn task_groups(&self) -> &[TaskGroup] {
        &self.ws.nav.tasks.groups
    }

    #[must_use]
    pub fn task_rows(&self) -> Vec<TaskRowView> {
        self.ws
            .nav
            .tasks
            .groups
            .iter()
            .map(|group| TaskRowView {
                name: group.name.clone(),
                repos: group.members.len(),
                complete: group.complete(),
                current: group.member_holding(&self.ws.cwd).is_some(),
            })
            .collect()
    }

    /// The tasks the sidebar lists: the newest few, always with the one on screen.
    #[must_use]
    pub fn task_sidebar_rows(&self) -> Vec<TaskRowView> {
        let mut rows = self.task_rows();
        rows.reverse();
        if rows.len() > SIDEBAR_TASKS {
            if let Some(at) = rows.iter().position(|row| row.current)
                && at >= SIDEBAR_TASKS
            {
                rows.swap(at, SIDEBAR_TASKS - 1);
            }
            rows.truncate(SIDEBAR_TASKS);
        }
        rows
    }

    /// The other repositories of the task a turn in `folder` works on.
    pub(crate) fn task_extra_roots(&self, folder: &Path) -> Vec<PathBuf> {
        task_group::sibling_members(&self.ws.nav.tasks.groups, folder)
            .into_iter()
            .map(|member| member.path.clone())
            .collect()
    }

    /// [`Self::task_extra_roots`] for a chat turn; a bot stays in its bound folder.
    pub(crate) fn turn_extra_roots(&self, bot: bool, folder: &Path) -> Vec<PathBuf> {
        if bot {
            Vec::new()
        } else {
            self.task_extra_roots(folder)
        }
    }

    /// The agent names a file of another task repository by its full path: that repository, and
    /// the change with the path inside it.
    pub(crate) fn task_change(
        &self,
        change: &lumen_provider::FileChange,
    ) -> Option<(PathBuf, lumen_provider::FileChange)> {
        let path = Path::new(&change.path);
        if !path.is_absolute() {
            return None;
        }
        self.ws
            .nav
            .tasks
            .groups
            .iter()
            .flat_map(|group| &group.members)
            .find_map(|member| {
                let inside = path.strip_prefix(&member.path).ok()?;
                let mut change = change.clone();
                change.path = inside.to_string_lossy().replace('\\', "/");
                Some((member.path.clone(), change))
            })
    }

    /// The part of the system prompt that names a task's repositories; empty outside a task.
    pub(crate) fn task_prompt_section(&self, folder: &Path) -> String {
        let others = task_group::sibling_members(&self.ws.nav.tasks.groups, folder);
        if others.is_empty() {
            return String::new();
        }
        let Some((group, own)) = self.ws.nav.tasks.groups.iter().find_map(|group| {
            let canonical =
                lumen_common::paths::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
            group
                .member_holding(&canonical)
                .map(|index| (group, &group.members[index]))
        }) else {
            return String::new();
        };
        let mut text = format!(
            "\n\nThis task, \"{}\", spans several repositories. You may read and change all of them.\n- {} (working directory): {} on branch {}",
            group.name,
            own.label,
            own.path.display(),
            own.branch
        );
        for member in others {
            text.push_str(&format!(
                "\n- {}: {} on branch {}",
                member.label,
                member.path.display(),
                member.branch
            ));
        }
        text.push_str(
            "\nUse absolute paths for files outside the working directory, and `git -C <folder>` for git commands there. Change one repository per patch.",
        );
        text
    }

    /// Show the grouped view of task `name`.
    pub fn open_task_group(&mut self, name: &str) {
        self.reload_task_groups();
        if !self
            .ws
            .nav
            .tasks
            .groups
            .iter()
            .any(|group| group.name == name)
        {
            return;
        }
        if self.ws.nav.tasks.open.as_deref() != Some(name) {
            self.ws.nav.tasks.statuses.clear();
            self.ws.nav.tasks.notes.clear();
            let tasks = &mut self.ws.nav.tasks;
            if let Some(previous) = tasks.open.take() {
                let typed = tasks.message.text().to_owned();
                tasks.drafts.insert(previous, typed);
            }
            let draft = tasks.drafts.remove(name).unwrap_or_default();
            tasks.message.set_text(&draft);
        }
        self.ws.nav.tasks.open = Some(name.to_owned());
        self.ws.nav.tasks.confirm = None;
        self.ws.nav.tasks.error = None;
        self.ws.nav.overlay = NavOverlay::TaskGroup;
        self.task_run(TaskAction::Refresh, None);
    }

    fn open_task(&self) -> Option<&TaskGroup> {
        let name = self.ws.nav.tasks.open.as_deref()?;
        self.ws
            .nav
            .tasks
            .groups
            .iter()
            .find(|group| group.name == name)
    }

    #[must_use]
    pub fn task_group_view(&self) -> Option<TaskGroupView> {
        if self.ws.nav.overlay != NavOverlay::TaskGroup {
            return None;
        }
        let group = self.open_task()?;
        let tasks = &self.ws.nav.tasks;
        let home = lumen_common::host::home_dir();
        let members = group
            .members
            .iter()
            .enumerate()
            .map(|(index, member)| {
                let status = tasks.statuses.get(index);
                let (summary, failed) = member_summary(member, status);
                let files: Vec<(String, String)> = status
                    .map(|status| {
                        status
                            .files
                            .iter()
                            .take(FILES_SHOWN)
                            .map(|file| (file.code.clone(), file.path.clone()))
                            .collect()
                    })
                    .unwrap_or_default();
                let changes = status.map_or(0, |status| status.files.len());
                TaskMemberView {
                    label: member.label.clone(),
                    branch: member.branch.clone(),
                    path: lumen_common::paths::tilde_display(&member.path, home.as_deref()),
                    summary,
                    failed,
                    ready: member.ready() && status.is_none_or(|status| status.exists),
                    more: changes.saturating_sub(files.len()),
                    files,
                    changes,
                    commits: status.map_or(0, |status| status.commits),
                    current: self.ws.cwd.starts_with(&member.path),
                    note: tasks.notes.get(&member.label).cloned(),
                }
            })
            .collect();
        Some(TaskGroupView {
            name: group.name.clone(),
            members,
            complete: group.complete(),
            message: FieldView::of(&tasks.message),
            busy: tasks.job.as_ref().map(|(label, _)| label.clone()),
            error: tasks.error.clone(),
            confirm: tasks.confirm.as_ref().map(|work| confirm_view(work)),
        })
    }

    /// Run `action` on every repository of the open task, or on the one at `only`.
    pub fn task_run(&mut self, action: TaskAction, only: Option<usize>) {
        if self.ws.nav.tasks.job.is_some() {
            return;
        }
        let Some(group) = self.open_task().cloned() else {
            return;
        };
        let message = self.ws.nav.tasks.message.text().trim().to_owned();
        if action == TaskAction::Commit && message.is_empty() {
            self.ws.nav.tasks.error = Some(tr("task.commit.need_message"));
            return;
        }
        self.ws.nav.tasks.error = None;
        self.ws.nav.tasks.confirm = None;
        if action != TaskAction::Refresh {
            self.ws.nav.tasks.notes.clear();
        }
        let label = tr(match action {
            TaskAction::Refresh => "task.busy.reading",
            TaskAction::Commit => "task.busy.committing",
            TaskAction::Push => "task.busy.pushing",
            TaskAction::PullRequest => "task.busy.requesting",
            TaskAction::Resume => "task.busy.creating",
        });
        let data_dir = self.host.data_dir.clone();
        let setup = action == TaskAction::Resume;
        self.ws.nav.tasks.job = Some((
            label,
            Job::spawn(lumen_i18n::inherit(move || {
                let mut outcome = Outcome::default();
                let mut group = group;
                if setup {
                    match super::create::resume_task(&data_dir, &group.name) {
                        Ok((resumed, warnings)) => {
                            group = resumed;
                            for (label, text) in warnings {
                                outcome.notes.insert(label, TaskNote { text, ok: false });
                            }
                        }
                        Err(err) => outcome.error = Some(lumen_i18n::error_text::localize(&err)),
                    }
                } else if action != TaskAction::Refresh {
                    let names: Vec<String> = group
                        .members
                        .iter()
                        .map(|member| member.label.clone())
                        .collect();
                    for (index, member) in group.members.iter().enumerate() {
                        if only.is_some_and(|only| only != index) || !member.ready() {
                            continue;
                        }
                        let note = match act(action, &group.name, &names, member, &message) {
                            Ok(text) => TaskNote { text, ok: true },
                            Err(err) => TaskNote {
                                text: lumen_i18n::error_text::localize(&err),
                                ok: false,
                            },
                        };
                        outcome.notes.insert(member.label.clone(), note);
                    }
                }
                outcome.statuses = group.members.iter().map(task_group::inspect).collect();
                outcome
            })),
        ));
    }

    /// Ask to remove the open task: first find what would be lost, then confirm.
    pub fn task_remove(&mut self) {
        if self.ws.nav.tasks.job.is_some() {
            return;
        }
        let Some(group) = self.open_task().cloned() else {
            return;
        };
        self.ws.nav.tasks.error = None;
        self.ws.nav.tasks.job = Some((
            tr("task.busy.reading"),
            Job::spawn(move || Outcome {
                check: Some(task_group::unsaved_work(&group)),
                statuses: group.members.iter().map(task_group::inspect).collect(),
                ..Outcome::default()
            }),
        ));
    }

    pub fn task_cancel_remove(&mut self) {
        self.ws.nav.tasks.confirm = None;
    }

    /// Remove the open task after the user confirmed what the view listed.
    pub fn task_confirm_remove(&mut self) {
        if self.ws.nav.tasks.job.is_some() {
            return;
        }
        let (Some(agreed), Some(group)) =
            (self.ws.nav.tasks.confirm.clone(), self.open_task().cloned())
        else {
            return;
        };
        let paths: Vec<String> = group
            .members
            .iter()
            .map(|member| member.path.to_string_lossy().into_owned())
            .collect();
        if self.refuse_removal_of_chat_work(&paths) {
            self.ws.nav.tasks.error = Some(self.status.to_string());
            return;
        }
        // The open workspace cannot be removed from under the app.
        if group.member_holding(&self.ws.cwd).is_some() {
            if let Some(member) = group.members.first() {
                self.set_workspace(&member.repo);
            }
            if group.member_holding(&self.ws.cwd).is_some() {
                self.ws.nav.tasks.error = Some(tr("task.remove.switch_first"));
                return;
            }
            self.ws.nav.overlay = NavOverlay::TaskGroup;
        }
        self.ws.nav.tasks.error = None;
        self.ws.nav.tasks.confirm = None;
        let data_dir = self.host.data_dir.clone();
        let name = group.name.clone();
        self.ws.nav.tasks.job = Some((
            tr("task.busy.removing"),
            Job::spawn(lumen_i18n::inherit(move || {
                let mut outcome = Outcome::default();
                // What the user agreed to lose; anything new since then asks again.
                let now = task_group::unsaved_work(&group);
                if !now.is_empty() && now != agreed {
                    outcome.check = Some(now);
                } else {
                    match task_group::remove(&data_dir, &name, !now.is_empty()) {
                        Ok(removal) => outcome.removal = Some(removal),
                        Err(task_group::RemoveError::Unsaved(work)) => outcome.check = Some(work),
                        Err(task_group::RemoveError::Failed(err)) => {
                            outcome.error =
                                Some(lumen_i18n::error_text::localize(&err.to_string()));
                        }
                    }
                }
                outcome.statuses = task_group::load(&data_dir)
                    .into_iter()
                    .find(|group| group.name == name)
                    .map(|group| group.members.iter().map(task_group::inspect).collect())
                    .unwrap_or_default();
                outcome
            })),
        ));
    }

    /// Switch to the worktree of repository `index`; with `review`, show its changes.
    pub fn task_open_member(&mut self, index: usize, review: bool) {
        let Some(path) = self
            .open_task()
            .and_then(|group| group.members.get(index))
            .filter(|member| member.ready())
            .map(|member| member.path.clone())
        else {
            return;
        };
        self.ws.nav.overlay = NavOverlay::None;
        if !self.ws.cwd.starts_with(&path) {
            self.set_workspace(&path);
        }
        if review && self.ws.cwd.starts_with(&path) {
            self.set_inspector_tab(crate::InspectorTab::SourceControl);
        }
    }

    pub(super) fn task_key(&mut self, key: &KeyInput) {
        match key {
            KeyInput::Escape if self.ws.nav.tasks.confirm.is_some() => self.task_cancel_remove(),
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Enter => self.task_run(TaskAction::Commit, None),
            _ => {
                if edit_field(&mut self.ws.nav.tasks.message, key) {
                    self.ws.nav.tasks.error = None;
                }
            }
        }
    }

    pub(super) fn poll_task_group(&mut self) -> bool {
        let Some((label, job)) = self.ws.nav.tasks.job.take() else {
            return false;
        };
        let outcome = match job.poll() {
            JobPoll::Pending => {
                self.ws.nav.tasks.job = Some((label, job));
                return false;
            }
            JobPoll::Lost => {
                self.ws.nav.tasks.error = Some(tr("task.failed"));
                return true;
            }
            JobPoll::Done(outcome) => outcome,
        };
        self.reload_task_groups();
        self.request_workspace_scan();
        self.ws.nav.tasks.statuses = outcome.statuses;
        if !outcome.notes.is_empty() {
            self.ws.nav.tasks.notes = outcome.notes;
        }
        self.ws.nav.tasks.error = outcome.error;
        self.ws.nav.tasks.confirm = outcome.check;
        if let Some(removal) = outcome.removal {
            self.finish_task_removal(removal);
        }
        true
    }

    fn finish_task_removal(&mut self, removal: Removal) {
        let name = self.ws.nav.tasks.open.clone().unwrap_or_default();
        if !removal.failed.is_empty() {
            for (label, reason) in removal.failed {
                let text = lumen_i18n::error_text::localize(&reason);
                self.ws
                    .nav
                    .tasks
                    .notes
                    .insert(label, TaskNote { text, ok: false });
            }
            return;
        }
        let mut message = tr_args("task.removed", &[("name", Arg::Str(&name))]);
        if !removal.kept_branches.is_empty() {
            let kept: Vec<String> = removal
                .kept_branches
                .iter()
                .map(|(label, branch)| format!("{label}: {branch}"))
                .collect();
            message.push(' ');
            message.push_str(&tr_args(
                "task.removed.kept",
                &[("list", Arg::Str(&kept.join(", ")))],
            ));
        }
        self.ws.nav.tasks.open = None;
        self.ws.nav.overlay = NavOverlay::None;
        self.status = StatusMessage::success(message);
        self.save();
    }

    pub(super) fn task_group_pending(&self) -> bool {
        self.ws.nav.tasks.job.is_some()
    }

    /// Scenes: a task over three repositories, without git.
    pub(crate) fn seed_scene_task(&mut self) {
        let member = |label: &str, state: MemberState| Member {
            label: label.to_owned(),
            repo: PathBuf::from(format!("/srv/code/{label}")),
            path: PathBuf::from(format!("/srv/code/{label}-login-redirect")),
            branch: "wt/login-redirect".to_owned(),
            base: "main".to_owned(),
            state,
            ..Member::default()
        };
        let changed = |code: &str, path: &str| task_group::FileState {
            code: code.to_owned(),
            path: path.to_owned(),
        };
        self.ws.nav.tasks.groups = vec![TaskGroup {
            name: "login-redirect".to_owned(),
            created: 0,
            members: vec![
                member("server", MemberState::Ready),
                member("web-client", MemberState::Ready),
                member(
                    "mobile",
                    MemberState::Failed("fatal: invalid reference: release".to_owned()),
                ),
            ],
        }];
        self.ws.nav.tasks.statuses = vec![
            Status {
                exists: true,
                commits: 2,
                files: vec![
                    changed("M", "src/session/redirect.rs"),
                    changed("??", "tests/redirect.rs"),
                ],
                ..Status::default()
            },
            Status {
                exists: true,
                ..Status::default()
            },
            Status::default(),
        ];
        self.ws.nav.tasks.open = Some("login-redirect".to_owned());
        self.ws.nav.tasks.job = None;
        self.ws.nav.overlay = NavOverlay::TaskGroup;
    }
}

fn member_summary(member: &Member, status: Option<&Status>) -> (String, bool) {
    match &member.state {
        MemberState::Failed(reason) => (
            tr_args(
                "task.row.failed",
                &[(
                    "reason",
                    Arg::Str(&lumen_i18n::error_text::localize(reason)),
                )],
            ),
            true,
        ),
        MemberState::Pending => (tr("task.row.pending"), true),
        MemberState::Ready => match status {
            None => (tr("task.row.reading"), false),
            Some(status) if !status.exists => (tr("task.row.missing"), true),
            Some(status) => {
                let mut parts = vec![if status.files.is_empty() {
                    tr("task.row.clean")
                } else {
                    tr_args("task.row.changes", &[("n", Arg::Usize(status.files.len()))])
                }];
                if status.commits > 0 {
                    parts.push(tr_args(
                        "task.row.commits",
                        &[("n", Arg::Usize(status.commits))],
                    ));
                }
                if let Some(behind) = status.evidence.behind.filter(|count| *count > 0) {
                    parts.push(tr_args("task.row.behind", &[("n", Arg::Usize(behind))]));
                }
                (parts.join(" · "), false)
            }
        },
    }
}

fn confirm_view(work: &[Unsaved]) -> TaskConfirmView {
    let mut lines = Vec::new();
    for item in work {
        let name = Arg::Str(&item.label);
        if item.unknown {
            lines.push(tr_args("task.confirm.unknown", &[("name", name)]));
            continue;
        }
        if item.changes > 0 {
            lines.push(tr_args(
                "task.confirm.changes",
                &[("name", name), ("n", Arg::Usize(item.changes))],
            ));
        }
        if !item.ignored.is_empty() {
            lines.push(tr_args(
                "task.confirm.ignored",
                &[
                    ("name", name),
                    ("files", Arg::Str(&item.ignored.join(", "))),
                ],
            ));
        }
    }
    TaskConfirmView {
        destructive: !work.is_empty(),
        lines,
    }
}

/// Commit, push or open a pull request for one repository; the text says what happened.
fn act(
    action: TaskAction,
    task: &str,
    repositories: &[String],
    member: &Member,
    message: &str,
) -> Result<String, String> {
    match action {
        TaskAction::Commit => Ok(tr(if task_group::commit_all(member, message)? {
            "task.result.committed"
        } else {
            "task.result.nothing"
        })),
        TaskAction::Push => {
            if task_group::inspect(member).commits == 0 {
                return Ok(tr("task.result.no_commits"));
            }
            task_group::push(member)?;
            Ok(tr("task.result.pushed"))
        }
        TaskAction::PullRequest => {
            let status = task_group::inspect(member);
            if status.commits == 0 {
                return Ok(tr("task.result.no_commits"));
            }
            if !status.files.is_empty() {
                return Err(tr("task.result.commit_first"));
            }
            task_group::push(member)?;
            let base = member
                .base
                .strip_prefix("origin/")
                .unwrap_or(&member.base)
                .to_owned();
            let title = if message.is_empty() {
                task.replace(['-', '_'], " ")
            } else {
                message.lines().next().unwrap_or(task).to_owned()
            };
            let body = format!(
                "Part of task `{task}`, which changes: {}.",
                repositories.join(", ")
            );
            let new = PrCreate {
                title,
                body,
                base: (base != "HEAD").then_some(base),
                ..PrCreate::default()
            };
            let url = crate::git::create_request(&member.path, new, None, PR_TIMEOUT)?;
            let url = url
                .split_whitespace()
                .rfind(|word| word.starts_with("http"));
            Ok(match url {
                Some(url) => tr_args("task.result.requested", &[("url", Arg::Str(url))]),
                None => tr("task.result.requested_no_url"),
            })
        }
        TaskAction::Refresh | TaskAction::Resume => Ok(String::new()),
    }
}
