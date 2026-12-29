//! The "new workspace" dialog: pick a repository, optionally link an issue or pull request from
//! the forge, choose a branch, base ref (optionally fetched), sparse-checkout preset, first
//! prompt and a queue of prompts, then create the worktree with its included files and trusted
//! setup commands. Creation and setup run on a worker and stream their output into the dialog.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::TextField;
use lumen_input::KeyInput;
use lumen_integrations::forge::tracker_issue;
use lumen_workspace::hooks::{self, HookOutcome, HookStream};
use lumen_workspace::repo_config::{self, RepoSettings, SparsePreset};
use lumen_workspace::task_group::{self, Choice, Made, Problem, ProblemKind, TaskGroup};
use lumen_workspace::worktree_scan::{self, CreateSpec, SetupSummary};

use super::attach::{LinkRefKind, WorkspaceLink};
use super::dialog::{NavOverlay, edit_field, field, multi_field};
use super::link::LinkedItem;
use crate::State;
use crate::status::StatusMessage;

/// The hook event that runs after a worktree is created.
const SETUP_EVENT: &str = hooks::SETUP_EVENT;
/// Most prompts one creation can queue.
const MAX_QUEUED_PROMPTS: usize = 8;
/// Longest prompt kept in the queue, in characters.
const MAX_QUEUED_CHARS: usize = 2_000;
/// Output lines the worker keeps for the dialog panel.
const MAX_LOG_LINES: usize = 120;
/// Output lines the dialog draws.
const LOG_LINES_SHOWN: usize = 6;
/// Longest log line shown, in characters.
const MAX_LOG_LINE_CHARS: usize = 160;

/// A control of the dialog, in tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateField {
    Repo,
    Link,
    Name,
    Branch,
    Base,
    Prompt,
    Queue,
    Sparse,
    Setup,
}

impl CreateField {
    /// Tab order, top to bottom as the dialog lays the controls out.
    const ORDER: [Self; 9] = [
        Self::Repo,
        Self::Link,
        Self::Name,
        Self::Prompt,
        Self::Branch,
        Self::Base,
        Self::Setup,
        Self::Sparse,
        Self::Queue,
    ];

    fn step(self, forward: bool, visible: impl Fn(Self) -> bool) -> Self {
        let count = Self::ORDER.len();
        let at = Self::ORDER.iter().position(|f| *f == self).unwrap_or(0);
        for offset in 1..=count {
            let index = if forward {
                (at + offset) % count
            } else {
                (at + count - offset % count) % count
            };
            let field = Self::ORDER[index];
            if visible(field) {
                return field;
            }
        }
        self
    }
}

/// What the New workspace dialog starts in the new worktree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceAgent {
    Chat,
    Cli(String),
    Blank,
}

/// A field's text split at its caret (preedit included before the caret), for drawing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldView {
    pub before: String,
    pub after: String,
    /// Byte range of the IME preedit at the end of `before`, when composing.
    pub preedit: Option<std::ops::Range<usize>>,
}

impl FieldView {
    pub(crate) fn of(field: &TextField) -> Self {
        let display = crate::composer_field::field::field_display(field, false);
        let text = display.text;
        let caret = display.caret.min(text.len());
        let (before, after) = text.split_at(caret);
        let preedit = display.preedit.map(|range| range.start..caret);
        Self {
            before: before.to_owned(),
            after: after.to_owned(),
            preedit,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }

    /// The whole field text.
    pub fn text(&self) -> String {
        format!("{}{}", self.before, self.after)
    }
}

/// The `Create from` tab: one smart field, GitHub work items, a base branch, or a plain name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceTab {
    #[default]
    Smart,
    Github,
    Branch,
    Name,
}

/// What the dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWorkspaceView {
    pub repo_name: String,
    pub repo_path: String,
    pub repo_count: usize,
    pub link: FieldView,
    /// `Issue #42 · Title` once a link resolved.
    pub link_status: Option<String>,
    pub link_error: Option<String>,
    pub linking: bool,
    pub name: FieldView,
    pub base: FieldView,
    pub prompt: FieldView,
    pub queue: FieldView,
    /// Prompts already added to the queue.
    pub queued: Vec<String>,
    pub focus: CreateField,
    pub advanced_open: bool,
    pub more_open: bool,
    pub from_link: bool,
    pub tab: SourceTab,
    /// An agent starts in the new worktree (`Agent` is not `Blank Terminal`).
    pub agent_on: bool,
    /// The installed CLI that runs it; `None` is Lumen's own chat.
    pub agent_cli: Option<String>,
    /// The agent list is open.
    pub agent_menu: bool,
    /// Every choice the list offers: `(id, label)`, chat first and blank terminal last.
    pub agent_choices: Vec<(WorkspaceAgent, String)>,
    /// Keep the dialog open after creating, for the next worktree.
    pub create_more: bool,
    /// The branch the worktree gets.
    pub branch: String,
    /// The same, as the editable field draws it.
    pub branch_field: FieldView,
    /// Where the worktree is created.
    pub destination: String,
    /// Branches the base can cycle through.
    pub branch_count: usize,
    /// Sparse-checkout preset in effect (`Full checkout` or the preset name and paths).
    pub preset_label: String,
    /// Configured sparse presets available in this repository.
    pub preset_count: usize,
    /// Fetch the base ref from the remote before branching.
    pub fetch_base: bool,
    pub include_entries: usize,
    pub include_globs: usize,
    pub hook_commands: usize,
    pub setup_script: bool,
    pub script_trusted: bool,
    /// Commits the base branch is missing from its remote, when it would be branched from as is.
    pub base_behind: Option<usize>,
    pub run_setup: bool,
    pub error: Option<String>,
    /// Why Create is disabled (empty name, existing directory, ...).
    pub problem: Option<String>,
    pub creating: bool,
    /// The step the worker is on.
    pub progress: String,
    /// Recent setup output lines, newest last.
    pub log: Vec<String>,
    /// Cancel was requested and the setup is stopping.
    pub cancelling: bool,
    /// Other projects that can join the task; empty when there is only one.
    pub also: Vec<AlsoProject>,
    /// The other-projects list is open.
    pub also_open: bool,
}

/// A project that can take the same branch as the chosen one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlsoProject {
    pub name: String,
    pub root: String,
    pub selected: bool,
    /// A plain folder cannot join.
    pub git: bool,
    /// The branch and folder it would get, or why it cannot get them.
    pub detail: String,
    pub failed: bool,
}

struct Created {
    path: PathBuf,
    warnings: Vec<String>,
    /// A task across projects with repositories still missing: show its view.
    incomplete: Option<String>,
}

impl Created {
    /// One worktree on its own.
    fn one(path: PathBuf, warnings: Vec<String>) -> Self {
        Self {
            path,
            warnings,
            incomplete: None,
        }
    }
}

struct CreateRun {
    job: Job<Result<Created, String>>,
    progress: Arc<Mutex<String>>,
    name: String,
    branch: String,
    prompt: String,
    queued: Vec<String>,
}

/// What the dialog learns about a repository off the UI thread.
struct RepoBranches {
    default: String,
    branches: Vec<String>,
    has_remote: bool,
    /// Local branches behind their remote, with the number of missing commits.
    behind: std::collections::BTreeMap<String, usize>,
}

type BranchJob = (PathBuf, Job<RepoBranches>);
type LinkJob = Job<Result<LinkedItem, String>>;

/// Bounded output of the creation/setup worker.
#[derive(Debug, Default)]
struct SetupLog {
    lines: VecDeque<String>,
}

impl SetupLog {
    fn push(&mut self, line: &str) {
        let text: String = line.chars().take(MAX_LOG_LINE_CHARS).collect();
        if self.lines.len() >= MAX_LOG_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(text);
    }

    fn recent(&self, count: usize) -> Vec<String> {
        let skip = self.lines.len().saturating_sub(count);
        self.lines.iter().skip(skip).cloned().collect()
    }
}

pub(crate) struct CreateState {
    pub(crate) repos: Vec<PathBuf>,
    pub(crate) repo: usize,
    /// Worktree the created one nests under (New Child Worktree).
    pub(crate) parent: Option<String>,
    pub(crate) branches: Vec<String>,
    pub(crate) name: TextField,
    pub(crate) base: TextField,
    pub(crate) prompt: TextField,
    pub(crate) link: TextField,
    pub(crate) queue: TextField,
    /// Other repositories the task spans.
    also: BTreeSet<PathBuf>,
    also_open: bool,
    pub(crate) base_touched: bool,
    pub(crate) focus: CreateField,
    /// `Advanced` section open (base branch and setup rows).
    pub(crate) advanced: bool,
    /// `More options` open inside Advanced (prompt queue and sparse checkout).
    pub(crate) more: bool,
    /// The `Create from` source is an issue or pull request link instead of a name.
    pub(crate) from_link: bool,
    pub(crate) tab: SourceTab,
    pub(crate) agent_on: bool,
    pub(crate) agent_cli: Option<String>,
    pub(crate) agent_menu: bool,
    pub(crate) create_more: bool,
    run_setup: bool,
    setup: SetupSummary,
    problem: Option<String>,
    error: Option<String>,
    /// Local branches behind their remote.
    behind: std::collections::BTreeMap<String, usize>,
    /// The tracker issue the dialog was opened for, attached to the new workspace.
    tracker_link: Option<WorkspaceLink>,
    /// The issue's description and comments being read, and the prompt they replace.
    tracker_job: Option<(String, Job<Option<String>>)>,
    branches_job: Option<BranchJob>,
    run: Option<CreateRun>,
    /// Branch chosen by a linked pull request; `None` follows the Git settings.
    pub(crate) branch: Option<String>,
    /// The branch the worktree gets: suggested from the name until the user edits it.
    pub(crate) branch_field: TextField,
    branch_edited: bool,
    repo_settings: RepoSettings,
    /// Where the worktree goes (Settings > General > Workspace folder), refreshed on every check.
    placement: lumen_workspace::placement::Placement,
    home: Option<PathBuf>,
    script_trusted: bool,
    presets: Vec<SparsePreset>,
    preset: usize,
    fetch_base: bool,
    pub(crate) link_job: Option<LinkJob>,
    pub(crate) linked: Option<LinkedItem>,
    pub(crate) link_error: Option<String>,
    queued: Vec<String>,
    log: Arc<Mutex<SetupLog>>,
    cancel: Arc<AtomicBool>,
}

impl std::fmt::Debug for CreateState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateState")
            .field("repos", &self.repos.len())
            .field("creating", &self.run.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for CreateState {
    fn default() -> Self {
        Self {
            repos: Vec::new(),
            repo: 0,
            parent: None,
            branches: Vec::new(),
            name: field(""),
            base: field(""),
            prompt: multi_field(),
            link: field(""),
            queue: field(""),
            also: BTreeSet::new(),
            also_open: false,
            base_touched: false,
            focus: CreateField::Name,
            advanced: false,
            more: false,
            from_link: false,
            tab: SourceTab::Smart,
            agent_on: false,
            agent_cli: None,
            agent_menu: false,
            create_more: false,
            run_setup: true,
            setup: SetupSummary::default(),
            problem: None,
            error: None,
            branches_job: None,
            behind: Default::default(),
            tracker_link: None,
            tracker_job: None,
            run: None,
            branch: None,
            branch_field: field(""),
            branch_edited: false,
            repo_settings: RepoSettings::default(),
            placement: lumen_workspace::placement::Placement::default(),
            home: None,
            script_trusted: false,
            presets: Vec::new(),
            preset: 0,
            fetch_base: false,
            link_job: None,
            linked: None,
            link_error: None,
            queued: Vec::new(),
            log: Arc::new(Mutex::new(SetupLog::default())),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl CreateState {
    /// Whether the dialog draws the control for `field` (collapsed sections and the inactive
    /// `Create from` source are not in the tab order).
    pub(crate) fn shows(&self, field: CreateField) -> bool {
        match field {
            CreateField::Repo => true,
            CreateField::Prompt => self.agent_on,
            CreateField::Link => self.from_link,
            CreateField::Name => !self.from_link,
            CreateField::Branch | CreateField::Base | CreateField::Setup => self.advanced,
            CreateField::Sparse | CreateField::Queue => self.advanced && self.more,
        }
    }

    pub(crate) fn root(&self) -> Option<&PathBuf> {
        self.repos.get(self.repo)
    }

    fn branch(&self) -> String {
        self.branch_field.text().trim().to_owned()
    }

    fn sparse_paths(&self) -> Vec<String> {
        if self.preset == 0 {
            Vec::new()
        } else {
            self.presets
                .get(self.preset - 1)
                .map(|preset| preset.paths.clone())
                .unwrap_or_default()
        }
    }

    fn spec(&self) -> CreateSpec {
        CreateSpec {
            name: self.name.text().trim().to_owned(),
            branch: self.branch(),
            base: self.base.text().trim().to_owned(),
            fetch: self.fetch_base,
            sparse: self.sparse_paths(),
            include_globs: self.repo_settings.include_globs.clone(),
            placement: self.placement.clone(),
            home: self.home.clone(),
        }
    }
}

impl State {
    /// Open the dialog on the repository the workspace is in (or the first known one).
    pub fn open_new_workspace(&mut self) {
        self.open_new_workspace_in(None, None);
    }

    /// Open the dialog on the project rooted at `root` (a project header's New workspace), and
    /// optionally nest the created worktree under `parent`.
    pub(crate) fn open_new_workspace_in(&mut self, root: Option<&Path>, parent: Option<String>) {
        // A plain folder has no branches to make a worktree from.
        let folder_asked = root.is_some_and(|root| self.is_folder_project(root));
        let mut repos: Vec<PathBuf> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| repo.git)
            .map(|repo| repo.root.clone())
            .collect();
        if folder_asked {
            self.status = StatusMessage::error(lumen_i18n::tr(
                "state.msg.open_a_git_repository_to_create_a_workspace",
            ));
            return;
        }
        if repos.is_empty() {
            match worktree_scan::main_checkout(&self.ws.cwd) {
                Ok(root) => repos.push(root),
                Err(_) => {
                    self.status = StatusMessage::error(lumen_i18n::tr(
                        "state.msg.open_a_git_repository_to_create_a_workspace",
                    ));
                    return;
                }
            }
        }
        let position = |wanted: Option<PathBuf>| {
            wanted.and_then(|root| repos.iter().position(|repo| *repo == root))
        };
        let index = position(root.map(Path::to_path_buf))
            .or_else(|| position(worktree_scan::main_checkout(&self.ws.cwd).ok()))
            .unwrap_or(0);
        let agent_on = self.default_agent_id().is_some();
        let state = CreateState {
            repos,
            repo: index,
            parent,
            run_setup: true,
            agent_on,
            ..CreateState::default()
        };
        self.ws.nav.create = state;
        self.ws.nav.overlay = NavOverlay::NewWorkspace;
        self.create_repo_changed();
    }

    /// The repository changed (opened, cycled): reload what depends on it.
    fn create_repo_changed(&mut self) {
        let Some(root) = self.ws.nav.create.root().cloned() else {
            return;
        };
        let hooks = hooks::event_commands(&self.host.data_dir, &root, SETUP_EVENT);
        let settings = repo_config::load(&root);
        let script_trusted = !settings.setup_script.trim().is_empty()
            && repo_config::load_trusted(&self.host.data_dir, &root).is_some();
        {
            let create = &mut self.ws.nav.create;
            create.setup = worktree_scan::setup_summary(&root, hooks.len());
            create.repo_settings = settings.clone();
            create.script_trusted = script_trusted;
            create.presets = settings.sparse_presets.clone();
            create.preset = 0;
            create.branches.clear();
            create.behind.clear();
            // Fetch first unless it was turned off for this repository; the branch job turns
            // it off again when there is no remote.
            create.fetch_base = !self
                .ws
                .nav
                .list
                .prefs
                .fetch_off
                .contains(root.to_string_lossy().as_ref());
            create.link_job = None;
            create.linked = None;
            create.link_error = None;
            create.branch = None;
            create.branch_edited = false;
            create.queued.clear();
            if !create.base_touched {
                create.base.set_text("");
            }
            create.log = Arc::new(Mutex::new(SetupLog::default()));
            create.cancel = Arc::new(AtomicBool::new(false));
            create.also.remove(&root);
        }
        let work_root = root.clone();
        // The repository's own base wins; the Git settings base fills in when it sets none.
        let settings_base = if settings.default_base.trim().is_empty() {
            self.app.settings_ui.workflow.default_base.trim().to_owned()
        } else {
            settings.default_base.trim().to_owned()
        };
        self.ws.nav.create.branches_job = Some((
            root,
            Job::spawn(lumen_i18n::inherit(move || {
                let default = if settings_base.is_empty() {
                    worktree_scan::default_base(&work_root)
                } else {
                    settings_base
                };
                RepoBranches {
                    default,
                    branches: worktree_scan::branches(&work_root),
                    has_remote: worktree_scan::has_remote(&work_root),
                    behind: worktree_scan::behind_counts(&work_root),
                }
            })),
        ));
        self.create_revalidate();
    }

    /// Fill the open dialog from a Linear or Jira issue. With `fetch`, the description and
    /// comments are read and replace `prompt` when they arrive.
    pub(crate) fn seed_tracker_workspace(
        &mut self,
        source: &str,
        key: &str,
        name: &str,
        url: &str,
        prompt: String,
        fetch: bool,
    ) {
        let create = &mut self.ws.nav.create;
        create.name.set_text(name);
        create.name.move_doc_end(false);
        create.prompt.set_text(&prompt);
        create.prompt.move_doc_end(false);
        create.tracker_link = Some(WorkspaceLink {
            kind: LinkRefKind::Issue,
            number: key.to_owned(),
            url: url.to_owned(),
        });
        if fetch {
            let (source, key) = (source.to_owned(), key.to_owned());
            create.tracker_job = Some((
                prompt,
                Job::spawn(lumen_i18n::inherit(move || {
                    let issue = tracker_issue(&source, &key).ok()?;
                    let comments: Vec<(String, String)> = issue
                        .detail
                        .comments
                        .into_iter()
                        .map(|comment| (comment.author, comment.body))
                        .collect();
                    Some(crate::agent_handoff::issue_prompt(
                        &issue.detail.pr.title,
                        &issue.detail.pr.url,
                        &issue.detail.body,
                        &comments,
                    ))
                })),
            ));
        }
        self.create_revalidate();
    }

    /// The issue or pull request the dialog was opened or filled for.
    fn create_links(&self) -> Vec<WorkspaceLink> {
        let create = &self.ws.nav.create;
        let linked = create.linked.as_ref().map(|item| WorkspaceLink {
            kind: match item.kind {
                super::link::LinkKind::Issue => LinkRefKind::Issue,
                super::link::LinkKind::PullRequest => LinkRefKind::Pr,
            },
            number: item.number.to_string(),
            url: item.url.clone(),
        });
        create.tracker_link.iter().cloned().chain(linked).collect()
    }

    pub(crate) fn create_revalidate(&mut self) {
        self.suggest_new_workspace_branch();
        let placement = self.workspace_placement();
        let home = self.home_for_settings();
        let create = &mut self.ws.nav.create;
        create.placement = placement;
        create.home = home;
        create.problem = match create.root() {
            Some(root) => worktree_scan::validate_spec(root, &create.spec()),
            None => Some("No repository".to_owned()),
        };
    }

    /// Keep the branch field showing what the settings would name, until the user types one.
    fn suggest_new_workspace_branch(&mut self) {
        if self.ws.nav.create.branch_edited {
            return;
        }
        let create = &self.ws.nav.create;
        let branch = create.branch.clone().unwrap_or_else(|| {
            match (create.root(), create.name.text().trim()) {
                (Some(root), name) if !name.is_empty() => self.default_branch(root, name),
                _ => String::new(),
            }
        });
        let field = &mut self.ws.nav.create.branch_field;
        if field.text() != branch {
            field.set_text(&branch);
            field.move_doc_end(false);
        }
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn new_workspace_view(&self) -> Option<NewWorkspaceView> {
        if self.ws.nav.overlay != NavOverlay::NewWorkspace {
            return None;
        }
        let create = &self.ws.nav.create;
        let root = create.root()?;
        let destination = create
            .spec()
            .destination(root)
            .map(|path| {
                crate::util::tilde_display(&path, lumen_common::host::home_dir().as_deref())
            })
            .unwrap_or_default();
        let progress = create
            .run
            .as_ref()
            .and_then(|run| run.progress.lock().ok().map(|text| text.clone()))
            .unwrap_or_default();
        let preset_label = if create.preset == 0 {
            lumen_i18n::tr("korean.msg.full_checkout")
        } else {
            create
                .presets
                .get(create.preset - 1)
                .map(|preset| {
                    let paths = preset.paths.join(", ");
                    format!("{} — {}", preset.name, paths)
                })
                .unwrap_or_else(|| "Full checkout".to_owned())
        };
        let log = create
            .log
            .lock()
            .ok()
            .map(|log| log.recent(LOG_LINES_SHOWN))
            .unwrap_or_default();
        Some(NewWorkspaceView {
            repo_name: root
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            repo_path: crate::util::tilde_display(root, lumen_common::host::home_dir().as_deref()),
            repo_count: create.repos.len(),
            link: FieldView::of(&create.link),
            link_status: create.linked.as_ref().map(LinkedItem::label),
            link_error: create.link_error.clone(),
            linking: create.link_job.is_some(),
            name: FieldView::of(&create.name),
            base: FieldView::of(&create.base),
            prompt: FieldView::of(&create.prompt),
            queue: FieldView::of(&create.queue),
            queued: create.queued.clone(),
            focus: create.focus,
            advanced_open: create.advanced,
            more_open: create.more,
            from_link: create.from_link,
            tab: create.tab,
            agent_on: create.agent_on,
            agent_cli: create.agent_cli.clone(),
            agent_menu: create.agent_menu,
            agent_choices: self.new_workspace_agent_choices(),
            create_more: create.create_more,
            branch: create.branch(),
            branch_field: FieldView::of(&create.branch_field),
            destination,
            branch_count: create.branches.len(),
            preset_label,
            preset_count: create.presets.len(),
            fetch_base: create.fetch_base,
            base_behind: (!create.fetch_base)
                .then(|| create.behind.get(create.base.text().trim()).copied())
                .flatten()
                .filter(|count| *count > 0),
            include_entries: create.setup.include_entries,
            include_globs: create.setup.include_globs,
            hook_commands: create.setup.hook_commands,
            setup_script: create.setup.setup_script,
            script_trusted: create.script_trusted,
            run_setup: create.run_setup,
            error: create.error.clone(),
            problem: create.problem.clone(),
            creating: create.run.is_some(),
            progress,
            log,
            cancelling: create.cancel.load(Ordering::SeqCst),
            also: self.also_projects(),
            also_open: create.also_open,
        })
    }

    /// Every other project of the sidebar, with what the task would create in the chosen ones.
    fn also_projects(&self) -> Vec<AlsoProject> {
        let create = &self.ws.nav.create;
        let Some(primary) = create.root() else {
            return Vec::new();
        };
        let name = create.name.text().trim().to_owned();
        let home = lumen_common::host::home_dir();
        self.ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| repo.root != *primary)
            .map(|repo| {
                let selected = create.also.contains(&repo.root);
                let (detail, failed) = if !repo.git {
                    (lumen_i18n::tr("task.dialog.not_git"), true)
                } else if selected && !name.is_empty() {
                    let spec = CreateSpec {
                        name: name.clone(),
                        branch: self.task_branch(&repo.root, &name),
                        placement: create.placement.clone(),
                        home: create.home.clone(),
                        ..CreateSpec::default()
                    };
                    let path = spec.destination(&repo.root).unwrap_or_default();
                    if path.exists() {
                        let problem = Problem {
                            label: String::new(),
                            kind: ProblemKind::FolderExists(path),
                        };
                        (problem_text(&problem), true)
                    } else {
                        let path = crate::util::tilde_display(&path, home.as_deref());
                        (format!("{} · {path}", spec.branch), false)
                    }
                } else {
                    (
                        crate::util::tilde_display(&repo.root, home.as_deref()),
                        false,
                    )
                };
                AlsoProject {
                    name: repo
                        .root
                        .file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                    root: repo.root.to_string_lossy().into_owned(),
                    selected,
                    git: repo.git,
                    detail,
                    failed,
                }
            })
            .collect()
    }

    /// The branch `repo` gets in a task across projects: the typed one, else its default.
    fn task_branch(&self, repo: &Path, name: &str) -> String {
        if self.ws.nav.create.branch_edited {
            self.ws.nav.create.branch()
        } else {
            self.default_branch(repo, name)
        }
    }

    /// The branch prefix of the Git settings; a repository's own setting wins over it.
    pub(crate) fn task_prefix(&self) -> String {
        let user = self
            .settings_ui()
            .git()
            .user()
            .to_lowercase()
            .replace(' ', "-");
        self.settings_ui().workflow().branch_prefix_for(&user)
    }

    /// The branch a new worktree of `repo` named `name` gets, from the New workspace dialog and
    /// `/worktree new` alike: the repository's own prefix, else the branch name pattern, else
    /// the Git settings prefix.
    pub(crate) fn default_branch(&self, repo: &Path, name: &str) -> String {
        let own = repo_config::load(repo).branch_prefix;
        if !own.is_empty() {
            return format!("{own}{name}");
        }
        let user = self
            .settings_ui()
            .git()
            .user()
            .to_lowercase()
            .replace(' ', "-");
        let date = crate::pane_prefs::ymd(lumen_core::timeutil::now_secs());
        self.pane_prefs()
            .branch_from_template(name, &date, &user)
            .unwrap_or_else(|| format!("{}{name}", self.task_prefix()))
    }

    /// Scenes: open the other-projects list with the first two git projects chosen.
    pub(super) fn seed_scene_task_choices(&mut self) {
        // One more repository and one plain folder, so both kinds of row are drawn.
        for (root, git) in [("/work/harbor-web", true), ("/work/notes", false)] {
            self.ws.nav.list.repos.push(super::list::ScanRepo {
                root: PathBuf::from(root),
                base: "main".to_owned(),
                hidden: Vec::new(),
                git,
                extras: Default::default(),
                items: Vec::new(),
            });
        }
        let primary = self.ws.nav.create.root().cloned();
        let others: BTreeSet<PathBuf> = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .filter(|repo| repo.git && Some(&repo.root) != primary.as_ref())
            .take(2)
            .map(|repo| repo.root.clone())
            .collect();
        self.ws.nav.create.also = others;
        self.ws.nav.create.also_open = true;
    }

    /// Open or close the list of other projects.
    pub fn new_workspace_toggle_also_list(&mut self) {
        self.ws.nav.create.also_open = !self.ws.nav.create.also_open;
    }

    /// Add the project at `root` to the task, or take it out.
    pub fn new_workspace_toggle_also(&mut self, root: &str) {
        let root = PathBuf::from(root);
        let joins = self
            .ws
            .nav
            .list
            .repos
            .iter()
            .any(|repo| repo.git && repo.root == root);
        let create = &mut self.ws.nav.create;
        if create.run.is_some() || !joins {
            return;
        }
        if !create.also.remove(&root) && create.also.len() + 1 < task_group::MAX_MEMBERS {
            create.also.insert(root);
        }
        create.error = None;
    }

    /// Focus `field`, opening the collapsed section or `Create from` source that holds it.
    pub fn new_workspace_focus(&mut self, field: CreateField) {
        let create = &mut self.ws.nav.create;
        match field {
            CreateField::Link => {
                create.from_link = true;
                create.tab = SourceTab::Github;
            }
            CreateField::Name => {
                create.from_link = false;
                if matches!(create.tab, SourceTab::Github | SourceTab::Branch) {
                    create.tab = SourceTab::Smart;
                }
            }
            CreateField::Branch | CreateField::Base | CreateField::Setup => create.advanced = true,
            CreateField::Sparse | CreateField::Queue => {
                create.advanced = true;
                create.more = true;
            }
            CreateField::Prompt => create.agent_on = true,
            CreateField::Repo => {}
        }
        create.focus = field;
    }

    /// Open or close `Advanced`; focus leaves a field that disappears with it.
    pub fn new_workspace_toggle_advanced(&mut self) {
        let create = &mut self.ws.nav.create;
        create.advanced = !create.advanced;
        if !create.shows(create.focus) {
            create.focus = CreateField::Name;
        }
    }

    /// Open or close `More options` (it only exists inside an open `Advanced`).
    pub fn new_workspace_toggle_more(&mut self) {
        let create = &mut self.ws.nav.create;
        create.more = !create.more;
        if !create.shows(create.focus) {
            create.focus = CreateField::Setup;
        }
    }

    /// Pick a `Create from` tab. `Branch` leaves the field as it is and edits the base.
    pub fn new_workspace_set_tab(&mut self, tab: SourceTab) {
        match tab {
            SourceTab::Github => self.new_workspace_focus(CreateField::Link),
            SourceTab::Smart | SourceTab::Name => {
                self.new_workspace_focus(CreateField::Name);
                self.ws.nav.create.tab = tab;
            }
            SourceTab::Branch => {
                self.new_workspace_focus(CreateField::Name);
                self.ws.nav.create.tab = SourceTab::Branch;
            }
        }
    }

    /// Open Settings on the pane that lists run targets (`Run on`).
    pub fn new_workspace_open_targets(&mut self) {
        self.ws.nav.overlay = NavOverlay::None;
        self.show_settings_pane(crate::SettingsPane::Remote);
    }

    /// Open Settings on the agent pane (the sliders beside `Agent`).
    pub fn new_workspace_open_agent_settings(&mut self) {
        self.ws.nav.overlay = NavOverlay::None;
        self.show_settings_pane(crate::SettingsPane::Agent);
    }

    /// Switch between `Blank Terminal` and starting an agent with a prompt.
    pub fn new_workspace_toggle_agent(&mut self) {
        let create = &mut self.ws.nav.create;
        create.agent_on = !create.agent_on;
        create.focus = if create.agent_on {
            CreateField::Prompt
        } else {
            CreateField::Name
        };
    }

    /// Open or close the agent list.
    pub fn new_workspace_toggle_agent_menu(&mut self) {
        self.ws.nav.create.agent_menu = !self.ws.nav.create.agent_menu;
    }

    pub fn new_workspace_pick_agent(&mut self, choice: WorkspaceAgent) {
        let create = &mut self.ws.nav.create;
        create.agent_on = choice != WorkspaceAgent::Blank;
        create.agent_cli = match choice {
            WorkspaceAgent::Cli(id) => Some(id),
            WorkspaceAgent::Chat | WorkspaceAgent::Blank => None,
        };
        create.agent_menu = false;
        create.focus = if create.agent_on {
            CreateField::Prompt
        } else {
            CreateField::Name
        };
    }

    fn new_workspace_agent_choices(&self) -> Vec<(WorkspaceAgent, String)> {
        let mut choices = vec![(WorkspaceAgent::Chat, lumen_i18n::tr("newws.agent_chat"))];
        choices.extend(
            self.agent_clis()
                .iter()
                .filter(|cli| {
                    cli.status.installed() && self.fleet.agent_launch.prefs.agent_enabled(cli.id)
                })
                .map(|cli| (WorkspaceAgent::Cli(cli.id.to_owned()), cli.name.to_owned())),
        );
        choices.push((WorkspaceAgent::Blank, lumen_i18n::tr("newws.agent_blank")));
        choices
    }

    /// Keep the dialog open after Create.
    pub fn new_workspace_toggle_create_more(&mut self) {
        self.ws.nav.create.create_more = !self.ws.nav.create.create_more;
    }

    /// Step to the next (`1`) or previous (`-1`) repository.
    pub fn new_workspace_cycle_repo(&mut self, delta: i32) {
        let count = self.ws.nav.create.repos.len();
        if count < 2 || self.ws.nav.create.run.is_some() {
            return;
        }
        let next = (self.ws.nav.create.repo as i32 + delta).rem_euclid(count as i32) as usize;
        self.ws.nav.create.repo = next;
        self.create_repo_changed();
    }

    pub fn new_workspace_toggle_setup(&mut self) {
        if self.ws.nav.create.run.is_none() {
            self.ws.nav.create.run_setup = !self.ws.nav.create.run_setup;
        }
    }

    /// Fetch the base branch from the remote before creating the worktree, or stop fetching.
    pub fn new_workspace_toggle_fetch(&mut self) {
        if self.ws.nav.create.run.is_some() {
            return;
        }
        let on = !self.ws.nav.create.fetch_base;
        self.ws.nav.create.fetch_base = on;
        // Remembered per repository.
        if let Some(root) = self.ws.nav.create.root() {
            let root = root.to_string_lossy().into_owned();
            if on {
                self.ws.nav.list.prefs.fetch_off.remove(&root);
            } else {
                self.ws.nav.list.prefs.fetch_off.insert(root);
            }
            self.save_nav_prefs();
        }
    }

    /// Step through "Full checkout" and the repository's sparse-checkout presets.
    pub fn new_workspace_cycle_sparse(&mut self, delta: i32) {
        if self.ws.nav.create.run.is_some() {
            return;
        }
        let count = self.ws.nav.create.presets.len() as i32 + 1;
        self.ws.nav.create.preset =
            (self.ws.nav.create.preset as i32 + delta).rem_euclid(count) as usize;
        self.create_revalidate();
    }

    /// Add the text of the queue field as the next queued prompt.
    pub fn new_workspace_add_queued_prompt(&mut self) {
        if self.ws.nav.create.run.is_some() {
            return;
        }
        let text = self.ws.nav.create.queue.text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if text.chars().count() > MAX_QUEUED_CHARS {
            self.ws.nav.create.error = Some(lumen_i18n::tr_with(
                "korean.msg.a_queued_prompt_must_be_at_most_characte",
                &[("MAX_QUEUED_CHARS", &MAX_QUEUED_CHARS)],
            ));
            return;
        }
        if self.ws.nav.create.queued.len() >= MAX_QUEUED_PROMPTS {
            self.ws.nav.create.error = Some(lumen_i18n::tr_with(
                "korean.msg.at_most_prompts_can_be_queued",
                &[("MAX_QUEUED_PROMPTS", &MAX_QUEUED_PROMPTS)],
            ));
            return;
        }
        self.ws.nav.create.queued.push(text);
        self.ws.nav.create.queue.set_text("");
        self.ws.nav.create.queue.move_doc_end(false);
        self.ws.nav.create.error = None;
    }

    /// The base-branch chip: step to the next (`1`) or previous (`-1`) known branch.
    pub fn new_workspace_cycle_base(&mut self, delta: i32) {
        if self.ws.nav.create.run.is_none() {
            self.create_cycle_base(delta);
            self.create_revalidate();
        }
    }

    /// Step through the known branches for the base field.
    fn create_cycle_base(&mut self, delta: i32) {
        let create = &mut self.ws.nav.create;
        if create.branches.is_empty() {
            return;
        }
        let count = create.branches.len() as i32;
        let next = match create.branches.iter().position(|b| b == create.base.text()) {
            Some(index) => (index as i32 + delta).rem_euclid(count),
            None if delta > 0 => 0,
            None => count - 1,
        } as usize;
        let value = create.branches[next].clone();
        create.base.set_text(&value);
        create.base.move_doc_end(false);
        create.base_touched = true;
    }

    /// Keys while the dialog is open; always consumed.
    pub(super) fn new_workspace_key(&mut self, key: &KeyInput) {
        if self.ws.nav.create.run.is_some() {
            if matches!(key, KeyInput::Escape) {
                self.cancel_new_workspace_setup();
            }
            return;
        }
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Tab => {
                let create = &self.ws.nav.create;
                self.ws.nav.create.focus = create.focus.step(true, |f| create.shows(f));
            }
            KeyInput::BackTab => {
                let create = &self.ws.nav.create;
                self.ws.nav.create.focus = create.focus.step(false, |f| create.shows(f));
            }
            KeyInput::Enter => match self.ws.nav.create.focus {
                CreateField::Link if !self.ws.nav.create.link.text().trim().is_empty() => {
                    self.new_workspace_lookup_link();
                }
                CreateField::Queue if !self.ws.nav.create.queue.text().trim().is_empty() => {
                    self.new_workspace_add_queued_prompt();
                }
                _ => self.submit_new_workspace(),
            },
            _ => self.create_edit_key(key),
        }
    }

    fn create_edit_key(&mut self, key: &KeyInput) {
        if self
            .composer
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key.ends_with("newws.cancel") || key.ends_with("newws.create"))
        {
            return;
        }
        let focus = self.ws.nav.create.focus;
        match (focus, key) {
            (CreateField::Repo, KeyInput::Left | KeyInput::Up) => self.new_workspace_cycle_repo(-1),
            (CreateField::Repo, KeyInput::Right | KeyInput::Down) => {
                self.new_workspace_cycle_repo(1);
            }
            (CreateField::Setup, KeyInput::Text(text)) if text == " " => {
                self.new_workspace_toggle_setup();
            }
            (CreateField::Setup, KeyInput::Left | KeyInput::Right) => {
                self.new_workspace_toggle_setup();
            }
            (CreateField::Sparse, KeyInput::Left | KeyInput::Up) => {
                self.new_workspace_cycle_sparse(-1);
            }
            (CreateField::Sparse, KeyInput::Right | KeyInput::Down) => {
                self.new_workspace_cycle_sparse(1);
            }
            (CreateField::Sparse, KeyInput::Text(text)) if text == " " => {
                self.new_workspace_cycle_sparse(1);
            }
            (CreateField::Link, _) => {
                if edit_field(&mut self.ws.nav.create.link, key) {
                    self.ws.nav.create.link_error = None;
                    self.ws.nav.create.linked = None;
                    self.ws.nav.create.branch = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Name, _) => {
                if edit_field(&mut self.ws.nav.create.name, key) {
                    self.ws.nav.create.error = None;
                    self.ws.nav.create.branch = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Branch, _) => {
                if edit_field(&mut self.ws.nav.create.branch_field, key) {
                    self.ws.nav.create.branch_edited = true;
                    self.ws.nav.create.error = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Base, KeyInput::Up) => self.create_cycle_base(-1),
            (CreateField::Base, KeyInput::Down) => self.create_cycle_base(1),
            (CreateField::Base, _) => {
                if edit_field(&mut self.ws.nav.create.base, key) {
                    self.ws.nav.create.base_touched = true;
                    self.ws.nav.create.error = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Prompt, KeyInput::Newline) => {
                self.ws.nav.create.prompt.insert_newline();
            }
            (CreateField::Prompt, _) => {
                edit_field(&mut self.ws.nav.create.prompt, key);
            }
            (CreateField::Queue, KeyInput::Newline) => {
                self.new_workspace_add_queued_prompt();
            }
            (CreateField::Queue, key) if edit_field(&mut self.ws.nav.create.queue, key) => {
                self.ws.nav.create.error = None;
            }
            _ => {}
        }
    }

    /// Stop the running setup (the worktree stays; the command is killed).
    pub fn cancel_new_workspace_setup(&mut self) {
        if self.ws.nav.create.run.is_some() {
            self.ws.nav.create.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Create the worktree now (Enter, or the Create button).
    pub fn submit_new_workspace(&mut self) {
        if self.ws.nav.overlay != NavOverlay::NewWorkspace || self.ws.nav.create.run.is_some() {
            return;
        }
        let update_base = self.settings_ui().workflow().update_local_base_branch;
        self.create_revalidate();
        let (root, spec, run_setup, mut queued, prompt) = {
            let create = &mut self.ws.nav.create;
            if let Some(problem) = create.problem.clone() {
                create.error = Some(problem);
                return;
            }
            let Some(root) = create.root().cloned() else {
                return;
            };
            let mut queued = create.queued.clone();
            let pending = create.queue.text().trim().to_owned();
            if !pending.is_empty() && queued.len() < MAX_QUEUED_PROMPTS {
                queued.push(pending);
            }
            let prompt = if create.agent_on {
                create.prompt.text().trim().to_owned()
            } else {
                String::new()
            };
            let spec = create.spec();
            create.error = None;
            create.cancel.store(false, Ordering::SeqCst);
            if let Ok(mut log) = create.log.lock() {
                log.lines.clear();
            }
            (root, spec, create.run_setup, queued, prompt)
        };
        if queued.len() > MAX_QUEUED_PROMPTS {
            queued.truncate(MAX_QUEUED_PROMPTS);
        }
        if !self.ws.nav.create.also.is_empty() {
            self.submit_task(root, spec, run_setup, update_base, queued, prompt);
            return;
        }
        let create = &mut self.ws.nav.create;
        let progress = Arc::new(Mutex::new(
            if spec.fetch {
                lumen_i18n::tr("korean.msg.fetching_the_base_ref_and_creating_the_w")
            } else {
                lumen_i18n::tr("korean.msg.creating_the_worktree")
            }
            .to_owned(),
        ));
        let worker_progress = Arc::clone(&progress);
        let data_dir = self.host.data_dir.clone();
        let (name, branch) = (spec.name.clone(), spec.branch.clone());
        let log = Arc::clone(&create.log);
        let cancel = Arc::clone(&create.cancel);
        create.run = Some(CreateRun {
            job: Job::spawn(lumen_i18n::inherit(move || {
                // Best effort: the workspace is still created when the base cannot be refreshed.
                let stale = update_base
                    .then(|| worktree_scan::update_local_base(&root, &spec.base).err())
                    .flatten();
                create_worker(
                    &root,
                    &spec,
                    run_setup,
                    &data_dir,
                    &worker_progress,
                    &log,
                    &cancel,
                )
                .map(|mut created| {
                    created.warnings.extend(stale.map(|err| err.to_string()));
                    created
                })
            })),
            progress,
            name,
            branch,
            prompt,
            queued,
        });
    }

    /// Create the same branch in the chosen repository and every other selected one.
    fn submit_task(
        &mut self,
        root: PathBuf,
        spec: CreateSpec,
        run_setup: bool,
        update_base: bool,
        queued: Vec<String>,
        prompt: String,
    ) {
        let prefix = self.task_prefix();
        let settings_base = self.settings_ui().workflow().default_base.trim().to_owned();
        let mut choices = vec![Choice {
            repo: root,
            base: spec.base.clone(),
            default_prefix: prefix.clone(),
            fetch: spec.fetch,
            sparse: spec.sparse.clone(),
            branch: String::new(),
        }];
        choices.extend(self.ws.nav.create.also.iter().map(|repo| {
            let own = repo_config::load(repo).default_base;
            Choice {
                repo: repo.clone(),
                base: if own.trim().is_empty() {
                    settings_base.clone()
                } else {
                    String::new()
                },
                default_prefix: prefix.clone(),
                fetch: !self
                    .ws
                    .nav
                    .list
                    .prefs
                    .fetch_off
                    .contains(repo.to_string_lossy().as_ref()),
                sparse: Vec::new(),
                branch: String::new(),
            }
        }));
        let data_dir = self.host.data_dir.clone();
        let name = spec.name.clone();
        for choice in &mut choices {
            choice.branch = self.task_branch(&choice.repo, &name);
        }
        let branch = spec.branch.clone();
        let create = &mut self.ws.nav.create;
        let progress = Arc::new(Mutex::new(lumen_i18n::tr(
            "korean.msg.creating_the_worktree",
        )));
        let worker_progress = Arc::clone(&progress);
        let log = Arc::clone(&create.log);
        let cancel = Arc::clone(&create.cancel);
        let task_name = name.clone();
        create.run = Some(CreateRun {
            job: Job::spawn(lumen_i18n::inherit(move || {
                let group = task_group::plan(
                    &data_dir,
                    &task_name,
                    &choices,
                    &spec.placement,
                    spec.home.as_deref(),
                )
                .map_err(|problems| {
                    problems
                        .iter()
                        .map(problem_text)
                        .collect::<Vec<_>>()
                        .join(" · ")
                })?;
                task_group::begin(&data_dir, &group).map_err(|err| err.to_string())?;
                let report = task_group::run(
                    &data_dir,
                    &task_name,
                    spec.home.as_deref(),
                    &cancel,
                    &mut |member, spec| {
                        // Best effort, as for a single worktree.
                        let stale = update_base
                            .then(|| {
                                worktree_scan::update_local_base(&member.repo, &spec.base).err()
                            })
                            .flatten();
                        if let Ok(mut log) = log.lock() {
                            log.push(&format!("— {} —", member.label));
                        }
                        create_worker(
                            &member.repo,
                            spec,
                            run_setup,
                            &data_dir,
                            &worker_progress,
                            &log,
                            &cancel,
                        )
                        .map(|mut created| {
                            created.warnings.extend(stale.map(|err| err.to_string()));
                            Made {
                                path: created.path,
                                warnings: created.warnings,
                            }
                        })
                    },
                )
                .map_err(|err| err.to_string())?;
                task_result(&data_dir, report)
            })),
            progress,
            name,
            branch,
            prompt,
            queued,
        });
    }

    pub(super) fn poll_create(&mut self) -> bool {
        let mut changed = false;
        if let Some((seed, job)) = self.ws.nav.create.tracker_job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.create.tracker_job = Some((seed, job)),
                JobPoll::Done(Some(prompt)) => {
                    // A prompt the user already edited stays.
                    if self.ws.nav.create.prompt.text() == seed {
                        self.ws.nav.create.prompt.set_text(&prompt);
                        self.ws.nav.create.prompt.move_doc_end(false);
                    }
                    changed = true;
                }
                JobPoll::Done(None) | JobPoll::Lost => changed = true,
            }
        }
        if let Some((root, job)) = self.ws.nav.create.branches_job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.create.branches_job = Some((root, job)),
                JobPoll::Done(RepoBranches {
                    default,
                    branches,
                    has_remote,
                    behind,
                }) => {
                    if self.ws.nav.create.root() == Some(&root) {
                        self.ws.nav.create.branches = branches;
                        self.ws.nav.create.behind = behind;
                        if !has_remote {
                            self.ws.nav.create.fetch_base = false;
                        }
                        if !self.ws.nav.create.base_touched && self.ws.nav.create.base.is_empty() {
                            self.ws.nav.create.base.set_text(&default);
                            self.ws.nav.create.base.move_doc_end(false);
                            self.create_revalidate();
                        }
                        changed = true;
                    }
                }
                JobPoll::Lost => {}
            }
        }
        if let Some(job) = self.ws.nav.create.link_job.take() {
            match job.poll() {
                JobPoll::Pending => self.ws.nav.create.link_job = Some(job),
                JobPoll::Done(Ok(item)) => {
                    self.apply_linked_item(item);
                    changed = true;
                }
                JobPoll::Done(Err(err)) => {
                    self.ws.nav.create.link_error = Some(lumen_i18n::error_text::localize(&err));
                    changed = true;
                }
                JobPoll::Lost => {
                    self.ws.nav.create.link_error = Some(lumen_i18n::tr(
                        "korean.msg.the_forge_lookup_stopped_unexpectedly",
                    ));
                    changed = true;
                }
            }
        }
        if let Some(run) = self.ws.nav.create.run.take() {
            match run.job.poll() {
                JobPoll::Pending => {
                    self.ws.nav.create.run = Some(run);
                    // The step label and output are shown live.
                    changed = true;
                }
                JobPoll::Done(Ok(created)) => {
                    let incomplete = created.incomplete.clone();
                    self.finish_create(&run.name, &run.branch, &run.prompt, &run.queued, created);
                    if let Some(task) = incomplete {
                        // Some repositories are missing: show them, with retry and roll back.
                        self.open_task_group(&task);
                    }
                    changed = true;
                }
                JobPoll::Done(Err(message)) => {
                    self.ws.nav.create.error = Some(lumen_i18n::error_text::localize(&message));
                    changed = true;
                }
                JobPoll::Lost => {
                    self.ws.nav.create.error =
                        Some(lumen_i18n::tr("korean.msg.creating_the_worktree_failed"));
                    changed = true;
                }
            }
        }
        changed
    }

    /// `Create more`: stay in the dialog with empty fields, ready for the next worktree.
    fn finish_create_more(&mut self, name: &str, branch: &str) {
        let create = &mut self.ws.nav.create;
        create.name.set_text("");
        create.link.set_text("");
        create.prompt.set_text("");
        create.queue.set_text("");
        create.queued.clear();
        create.also.clear();
        create.linked = None;
        create.tracker_link = None;
        create.tracker_job = None;
        create.link_error = None;
        create.branch = None;
        create.error = None;
        create.focus = if create.from_link {
            CreateField::Link
        } else {
            CreateField::Name
        };
        self.create_revalidate();
        self.status = worktree_status(name, branch);
        self.save();
    }

    fn finish_create(
        &mut self,
        name: &str,
        branch: &str,
        prompt: &str,
        queued: &[String],
        created: Created,
    ) {
        self.reload_task_groups();
        self.ws.nav.create.also.clear();
        let start_agent = self.ws.nav.create.agent_on;
        let links = self.create_links();
        if !links.is_empty() {
            self.set_workspace_links(&created.path.to_string_lossy(), links);
        }
        if let Some(parent) = self.ws.nav.create.parent.clone() {
            self.nest_workspace(&created.path.to_string_lossy(), &parent);
        }
        self.request_workspace_scan();
        let cli = self.ws.nav.create.agent_cli.clone().filter(|_| start_agent);
        let blank = !start_agent;
        let folder = created.path.clone();
        let mut note = lumen_i18n::tr_with(
            "korean.msg.created_worktree_on_branch",
            &[("cwd", &folder.display()), ("branch", &branch)],
        );
        for warning in &created.warnings {
            note.push_str("\nSetup: ");
            note.push_str(warning);
        }
        let mut prompts: Vec<String> = Vec::new();
        if start_agent && !prompt.is_empty() {
            prompts.push(prompt.to_owned());
        }
        prompts.extend(queued.iter().cloned());
        if self.ws.nav.create.create_more {
            let previous = self.ws.cwd.clone();
            self.finish_create_more(name, branch);
            if let Some(id) = cli {
                // A terminal agent starts in the folder on screen: visit it and come back.
                self.set_workspace(&folder);
                if self.ws.cwd == folder {
                    // A terminal takes one opening message: it carries the follow-ups too.
                    let opening = prompts.join("\n\n");
                    self.launch_agent_cli_with(&id, None, Some(&opening));
                    self.set_workspace(&previous);
                } else if !prompts.is_empty() {
                    self.start_background_chat(name, &folder, note, prompts);
                }
                self.ws.nav.overlay = NavOverlay::NewWorkspace;
            } else if !blank && !prompts.is_empty() {
                self.start_background_chat(name, &folder, note, prompts);
            }
            return;
        }
        self.ws.nav.overlay = NavOverlay::None;
        self.set_workspace(&folder);
        if self.ws.cwd != folder {
            // The switch was refused (an unsaved buffer): the agent still starts over there.
            if !blank && !prompts.is_empty() {
                self.start_background_chat(name, &folder, note, prompts);
            }
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.created_worktree_on_branch_switch_to_it",
                &[("a1", &folder.display()), ("branch", &branch)],
            ));
            return;
        }
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.title = format!("Worktree {name}");
            session.updated = lumen_core::timeutil::now_secs();
        }
        if let Some(id) = self.active_session().map(|session| session.id.clone()) {
            self.note_session_home(&id, &folder);
        }
        self.status = worktree_status(name, branch);
        self.push_system(note);
        if let Some(id) = cli {
            let opening = prompts.join("\n\n");
            self.launch_agent_cli_with(&id, None, Some(&opening));
            return;
        }
        if blank {
            self.run_menu_action(crate::menus::MenuAction::OpenTerminalTab);
        }
        if prompts.is_empty() {
            return;
        }
        let first = prompts.remove(0);
        if blank {
            self.prefill_composer(&first);
        } else if self.enter_would_queue() {
            let session = self.active_session().map(|session| session.id.clone());
            if self.queue_prompt(first, session, Vec::new()) {
                self.push_system(lumen_i18n::tr(
                    "state.msg.message_queued_sends_when_this_turn_ends",
                ));
            }
        } else if self.send_prompt_text(&first) {
            self.push_system(lumen_i18n::tr(
                "korean.msg.started_the_agent_with_your_prompt",
            ));
        } else {
            self.prefill_composer(&first);
            self.push_system(lumen_i18n::tr(
                "korean.msg.prompt_is_in_the_composer_press_enter_to",
            ));
        }
        let session = self.active_session().map(|session| session.id.clone());
        let count = prompts.len();
        for queued in prompts {
            self.queue_prompt(queued, session.clone(), Vec::new());
        }
        if count > 0 {
            self.push_system(lumen_i18n::tr_with(
                "korean.msg.queued_will_run_in_order",
                &[
                    ("count", &count),
                    ("a2", &(if count == 1 { "prompt" } else { "prompts" })),
                ],
            ));
        }
        self.save();
    }

    /// A chat for the new worktree that the view does not switch to: its prompts wait in the
    /// queue and run there as soon as no other turn does.
    fn start_background_chat(
        &mut self,
        name: &str,
        folder: &Path,
        note: String,
        prompts: Vec<String>,
    ) {
        let index = self.new_background_session();
        let Some(session) = self.chats.sessions.get_mut(index) else {
            return;
        };
        session.title = format!("Worktree {name}");
        session.messages.push(crate::model::Msg::system(note));
        let id = session.id.clone();
        self.note_session_home(&id, folder);
        for prompt in prompts {
            self.queue_prompt(prompt, Some(id.clone()), Vec::new());
        }
        self.drain_pending_prompt();
        self.save();
    }

    /// Scenes: fix the branch list and setup facts so a snapshot never waits on git.
    pub(super) fn freeze_new_workspace_for_scene(&mut self, branches: &[&str], hooks: usize) {
        let create = &mut self.ws.nav.create;
        create.branches_job = None;
        create.branches = branches.iter().map(|b| (*b).to_owned()).collect();
        create.setup = SetupSummary {
            include_entries: 2,
            hook_commands: hooks,
            include_globs: 1,
            sparse_presets: 1,
            setup_script: true,
        };
        create.script_trusted = true;
        create.presets = vec![SparsePreset {
            name: "Frontend".to_owned(),
            paths: vec!["apps/web".to_owned(), "packages/ui".to_owned()],
        }];
        create.problem = None;
    }

    pub(super) fn create_pending(&self) -> bool {
        self.ws.nav.create.run.is_some()
            || self.ws.nav.create.branches_job.is_some()
            || self.ws.nav.create.link_job.is_some()
            || self.ws.nav.create.tracker_job.is_some()
    }
}

/// The status line naming a new worktree and its branch.
fn worktree_status(name: &str, branch: &str) -> StatusMessage {
    StatusMessage::info(lumen_i18n::tr_args(
        "state.msg.worktree_name_branch",
        &[
            (
                "name",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&name)),
            ),
            (
                "branch",
                lumen_i18n::Arg::Str(&lumen_i18n::display_arg(&branch)),
            ),
        ],
    ))
}

fn describe_outcome(outcome: &HookOutcome) -> String {
    if outcome.cancelled {
        return format!("`{}` cancelled", outcome.command);
    }
    if outcome.timed_out {
        return format!("`{}` timed out", outcome.command);
    }
    let reason = outcome
        .stderr
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .or_else(|| {
            outcome
                .stdout
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
        })
        .unwrap_or("failed");
    let reason: String = reason.chars().take(120).collect();
    format!("`{}` {reason}", outcome.command)
}

/// One line of setup output into the dialog log, error output marked.
fn log_output(log: &Mutex<SetupLog>, stream: HookStream, line: &str) {
    if let Ok(mut log) = log.lock() {
        if stream == HookStream::Stderr {
            log.push(&format!("! {line}"));
        } else {
            log.push(line);
        }
    }
}

/// Fetch the base before branching from it. A failed fetch (offline, no access) still creates
/// the worktree, from the local base: the returned warning says so.
fn fetch_first(root: &Path, spec: &mut CreateSpec) -> Option<String> {
    if !std::mem::take(&mut spec.fetch) || !worktree_scan::has_remote(root) {
        return None;
    }
    let wanted = if spec.base.trim().is_empty() {
        worktree_scan::default_base(root)
    } else {
        spec.base.trim().to_owned()
    };
    match worktree_scan::fetch_base(root, &wanted) {
        Ok(fetched) => {
            spec.base = fetched;
            None
        }
        Err(err) => Some(lumen_i18n::tr_with(
            "review_loop.create.fetch_failed",
            &[("base", &wanted), ("err", &err.to_string())],
        )),
    }
}

/// Worker half: create the worktree, then run the trusted setup hooks and repository setup
/// script inside it, streaming their output into the dialog log.
fn create_worker(
    root: &Path,
    spec: &CreateSpec,
    run_setup: bool,
    data_dir: &Path,
    progress: &Mutex<String>,
    log: &Mutex<SetupLog>,
    cancel: &AtomicBool,
) -> Result<Created, String> {
    let cancelled = lumen_i18n::tr_source("Setup cancelled");
    let say = |text: &str| {
        if let Ok(mut slot) = progress.lock() {
            text.clone_into(&mut slot);
        }
    };
    let push = |line: &str| {
        if let Ok(mut log) = log.lock() {
            log.push(line);
        }
    };
    let initial = if spec.fetch {
        lumen_i18n::tr("korean.msg.fetching_the_base_ref_and_creating_the_w")
    } else {
        lumen_i18n::tr("korean.msg.creating_the_worktree")
    };
    say(&initial);
    push(&initial);
    let mut spec = spec.clone();
    let mut warnings = Vec::new();
    if let Some(warning) = fetch_first(root, &mut spec) {
        push(&warning);
        warnings.push(warning);
    }
    let spec = &spec;
    let path = worktree_scan::create(root, spec)?;
    push(&lumen_i18n::tr("korean.msg.worktree_created"));
    if !run_setup {
        return Ok(Created::one(path, warnings));
    }
    if cancel.load(Ordering::SeqCst) {
        push(&cancelled);
        warnings.push(cancelled.clone());
        return Ok(Created::one(path, warnings));
    }
    let payload = serde_json::json!({
        "event": SETUP_EVENT,
        "workspace": path.to_string_lossy(),
        "repository": root.to_string_lossy(),
        "branch": spec.branch,
    })
    .to_string();
    let env = lumen_workspace::worktree_env::env_for(data_dir, &path);
    let hooks = hooks::event_hooks(data_dir, root, SETUP_EVENT);
    if !hooks.is_empty() {
        say(&lumen_i18n::tr("korean.msg.running_setup_hooks"));
        push(&lumen_i18n::tr_source("Running setup hooks"));
        let mut sink = |stream, line: &str| log_output(log, stream, line);
        for outcome in hooks::run_commands_streaming(
            &path,
            SETUP_EVENT,
            &payload,
            &env,
            &hooks,
            cancel,
            &mut sink,
        ) {
            if !outcome.ok {
                warnings.push(describe_outcome(&outcome));
            }
        }
        if cancel.load(Ordering::SeqCst) {
            push(&cancelled.clone());
            warnings.push(cancelled.clone());
        }
    }
    let settings = repo_config::load(root);
    let script = settings.setup_script.trim().to_owned();
    if !script.is_empty() {
        if cancel.load(Ordering::SeqCst) {
            if !warnings.contains(&cancelled) {
                warnings.push(cancelled.clone());
            }
        } else if let Some(trusted) = repo_config::load_trusted(data_dir, root) {
            let script = trusted.setup_script.trim().to_owned();
            if !script.is_empty() {
                say(&lumen_i18n::tr(
                    "korean.msg.running_the_repository_setup_script",
                ));
                push(&format!("$ {script}"));
                let mut sink = |stream, line: &str| log_output(log, stream, line);
                let outcome = hooks::run_shell_streaming(
                    &hooks::Script {
                        cwd: &path,
                        command: &script,
                        env: &env,
                    },
                    SETUP_EVENT,
                    &payload,
                    trusted.setup_timeout(),
                    cancel,
                    &mut sink,
                );
                if !outcome.ok {
                    warnings.push(describe_outcome(&outcome));
                }
                if cancel.load(Ordering::SeqCst) {
                    push(&cancelled);
                    warnings.push(cancelled.clone());
                }
            }
        } else {
            let line = lumen_i18n::tr("korean.msg.repository_setup_script_skipped_lumen_re");
            push(&line);
            warnings.push(lumen_i18n::tr_with(
                "korean.msg.trust_it_in_settings_repository",
                &[("line", &line)],
            ));
        }
    }
    if warnings.is_empty() {
        push(&lumen_i18n::tr("korean.msg.setup_finished"));
    } else {
        push("Setup finished with warnings");
    }
    Ok(Created::one(path, warnings))
}

/// The workspace to open after creating a task: its first ready repository. A task where nothing
/// could be created is forgotten, so the dialog can simply be corrected and submitted again.
fn task_result(data_dir: &Path, report: task_group::Report) -> Result<Created, String> {
    let mut warnings: Vec<String> = report
        .warnings
        .iter()
        .map(|(label, warning)| format!("{label}: {warning}"))
        .collect();
    let mut failures = Vec::new();
    for member in &report.group.members {
        if let task_group::MemberState::Failed(reason) = &member.state {
            failures.push(format!("{}: {reason}", member.label));
        }
    }
    let Some(path) = report
        .group
        .members
        .iter()
        .find(|member| member.ready())
        .map(|member| member.path.clone())
    else {
        task_group::forget(data_dir, &report.group.name).map_err(|err| err.to_string())?;
        return Err(if failures.is_empty() {
            lumen_i18n::tr_source("Setup cancelled")
        } else {
            failures.join(" · ")
        });
    };
    warnings.extend(failures);
    Ok(Created {
        path,
        warnings,
        incomplete: (!report.group.complete()).then_some(report.group.name),
    })
}

/// Create the worktrees a task still misses, with the same setup as at first.
pub(super) fn resume_task(
    data_dir: &Path,
    name: &str,
) -> Result<(TaskGroup, Vec<(String, String)>), String> {
    let cancel = AtomicBool::new(false);
    let progress = Mutex::new(String::new());
    let log = Mutex::new(SetupLog::default());
    let report = task_group::run(
        data_dir,
        name,
        lumen_common::host::home_dir().as_deref(),
        &cancel,
        &mut |member, spec| {
            create_worker(&member.repo, spec, true, data_dir, &progress, &log, &cancel).map(
                |created| Made {
                    path: created.path,
                    warnings: created.warnings,
                },
            )
        },
    )
    .map_err(|err| err.to_string())?;
    Ok((report.group, report.warnings))
}

/// A planning problem in the user's language.
fn problem_text(problem: &Problem) -> String {
    use lumen_i18n::{Arg, tr, tr_args};
    let text = match &problem.kind {
        ProblemKind::Count => tr("task.problem.count"),
        ProblemKind::Name => tr("task.problem.name"),
        ProblemKind::TaskExists => tr("task.problem.exists"),
        ProblemKind::Remote => tr("task.problem.remote"),
        ProblemKind::NotGit => tr("task.dialog.not_git"),
        ProblemKind::Duplicate => tr("task.problem.duplicate"),
        ProblemKind::BranchExists(branch) => tr_args(
            "task.problem.branch_exists",
            &[("branch", Arg::Str(branch))],
        ),
        ProblemKind::FolderExists(path) => tr_args(
            "task.problem.folder_exists",
            &[("path", Arg::Str(&path.display().to_string()))],
        ),
        ProblemKind::FolderShared(path) => tr_args(
            "task.problem.folder_shared",
            &[("path", Arg::Str(&path.display().to_string()))],
        ),
        ProblemKind::Invalid(reason) => lumen_i18n::error_text::localize(reason),
    };
    if problem.label.is_empty() {
        text
    } else {
        format!("{}: {text}", problem.label)
    }
}
