//! The "new workspace" dialog: pick a repository, a base branch and a name, optionally a first
//! prompt, and create the worktree with its `.worktreeinclude` files and trusted setup hooks.
//! Creation runs on a worker and reports its step while it runs.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lumen_core::jobs::{Job, JobPoll};
use lumen_core::textfield::TextField;
use lumen_input::KeyInput;
use lumen_workspace::worktree_scan::{self, CreateSpec, SetupSummary};

use super::dialog::{NavOverlay, edit_field, field, multi_field};
use crate::State;
use crate::status::StatusMessage;

/// The hook event that runs after a worktree is created.
const SETUP_EVENT: &str = "on_worktree_created";

/// A control of the dialog, in tab order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreateField {
    Repo,
    Name,
    Base,
    Prompt,
    Setup,
}

impl CreateField {
    fn next(self) -> Self {
        match self {
            Self::Repo => Self::Name,
            Self::Name => Self::Base,
            Self::Base => Self::Prompt,
            Self::Prompt => Self::Setup,
            Self::Setup => Self::Repo,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Repo => Self::Setup,
            Self::Name => Self::Repo,
            Self::Base => Self::Name,
            Self::Prompt => Self::Base,
            Self::Setup => Self::Prompt,
        }
    }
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
}

/// What the dialog draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewWorkspaceView {
    pub repo_name: String,
    pub repo_path: String,
    pub repo_count: usize,
    pub name: FieldView,
    pub base: FieldView,
    pub prompt: FieldView,
    pub focus: CreateField,
    /// The branch the worktree gets.
    pub branch: String,
    /// Where the worktree is created.
    pub destination: String,
    /// Branches the base can cycle through.
    pub branch_count: usize,
    pub include_entries: usize,
    pub hook_commands: usize,
    pub run_setup: bool,
    pub error: Option<String>,
    /// Why Create is disabled (empty name, existing directory, ...).
    pub problem: Option<String>,
    pub creating: bool,
    /// The step the worker is on.
    pub progress: String,
}

struct Created {
    path: PathBuf,
    warnings: Vec<String>,
}

struct CreateRun {
    job: Job<Result<Created, String>>,
    progress: Arc<Mutex<String>>,
    name: String,
    branch: String,
    prompt: String,
}

type BranchJob = (PathBuf, Job<(String, Vec<String>)>);

pub(crate) struct CreateState {
    pub(crate) repos: Vec<PathBuf>,
    pub(crate) repo: usize,
    pub(crate) branches: Vec<String>,
    pub(crate) name: TextField,
    pub(crate) base: TextField,
    pub(crate) prompt: TextField,
    pub(crate) base_touched: bool,
    pub(crate) focus: CreateField,
    run_setup: bool,
    setup: SetupSummary,
    problem: Option<String>,
    error: Option<String>,
    branches_job: Option<BranchJob>,
    run: Option<CreateRun>,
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
            branches: Vec::new(),
            name: field(""),
            base: field(""),
            prompt: multi_field(),
            base_touched: false,
            focus: CreateField::Name,
            run_setup: true,
            setup: SetupSummary::default(),
            problem: None,
            error: None,
            branches_job: None,
            run: None,
        }
    }
}

impl CreateState {
    fn root(&self) -> Option<&PathBuf> {
        self.repos.get(self.repo)
    }

    fn branch(&self) -> String {
        format!("wt/{}", self.name.text().trim())
    }

    fn spec(&self) -> CreateSpec {
        CreateSpec {
            name: self.name.text().trim().to_owned(),
            branch: self.branch(),
            base: self.base.text().trim().to_owned(),
        }
    }
}

impl State {
    /// Open the dialog on the repository the workspace is in (or the first known one).
    pub fn open_new_workspace(&mut self) {
        let mut repos: Vec<PathBuf> = self
            .nav
            .list
            .repos
            .iter()
            .map(|repo| repo.root.clone())
            .collect();
        if repos.is_empty() {
            match worktree_scan::main_checkout(&self.cwd) {
                Ok(root) => repos.push(root),
                Err(_) => {
                    self.status =
                        StatusMessage::error("Open a git repository to create a workspace");
                    return;
                }
            }
        }
        let current = worktree_scan::main_checkout(&self.cwd).ok();
        let index = current
            .and_then(|root| repos.iter().position(|repo| *repo == root))
            .unwrap_or(0);
        let mut state = CreateState {
            repos,
            repo: index,
            ..CreateState::default()
        };
        state.run_setup = true;
        self.nav.create = state;
        self.nav.overlay = NavOverlay::NewWorkspace;
        self.create_repo_changed();
    }

    /// The repository changed (opened, cycled): reload what depends on it.
    fn create_repo_changed(&mut self) {
        let Some(root) = self.nav.create.root().cloned() else {
            return;
        };
        let hooks = lumen_workspace::hooks::event_commands(&self.data_dir, &root, SETUP_EVENT);
        self.nav.create.setup = worktree_scan::setup_summary(&root, hooks.len());
        self.nav.create.branches.clear();
        if !self.nav.create.base_touched {
            self.nav.create.base.set_text("");
        }
        let work_root = root.clone();
        self.nav.create.branches_job = Some((
            root,
            Job::spawn(move || {
                (
                    worktree_scan::default_base(&work_root),
                    worktree_scan::branches(&work_root),
                )
            }),
        ));
        self.create_revalidate();
    }

    fn create_revalidate(&mut self) {
        let create = &mut self.nav.create;
        create.problem = match create.root() {
            Some(root) => worktree_scan::validate_spec(root, &create.spec()),
            None => Some("No repository".to_owned()),
        };
    }

    /// The dialog as drawn; `None` while it is closed.
    pub fn new_workspace_view(&self) -> Option<NewWorkspaceView> {
        if self.nav.overlay != NavOverlay::NewWorkspace {
            return None;
        }
        let create = &self.nav.create;
        let root = create.root()?;
        let destination =
            lumen_workspace::worktree::sibling_destination(root, create.name.text().trim())
                .map(|path| crate::util::tilde_display(&path, crate::util::home_dir().as_deref()))
                .unwrap_or_default();
        let progress = create
            .run
            .as_ref()
            .and_then(|run| run.progress.lock().ok().map(|text| text.clone()))
            .unwrap_or_default();
        Some(NewWorkspaceView {
            repo_name: root
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            repo_path: crate::util::tilde_display(root, crate::util::home_dir().as_deref()),
            repo_count: create.repos.len(),
            name: FieldView::of(&create.name),
            base: FieldView::of(&create.base),
            prompt: FieldView::of(&create.prompt),
            focus: create.focus,
            branch: create.branch(),
            destination,
            branch_count: create.branches.len(),
            include_entries: create.setup.include_entries,
            hook_commands: create.setup.hook_commands,
            run_setup: create.run_setup,
            error: create.error.clone(),
            problem: create.problem.clone(),
            creating: create.run.is_some(),
            progress,
        })
    }

    pub fn new_workspace_focus(&mut self, field: CreateField) {
        self.nav.create.focus = field;
    }

    /// Step to the next (`1`) or previous (`-1`) repository.
    pub fn new_workspace_cycle_repo(&mut self, delta: i32) {
        let count = self.nav.create.repos.len();
        if count < 2 || self.nav.create.run.is_some() {
            return;
        }
        let next = (self.nav.create.repo as i32 + delta).rem_euclid(count as i32) as usize;
        self.nav.create.repo = next;
        self.create_repo_changed();
    }

    pub fn new_workspace_toggle_setup(&mut self) {
        self.nav.create.run_setup = !self.nav.create.run_setup;
    }

    /// Step through the known branches for the base field.
    fn create_cycle_base(&mut self, delta: i32) {
        let create = &mut self.nav.create;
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
        if self.nav.create.run.is_some() {
            return;
        }
        match key {
            KeyInput::Escape => self.close_nav_overlay(),
            KeyInput::Tab => self.nav.create.focus = self.nav.create.focus.next(),
            KeyInput::BackTab => self.nav.create.focus = self.nav.create.focus.prev(),
            KeyInput::Enter => self.submit_new_workspace(),
            _ => self.create_edit_key(key),
        }
    }

    fn create_edit_key(&mut self, key: &KeyInput) {
        if self
            .fields
            .kb_focus
            .as_deref()
            .is_some_and(|key| key.ends_with("newws.cancel") || key.ends_with("newws.create"))
        {
            return;
        }
        let focus = self.nav.create.focus;
        match (focus, key) {
            (CreateField::Repo, KeyInput::Left | KeyInput::Up) => self.new_workspace_cycle_repo(-1),
            (CreateField::Repo, KeyInput::Right | KeyInput::Down) => {
                self.new_workspace_cycle_repo(1)
            }
            (CreateField::Setup, KeyInput::Text(text)) if text == " " => {
                self.new_workspace_toggle_setup();
            }
            (CreateField::Setup, KeyInput::Left | KeyInput::Right) => {
                self.new_workspace_toggle_setup();
            }
            (CreateField::Name, _) => {
                if edit_field(&mut self.nav.create.name, key) {
                    self.nav.create.error = None;
                    self.create_revalidate();
                }
            }
            (CreateField::Base, KeyInput::Up) => self.create_cycle_base(-1),
            (CreateField::Base, KeyInput::Down) => self.create_cycle_base(1),
            (CreateField::Base, _) => {
                if edit_field(&mut self.nav.create.base, key) {
                    self.nav.create.base_touched = true;
                    self.nav.create.error = None;
                }
            }
            (CreateField::Prompt, KeyInput::Newline) => {
                self.nav.create.prompt.insert_newline();
            }
            (CreateField::Prompt, _) => {
                edit_field(&mut self.nav.create.prompt, key);
            }
            _ => {}
        }
    }

    /// Create the worktree now (Enter, or the Create button).
    pub fn submit_new_workspace(&mut self) {
        if self.nav.overlay != NavOverlay::NewWorkspace || self.nav.create.run.is_some() {
            return;
        }
        self.create_revalidate();
        let create = &mut self.nav.create;
        if let Some(problem) = create.problem.clone() {
            create.error = Some(problem);
            return;
        }
        let Some(root) = create.root().cloned() else {
            return;
        };
        let spec = create.spec();
        let run_setup = create.run_setup;
        let progress = Arc::new(Mutex::new("Creating worktree…".to_owned()));
        let worker_progress = Arc::clone(&progress);
        let data_dir = self.data_dir.clone();
        let (name, branch) = (spec.name.clone(), spec.branch.clone());
        let prompt = create.prompt.text().trim().to_owned();
        create.error = None;
        create.run = Some(CreateRun {
            job: Job::spawn(move || {
                create_worker(&root, &spec, run_setup, &data_dir, &worker_progress)
            }),
            progress,
            name,
            branch,
            prompt,
        });
    }

    pub(super) fn poll_create(&mut self) -> bool {
        let mut changed = false;
        if let Some((root, job)) = self.nav.create.branches_job.take() {
            match job.poll() {
                JobPoll::Pending => self.nav.create.branches_job = Some((root, job)),
                JobPoll::Done((default, branches)) => {
                    if self.nav.create.root() == Some(&root) {
                        self.nav.create.branches = branches;
                        if !self.nav.create.base_touched && self.nav.create.base.is_empty() {
                            self.nav.create.base.set_text(&default);
                            self.nav.create.base.move_doc_end(false);
                        }
                        changed = true;
                    }
                }
                JobPoll::Lost => {}
            }
        }
        if let Some(run) = self.nav.create.run.take() {
            match run.job.poll() {
                JobPoll::Pending => {
                    self.nav.create.run = Some(run);
                    // The step label is shown live.
                    changed = true;
                }
                JobPoll::Done(Ok(created)) => {
                    self.finish_create(&run.name, &run.branch, &run.prompt, created);
                    changed = true;
                }
                JobPoll::Done(Err(message)) => {
                    self.nav.create.error = Some(message);
                    changed = true;
                }
                JobPoll::Lost => {
                    self.nav.create.error = Some("Creating the worktree failed".to_owned());
                    changed = true;
                }
            }
        }
        changed
    }

    fn finish_create(&mut self, name: &str, branch: &str, prompt: &str, created: Created) {
        self.nav.overlay = NavOverlay::None;
        self.request_workspace_scan();
        self.set_workspace(&created.path);
        if self.cwd != created.path {
            self.push_system(format!(
                "Created worktree {} on branch {branch}; switch to it from the workspace list.",
                created.path.display()
            ));
            return;
        }
        self.new_session();
        if let Some(session) = self.active_session_mut() {
            session.title = format!("Worktree {name}");
            session.updated = lumen_core::timeutil::now_secs();
        }
        self.status = StatusMessage::info(format!("Worktree {name} · {branch}"));
        let mut note = format!("Created worktree {} on branch {branch}", self.cwd.display());
        for warning in &created.warnings {
            note.push_str("\nSetup: ");
            note.push_str(warning);
        }
        self.push_system(note);
        if !prompt.is_empty() {
            self.prefill_composer(prompt);
            self.push_system("Prompt is in the composer · press Enter to send it");
        }
        self.save();
    }

    /// Scenes: fix the branch list and setup facts so a snapshot never waits on git.
    pub(super) fn freeze_new_workspace_for_scene(&mut self, branches: &[&str], hooks: usize) {
        let create = &mut self.nav.create;
        create.branches_job = None;
        create.branches = branches.iter().map(|b| (*b).to_owned()).collect();
        create.setup = SetupSummary {
            include_entries: 2,
            hook_commands: hooks,
        };
        create.problem = None;
    }

    pub(super) fn create_pending(&self) -> bool {
        self.nav.create.run.is_some() || self.nav.create.branches_job.is_some()
    }
}

/// Worker half: create the worktree, then run the trusted setup hooks inside it.
fn create_worker(
    root: &std::path::Path,
    spec: &CreateSpec,
    run_setup: bool,
    data_dir: &std::path::Path,
    progress: &Mutex<String>,
) -> Result<Created, String> {
    let say = |text: &str| {
        if let Ok(mut slot) = progress.lock() {
            text.clone_into(&mut slot);
        }
    };
    say("Creating worktree and copying included files…");
    let path = worktree_scan::create(root, spec)?;
    let mut warnings = Vec::new();
    if run_setup {
        let commands = lumen_workspace::hooks::event_commands(data_dir, root, SETUP_EVENT);
        if !commands.is_empty() {
            say("Running setup hooks…");
            let payload = serde_json::json!({
                "event": SETUP_EVENT,
                "workspace": path.to_string_lossy(),
                "repository": root.to_string_lossy(),
                "branch": spec.branch,
            })
            .to_string();
            for outcome in
                lumen_workspace::hooks::run_commands(&path, SETUP_EVENT, &payload, &commands)
            {
                if !outcome.ok {
                    let reason = outcome
                        .stderr
                        .lines()
                        .find(|line| !line.trim().is_empty())
                        .unwrap_or(if outcome.timed_out {
                            "timed out"
                        } else {
                            "failed"
                        });
                    warnings.push(format!("`{}` {reason}", outcome.command));
                }
            }
        }
    }
    Ok(Created { path, warnings })
}
