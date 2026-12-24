//! Orchestration state for the app: settings helpers, the dashboard snapshot and the page switch.
//!
//! The engine and its JSONL store live in `lumen-orchestration`; this module reads the store into
//! [`OrchestrationUi`] for the view and writes the settings edits back to `config.json`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lumen_orchestration::model::{
    AgentConfig, AgentRole, Decider, OrchestrationConfig, PermissionRequest, PermissionStatus, Run,
    RunState, TaskState,
};
use lumen_orchestration::store::{RunSummary, Store};

use crate::State;
use crate::pages::PageKind;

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
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

/// Step `run_id` until it leaves the running state and no agent of it is still alive.
fn drive(dir: &Path, run_id: &str, stop: &AtomicBool) -> Result<(), String> {
    let mut engine = lumen_orchestration::Orchestrator::open(dir);
    let mut running = true;
    while !stop.load(Ordering::Relaxed) {
        let run = if running {
            engine.tick(run_id)?.run
        } else {
            engine.poll(run_id)?
        };
        running = run.state == RunState::Running;
        if !running && engine.live_runs().is_empty() {
            break;
        }
        // Parked, not asleep: dropping the driver wakes it to stop at once.
        std::thread::park_timeout(DRIVE_INTERVAL);
    }
    Ok(())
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
        self.orchestration.engine = None;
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
        self.orchestration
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
            .orchestration
            .run
            .as_ref()
            .map(|run| run.meta.id.clone())
        else {
            return;
        };
        let result = lumen_orchestration::Orchestrator::open(self.data_dir()).decide_permission(
            &run_id,
            id,
            allow,
            Decider::User,
            "",
        );
        if let Err(err) = result {
            self.status = crate::status::StatusMessage::error(err);
        }
        self.orchestration_refresh();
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
            .settings_ui
            .field_mut(crate::SettingsField::OrchestrationPrompt)
        {
            field.set_text("");
            field.move_doc_end(false);
        }
    }

    /// Advance `run_id` in the background until it finishes. A no-op while it is being driven.
    pub(crate) fn orchestration_drive(&mut self, run_id: &str) {
        if self.orchestration_driving(run_id) {
            return;
        }
        let dir = self.data_dir().to_path_buf();
        let id = run_id.to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = std::thread::spawn(move || drive(&dir, &id, &stopped));
        self.orchestration.drivers.insert(
            run_id.to_owned(),
            Driver {
                stop,
                thread: Some(thread),
            },
        );
    }

    /// True while a background scheduler owns `run_id`.
    pub(crate) fn orchestration_driving(&self, run_id: &str) -> bool {
        self.orchestration
            .drivers
            .get(run_id)
            .is_some_and(|driver| {
                driver
                    .thread
                    .as_ref()
                    .is_some_and(|thread| !thread.is_finished())
            })
    }

    /// True while any orchestration work started by this app is in flight.
    pub(crate) fn orchestration_pending(&self) -> bool {
        !self.orchestration.drivers.is_empty()
    }

    /// Reload the dashboard while runs advance, report scheduler errors and collect agents the
    /// IPC engine started (a reviewer launched by an `orchestration.done` call).
    pub(crate) fn poll_orchestration(&mut self) -> bool {
        let live = self
            .orchestration
            .engine
            .as_ref()
            .map(lumen_orchestration::Orchestrator::live_runs)
            .unwrap_or_default();
        if (self.orchestration.drivers.is_empty() && live.is_empty())
            || self
                .orchestration
                .driven_at
                .is_some_and(|at| at.elapsed() < DRIVE_INTERVAL)
        {
            return false;
        }
        self.orchestration.driven_at = Some(Instant::now());
        let mut errors = Vec::new();
        self.orchestration.drivers.retain(|_, driver| {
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
        if let Some(engine) = self.orchestration.engine.as_mut() {
            for run_id in live {
                if let Err(err) = engine.poll(&run_id) {
                    errors.push(err);
                }
            }
        }
        if let Some(err) = errors.pop() {
            self.status = crate::status::StatusMessage::error(err);
        }
        self.orchestration_refresh();
        true
    }

    /// Reload the dashboard snapshot from the JSONL store.
    pub fn orchestration_refresh(&mut self) {
        let store = Store::new(self.data_dir());
        self.orchestration.runs = store.list_runs().unwrap_or_default();
        self.orchestration.run = store
            .latest_run_id()
            .ok()
            .flatten()
            .and_then(|id| store.load_run(&id).ok());
    }

    pub fn orchestration_view_run(&self) -> Option<&Run> {
        self.orchestration.run.as_ref()
    }

    pub fn orchestration_runs(&self) -> &[RunSummary] {
        &self.orchestration.runs
    }

    /// Last restart recovery list shown under the dashboard heading.
    pub fn orchestration_recovered(&self) -> &[String] {
        &self.orchestration.recovered
    }

    /// Recover interrupted tasks of the viewed run from the store and reload.
    pub fn orchestration_recover(&mut self) {
        let store = Store::new(self.data_dir());
        let Ok(Some(id)) = store.latest_run_id() else {
            return;
        };
        // Tasks this app is driving have live agents; requeueing them would start a second one.
        if self.orchestration_driving(&id) {
            return;
        }
        let mut orchestrator = lumen_orchestration::Orchestrator::open(self.data_dir());
        self.orchestration.recovered = orchestrator.recover(&id).unwrap_or_default();
        if !self.orchestration.recovered.is_empty() {
            self.orchestration_drive(&id);
        }
        self.orchestration_refresh();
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
        self.orchestration.check = Some(if missing {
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
        self.orchestration.check = Some(missing);
    }

    /// Roles whose agent program was not found by the last check (`None` before the first).
    pub fn orchestration_check(&self) -> Option<&[(AgentRole, String)]> {
        self.orchestration.check.as_deref()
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
            id: "r-scene".to_owned(),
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
            dispatches: Vec::new(),
            order: 2,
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
            dispatches: Vec::new(),
            order: 3,
        });
        let message = Message {
            id: "m1".to_owned(),
            run_id: "r-scene".to_owned(),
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
            run_id: "r-scene".to_owned(),
            task_id: "notes".to_owned(),
            action: "cargo fmt --all".to_owned(),
            reason: "The reviewer asked for formatted sources.".to_owned(),
            status: PermissionStatus::Pending,
            decided_by: None,
            decision_reason: String::new(),
            created_at: 1_700_000_340,
            decided_at: None,
        });
        self.orchestration.run = Some(run.clone());
        self.orchestration.runs = vec![lumen_orchestration::summarize(&run)];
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
