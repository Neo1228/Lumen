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
use crate::decompose::{decompose_with_agent, load_plan_file};
use crate::error::OrchestrationError;
use crate::graph::{self, FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS, Outcome};
use crate::ledger::{self, Judged};
use crate::model::task_name;
use crate::model::{
    AcceptanceSpec, AgentKind, CriterionJudge, CriterionResult, Decider, Dispatch, DispatchKind,
    DispatchStatus, Event, Failure, GateRun, GateSpec, Message, MessageKind, OrchestrationConfig,
    PermissionRequest, PermissionStatus, RUN_FORMAT, Run, RunMeta, RunState, SpecVerifier, Task,
    TaskSpec, TaskState, clip, truncate,
};
use crate::provider::{
    PERMISSION_WAIT, ProviderHost, ProviderTask, installed_host, permission_queue, provider_of,
    run_provider,
};
use crate::store::{DriverLock, PermissionWaiter, Store, fresh_id, now_secs};

mod folder;
mod gates;
mod messages;
mod owed;
mod ownership;
mod parse_results;
mod permissions;
mod results;
mod spawn;
mod verify;
mod watch;
mod worker;
use self::gates::GateDone;
use self::owed::{HOLD_PROCESS, HOLD_UNTRUSTED};
pub use self::ownership::DispatchStep;
use self::parse_results::{
    acceptance_brief, continuation, criteria_report, merge_judgements, name_failed_criteria,
    parse_reviewer_result, parse_verification, unknown_task, verifier_prompt, worker_report,
};
use self::watch::answered;

/// Permission requests of one run that may wait for an answer at the same time. Answered ones
/// do not count.
const MAX_PENDING_PERMISSIONS: usize = 256;
/// The longest action a permission request may carry, in bytes. A request is shown and allowed
/// whole, so a longer one is refused rather than cut.
pub(crate) const MAX_ACTION_BYTES: usize = 16 * 1024;

/// How long an agent that reported `done` may take to leave before it is ended.
const DONE_GRACE: Duration = Duration::from_secs(30);

type StepHook = Box<dyn Fn(DispatchStep) + Send>;

/// Lower each limit of `config` to that of the run it nests under. A budget or timeout of 0 is
/// none, so the smallest other value wins.
fn lower_to(config: &mut OrchestrationConfig, above: &OrchestrationConfig) {
    config.max_concurrent = config.max_concurrent.min(above.max_concurrent);
    config.max_retries = config.max_retries.min(above.max_retries);
    config.max_worker_depth = config.max_worker_depth.min(above.max_worker_depth);
    config.coordinator_approvals &= above.coordinator_approvals;
    config.terminal_approvals &= above.terminal_approvals;
    if above.timeout_secs != 0
        && (config.timeout_secs == 0 || above.timeout_secs < config.timeout_secs)
    {
        config.timeout_secs = above.timeout_secs;
    }
}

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
}

/// What a thread waiting for a process sends back.
enum Report {
    Agent(Finished),
    Gate(GateDone),
}

struct SpawnRequest {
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
    done_grace: Duration,
    step_hook: Option<StepHook>,
    /// Results and gates not yet applied, oldest first.
    backlog: VecDeque<Owed>,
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
            done_grace: DONE_GRACE,
            step_hook: None,
            backlog: VecDeque::new(),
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

    /// Create a run for `goal`. Uses `plan` when given, otherwise asks the coordinator agent.
    pub fn start(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        plan_file: Option<&Path>,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        self.start_in(goal, repo, None, base_branch, plan_file, depth)
    }

    /// [`Self::start`] for a caller in another process: without a repository the tasks run in
    /// `folder`, not in this process's own directory.
    pub fn start_in(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        folder: Option<&Path>,
        base_branch: Option<&str>,
        plan_file: Option<&Path>,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        self.check_depth(depth)?;
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("a goal is required".to_owned().into());
        }
        let workspace = match repo {
            Some(path) => lumen_common::paths::canonicalize(path)
                .map_err(|err| format!("repo {}: {err}", path.display()))?,
            None => match folder {
                Some(folder) => folder.to_path_buf(),
                None => std::env::current_dir().map_err(|err| format!("cwd: {err}"))?,
            },
        };
        // Before the coordinator agent runs there.
        self.check_trust(&workspace, &workspace)?;
        let run_id = fresh_id("r");
        let specs: Vec<TaskSpec> = match plan_file {
            Some(path) => load_plan_file(path, &self.config)?,
            None => decompose_with_agent(&self.config, goal, Some(&workspace), &run_id)?,
        };
        self.start_planned(goal, repo, base_branch, specs, workspace, depth)
    }

    /// A run at `depth` dispatches workers one deeper, so it cannot start at the limit.
    fn check_depth(&self, depth: u32) -> Result<(), OrchestrationError> {
        let mut limit = self.config.max_worker_depth;
        let depth = match &self.nested {
            Some(agent) => {
                let above = self.store.load_run(&agent.run_id)?.meta;
                limit = limit.min(above.config.max_worker_depth);
                above.depth.saturating_add(1)
            }
            None => depth,
        };
        if depth >= limit {
            return Err(format!(
                "worker nesting depth {} exceeds the limit {limit}",
                depth.saturating_add(1)
            )
            .into());
        }
        Ok(())
    }

    /// Create a run from an explicit task plan without asking a coordinator agent.
    pub fn start_with_specs(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        specs: Vec<TaskSpec>,
        workspace: PathBuf,
    ) -> Result<Run, OrchestrationError> {
        self.start_planned(goal, repo, base_branch, specs, workspace, 0)
    }

    /// [`Self::start_with_specs`] for a caller nested `depth` agents deep.
    pub fn start_planned(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        specs: Vec<TaskSpec>,
        workspace: PathBuf,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        self.check_depth(depth)?;
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("a goal is required".to_owned().into());
        }
        graph::validate_specs(&specs)?;
        let run_id = fresh_id("r");
        let workspace = lumen_common::paths::canonicalize(&workspace).unwrap_or(workspace);
        self.check_trust(&workspace, &workspace)?;
        let mut config = self.config.clone();
        let mut depth = depth;
        let mut parent = None;
        if let Some(agent) = &self.nested {
            let above = self.store.load_run(&agent.run_id)?.meta;
            lower_to(&mut config, &above.config);
            depth = above.depth.saturating_add(1);
            parent = Some(format!(
                "{}/{}/{}",
                agent.run_id, agent.task_id, agent.dispatch_id
            ));
        }
        let meta = RunMeta {
            id: run_id.clone(),
            goal: goal.to_owned(),
            repo: repo.map(|_| workspace.to_string_lossy().into_owned()),
            base_commit: repo.and_then(|repo| {
                snapshot::resolve_commit(repo, base_branch.unwrap_or("HEAD")).ok()
            }),
            base_branch: base_branch
                .map(str::to_owned)
                .or_else(|| repo.and_then(snapshot::current_branch)),
            workspace: workspace.to_string_lossy().into_owned(),
            created_at: now_secs(),
            depth,
            config: config.clone(),
            format: RUN_FORMAT,
            parent,
        };
        self.store.create_run(&meta)?;
        let tasks: Vec<Event> = specs
            .iter()
            .zip(0u64..)
            .map(|(spec, index)| Event::TaskAdded {
                task: graph::task_from_spec(spec, index, config.max_retries, config.timeout_secs),
            })
            .collect();
        self.store
            .with_lock(|store| store.append_events(&run_id, &tasks))?;
        self.refresh_and_persist(&run_id)?;
        self.store.load_run(&run_id)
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
        let spec_title = spec.title.clone();
        let task_id = spec.id.clone();
        let mut specs = self.existing_specs(run_id)?;
        specs.push(spec);
        graph::validate_specs(&specs)?;
        let run = self.store.load_run(run_id)?;
        let order = run.tasks.len() as u64;
        let task = graph::task_from_spec(
            specs.last().map_or(
                &TaskSpec {
                    id: task_id.clone(),
                    title: spec_title,
                    prompt: String::new(),
                    deps: Vec::new(),
                    agent: String::new(),
                    gates: Vec::new(),
                    max_retries: None,
                    timeout_secs: None,
                },
                |value| value,
            ),
            order,
            self.config.max_retries,
            self.config.timeout_secs,
        );
        let task = Task {
            id: task_id,
            ..task
        };
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run.task(&task.id).is_some() {
                return Err(format!("task '{}' already exists", task.id).into());
            }
            store.append_event(run_id, &Event::TaskAdded { task: task.clone() })?;
            let changed = graph::refresh_ready(&mut run);
            let _ = changed;
            for id in &changed {
                if let Some(updated) = run.task(id) {
                    store.append_event(
                        run_id,
                        &Event::TaskUpdated {
                            task: updated.clone(),
                        },
                    )?;
                }
            }
            Ok(())
        })?;
        self.refresh_and_persist(run_id)?;
        self.store
            .load_run(run_id)?
            .task(&task.id)
            .cloned()
            .ok_or_else(|| {
                OrchestrationError::Corrupt(format!("task '{}' missing after add", task.id))
            })
    }

    /// Task specs of an existing run, for graph validation when adding tasks.
    fn existing_specs(&self, run_id: &str) -> Result<Vec<TaskSpec>, OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        Ok(run
            .tasks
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
            .collect())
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

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, reason = "test assertions")]

    use super::*;

    fn one_task(tag: &str) -> (PathBuf, Orchestrator, String) {
        let dir = std::env::temp_dir().join(format!("lumen-orch-{tag}-{}", fresh_id("t")));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut orch = Orchestrator::open(&dir);
        let spec = TaskSpec {
            id: "a".to_owned(),
            title: "a".to_owned(),
            prompt: "a".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: Vec::new(),
            max_retries: Some(1),
            timeout_secs: None,
        };
        let run = orch
            .start_with_specs("goal", None, None, vec![spec], dir.clone())
            .expect("run");
        (dir, orch, run.meta.id)
    }

    #[test]
    fn an_exit_after_done_does_not_overrule_the_report() {
        let (dir, mut orch, run_id) = one_task("late-exit");
        let mut run = orch.run(&run_id).expect("run");
        graph::start_dispatch(&mut run, "a", DispatchKind::Worker, "", "", "w", "d-1", 1);
        let task = run.task("a").expect("task").clone();
        orch.store
            .append_event(&run_id, &Event::TaskUpdated { task })
            .expect("append");
        orch.mark_done(&run_id, "a", false, Some("no"))
            .expect("done");
        orch.handle_finished(&Finished {
            run_id: run_id.clone(),
            dispatch_id: "d-1".to_owned(),
            task_id: "a".to_owned(),
            output: AgentOutput {
                code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
                timed_out: false,
            },
        })
        .expect("finished");
        let run = orch.run(&run_id).expect("run");
        assert_eq!(run.task("a").map(|task| task.state), Some(TaskState::Ready));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_idle_run_does_not_grow_its_log_and_survives_a_torn_line() {
        let (dir, mut orch, run_id) = one_task("log");
        let path = orch.store.events_path(&run_id).expect("path");
        let size = || std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        let before = size();
        orch.poll(&run_id).expect("poll");
        assert_eq!(size(), before);
        let mut log = std::fs::read(&path).expect("log");
        log.extend_from_slice(b"{\"half");
        std::fs::write(&path, log).expect("tear");
        orch.cancel(&run_id, None).expect("cancel");
        assert_eq!(
            orch.run(&run_id).expect("run").task("a").map(|t| t.state),
            Some(TaskState::Cancelled)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_result_that_meets_a_locked_store_is_applied_on_the_next_step() {
        let (dir, mut orch, run_id) = one_task("busy");
        let mut run = orch.run(&run_id).expect("run");
        graph::start_dispatch(&mut run, "a", DispatchKind::Worker, "", "", "w", "d-1", 1);
        let task = run.task("a").expect("task").clone();
        orch.store
            .append_event(&run_id, &Event::TaskUpdated { task })
            .expect("append");
        orch.tx
            .send(Report::Agent(Finished {
                run_id: run_id.clone(),
                dispatch_id: "d-1".to_owned(),
                task_id: "a".to_owned(),
                output: AgentOutput {
                    code: Some(0),
                    stdout: r#"{"status":"ok","summary":"built"}"#.to_owned(),
                    stderr: String::new(),
                    timed_out: false,
                },
            }))
            .expect("queue");
        let lock = dir.join("orchestration").join(".lock");
        let held = lumen_common::fslock::lock_file(&lock, Duration::from_secs(1)).expect("lock");
        let err = orch.poll(&run_id).expect_err("locked");
        assert!(err.is_transient(), "{err}");
        assert!(!orch.idle(&run_id), "the result is still owed");
        drop(held);
        let run = orch.poll(&run_id).expect("retried");
        assert_eq!(
            run.task("a").map(|task| task.state),
            Some(TaskState::Passed)
        );
        assert!(orch.idle(&run_id));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_log_past_its_cap_is_compacted_and_stays_readable_and_cancellable() {
        let (dir, mut orch, run_id) = one_task("cap");
        let path = orch.store.events_path(&run_id).expect("path");
        let mut task = orch.run(&run_id).expect("run").tasks[0].clone();
        for round in 0..30 {
            task.prompt = format!("{round}:{}", "p".repeat(400_000));
            let task = task.clone();
            orch.store
                .with_lock(|store| store.append_event(&run_id, &Event::TaskUpdated { task }))
                .expect("append");
            let run = orch.run(&run_id).expect("read back");
            assert!(run.tasks[0].prompt.starts_with(&format!("{round}:")));
        }
        assert!(std::fs::metadata(&path).expect("log").len() <= 8 * 1024 * 1024);
        orch.cancel(&run_id, None).expect("cancel");
        assert!(orch.store.cancel_requested(&run_id, "a"));
        // The mark stands without a replayable log: a live agent can still be stopped.
        std::fs::write(&path, b"garbage\n").expect("damage");
        assert!(orch.run(&run_id).is_err());
        assert!(orch.store.cancel_requested(&run_id, "a"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn recording_a_report_runs_no_gate_until_it_is_resumed() {
        let dir = std::env::temp_dir().join(format!("lumen-orch-gate-{}", fresh_id("t")));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let mut orch = Orchestrator::open(&dir);
        let spec = TaskSpec {
            id: "a".to_owned(),
            title: "a".to_owned(),
            prompt: "a".to_owned(),
            deps: Vec::new(),
            agent: String::new(),
            gates: vec![GateSpec::Tests {
                command: ["git", "init", "-q", "gate-ran"]
                    .map(str::to_owned)
                    .to_vec(),
            }],
            max_retries: Some(0),
            timeout_secs: None,
        };
        let run = orch
            .start_with_specs("goal", None, None, vec![spec], dir.clone())
            .expect("run");
        let (run, next) = orch
            .record_done(&run.meta.id, "a", true, None)
            .expect("record");
        let marker = dir.join("gate-ran");
        assert!(!marker.exists(), "recording must not run the command");
        assert_eq!(
            run.task("a").map(|task| task.state),
            Some(TaskState::Verifying)
        );
        let run = orch.resume(next.expect("a gate is owed")).expect("resume");
        assert!(marker.exists());
        assert_eq!(
            run.task("a").map(|task| task.state),
            Some(TaskState::Passed)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn errors_say_what_went_wrong_by_type_not_by_wording() {
        let (dir, mut orch, run_id) = one_task("typed");
        let bad = TaskSpec {
            id: "b".to_owned(),
            title: String::new(),
            prompt: String::new(),
            deps: vec!["unknown-task".to_owned()],
            agent: String::new(),
            gates: Vec::new(),
            max_retries: None,
            timeout_secs: None,
        };
        assert!(matches!(
            orch.add_task(&run_id, bad),
            Err(OrchestrationError::Invalid(_))
        ));
        assert!(matches!(
            orch.run("r-none"),
            Err(OrchestrationError::NotFound(_))
        ));
        let config = dir.join("orchestration").join("config.json");
        std::fs::write(&config, "{broken").expect("damage");
        orch.reload_config();
        let kept = lumen_core::fsutil::corrupt_copy_path(&config);
        assert_eq!(std::fs::read_to_string(kept).expect("kept"), "{broken");
        let _ = std::fs::remove_dir_all(dir);
    }
}
