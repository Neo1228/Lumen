//! Orchestration runtime: start runs, dispatch agents into worktrees, run gates, collect
//! mailbox messages, tick timeouts and recover after a restart.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use lumen_workspace::placement::Placement;
use lumen_workspace::worktree_scan::{self, CreateSpec, snapshot};

use crate::actor::{self, Action, Actor, AgentId, Caller, PROOF_VAR};
use crate::agent::{AgentEnv, AgentOutput, launch_agent};
use crate::check::command_line;
use crate::decompose::{check_agent_names, load_plan_file};
use crate::error::OrchestrationError;
use crate::graph::{self, FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS, Outcome};
use crate::ledger::{self, Judged};
use crate::model::task_name;
use crate::model::{
    AcceptanceSpec, AgentKind, CommandOrigin, CriterionJudge, CriterionResult, Decider, Dispatch,
    DispatchKind, DispatchStatus, Event, Failure, GateRun, GateSpec, Message, MessageKind,
    OrchestrationConfig, PermissionRequest, PermissionStatus, RUN_FORMAT, Run, RunMeta, RunState,
    SpecVerifier, Task, TaskSpec, TaskState, clip, truncate,
};
use crate::provider::{
    PERMISSION_WAIT, ProviderHost, ProviderTask, installed_host, permission_queue, provider_of,
    run_provider,
};
use crate::store::{DriverLock, PermissionWaiter, Store, fresh_id, now_secs};

mod capacity;
mod checks;
mod commands;
mod creating;
mod folder;
mod gates;
mod mail;
mod messages;
pub use mail::{Outgoing, open_questions};
mod owed;
mod ownership;
mod parse_results;
mod permissions;
mod preview;
pub use preview::combined_preview;
mod results;
mod spawn;
mod start;
mod verdict_schema;
mod verify;
mod watch;
mod worker;
use self::gates::GateDone;
use self::owed::{HOLD_PROCESS, HOLD_UNTRUSTED};
pub use self::ownership::DispatchStep;
use self::parse_results::{
    acceptance_brief, continuation, criteria_report, merge_judgements, name_failed_criteria,
    parse_reviewer_result, parse_verification, stated_report, unknown_task, verifier_prompt,
    worker_report,
};
use self::watch::answered;
use crate::quit::{self, Ticket};

/// Permission requests of one run that may wait for an answer at the same time. Answered ones
/// do not count.
const MAX_PENDING_PERMISSIONS: usize = 256;
/// The longest action a permission request may carry, in bytes. A request is shown and allowed
/// whole, so a longer one is refused rather than cut.
pub(crate) const MAX_ACTION_BYTES: usize = 16 * 1024;

/// How long an agent that reported `done` may take to leave before it is ended.
const DONE_GRACE: Duration = Duration::from_secs(30);

type StepHook = Box<dyn Fn(DispatchStep) + Send>;

/// Result of one driver tick.
#[derive(Clone, Debug)]
pub struct TickReport {
    pub run: Run,
    pub dispatched: Vec<String>,
    pub finished: Vec<String>,
}

struct Finished {
    run_id: String,
    dispatch_id: String,
    task_id: String,
    output: AgentOutput,
    /// What the work came to in git, kept by the thread that waited.
    taken: results::Taken,
    /// Held until the report is applied, so that a quit waits for it; `None` for an agent
    /// that never started.
    ticket: Option<Ticket>,
}

/// What a thread waiting for a process sends back.
enum Report {
    Agent(Finished),
    Gate(GateDone),
}

struct SpawnRequest {
    /// The place among this computer's agents, taken before the dispatch was recorded.
    slot: Option<crate::store::Slot>,
    run_id: String,
    dispatch_id: String,
    task_id: String,
    prompt: String,
    config: crate::model::AgentConfig,
    worktree: PathBuf,
    timeout_secs: u64,
    role: &'static str,
    depth: u32,
    kind: AgentKind,
}

/// A task whose result is recorded and whose next gate still has to run: a tests command, or a
/// reviewer to launch. [`Orchestrator::queue`] or [`Orchestrator::resume`] carries it on.
#[derive(Debug)]
pub struct Continuation {
    run_id: String,
    task_id: String,
    outcome: Outcome,
}

impl Continuation {
    pub fn run_id(&self) -> &str {
        &self.run_id
    }
}

/// Work the engine owes a run. It stays queued until it succeeds or fails for good.
enum Owed {
    Finished(Finished),
    GateDone(GateDone),
    Gate(Continuation),
}

/// The orchestration engine over one data directory.
pub struct Orchestrator {
    store: Store,
    config: OrchestrationConfig,
    tx: mpsc::Sender<Report>,
    rx: Receiver<Report>,
    /// Process groups of earlier dispatches being ended, off the calling thread.
    endings: HashMap<u32, thread::JoinHandle<()>>,
    /// The agent on whose behalf runs are started: they nest under its dispatch.
    nested: Option<AgentId>,
    /// Whether a cancel may return before what it cancelled is gone.
    background_endings: bool,
    /// Dispatches with a running process, by dispatch id, with the run and task they belong to.
    live: HashMap<String, (String, String)>,
    /// The runs this engine drives. Every agent thread shares its run's lock.
    locks: HashMap<String, Arc<DriverLock>>,
    /// The working folders this driver's tasks hold, by run and task, each with its lock name.
    folders: std::sync::Mutex<folder::FolderHolds>,
    /// The places this driver's runs keep in the queue for an agent slot.
    queue: std::sync::Mutex<capacity::Queue>,
    done_grace: Duration,
    step_hook: Option<StepHook>,
    /// Results and gates not yet applied, oldest first.
    backlog: VecDeque<Owed>,
    creations: creating::Creations,
    /// Whose plans and tasks the next starts and additions are.
    author: CommandOrigin,
    /// Runs `kind: provider` agents and writes their ledger.
    host: Option<Arc<dyn ProviderHost>>,
    permission_wait: Duration,
}

impl std::fmt::Debug for Orchestrator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Orchestrator")
            .field("store", &self.store)
            .field("config", &self.config)
            .field("live", &self.live.len())
            .finish()
    }
}

impl Orchestrator {
    /// Open the engine for `data_dir`, reading `orchestration/config.json`.
    pub fn open(data_dir: &Path) -> Self {
        let store = Store::new(data_dir);
        let config = store.load_config();
        let (tx, rx) = mpsc::channel();
        Self {
            store,
            config,
            tx,
            rx,
            endings: HashMap::new(),
            background_endings: false,
            nested: None,
            live: HashMap::new(),
            locks: HashMap::new(),
            folders: std::sync::Mutex::default(),
            queue: std::sync::Mutex::default(),
            done_grace: DONE_GRACE,
            step_hook: None,
            backlog: VecDeque::new(),
            creations: creating::Creations::default(),
            author: CommandOrigin::Person,
            host: installed_host(),
            permission_wait: PERMISSION_WAIT,
        }
    }

    /// Run `kind: provider` agents on `host`, and deny their tool calls after
    /// `permission_wait` without an answer.
    #[must_use]
    pub fn with_provider_host(
        mut self,
        host: Arc<dyn ProviderHost>,
        permission_wait: Duration,
    ) -> Self {
        self.host = Some(host);
        self.permission_wait = permission_wait;
        self
    }

    /// Who `caller` is, if it may do `action` to the run.
    pub fn allow(
        &self,
        caller: &Caller,
        run_id: Option<&str>,
        action: Action<'_>,
    ) -> Result<Actor, OrchestrationError> {
        let actor = actor::identify(&self.store, caller)?;
        actor::authorize(&self.store, &actor, run_id, action)?;
        Ok(actor)
    }

    /// Start the next runs for `agent`, or for nobody's agent. Where such a run sits and how
    /// deep comes from the agent's dispatch, never from what it asks, and it may lower the
    /// limits of its parent, not raise them.
    pub fn nest_under(&mut self, agent: Option<AgentId>) {
        self.author = if agent.is_some() {
            CommandOrigin::Agent
        } else {
            CommandOrigin::Person
        };
        self.nested = agent;
    }

    /// Return from a cancel without waiting for the processes it ends: for a caller on a
    /// thread that must not stall, which stays alive long enough for them to be ended.
    #[must_use]
    pub fn with_background_endings(mut self) -> Self {
        self.background_endings = true;
        self
    }

    /// Give an agent `grace` to leave after it reported, before it is ended.
    #[doc(hidden)]
    #[must_use]
    pub fn with_done_grace(mut self, grace: Duration) -> Self {
        self.done_grace = grace;
        self
    }

    /// Call `hook` at every step of the dispatch order, so a test can kill the driver there.
    #[doc(hidden)]
    #[must_use]
    pub fn with_step_hook(mut self, hook: impl Fn(DispatchStep) + Send + 'static) -> Self {
        self.step_hook = Some(Box::new(hook));
        self
    }

    fn step(&self, step: DispatchStep) {
        if let Some(hook) = &self.step_hook {
            hook(step);
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn config(&self) -> &OrchestrationConfig {
        &self.config
    }

    /// Use `config` for runs this engine starts from now on, without saving it.
    pub fn use_config(&mut self, mut config: OrchestrationConfig) {
        config.sanitize();
        self.config = config;
    }

    /// Reload settings from disk.
    pub fn reload_config(&mut self) {
        self.config = self.store.load_config();
    }

    /// Save settings and use them from now on.
    pub fn save_config(&mut self, config: OrchestrationConfig) -> Result<(), OrchestrationError> {
        self.store.save_config(&config)?;
        self.reload_config();
        Ok(())
    }

    /// Drain finished agent results and refresh task states without dispatching new workers.
    pub fn poll(&mut self, run_id: &str) -> Result<Run, OrchestrationError> {
        self.drain_finished()?;
        self.queue_owed(run_id)?;
        self.drain_finished()?;
        self.refresh_and_persist(run_id)
    }

    /// Runs with a worker or reviewer process started by this engine and not yet collected.
    pub fn live_runs(&self) -> BTreeSet<String> {
        self.live.values().map(|(run, _)| run.clone()).collect()
    }

    /// Apply every finished agent result to its own run; returns the finished task ids. A
    /// result that meets a passing fault (a locked store, a full disk) stays queued, so the
    /// next step retries it instead of leaving its task running forever.
    fn drain_finished(&mut self) -> Result<Vec<(String, String)>, OrchestrationError> {
        let mut done = Vec::new();
        while let Ok(report) = self.rx.try_recv() {
            match report {
                Report::Agent(finished) => {
                    self.live.remove(&finished.dispatch_id);
                    done.push((finished.run_id.clone(), finished.task_id.clone()));
                    self.backlog.push_back(Owed::Finished(finished));
                }
                Report::Gate(gate) => {
                    done.push((gate.run_id.clone(), gate.task_id.clone()));
                    self.backlog.push_back(Owed::GateDone(gate));
                }
            }
        }
        while let Some(owed) = self.backlog.pop_front() {
            let step = match &owed {
                Owed::Finished(finished) => self.handle_finished(finished),
                Owed::GateDone(gate) => self.apply_gate(gate),
                Owed::Gate(next) => self.continue_outcome(next).map(|()| None),
            };
            match step {
                Ok(Some(next)) => self.backlog.push_front(Owed::Gate(next)),
                Ok(None) => {}
                Err(err) => {
                    if err.is_transient() {
                        self.backlog.push_front(owed);
                    }
                    return Err(err);
                }
            }
        }
        Ok(done)
    }

    /// Nothing is running or queued for `run_id` in this engine.
    pub fn idle(&self, run_id: &str) -> bool {
        !self.live.values().any(|(run, _)| run == run_id)
            && !self.creations.any_of(run_id)
            && !self.backlog.iter().any(|owed| match owed {
                Owed::Finished(finished) => finished.run_id == run_id,
                Owed::GateDone(gate) => gate.run_id == run_id,
                Owed::Gate(next) => next.run_id == run_id,
            })
    }

    /// Have the next [`Orchestrator::tick`] or [`Orchestrator::poll`] carry `next` on.
    pub fn queue(&mut self, next: Continuation) {
        self.backlog.push_back(Owed::Gate(next));
    }

    /// Add one task manually to a running run.
    pub fn add_task(&mut self, run_id: &str, spec: TaskSpec) -> Result<Task, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let mut specs = specs_of(&run);
            specs.push(spec.clone());
            graph::validate_specs(&specs)?;
            if run.task(&spec.id).is_some() {
                return Err(format!("task '{}' already exists", spec.id).into());
            }
            if self.author == CommandOrigin::Agent {
                check_agent_names(std::slice::from_ref(&spec), &self.config)?;
            }
            let order = u64::try_from(run.tasks.len()).unwrap_or(u64::MAX);
            let mut task = graph::task_from_spec(
                &spec,
                order,
                self.config.max_retries,
                self.config.timeout_secs,
            );
            task.command_origin = self.author;
            store.append_event(run_id, &Event::TaskAdded { task: task.clone() })?;
            run.tasks.push(task);
            for id in graph::refresh_ready(&mut run) {
                if let Some(task) = run.task(&id) {
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                }
            }
            Ok(())
        })?;
        let mut run = self.refresh_and_persist(run_id)?;
        let at = run.tasks.iter().position(|task| task.id == spec.id);
        at.map(|at| run.tasks.swap_remove(at)).ok_or_else(|| {
            OrchestrationError::Corrupt(format!("task '{}' missing after add", spec.id))
        })
    }

    /// Load a run as stored (no mutation).
    pub fn run(&self, run_id: &str) -> Result<Run, OrchestrationError> {
        self.store.load_run(run_id)
    }

    /// The requested run, or the newest one when `run_id` is `None`.
    pub fn resolve_run(&self, run_id: Option<&str>) -> Result<Run, OrchestrationError> {
        match run_id {
            Some(id) => self.store.load_run(id),
            None => {
                let latest = self.store.latest_run_id()?.ok_or_else(|| {
                    OrchestrationError::NotFound("no orchestration runs yet".to_owned())
                })?;
                self.store.load_run(&latest)
            }
        }
    }

    /// Cancel the whole run, or one task when `task_id` is given.
    pub fn cancel(
        &mut self,
        run_id: &str,
        task_id: Option<&str>,
    ) -> Result<Run, OrchestrationError> {
        // Before the log, which may be locked or full: running agents watch the mark.
        self.store.mark_cancelled(run_id, task_id)?;
        let run = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let now = now_secs();
            let changed: Vec<String> = match task_id {
                Some(id) => {
                    if graph::cancel_task(&mut run, id, now) {
                        vec![id.to_owned()]
                    } else {
                        Vec::new()
                    }
                }
                None => graph::cancel_run(&mut run, now),
            };
            for id in &changed {
                if let Some(task) = run.task(id) {
                    for dispatch in &task.dispatches {
                        if dispatch.status == DispatchStatus::Cancelled {
                            store.mark_dispatch_cancelled(run_id, &dispatch.id)?;
                        }
                    }
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                }
            }
            graph::refresh_run_state(&mut run);
            store.append_event(
                run_id,
                &Event::RunUpdated {
                    state: run.state,
                    cancelled: run.cancelled,
                    at: now,
                },
            )?;
            // Nothing stays waiting on a stopped task.
            let waiting = run.permissions.iter().filter(|request| {
                request.status == PermissionStatus::Pending && changed.contains(&request.task_id)
            });
            for request in waiting {
                store.append_event(
                    run_id,
                    &Event::PermissionDecided {
                        id: request.id.clone(),
                        allowed: false,
                        by: Decider::User,
                        reason: "denied: the task was cancelled".to_owned(),
                        at: now,
                    },
                )?;
            }
            store.load_run(run_id)
        })?;
        self.end_cancelled(run_id)?;
        Ok(run)
    }

    /// Run a failed or cancelled task again. The next [`Orchestrator::tick`] dispatches it.
    pub fn retry(&mut self, run_id: &str, task_id: &str) -> Result<Run, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run.task(task_id).is_none() {
                return Err(unknown_task(task_id));
            }
            // Lifting the run's mark must not let off a process of an earlier cancellation.
            let cancelled = run
                .tasks
                .iter()
                .flat_map(|task| &task.dispatches)
                .filter(|dispatch| dispatch.status == DispatchStatus::Cancelled);
            for dispatch in cancelled {
                store.mark_dispatch_cancelled(run_id, &dispatch.id)?;
            }
            let changed =
                graph::retry_task(&mut run, task_id).map_err(OrchestrationError::Invalid)?;
            store.clear_cancelled(run_id, task_id)?;
            for id in &changed {
                if let Some(task) = run.task(id) {
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                }
            }
            store.append_event(
                run_id,
                &Event::RunUpdated {
                    state: run.state,
                    cancelled: run.cancelled,
                    at: now_secs(),
                },
            )?;
            Ok(run)
        })
    }

    /// Drive a run until it completes/fails/cancels or `timeout_secs` elapses. Recovers stale
    /// tasks first when `recover_stale` is true (a fresh process driving an existing run).
    pub fn drive(
        &mut self,
        run_id: &str,
        timeout_secs: u64,
        poll_ms: u64,
        recover_stale: bool,
    ) -> Result<Run, OrchestrationError> {
        if recover_stale {
            self.recover(run_id)?;
        }
        let started = Instant::now();
        let mut running = true;
        loop {
            // A failed run dispatches nothing more, but its other agents are still collected.
            let step = if running {
                self.tick(run_id).map(|report| report.run)
            } else {
                self.poll(run_id)
            };
            match step {
                Ok(run) => {
                    running = run.state == RunState::Running;
                    if !running && self.idle(run_id) {
                        if self.leave(run_id)? {
                            return Ok(run);
                        }
                        running = true;
                    }
                }
                // What it could not apply is still queued: try again.
                Err(err) if err.is_transient() => {}
                Err(err) => return Err(err),
            }
            // Quitting: nothing more starts, so the run stays as recorded for a resume.
            if quit::closed(self.store.data_dir()) && self.idle(run_id) {
                return self.run(run_id);
            }
            if timeout_secs > 0 && started.elapsed() >= Duration::from_secs(timeout_secs) {
                return Err(OrchestrationError::Invalid(format!(
                    "run '{run_id}' did not finish in {timeout_secs}s"
                )));
            }
            thread::sleep(Duration::from_millis(poll_ms.max(5)));
        }
    }

    /// Wait without dispatching new work: returns when the run leaves Running.
    pub fn wait(
        &self,
        run_id: &str,
        timeout_secs: u64,
        poll_ms: u64,
    ) -> Result<Run, OrchestrationError> {
        let started = Instant::now();
        loop {
            let run = self.store.load_run(run_id)?;
            if run.state != RunState::Running {
                return Ok(run);
            }
            if timeout_secs > 0 && started.elapsed() >= Duration::from_secs(timeout_secs) {
                return Err(OrchestrationError::Invalid(format!(
                    "run '{run_id}' still running after {timeout_secs}s"
                )));
            }
            thread::sleep(Duration::from_millis(poll_ms.max(5)));
        }
    }
}

/// The tasks of a run as a plan names them, for validating one more.
fn specs_of(run: &Run) -> Vec<TaskSpec> {
    run.tasks
        .iter()
        .map(|task| TaskSpec {
            id: task.id.clone(),
            title: task.title.clone(),
            prompt: task.prompt.clone(),
            deps: task.deps.clone(),
            agent: task.agent.clone(),
            gates: task.gates.clone(),
            max_retries: Some(task.max_retries),
            timeout_secs: Some(task.timeout_secs),
        })
        .collect()
}

#[cfg(test)]
mod tests;
