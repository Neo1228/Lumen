//! Orchestration state for the app: settings helpers, the dashboard snapshot and the page switch.
//!
//! The engine and its JSONL store live in `lumen-orchestration`; this module reads the store into
//! [`OrchestrationUi`] for the view and writes the settings edits back to `config.json`.

use crate::approval_reading::permission_subject;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lumen_orchestration::Continuation;
use lumen_orchestration::model::{
    AgentConfig, AgentKind, AgentRole, Decider, OrchestrationConfig, PermissionRequest,
    PermissionStatus, Run, RunState, TaskState,
};
use lumen_orchestration::store::{RunSummary, Store};
use lumen_terminal::terminal::quote_path;

use crate::State;
use crate::pages::PageKind;
use crate::status::StatusMessage;

/// Agent CLIs offered when cycling the default agent rows in Settings.
pub const ORCHESTRATION_AGENTS: &[(&str, &[&str])] = &[
    ("claude", &["-p"]),
    ("codex", &["exec"]),
    ("gemini", &["-p"]),
    ("opencode", &["run"]),
    ("cursor-agent", &["-p"]),
    ("copilot", &["-p"]),
    ("droid", &["exec"]),
    ("aider", &["--message"]),
    ("goose", &["run", "-t"]),
    ("amp", &["-x"]),
];

/// One "How to use it" starter: id, title id, summary id and the prompt an agent receives.
#[derive(Clone, Copy, Debug)]
pub struct OrchestrationStarter {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub prompt: &'static str,
}

/// The "How to use it" cards of the Orchestration pane. Prompts are agent input, not UI text.
pub const ORCHESTRATION_STARTERS: [OrchestrationStarter; 5] = [
    OrchestrationStarter {
        id: "handoff",
        title: "settings.orchestration_ex_handoff",
        summary: "settings.orchestration_ex_handoff_desc",
        prompt: "Use `lumen orchestrate` to hand off this billing settings task to the idle Claude agent. Include the goal, current context, and next steps. Report delivery, then stop.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "worktree-handoff",
        title: "settings.orchestration_ex_worktree",
        summary: "settings.orchestration_ex_worktree_desc",
        prompt: "Use `lumen orchestrate` to hand off the cleanup to the agent in the settings-polish worktree. Send the goal, files, and expected result. Report delivery, then stop.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-sequence",
        title: "settings.orchestration_ex_sequence",
        summary: "settings.orchestration_ex_sequence_desc",
        prompt: "Use `lumen orchestrate` to run this auth refactor in phases: plan, backend, UI, then tests. Start each child agent after the previous phase is done.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-parallel",
        title: "settings.orchestration_ex_parallel",
        summary: "settings.orchestration_ex_parallel_desc",
        prompt: "Use `lumen orchestrate` to split this auth refactor across parallel child agents: API contract, backend call sites, UI flow, and test gaps.", // i18n-ignore
    },
    OrchestrationStarter {
        id: "child-worktrees",
        title: "settings.orchestration_ex_split",
        summary: "settings.orchestration_ex_split_desc",
        prompt: "Use `lumen orchestrate` to split this onboarding update into smaller PRs, each in its own child worktree: setup state, settings UI, copy, and tests.", // i18n-ignore
    },
];

/// Numeric settings steppers of the Orchestration pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrchestrationNumber {
    Concurrency,
    Retries,
    Timeout,
    Depth,
}

/// Snapshot the orchestration dashboard view reads.
#[derive(Debug, Default)]
pub(crate) struct OrchestrationUi {
    pub(crate) run: Option<Run>,
    pub(crate) runs: Vec<RunSummary>,
    pub(crate) recovered: Vec<String>,
    /// The run the dashboard shows; `None` follows the newest one.
    selected: Option<String>,
    /// The run whose Cancel button waits for its confirming press.
    cancel_armed: Option<String>,
    /// Agent programs the last check could not find, as `(role, program)`; `None` before the
    /// first check.
    pub(crate) check: Option<Vec<(AgentRole, String)>>,
    /// The engine the IPC methods drive, opened on first use so live worker results survive
    /// across calls. Local CLI runs without the app use their own engine.
    pub(crate) engine: Option<lumen_orchestration::Orchestrator>,
    /// Background schedulers of the runs this app started or recovered, by run id.
    drivers: BTreeMap<String, Driver>,
    /// When the drivers were last looked at.
    driven_at: Option<Instant>,
}

/// How often a driver steps its run and the app reloads the dashboard.
const DRIVE_INTERVAL: Duration = Duration::from_millis(500);

/// A thread that owns one run's scheduler, so agents, worktrees and tests gates never block the
/// UI. Dropping it stops the scheduler; agents already running are left to finish.
#[derive(Debug)]
struct Driver {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), String>>>,
    queue: Arc<Mutex<DriverQueue>>,
}

/// Gates the UI recorded a result for and hands to the driver to run.
#[derive(Debug, Default)]
struct DriverQueue {
    gates: Vec<Continuation>,
    /// The thread has decided to end: a later gate needs a new driver.
    closed: bool,
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

/// Step `run_id` until it leaves the running state and nothing of it is alive or queued. A
/// passing fault (a locked store, a full disk) is retried: the engine keeps what it could not
/// apply, and ending the thread would leave the task running with nobody to finish it.
fn drive(
    dir: &Path,
    run_id: &str,
    stop: &AtomicBool,
    queue: &Mutex<DriverQueue>,
) -> Result<(), String> {
    let mut engine = lumen_orchestration::Orchestrator::open(dir);
    let mut running = true;
    let ended = loop {
        if stop.load(Ordering::Relaxed) {
            break Ok(());
        }
        for next in std::mem::take(&mut lock_queue(queue).gates) {
            engine.queue(next);
        }
        let step = if running {
            engine.tick(run_id).map(|report| report.run)
        } else {
            engine.poll(run_id)
        };
        match step {
            Ok(run) => {
                running = run.state == RunState::Running;
                if !running && engine.idle(run_id) {
                    let mut queue = lock_queue(queue);
                    if queue.gates.is_empty() {
                        queue.closed = true;
                        break Ok(());
                    }
                    continue;
                }
            }
            Err(err) if err.is_transient() => {}
            Err(err) => break Err(err.to_string()),
        }
        // Parked, not asleep: dropping the driver wakes it to stop at once.
        std::thread::park_timeout(DRIVE_INTERVAL);
    };
    lock_queue(queue).closed = true;
    ended
}

fn lock_queue(queue: &Mutex<DriverQueue>) -> MutexGuard<'_, DriverQueue> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The agent configuration for `program`, using the preset arguments when known.
pub fn orchestration_agent_for(program: &str) -> AgentConfig {
    ORCHESTRATION_AGENTS
        .iter()
        .find(|(known, _)| *known == program)
        .map(|(known, args)| AgentConfig {
            program: (*known).to_owned(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        })
        .unwrap_or_else(|| AgentConfig {
            program: program.to_owned(),
            args: Vec::new(),
        })
}

/// Next preset agent program after `current` (`delta` steps, wrapping).
pub fn orchestration_next_agent(current: &str, delta: i32) -> &'static str {
    let count = ORCHESTRATION_AGENTS.len() as i32;
    let position = ORCHESTRATION_AGENTS
        .iter()
        .position(|(known, _)| *known == current)
        .map_or(0, |index| index as i32);
    let next = (position + delta).rem_euclid(count.max(1));
    ORCHESTRATION_AGENTS
        .get(next as usize)
        .map_or("claude", |(program, _)| *program)
}

impl State {
    /// Orchestration settings from `<data>/orchestration/config.json`.
    pub fn orchestration_config(&self) -> OrchestrationConfig {
        Store::new(self.data_dir()).load_config()
    }

    fn update_orchestration_config(&mut self, edit: impl FnOnce(&mut OrchestrationConfig)) {
        let store = Store::new(self.data_dir());
        let mut config = store.load_config();
        edit(&mut config);
        config.sanitize();
        let _ = store.save_config(&config);
        self.fleet.orchestration.engine = None;
    }

    /// Step one numeric orchestration setting by `delta` (clamped by `sanitize`).
    pub fn orchestration_step(&mut self, field: OrchestrationNumber, delta: i32) {
        self.update_orchestration_config(|config| match field {
            OrchestrationNumber::Concurrency => {
                config.max_concurrent = step_u32(config.max_concurrent, delta, 1, 16);
            }
            OrchestrationNumber::Retries => {
                config.max_retries = step_u32(config.max_retries, delta, 0, 8);
            }
            OrchestrationNumber::Timeout => {
                config.timeout_secs = step_u64(config.timeout_secs, delta, 60, 86_400, 300);
            }
            OrchestrationNumber::Depth => {
                config.max_worker_depth = step_u32(config.max_worker_depth, delta, 1, 8);
            }
        });
    }

    /// Cycle a role's default agent through the preset CLIs.
    pub fn orchestration_cycle_agent(&mut self, role: AgentRole, delta: i32) {
        self.update_orchestration_config(|config| {
            let slot = match role {
                AgentRole::Coordinator => &mut config.coordinator_agent,
                AgentRole::Worker => &mut config.worker_agent,
                AgentRole::Reviewer => &mut config.reviewer_agent,
            };
            let next = orchestration_next_agent(&slot.program, delta);
            *slot = orchestration_agent_for(next);
        });
    }

    /// Turn the default tests gate on or off; when turned on and no command is stored, use
    /// `cargo test`.
    pub fn orchestration_set_tests_gate(&mut self, on: bool) {
        self.update_orchestration_config(|config| {
            config.default_tests_gate = on;
            if config.test_command.is_empty() {
                config.test_command = vec!["cargo".into(), "test".into()];
            }
        });
    }

    /// Turn the default review gate on or off.
    pub fn orchestration_set_review_gate(&mut self, on: bool) {
        self.update_orchestration_config(|config| config.default_review_gate = on);
    }

    /// Allow or forbid coordinators to answer worker permission requests. The runtime reads the
    /// flag on every answer, so it takes effect for requests already waiting.
    pub fn orchestration_set_coordinator_approvals(&mut self, on: bool) {
        self.update_orchestration_config(|config| config.coordinator_approvals = on);
    }

    /// Set the worker nesting limit directly (clamped to 1-8).
    pub fn orchestration_set_depth(&mut self, depth: u32) {
        self.update_orchestration_config(|config| config.max_worker_depth = depth);
    }

    /// Put the stored nesting limit into the number field's text.
    pub fn orchestration_sync_depth_field(&mut self) {
        let depth = self.orchestration_config().max_worker_depth.to_string();
        self.settings_set_text(crate::SettingsField::OrchestrationDepth, &depth);
    }

    /// Commit the number field: a positive integer is stored (clamped to 1-8), anything else
    /// restores the stored value.
    pub fn orchestration_commit_depth_text(&mut self, text: &str) {
        if let Ok(depth) = text.trim().parse::<u32>()
            && depth >= 1
        {
            self.orchestration_set_depth(depth);
        }
        self.orchestration_sync_depth_field();
    }

    /// Permission requests of the viewed run still waiting for an answer.
    pub fn orchestration_pending_permissions(&self) -> Vec<&PermissionRequest> {
        self.fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| {
                run.permissions
                    .iter()
                    .filter(|request| request.status == PermissionStatus::Pending)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Answer a permission request of the viewed run as the user. The first answer counts, so a
    /// request a coordinator already answered is left as it is.
    pub fn orchestration_answer_permission(&mut self, id: &str, allow: bool) {
        let Some(run_id) = self
            .fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.clone())
        else {
            return;
        };
        let unread = self.fleet.orchestration.run.as_ref().is_some_and(|run| {
            run.permissions
                .iter()
                .any(|known| known.id == id && self.approval_text_unread(&known.action))
        });
        if allow && !self.approval_armed(permission_subject(&run_id, id)) {
            self.ask_to_look_again();
            return;
        }
        if allow && unread {
            self.ask_to_read_first(None);
            return;
        }
        // A request on the attention list is answered there, so this page, the chat and a
        // paired phone decide it once between them.
        self.sync_attention();
        if let Some(listed) = self.attention_id_of_permission(&run_id, id) {
            self.answer_attention(listed, allow);
        } else {
            let result = lumen_orchestration::Orchestrator::open(self.data_dir())
                .decide_permission(&run_id, id, allow, Decider::User, "");
            if let Err(err) = result {
                self.status = StatusMessage::error(err.to_string());
            }
        }
        self.orchestration_refresh();
    }

    /// Whether `role`'s agent runs as a provider turn, behind Lumen's checks, rather than as a
    /// command of its own. The coordinator is always a command.
    #[must_use]
    pub fn orchestration_gated(&self, role: AgentRole) -> bool {
        let config = self.orchestration_config();
        match role {
            AgentRole::Worker => config.worker_kind == AgentKind::Provider,
            AgentRole::Reviewer => config.reviewer_kind == AgentKind::Provider,
            AgentRole::Coordinator => false,
        }
    }

    /// Run `role`'s agent through Lumen's checks (`gated`) or as a plain command. Runs started
    /// afterwards use it.
    pub fn orchestration_set_gated(&mut self, role: AgentRole, gated: bool) {
        let kind = if gated {
            AgentKind::Provider
        } else {
            AgentKind::Command
        };
        self.update_orchestration_config(|config| match role {
            AgentRole::Worker => config.worker_kind = kind,
            AgentRole::Reviewer => config.reviewer_kind = kind,
            AgentRole::Coordinator => {}
        });
    }

    /// Turn worktree auto-release on or off.
    pub fn orchestration_set_auto_release(&mut self, on: bool) {
        self.update_orchestration_config(|config| config.worker_auto_release = on);
    }

    /// Replace the coordinator prompt (Enter in the prompt field).
    pub fn orchestration_set_prompt(&mut self, prompt: &str) {
        let prompt = prompt.trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        self.update_orchestration_config(|config| config.coordinator_prompt = prompt.clone());
        if let Some(field) = self
            .app
            .settings_ui
            .field_mut(crate::SettingsField::OrchestrationPrompt)
        {
            field.set_text("");
            field.move_doc_end(false);
        }
    }

    /// Advance `run_id` in the background until it finishes. A no-op while it is being driven.
    pub(crate) fn orchestration_drive(&mut self, run_id: &str) {
        if !self.orchestration_driving(run_id) {
            self.orchestration_spawn_driver(run_id, Vec::new());
        }
    }

    /// Hand the gates `next` owes to the run's driver: a tests gate can run for minutes and
    /// must not do so on the UI thread.
    pub(crate) fn orchestration_resume(&mut self, next: Continuation) {
        let run_id = next.run_id().to_owned();
        if let Some(driver) = self.fleet.orchestration.drivers.get(&run_id) {
            let mut queue = lock_queue(&driver.queue);
            if !queue.closed {
                queue.gates.push(next);
                if let Some(thread) = &driver.thread {
                    thread.thread().unpark();
                }
                return;
            }
        }
        self.orchestration_spawn_driver(&run_id, vec![next]);
    }

    fn orchestration_spawn_driver(&mut self, run_id: &str, gates: Vec<Continuation>) {
        let dir = self.data_dir().to_path_buf();
        let id = run_id.to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let queue = Arc::new(Mutex::new(DriverQueue {
            gates,
            closed: false,
        }));
        let owed = Arc::clone(&queue);
        let thread = std::thread::spawn(move || drive(&dir, &id, &stopped, &owed));
        self.fleet.orchestration.drivers.insert(
            run_id.to_owned(),
            Driver {
                stop,
                thread: Some(thread),
                queue,
            },
        );
    }

    /// True while a background scheduler owns `run_id`.
    pub(crate) fn orchestration_driving(&self, run_id: &str) -> bool {
        self.fleet
            .orchestration
            .drivers
            .get(run_id)
            .is_some_and(|driver| {
                !lock_queue(&driver.queue).closed
                    && driver
                        .thread
                        .as_ref()
                        .is_some_and(|thread| !thread.is_finished())
            })
    }

    /// True while any orchestration work started by this app is in flight.
    pub(crate) fn orchestration_pending(&self) -> bool {
        !self.fleet.orchestration.drivers.is_empty()
    }

    /// Reload the dashboard while runs advance and report scheduler errors.
    pub(crate) fn poll_orchestration(&mut self) -> bool {
        if self.fleet.orchestration.drivers.is_empty()
            || self
                .fleet
                .orchestration
                .driven_at
                .is_some_and(|at| at.elapsed() < DRIVE_INTERVAL)
        {
            return false;
        }
        self.fleet.orchestration.driven_at = Some(Instant::now());
        let mut errors = Vec::new();
        self.fleet.orchestration.drivers.retain(|_, driver| {
            if driver
                .thread
                .as_ref()
                .is_some_and(|thread| !thread.is_finished())
            {
                return true;
            }
            if let Some(Ok(Err(err))) = driver.thread.take().map(JoinHandle::join) {
                errors.push(err);
            }
            false
        });
        if let Some(err) = errors.pop() {
            self.status = StatusMessage::error(err);
        }
        self.orchestration_refresh();
        true
    }

    /// Reload the dashboard snapshot from the JSONL store.
    pub fn orchestration_refresh(&mut self) {
        let store = Store::new(self.data_dir());
        self.fleet.orchestration.runs = store.list_runs().unwrap_or_default();
        let shown = self
            .fleet
            .orchestration
            .selected
            .clone()
            .filter(|id| {
                self.fleet
                    .orchestration
                    .runs
                    .iter()
                    .any(|run| run.id == *id)
            })
            .or_else(|| {
                self.fleet
                    .orchestration
                    .runs
                    .first()
                    .map(|run| run.id.clone())
            });
        self.fleet.orchestration.run = shown.and_then(|id| store.load_run(&id).ok());
    }

    pub fn orchestration_view_run(&self) -> Option<&Run> {
        self.fleet.orchestration.run.as_ref()
    }

    /// Stored runs, newest first.
    pub fn orchestration_runs(&self) -> &[RunSummary] {
        &self.fleet.orchestration.runs
    }

    /// Position of the shown run among [`Self::orchestration_runs`] (0 is the newest).
    pub fn orchestration_run_position(&self) -> usize {
        let shown = self
            .fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.as_str());
        self.fleet
            .orchestration
            .runs
            .iter()
            .position(|run| Some(run.id.as_str()) == shown)
            .unwrap_or(0)
    }

    /// Show the run `delta` places older (negative: newer) than the shown one.
    pub fn orchestration_show_run(&mut self, delta: i32) {
        let last = self.fleet.orchestration.runs.len().saturating_sub(1);
        let at = self
            .orchestration_run_position()
            .saturating_add_signed(delta as isize)
            .min(last);
        // The newest run stays unpinned, so a run started later takes its place.
        self.fleet.orchestration.selected = (at > 0)
            .then(|| {
                self.fleet
                    .orchestration
                    .runs
                    .get(at)
                    .map(|run| run.id.clone())
            })
            .flatten();
        self.fleet.orchestration.cancel_armed = None;
        self.fleet.orchestration.recovered.clear();
        self.orchestration_refresh();
    }

    /// True while Cancel waits for its second press.
    pub fn orchestration_cancel_armed(&self) -> bool {
        self.fleet.orchestration.cancel_armed.is_some()
            && self.fleet.orchestration.cancel_armed.as_deref()
                == self
                    .fleet
                    .orchestration
                    .run
                    .as_ref()
                    .map(|run| run.meta.id.as_str())
    }

    /// Cancel the shown run. It stops agents, so the first press only arms the button.
    pub fn orchestration_cancel_run(&mut self) {
        let Some(id) = self
            .fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.clone())
        else {
            return;
        };
        if !self.orchestration_cancel_armed() {
            self.fleet.orchestration.cancel_armed = Some(id);
            return;
        }
        self.fleet.orchestration.cancel_armed = None;
        let result = self.orchestration_engine().cancel(&id, None);
        self.status = match result {
            Ok(_) => StatusMessage::success(crate::i18n::tr("fixup.orchestration.run_cancelled")),
            Err(err) => StatusMessage::error(err.to_string()),
        };
        self.orchestration_refresh();
    }

    /// Run a failed or cancelled task of the shown run again.
    pub fn orchestration_retry_task(&mut self, task: &str) {
        let Some(id) = self
            .fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.clone())
        else {
            return;
        };
        match self.orchestration_engine().retry(&id, task) {
            Ok(_) => self.orchestration_drive(&id),
            Err(err) => self.status = StatusMessage::error(err.to_string()),
        }
        self.orchestration_refresh();
    }

    /// Answer a task of the shown run that waits for a review.
    pub fn orchestration_decide_gate(&mut self, task: &str, approved: bool) {
        let Some(id) = self
            .fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.clone())
        else {
            return;
        };
        let recorded = self
            .orchestration_engine()
            .record_gate(&id, task, approved, None);
        match recorded {
            Ok((run, next)) => {
                if let Some(next) = next {
                    self.orchestration_resume(next);
                } else if run.state == RunState::Running {
                    self.orchestration_drive(&id);
                }
            }
            Err(err) => self.status = StatusMessage::error(err.to_string()),
        }
        self.orchestration_refresh();
    }

    /// Last restart recovery list shown under the dashboard heading.
    pub fn orchestration_recovered(&self) -> &[String] {
        &self.fleet.orchestration.recovered
    }

    /// Recover interrupted tasks of the viewed run from the store and reload. The status line
    /// always says what happened.
    pub fn orchestration_recover(&mut self) {
        self.orchestration_refresh();
        let Some(id) = self
            .fleet
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.clone())
        else {
            self.status = StatusMessage::info(crate::i18n::tr("fixup.orchestration.recover_none"));
            return;
        };
        // Tasks this app is driving have live agents; requeueing them would start a second one.
        if self.orchestration_driving(&id) {
            self.status = StatusMessage::info(crate::i18n::tr("fixup.orchestration.recover_live"));
            return;
        }
        let mut orchestrator = lumen_orchestration::Orchestrator::open(self.data_dir());
        match orchestrator.recover(&id) {
            Ok(recovered) => {
                self.fleet.orchestration.recovered = recovered;
                if self.fleet.orchestration.recovered.is_empty() {
                    self.status =
                        StatusMessage::info(crate::i18n::tr("fixup.orchestration.recover_nothing"));
                } else {
                    self.status = StatusMessage::success(crate::i18n::tr_args(
                        "fixup.orchestration.recover_done",
                        &[(
                            "n",
                            crate::i18n::Arg::Usize(self.fleet.orchestration.recovered.len()),
                        )],
                    ));
                    self.orchestration_drive(&id);
                }
            }
            Err(err) => self.status = StatusMessage::error(err.to_string()),
        }
        self.orchestration_refresh();
    }

    /// The command that runs a goal against the open project, for the empty page to copy.
    pub fn orchestration_start_command(&self) -> String {
        format!(
            "lumen orchestrate run --goal \"...\" --repo {}",
            quote_path(&self.ws.cwd.to_string_lossy())
        )
    }

    /// Copy the prompt of "How to use it" starter `index` to the clipboard.
    pub fn orchestration_copy_starter(&mut self, index: usize) {
        if let Some(starter) = ORCHESTRATION_STARTERS.get(index) {
            self.copy_text(starter.prompt, "starter prompt");
        }
    }

    /// Deterministic check result for scene renders: every agent found, or the three roles'
    /// default programs missing.
    pub(crate) fn scene_orchestration_check(&mut self, missing: bool) {
        self.fleet.orchestration.check = Some(if missing {
            vec![(AgentRole::Worker, "claude".to_owned())]
        } else {
            Vec::new()
        });
    }

    /// Re-run the "Orchestration tools" check: every role's agent program must resolve on PATH
    /// (or be an existing absolute path). Missing programs are listed in the Settings pane.
    pub fn orchestration_recheck(&mut self) {
        let config = self.orchestration_config();
        let missing = AgentRole::ALL
            .into_iter()
            .filter_map(|role| {
                let program = config.agent(role).program.trim().to_owned();
                (program.is_empty() || !lumen_workspace::open_in::on_path(&program))
                    .then_some((role, program))
            })
            .collect();
        self.fleet.orchestration.check = Some(missing);
    }

    /// Roles whose agent program was not found by the last check (`None` before the first).
    pub fn orchestration_check(&self) -> Option<&[(AgentRole, String)]> {
        self.fleet.orchestration.check.as_deref()
    }

    /// Show the evidence ledger of the run on screen.
    pub fn orchestration_open_ledger(&mut self) {
        if let Some(run) = self.fleet.orchestration.run.as_ref() {
            let session = lumen_orchestration::ledger::session_of(&run.meta.id);
            self.open_evidence_of(&session);
        }
    }

    /// Scene: two tasks judged by acceptance criteria, one waiting for approval.
    pub(crate) fn scene_orchestration_spec(&mut self) {
        use lumen_orchestration::model::{
            AcceptanceSpec, Criterion, CriterionJudge, CriterionResult, GateSpec, RunMeta, Task,
            TaskSpec,
        };
        let ko = self.lang() == crate::Language::Ko;
        let text = |english: &str, korean: &str| if ko { korean } else { english }.to_owned();
        let criterion = |text: String, check: &str| Criterion {
            text,
            check: check.split_whitespace().map(str::to_owned).collect(),
        };
        let result = |number, passed, detail: &str| CriterionResult {
            number,
            passed,
            by: CriterionJudge::Check,
            detail: detail.to_owned(),
            at: 1_700_000_400,
        };
        let config = OrchestrationConfig::default();
        let mut run = Run::new(RunMeta {
            id: "r-91c2".to_owned(),
            goal: text(
                "Make uploads survive a dropped connection",
                "연결이 끊겨도 업로드가 이어지게 만들기",
            ),
            repo: Some("/work/lumen".to_owned()),
            base_branch: Some("main".to_owned()),
            workspace: "/work/lumen".to_owned(),
            created_at: 1_700_000_000,
            depth: 0,
            config: config.clone(),
        });
        run.state = RunState::Running;
        let task = |id: &str, title: String, spec: AcceptanceSpec| {
            lumen_orchestration::graph::task_from_spec(
                &TaskSpec {
                    id: id.to_owned(),
                    title,
                    prompt: String::new(),
                    deps: Vec::new(),
                    agent: String::new(),
                    gates: vec![GateSpec::Spec(spec)],
                    max_retries: None,
                    timeout_secs: None,
                },
                0,
                config.max_retries,
                config.timeout_secs,
            )
        };
        let retry = task(
            "retry",
            text("Retry failed uploads", "실패한 업로드 다시 시도"),
            AcceptanceSpec {
                goal: text(
                    "A dropped connection does not lose the file",
                    "연결이 끊겨도 파일을 잃지 않는다",
                ),
                non_goals: vec![text("Changing the server protocol", "서버 프로토콜 변경")],
                criteria: vec![
                    criterion(
                        text("Upload tests pass", "업로드 테스트가 통과한다"),
                        "cargo test -p upload",
                    ),
                    criterion(
                        text("No lint warnings", "린트 경고가 없다"),
                        "cargo clippy -p upload",
                    ),
                    criterion(
                        text(
                            "The progress bar resumes where it stopped",
                            "진행 막대가 멈춘 지점부터 이어진다",
                        ),
                        "",
                    ),
                ],
                ..AcceptanceSpec::default()
            },
        );
        run.tasks.push(Task {
            state: TaskState::Review,
            attempts: 1,
            criteria: vec![result(1, true, "ok"), result(2, true, "ok")],
            ..retry
        });
        let resume = task(
            "resume",
            text("Resume after restart", "다시 시작한 뒤 이어 올리기"),
            AcceptanceSpec {
                criteria: vec![criterion(
                    text("Restart tests pass", "재시작 테스트가 통과한다"),
                    "cargo test -p upload",
                )],
                ..AcceptanceSpec::default()
            },
        );
        run.tasks.push(Task {
            state: TaskState::Failed,
            attempts: 2,
            criteria: vec![result(1, false, "1 test failed")],
            error: Some("spec gate failed: criteria 1".to_owned()),
            order: 1,
            ..resume
        });
        self.fleet.orchestration.runs = vec![lumen_orchestration::summarize(&run)];
        self.fleet.orchestration.run = Some(run);
        self.route_to_page(PageKind::Orchestration);
    }

    /// Open the Orchestration page (task graph with states).
    pub fn open_orchestration_page(&mut self) {
        self.note_feature("orchestration");
        self.orchestration_refresh();
        self.route_to_page(PageKind::Orchestration);
    }

    /// The engine used by the IPC methods, opened against the data directory on first use.
    pub(crate) fn orchestration_engine(&mut self) -> &mut lumen_orchestration::Orchestrator {
        let dir = self.data_dir().to_path_buf();
        let engine = self
            .fleet
            .orchestration
            .engine
            .get_or_insert_with(|| lumen_orchestration::Orchestrator::open(&dir));
        engine.reload_config();
        engine
    }

    /// Build a deterministic task graph for scene renders and tests (no store reads).
    #[allow(
        clippy::too_many_lines,
        reason = "one full fixture graph with dispatches, gates and a message in scene order"
    )]
    pub fn scene_orchestration_fixture(&mut self) {
        use lumen_orchestration::model::{
            Dispatch, DispatchKind, DispatchStatus, GateSpec, Message, MessageKind, RunMeta, Task,
        };
        let config = OrchestrationConfig::default();
        let meta = RunMeta {
            id: "r-7f3a".to_owned(),
            goal: "Ship the release notes and verify the build".to_owned(),
            repo: Some("/work/lumen".to_owned()),
            base_branch: Some("main".to_owned()),
            workspace: "/work/lumen".to_owned(),
            created_at: 1_700_000_000,
            depth: 0,
            config: config.clone(),
        };
        let mut run = Run::new(meta);
        run.state = RunState::Running;
        run.updated_at = 1_700_000_600;
        let mut add = |task: Task| run.tasks.push(task);
        add(Task {
            id: "plan".to_owned(),
            title: "Inspect the changelog and open issues".to_owned(),
            prompt: "Read CHANGELOG.md and list candidate release notes.".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            gate_index: 0,
            max_retries: 1,
            timeout_secs: 1_800,
            state: TaskState::Passed,
            attempts: 1,
            worktree: "/work/lumen-orchestrate-a1b2c3-plan".to_owned(),
            branch: "lumen-orchestrate-a1b2c3-plan".to_owned(),
            summary: Some("Found 6 merged pull requests for this release.".to_owned()),
            error: None,
            gate_output: None,
            criteria: Vec::new(),
            dispatches: vec![Dispatch {
                id: "d-plan-1".to_owned(),
                task_id: "plan".to_owned(),
                kind: DispatchKind::Worker,
                agent: "claude".to_owned(),
                worktree: "/work/lumen-orchestrate-a1b2c3-plan".to_owned(),
                attempt: 1,
                status: DispatchStatus::Done,
                started_at: 1_700_000_010,
                finished_at: Some(1_700_000_120),
                exit_code: Some(0),
                pid: None,
                result: None,
            }],
            order: 0,
            retried: false,
        });
        add(Task {
            id: "notes".to_owned(),
            title: "Draft release notes".to_owned(),
            prompt: "Write the 0.1.0 release notes from the merged PRs.".to_owned(),
            deps: vec!["plan".to_owned()],
            agent: String::new(),
            gates: vec![
                GateSpec::Tests {
                    command: vec!["cargo".into(), "test".into()],
                },
                GateSpec::default_review(),
            ],
            gate_index: 1,
            max_retries: 2,
            timeout_secs: 1_800,
            state: TaskState::Review,
            attempts: 1,
            worktree: "/work/lumen-orchestrate-a1b2c3-notes".to_owned(),
            branch: "lumen-orchestrate-a1b2c3-notes".to_owned(),
            summary: Some("Drafted 12 bullets; tests pass.".to_owned()),
            error: None,
            gate_output: Some("test result: ok. 3762 passed".to_owned()),
            criteria: Vec::new(),
            dispatches: vec![
                Dispatch {
                    id: "d-notes-1".to_owned(),
                    task_id: "notes".to_owned(),
                    kind: DispatchKind::Worker,
                    agent: "claude".to_owned(),
                    worktree: "/work/lumen-orchestrate-a1b2c3-notes".to_owned(),
                    attempt: 1,
                    status: DispatchStatus::Done,
                    started_at: 1_700_000_200,
                    finished_at: Some(1_700_000_310),
                    exit_code: Some(0),
                    pid: None,
                    result: None,
                },
                Dispatch {
                    id: "d-notes-review".to_owned(),
                    task_id: "notes".to_owned(),
                    kind: DispatchKind::Reviewer,
                    agent: "claude".to_owned(),
                    worktree: "/work/lumen-orchestrate-a1b2c3-notes".to_owned(),
                    attempt: 1,
                    status: DispatchStatus::Running,
                    started_at: 1_700_000_330,
                    finished_at: None,
                    exit_code: None,
                    pid: None,
                    result: None,
                },
            ],
            order: 1,
            retried: false,
        });
        add(Task {
            id: "verify".to_owned(),
            title: "Run the regression gate".to_owned(),
            prompt: "Run scripts/regression_gate.sh and report failures.".to_owned(),
            deps: vec!["notes".to_owned()],
            agent: String::new(),
            gates: vec![GateSpec::Tests {
                command: vec!["cargo".to_owned(), "test".to_owned()],
            }],
            gate_index: 0,
            max_retries: 1,
            timeout_secs: 2_400,
            state: TaskState::Pending,
            attempts: 0,
            worktree: String::new(),
            branch: String::new(),
            summary: None,
            error: None,
            gate_output: None,
            criteria: Vec::new(),
            dispatches: Vec::new(),
            order: 2,
            retried: false,
        });
        add(Task {
            id: "docs".to_owned(),
            title: "Update the README screenshots".to_owned(),
            prompt: "Refresh the dashboard screenshot.".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            gate_index: 0,
            max_retries: 0,
            timeout_secs: 1_200,
            state: TaskState::Failed,
            attempts: 1,
            worktree: "/work/lumen-orchestrate-a1b2c3-docs".to_owned(),
            branch: "lumen-orchestrate-a1b2c3-docs".to_owned(),
            summary: None,
            error: Some("worker exited 1: screenshot tool unavailable".to_owned()),
            gate_output: None,
            criteria: Vec::new(),
            dispatches: Vec::new(),
            order: 3,
            retried: false,
        });
        let message = Message {
            id: "m1".to_owned(),
            run_id: "r-7f3a".to_owned(),
            from: "notes".to_owned(),
            to: "coordinator".to_owned(),
            kind: MessageKind::Status,
            subject: "Draft ready for review".to_owned(),
            body: "Twelve bullets written; waiting on the reviewer.".to_owned(),
            task_id: Some("notes".to_owned()),
            created_at: 1_700_000_320,
            read: false,
            delivered: true,
            held: false,
        };
        run.messages.push(message);
        run.permissions.push(PermissionRequest {
            id: "p1".to_owned(),
            run_id: "r-7f3a".to_owned(),
            task_id: "notes".to_owned(),
            action: "cargo fmt --all".to_owned(),
            reason: "The reviewer asked for formatted sources.".to_owned(),
            status: PermissionStatus::Pending,
            decided_by: None,
            decision_reason: String::new(),
            created_at: 1_700_000_340,
            decided_at: None,
        });
        self.fleet.orchestration.run = Some(run.clone());
        self.fleet.orchestration.runs = vec![lumen_orchestration::summarize(&run)];
        self.route_to_page(PageKind::Orchestration);
    }
}

fn step_u32(value: u32, delta: i32, min: u32, max: u32) -> u32 {
    let next = i64::from(value) + i64::from(delta);
    next.clamp(i64::from(min), i64::from(max)) as u32
}

fn step_u64(value: u64, delta: i32, min: u64, max: u64, step: u64) -> u64 {
    let delta = i64::from(delta) * i64::try_from(step).unwrap_or(1);
    let next = i128::from(value) + i128::from(delta);
    next.clamp(i128::from(min), i128::from(max)) as u64
}
