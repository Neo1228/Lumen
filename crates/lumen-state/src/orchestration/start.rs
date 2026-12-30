//! Starting a run from the app: the form, a plan the person reads and edits, then Go.
//! Planning and starting run off the UI thread.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use lumen_core::textfield::TextField;
use lumen_input::{Chord, ChordKey, KeyInput};
use lumen_orchestration::model::{AgentKind, GateSpec, OrchestrationConfig, TaskSpec};
use lumen_orchestration::{OrchestrationError, Orchestrator};

use super::plan_review::{PlanTaskReview, review};
use crate::State;
use crate::composer_field::field::edit_field_key;
use crate::status::StatusMessage;

/// The focus key of the goal field.
pub const ORCHESTRATION_GOAL_KEY: &str = "orchestration.start.goal";
/// The focus key of a planned task's instructions, before its number.
pub const ORCHESTRATION_TASK_KEY: &str = "orchestration.start.task.";

/// A plan and the repository it is for, when the folder is one.
type Planned = (Vec<TaskSpec>, Option<PathBuf>);

#[derive(Debug)]
pub(super) enum Failure {
    /// The folder's trust review is open.
    Untrusted,
    Failed(String),
}

impl From<OrchestrationError> for Failure {
    fn from(error: OrchestrationError) -> Self {
        match error {
            OrchestrationError::Untrusted(_) => Self::Untrusted,
            other => Self::Failed(other.to_string()),
        }
    }
}

#[derive(Debug, Default)]
pub(super) enum Phase {
    #[default]
    Edit,
    Planning(Arc<AtomicBool>, JoinHandle<Result<Planned, Failure>>),
    Review(Planned),
    Starting(Planned, JoinHandle<Result<String, Failure>>),
}

/// What the form holds. The goal stays typed through failures.
#[derive(Debug, Default)]
pub(crate) struct StartForm {
    open: bool,
    goal: TextField,
    /// The instructions of each planned task, in plan order.
    prompts: Vec<TextField>,
    base: String,
    /// Workers and reviewers run behind Lumen's checks.
    gated: bool,
    budget_microusd: u64,
    agents: u32,
    error: Option<String>,
    /// What each planned task would run, in plan order.
    pub(super) reviews: Vec<PlanTaskReview>,
    pub(super) phase: Phase,
}

/// What the form shows.
#[derive(Debug)]
pub struct OrchestrationStart<'a> {
    pub goal: &'a TextField,
    pub prompts: &'a [TextField],
    pub reviews: &'a [PlanTaskReview],
    pub base: &'a str,
    pub gated: bool,
    pub budget_microusd: u64,
    pub agents: u32,
    pub error: Option<&'a str>,
    /// The tasks to read and edit before Go; `None` before there is a plan.
    pub plan: Option<&'a [TaskSpec]>,
    pub planning: bool,
    pub starting: bool,
}

fn prompt_fields(tasks: &[TaskSpec]) -> Vec<TextField> {
    tasks
        .iter()
        .map(|task| {
            let mut field = TextField::default();
            field.set_text(&task.prompt);
            field
        })
        .collect()
}

impl StartForm {
    fn config(&self, mut config: OrchestrationConfig) -> OrchestrationConfig {
        let kind = if self.gated {
            AgentKind::Provider
        } else {
            AgentKind::Command
        };
        config.worker_kind = kind;
        config.reviewer_kind = kind;
        config.budget_microusd = self.budget_microusd;
        config.max_concurrent = self.agents;
        config
    }

    pub(super) fn busy(&self) -> bool {
        matches!(self.phase, Phase::Planning(..) | Phase::Starting(..))
    }
}

impl State {
    /// The form, when it is open.
    #[must_use]
    pub fn orchestration_start_form(&self) -> Option<OrchestrationStart<'_>> {
        let form = &self.fleet.orchestration.start;
        form.open.then(|| OrchestrationStart {
            goal: &form.goal,
            prompts: &form.prompts,
            reviews: &form.reviews,
            base: &form.base,
            gated: form.gated,
            budget_microusd: form.budget_microusd,
            agents: form.agents,
            error: form.error.as_deref(),
            plan: match &form.phase {
                Phase::Review((tasks, _)) | Phase::Starting((tasks, _), _) => Some(tasks),
                Phase::Edit | Phase::Planning(..) => None,
            },
            planning: matches!(form.phase, Phase::Planning(..)),
            starting: matches!(form.phase, Phase::Starting(..)),
        })
    }

    /// Open the form on the page, with today's settings as its defaults.
    pub fn orchestration_open_start(&mut self) {
        self.open_orchestration_page();
        let config = self.orchestration_config();
        let form = &mut self.fleet.orchestration.start;
        if !form.open {
            form.open = true;
            form.gated = config.worker_kind == AgentKind::Provider;
            form.budget_microusd = config.budget_microusd;
            form.agents = config.max_concurrent;
        }
        self.request_focus_key(ORCHESTRATION_GOAL_KEY);
    }

    /// Close the form; a plan under way is cancelled.
    pub fn orchestration_close_start(&mut self) {
        self.orchestration_cancel_plan();
        self.fleet.orchestration.start.open = false;
    }

    pub fn orchestration_set_goal(&mut self, text: &str) {
        self.fleet.orchestration.start.goal.set_text(text);
    }

    /// The form's multi-line field with keyboard focus.
    fn orchestration_focused_field(&mut self) -> Option<&mut TextField> {
        if self.page() != Some(crate::PageKind::Orchestration) {
            return None;
        }
        let focus = self.frame.element_focus.as_deref()?;
        let form = &mut self.fleet.orchestration.start;
        if !form.open {
            return None;
        }
        if focus == ORCHESTRATION_GOAL_KEY {
            return Some(&mut form.goal);
        }
        let index: usize = focus.strip_prefix(ORCHESTRATION_TASK_KEY)?.parse().ok()?;
        form.prompts.get_mut(index)
    }

    /// Whether Enter and Space belong to a field of the form.
    pub(crate) fn orchestration_field_focused(&self) -> bool {
        let form = &self.fleet.orchestration.start;
        form.open
            && self.page() == Some(crate::PageKind::Orchestration)
            && self.frame.element_focus.as_deref().is_some_and(|focus| {
                focus == ORCHESTRATION_GOAL_KEY || focus.starts_with(ORCHESTRATION_TASK_KEY)
            })
    }

    /// Typing in a field of the form. True when the key was its own.
    pub(crate) fn orchestration_field_key(&mut self, key: &KeyInput) -> bool {
        let Some(field) = self.orchestration_focused_field() else {
            return false;
        };
        match key {
            KeyInput::Enter | KeyInput::Newline => {
                field.insert_newline();
                true
            }
            KeyInput::Copy => {
                if let Some(text) = field.copy().map(str::to_owned) {
                    self.copy_text(&text, "selection");
                }
                true
            }
            KeyInput::Cut => {
                if let Some(text) = field.cut() {
                    self.copy_text(&text, "selection");
                }
                true
            }
            other => edit_field_key(field, other),
        }
    }

    /// Cmd/Ctrl+Enter in a field: make the plan, or start it.
    pub(crate) fn orchestration_chord(&mut self, chord: Chord) -> bool {
        if !chord.is(ChordKey::Enter, false, false, true) || !self.orchestration_field_focused() {
            return false;
        }
        if matches!(self.fleet.orchestration.start.phase, Phase::Review(_)) {
            self.orchestration_go();
        } else {
            self.orchestration_plan();
        }
        true
    }

    pub fn orchestration_set_base(&mut self, text: &str) {
        text.clone_into(&mut self.fleet.orchestration.start.base);
    }

    pub fn orchestration_set_start_gated(&mut self, gated: bool) {
        self.fleet.orchestration.start.gated = gated;
    }

    /// Step the run's limit of money, in whole dollars; 0 is none.
    pub fn orchestration_step_start_budget(&mut self, delta: i32) {
        let form = &mut self.fleet.orchestration.start;
        form.budget_microusd = form
            .budget_microusd
            .saturating_add_signed(i64::from(delta) * 1_000_000)
            .min(1_000_000_000);
    }

    /// Step the run's limit of agents at once.
    pub fn orchestration_step_start_agents(&mut self, delta: i32) {
        let form = &mut self.fleet.orchestration.start;
        form.agents = form.agents.saturating_add_signed(delta).clamp(1, 16);
    }

    /// Ask the coordinator for a plan of the goal in the open project.
    pub fn orchestration_plan(&mut self) {
        let dir = self.data_dir().to_path_buf();
        let folder = self.ws.cwd.clone();
        let form = &mut self.fleet.orchestration.start;
        if form.busy() {
            return;
        }
        if form.goal.text().trim().is_empty() {
            form.error = Some(lumen_i18n::tr("orchestration.start.no_goal"));
            return;
        }
        form.error = None;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let goal = form.goal.text().to_owned();
        let form_config = StartForm {
            gated: form.gated,
            budget_microusd: form.budget_microusd,
            agents: form.agents,
            ..StartForm::default()
        };
        let thread = std::thread::spawn(move || {
            let mut engine = Orchestrator::open(&dir);
            let config = form_config.config(engine.config().clone());
            engine.use_config(config);
            let repo = lumen_workspace::worktree_scan::repo_root(&folder).ok();
            let tasks = engine.plan(&goal, repo.as_deref().unwrap_or(&folder), &stopped)?;
            Ok((tasks, repo))
        });
        form.phase = Phase::Planning(stop, thread);
    }

    /// Stop planning, or drop the plan, and keep what was typed.
    pub fn orchestration_cancel_plan(&mut self) {
        let form = &mut self.fleet.orchestration.start;
        match &form.phase {
            Phase::Planning(stop, _) => stop.store(true, Ordering::Relaxed),
            Phase::Review(_) => {}
            Phase::Edit | Phase::Starting(..) => return,
        }
        form.phase = Phase::Edit;
        form.error = None;
    }

    /// Take task `index` out of the plan; what waited for it no longer does.
    pub fn orchestration_remove_task(&mut self, index: usize) {
        let form = &mut self.fleet.orchestration.start;
        if let Phase::Review((tasks, _)) = &mut form.phase
            && index < tasks.len()
            && tasks.len() > 1
        {
            let gone = tasks.remove(index).id;
            for task in tasks {
                task.deps.retain(|dep| *dep != gone);
            }
            if index < form.prompts.len() {
                form.prompts.remove(index);
            }
            if index < form.reviews.len() {
                form.reviews.remove(index);
            }
        }
    }

    /// Start the workers on the plan as it now reads.
    pub fn orchestration_go(&mut self) {
        let dir = self.data_dir().to_path_buf();
        let folder = self.ws.cwd.clone();
        let form = &mut self.fleet.orchestration.start;
        let Phase::Review((tasks, repo)) = &form.phase else {
            return;
        };
        let (mut tasks, repo) = (tasks.clone(), repo.clone());
        for (task, prompt) in tasks.iter_mut().zip(&form.prompts) {
            prompt.text().clone_into(&mut task.prompt);
        }
        let goal = form.goal.text().to_owned();
        let base = form.base.trim().to_owned();
        let form_config = StartForm {
            gated: form.gated,
            budget_microusd: form.budget_microusd,
            agents: form.agents,
            ..StartForm::default()
        };
        let planned = (tasks.clone(), repo.clone());
        let thread = std::thread::spawn(move || {
            let mut engine = Orchestrator::open(&dir);
            let config = form_config.config(engine.config().clone());
            engine.use_config(config);
            let base = (!base.is_empty()).then_some(base);
            let workspace = repo.clone().unwrap_or(folder);
            let run = engine.start_with_specs(
                &goal,
                repo.as_deref(),
                base.as_deref(),
                tasks,
                workspace,
            )?;
            Ok(run.meta.id)
        });
        form.error = None;
        form.phase = Phase::Starting(planned, thread);
    }

    /// The same plan for a test to read.
    #[cfg(any(test, feature = "test-support"))]
    pub fn orchestration_seed_plan(&mut self) {
        self.scene_orchestration_start();
    }

    /// The form with a plan to read, painted for renders.
    pub(crate) fn scene_orchestration_start(&mut self) {
        self.fleet.orchestration.run = None;
        self.fleet.orchestration.runs.clear();
        self.route_to_page(crate::PageKind::Orchestration);
        let task = |id: &str, title: &str, prompt: &str, deps: &[&str]| TaskSpec {
            id: id.to_owned(),
            title: title.to_owned(),
            prompt: prompt.to_owned(),
            deps: deps.iter().map(|dep| (*dep).to_owned()).collect(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        let tests = |words: &[&str]| GateSpec::Tests {
            command: words.iter().map(|word| (*word).to_owned()).collect(),
        };
        let mut tasks = vec![
            task(
                "retry",
                "Retry failed uploads",
                "Retry with backoff in src/upload/retry.rs",
                &[],
            ),
            task(
                "resume",
                "Resume after restart",
                "Store the offset and continue",
                &["retry"],
            ),
        ];
        tasks[0].gates = vec![tests(&["cargo", "test", "--offline", "upload"])];
        tasks[1].agent = "codex".to_owned();
        tasks[1].gates = vec![tests(&["rm", "-rf", "target/uploads\u{202e}gol.tmp"])];
        let mut goal = TextField::default();
        goal.set_text(
            "Make uploads survive a dropped connection\nKeep the progress bar where it stopped",
        );
        self.fleet.orchestration.start = StartForm {
            open: true,
            goal,
            prompts: prompt_fields(&tasks),
            reviews: review(&tasks, &OrchestrationConfig::default()),
            gated: true,
            budget_microusd: 5_000_000,
            agents: 3,
            phase: Phase::Review((tasks, None)),
            ..StartForm::default()
        };
    }

    /// Take up what a finished plan or start came to.
    pub(super) fn orchestration_finish_start(&mut self) {
        let finished_plan = matches!(
            &self.fleet.orchestration.start.phase,
            Phase::Planning(_, thread) if thread.is_finished()
        );
        let config = finished_plan.then(|| self.orchestration_config());
        let form = &mut self.fleet.orchestration.start;
        let finished = match &form.phase {
            Phase::Planning(_, thread) => thread.is_finished(),
            Phase::Starting(_, thread) => thread.is_finished(),
            Phase::Edit | Phase::Review(_) => false,
        };
        if !finished {
            return;
        }
        let failed = match std::mem::take(&mut form.phase) {
            // A thread that panicked leaves the form as it was typed.
            Phase::Planning(_, thread) => match thread.join() {
                Ok(Ok(planned)) => {
                    form.prompts = prompt_fields(&planned.0);
                    if let Some(config) = &config {
                        form.reviews = review(&planned.0, config);
                    }
                    form.phase = Phase::Review(planned);
                    None
                }
                Ok(Err(failure)) => Some(failure),
                Err(_) => None,
            },
            Phase::Starting(planned, thread) => match thread.join() {
                Ok(Ok(run)) => {
                    *form = StartForm::default();
                    self.status =
                        StatusMessage::success(lumen_i18n::tr("orchestration.start.started"));
                    self.fleet.orchestration.selected = Some(run.clone());
                    self.orchestration_drive(&run);
                    None
                }
                Ok(Err(failure)) => {
                    form.phase = Phase::Review(planned);
                    Some(failure)
                }
                Err(_) => None,
            },
            Phase::Edit | Phase::Review(_) => None,
        };
        match failed {
            Some(Failure::Untrusted) => {
                self.fleet.orchestration.start.error =
                    Some(lumen_i18n::tr("orchestration.start.untrusted"));
                self.open_trust_workspace_dialog();
            }
            Some(Failure::Failed(why)) => self.fleet.orchestration.start.error = Some(why),
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "start_tests.rs"]
mod tests;
