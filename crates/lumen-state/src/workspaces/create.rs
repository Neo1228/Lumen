//! The "new workspace" dialog: pick a repository, optionally link an issue or pull request from
//! the forge, choose a branch, base ref (optionally fetched), sparse-checkout preset, first
//! prompt and a queue of prompts, then create the worktree with its included files and trusted
//! setup commands. Creation and setup run on a worker and stream their output into the dialog.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::TextField;
use lumen_input::KeyInput;
use lumen_integrations::forge::tracker_issue;
use lumen_workspace::hooks::{self, HookStream};
use lumen_workspace::repo_config::{self, RepoSettings, SparsePreset};
use lumen_workspace::task_group::{self, Choice, Made, Problem, ProblemKind, TaskGroup};
use lumen_workspace::worktree_scan::{self, CreateSpec, SetupSummary};

use super::dialog::{NavOverlay, edit_field, field, multi_field};
use crate::State;
use crate::status::StatusMessage;
use lumen_integrations::links::LinkedItem;
use lumen_integrations::links::attach::{LinkRefKind, WorkspaceLink};

mod keys;
mod open;
mod submit;
mod view_model;
mod worker;
pub(crate) use self::worker::resume_task;
use self::worker::{create_worker, problem_text, task_result, worktree_status};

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
    started: Instant,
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
