//! Orchestration runtime: start runs, dispatch agents into worktrees, run gates, collect
//! mailbox messages, tick timeouts and recover after a restart.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use lumen_workspace::placement::Placement;
use lumen_workspace::worktree_scan::{self, CreateSpec};

use crate::agent::{AgentEnv, AgentOutput, run_agent_until};
use crate::decompose::{decompose_with_agent, load_plan_file};
use crate::error::OrchestrationError;
use crate::graph::{self, Outcome};
use crate::model::{
    Decider, DispatchKind, DispatchStatus, Event, GateSpec, Message, MessageKind,
    OrchestrationConfig, PermissionRequest, PermissionStatus, Run, RunMeta, RunState, Task,
    TaskSpec, TaskState, truncate,
};
use crate::store::{Store, fresh_id, now_secs};

/// Most permission requests one run keeps.
const MAX_PERMISSIONS: usize = 256;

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
    Gate(Continuation),
}

/// The orchestration engine over one data directory.
pub struct Orchestrator {
    store: Store,
    config: OrchestrationConfig,
    tx: mpsc::Sender<Finished>,
    rx: Receiver<Finished>,
    /// Dispatches with a running process, by dispatch id, with the run they belong to.
    live: HashMap<String, String>,
    /// Results and gates not yet applied, oldest first.
    backlog: VecDeque<Owed>,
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
            live: HashMap::new(),
            backlog: VecDeque::new(),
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
        if depth > self.config.max_worker_depth {
            return Err(format!(
                "worker nesting depth {depth} exceeds the limit {}",
                self.config.max_worker_depth
            )
            .into());
        }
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
        let run_id = fresh_id("r");
        let specs: Vec<TaskSpec> = match plan_file {
            Some(path) => load_plan_file(path, &self.config)?,
            None => decompose_with_agent(&self.config, goal, Some(&workspace), &run_id)?,
        };
        self.start_with_specs_depth(goal, repo, base_branch, specs, workspace, depth)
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
        self.start_with_specs_depth(goal, repo, base_branch, specs, workspace, 0)
    }

    fn start_with_specs_depth(
        &mut self,
        goal: &str,
        repo: Option<&Path>,
        base_branch: Option<&str>,
        specs: Vec<TaskSpec>,
        workspace: PathBuf,
        depth: u32,
    ) -> Result<Run, OrchestrationError> {
        let goal = goal.trim();
        if goal.is_empty() {
            return Err("a goal is required".to_owned().into());
        }
        graph::validate_specs(&specs)?;
        let run_id = fresh_id("r");
        let workspace = lumen_common::paths::canonicalize(&workspace).unwrap_or(workspace);
        let meta = RunMeta {
            id: run_id.clone(),
            goal: goal.to_owned(),
            repo: repo.map(|_| workspace.to_string_lossy().into_owned()),
            base_branch: base_branch.map(str::to_owned),
            workspace: workspace.to_string_lossy().into_owned(),
            created_at: now_secs(),
            depth,
            config: self.config.clone(),
        };
        self.store.create_run(&meta)?;
        let tasks: Vec<Event> = specs
            .iter()
            .zip(0u64..)
            .map(|(spec, index)| Event::TaskAdded {
                task: graph::task_from_spec(
                    spec,
                    index,
                    self.config.max_retries,
                    self.config.timeout_secs,
                ),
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
        self.refresh_and_persist(run_id)
    }

    /// Runs with a worker or reviewer process started by this engine and not yet collected.
    pub fn live_runs(&self) -> BTreeSet<String> {
        self.live.values().cloned().collect()
    }

    /// Apply every finished agent result to its own run; returns the finished task ids. A
    /// result that meets a passing fault (a locked store, a full disk) stays queued, so the
    /// next step retries it instead of leaving its task running forever.
    fn drain_finished(&mut self) -> Result<Vec<(String, String)>, OrchestrationError> {
        let mut done = Vec::new();
        while let Ok(finished) = self.rx.try_recv() {
            self.live.remove(&finished.dispatch_id);
            done.push((finished.run_id.clone(), finished.task_id.clone()));
            self.backlog.push_back(Owed::Finished(finished));
        }
        while let Some(owed) = self.backlog.pop_front() {
            let (owed, err) = match owed {
                Owed::Finished(finished) => match self.handle_finished(&finished) {
                    Ok(Some(next)) => {
                        self.backlog.push_front(Owed::Gate(next));
                        continue;
                    }
                    Ok(None) => continue,
                    Err(err) => (Owed::Finished(finished), err),
                },
                Owed::Gate(mut next) => match self.continue_outcome(&mut next) {
                    Ok(()) => continue,
                    Err(err) => (Owed::Gate(next), err),
                },
            };
            if err.is_transient() {
                self.backlog.push_front(owed);
            }
            return Err(err);
        }
        Ok(done)
    }

    /// Nothing is running or queued for `run_id` in this engine.
    pub fn idle(&self, run_id: &str) -> bool {
        !self.live.values().any(|id| id == run_id)
            && !self.backlog.iter().any(|owed| match owed {
                Owed::Finished(finished) => finished.run_id == run_id,
                Owed::Gate(next) => next.run_id == run_id,
            })
    }

    /// Have the next [`Orchestrator::tick`] or [`Orchestrator::poll`] carry `next` on.
    pub fn queue(&mut self, next: Continuation) {
        self.backlog.push_back(Owed::Gate(next));
    }

    /// Run the gates `next` still owes now, on this thread.
    pub fn resume(&mut self, next: Continuation) -> Result<Run, OrchestrationError> {
        let run_id = next.run_id.clone();
        self.queue(next);
        self.drain_finished()?;
        self.refresh_and_persist(&run_id)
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

    /// Refresh ready/terminal states and persist every changed task.
    fn refresh_and_persist(&self, run_id: &str) -> Result<Run, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let before = (run.state, run.cancelled);
            let changed = graph::refresh_ready(&mut run);
            for id in &changed {
                if let Some(task) = run.task(id) {
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                }
            }
            graph::refresh_run_state(&mut run);
            // A driver ticks many times a second: an unchanged run must not grow its log.
            if !changed.is_empty() || (run.state, run.cancelled) != before {
                let at = now_secs();
                run.updated_at = at;
                store.append_event(
                    run_id,
                    &Event::RunUpdated {
                        state: run.state,
                        cancelled: run.cancelled,
                        at,
                    },
                )?;
            }
            Ok(run)
        })
    }

    /// Send a mailbox message. `to` may be a task id, `coordinator`, or `*` (everyone).
    #[allow(
        clippy::too_many_arguments,
        reason = "a message carries sender, recipient, kind, subject, body and optional task"
    )]
    pub fn send(
        &mut self,
        run_id: &str,
        from: &str,
        to: &str,
        kind: MessageKind,
        subject: &str,
        body: &str,
        task_id: Option<&str>,
    ) -> Result<Message, OrchestrationError> {
        let from = from.trim();
        let to = to.trim();
        if from.is_empty() || to.is_empty() {
            return Err("message needs --from and --to".to_owned().into());
        }
        self.store.with_lock(|store| {
            let run = store.load_run(run_id)?;
            let broadcast = matches!(to, "*" | "all");
            let recipient = if broadcast || to == "coordinator" {
                None
            } else {
                Some(run.task(to).ok_or_else(|| {
                    OrchestrationError::NotFound(format!(
                        "unknown recipient '{to}' (no task or coordinator)"
                    ))
                })?)
            };
            if let Some(task) = task_id
                && !broadcast
                && to != task
                && run.task(task).is_none()
            {
                return Err(unknown_task(task));
            }
            let held = recipient.is_some_and(|task| {
                matches!(
                    task.state,
                    TaskState::Passed | TaskState::Failed | TaskState::Cancelled
                )
            });
            let message = Message {
                id: run.next_message_id(),
                run_id: run_id.to_owned(),
                from: from.to_owned(),
                to: to.to_owned(),
                kind,
                subject: truncate(subject.trim(), 200),
                body: truncate(body, crate::model::MAX_TEXT_CHARS),
                task_id: task_id.map(str::to_owned),
                created_at: now_secs(),
                read: false,
                delivered: !held,
                held,
            };
            store.append_event(
                run_id,
                &Event::MessageAdded {
                    message: message.clone(),
                },
            )?;
            Ok(message)
        })
    }

    /// Unread messages for `agent` (or every message with `peek`). Marks returned messages read
    /// unless `peek`.
    pub fn inbox(
        &mut self,
        run_id: &str,
        agent: &str,
        peek: bool,
    ) -> Result<Vec<Message>, OrchestrationError> {
        let agent = agent.trim();
        if agent.is_empty() {
            return Err("inbox needs --agent".to_owned().into());
        }
        self.store.with_lock(|store| {
            let run = store.load_run(run_id)?;
            let broadcast_reads = run.mailbox_reads.get(agent);
            let is_read = |message: &Message| {
                if message.to == "*" || message.to == "all" {
                    broadcast_reads.is_some_and(|ids| ids.iter().any(|id| id == &message.id))
                } else {
                    message.read
                }
            };
            let found: Vec<Message> = run
                .messages
                .iter()
                .filter(|message| {
                    (message.to == agent || message.to == "*" || message.to == "all")
                        && (peek || !is_read(message))
                })
                .cloned()
                .collect();
            if !peek && !found.is_empty() {
                let broadcast: Vec<String> = found
                    .iter()
                    .filter(|message| message.to == "*" || message.to == "all")
                    .map(|message| message.id.clone())
                    .collect();
                let direct: Vec<String> = found
                    .iter()
                    .filter(|message| message.to != "*" && message.to != "all")
                    .map(|message| message.id.clone())
                    .collect();
                if !direct.is_empty() {
                    store.append_event(run_id, &Event::MessagesRead { ids: direct })?;
                }
                if !broadcast.is_empty() {
                    store.append_event(
                        run_id,
                        &Event::MessagesReadBy {
                            agent: agent.to_owned(),
                            ids: broadcast,
                        },
                    )?;
                }
            }
            Ok(found)
        })
    }

    /// Unread mail for `task_id` that someone else sent, marked read. This is how mail reaches
    /// a worker: it is headless, so the text goes into its prompt or into the answer to `done`.
    fn take_mail(&mut self, run_id: &str, task_id: &str) -> Result<String, OrchestrationError> {
        Ok(self
            .inbox(run_id, task_id, false)?
            .iter()
            .filter(|message| message.from != task_id)
            .map(|message| {
                format!(
                    "- from {}: {}\n  {}\n",
                    message.from, message.subject, message.body
                )
            })
            .collect())
    }

    /// Record a worker result by task id (`lumen orchestrate done`). Applies the result and
    /// advances gates, running tests commands or launching a reviewer when required.
    ///
    /// A successful report of a running task with unread mail is refused once, with the mail in
    /// the error, so the worker reads it before the task closes.
    pub fn mark_done(
        &mut self,
        run_id: &str,
        task_id: &str,
        ok: bool,
        summary: Option<&str>,
    ) -> Result<Run, OrchestrationError> {
        match self.record_done(run_id, task_id, ok, summary)? {
            (_, Some(next)) => self.resume(next),
            (run, None) => Ok(run),
        }
    }

    /// The quick half of [`Orchestrator::mark_done`]: record the report and hand back the gates
    /// it still owes, which may run for minutes, for another thread to carry on.
    pub fn record_done(
        &mut self,
        run_id: &str,
        task_id: &str,
        ok: bool,
        summary: Option<&str>,
    ) -> Result<(Run, Option<Continuation>), OrchestrationError> {
        let running = self
            .store
            .load_run(run_id)?
            .task(task_id)
            .is_some_and(|task| task.state == TaskState::Running);
        if ok && running {
            let mail = self.take_mail(run_id, task_id)?;
            if !mail.is_empty() {
                return Err(OrchestrationError::Invalid(format!(
                    "not done yet: unread messages for task '{task_id}'. Act on them, then report again.\n{mail}"
                )));
            }
        }
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let outcome = graph::complete_worker(
                &mut run,
                task_id,
                ok,
                summary.map(str::to_owned),
                now_secs(),
            );
            self.persist_outcome(store, run_id, &mut run, task_id, &outcome)?;
            Ok(outcome)
        })?;
        self.recorded(run_id, task_id, outcome)
    }

    fn recorded(
        &self,
        run_id: &str,
        task_id: &str,
        outcome: Outcome,
    ) -> Result<(Run, Option<Continuation>), OrchestrationError> {
        let run = self.refresh_and_persist(run_id)?;
        Ok((run, continuation(run_id, task_id, outcome)))
    }

    /// Persist a task snapshot, run state, and any dispatch created for a gate outcome.
    fn persist_outcome(
        &self,
        store: &Store,
        run_id: &str,
        run: &mut Run,
        task_id: &str,
        outcome: &Outcome,
    ) -> Result<(), OrchestrationError> {
        let now = now_secs();
        if let Outcome::Gate {
            gate: GateSpec::Review { .. },
            ..
        } = outcome
        {
            let dispatch_id = fresh_id("d");
            let agent = self.config.reviewer_agent.program.clone();
            let worktree = run
                .task(task_id)
                .map(|task| task.worktree.clone())
                .unwrap_or_default();
            graph::start_dispatch(
                run,
                task_id,
                DispatchKind::Reviewer,
                &worktree,
                "",
                &agent,
                &dispatch_id,
                now,
            );
        }
        let mut events = Vec::with_capacity(2);
        if let Some(task) = run.task(task_id) {
            events.push(Event::TaskUpdated { task: task.clone() });
        }
        graph::refresh_run_state(run);
        events.push(Event::RunUpdated {
            state: run.state,
            cancelled: run.cancelled,
            at: now,
        });
        // One write: a task never moves on without its run state.
        store.append_events(run_id, &events)
    }

    /// Build and launch a reviewer for a task in Review state.
    fn spawn_for_outcome(
        &mut self,
        run_id: &str,
        task_id: &str,
        outcome: &Outcome,
    ) -> Result<Option<SpawnRequest>, OrchestrationError> {
        let Outcome::Gate {
            gate: GateSpec::Review { prompt },
            ..
        } = outcome
        else {
            return Ok(None);
        };
        let run = self.store.load_run(run_id)?;
        let task = run.task(task_id).ok_or_else(|| unknown_task(task_id))?;
        let dispatch = task
            .dispatches
            .iter()
            .rev()
            .find(|dispatch| {
                dispatch.kind == DispatchKind::Reviewer
                    && dispatch.status == DispatchStatus::Running
            })
            .cloned()
            .ok_or_else(|| OrchestrationError::Corrupt("reviewer dispatch missing".to_owned()))?;
        let reviewer = self.reviewer_agent(task);
        let prompt = self.reviewer_prompt(&run, task, prompt);
        Ok(Some(SpawnRequest {
            run_id: run_id.to_owned(),
            dispatch_id: dispatch.id.clone(),
            task_id: task.id.clone(),
            prompt,
            config: reviewer,
            worktree: self.task_cwd(&run, task),
            timeout_secs: task.timeout_secs,
            role: "reviewer",
            depth: run.meta.depth.saturating_add(1),
        }))
    }

    fn reviewer_agent(&self, _task: &Task) -> crate::model::AgentConfig {
        self.config.reviewer_agent.clone()
    }

    fn reviewer_prompt(&self, run: &Run, task: &Task, extra: &str) -> String {
        format!(
            "{}\n\nYou are the reviewer for task '{}' of run {}.\nGoal: {}\nWorker summary: {}\n{}\nInspect the worktree and answer with one JSON object: {{\"approved\":true|false,\"summary\":\"...\"}}.",
            self.config.coordinator_prompt.trim(),
            task.id,
            run.meta.id,
            run.meta.goal,
            task.summary.as_deref().unwrap_or("(none)"),
            extra.trim()
        )
    }

    fn worker_prompt(&self, run: &Run, task: &Task) -> String {
        let deps: String = task
            .deps
            .iter()
            .filter_map(|dep| {
                run.task(dep).map(|done| {
                    format!(
                        "- {}: {}",
                        done.id,
                        done.summary.as_deref().unwrap_or("done")
                    )
                })
            })
            .collect::<Vec<_>>()
            .join("\n");
        let inbox = format!(
            "lumen orchestrate inbox --run {} --agent {}",
            run.meta.id, task.id
        );
        let send = format!(
            "lumen orchestrate send --run {} --from {} --to coordinator --subject \"...\" --body \"...\"",
            run.meta.id, task.id
        );
        let done = format!(
            "lumen orchestrate done --run {} --task {} --status ok --summary \"...\"",
            run.meta.id, task.id
        );
        format!(
            "{}\n\nGoal: {}\n\nTask {}: {}\n{}\n\nDependencies:\n{}\n\nYou work in {}. When finished, report with: {done}\nRead messages with: {inbox}\nSend messages with: {send}\n",
            self.config.coordinator_prompt.trim(),
            run.meta.goal,
            task.id,
            task.title,
            task.prompt,
            if deps.is_empty() {
                "(none)"
            } else {
                deps.as_str()
            },
            if task.worktree.is_empty() {
                "(workspace)"
            } else {
                task.worktree.as_str()
            },
        )
    }

    fn worker_agent(&self, task: &Task) -> crate::model::AgentConfig {
        let mut agent = self.config.worker_agent.clone();
        if !task.agent.is_empty() {
            agent.program = task.agent.clone();
        }
        agent
    }

    /// The worker launch for `task`, with `mail` appended to its prompt.
    fn worker_request(
        &self,
        run: &Run,
        task: &Task,
        dispatch_id: String,
        mail: &str,
    ) -> SpawnRequest {
        let mut prompt = self.worker_prompt(run, task);
        if !mail.is_empty() {
            prompt.push_str("\nUnread messages for you:\n");
            prompt.push_str(mail);
        }
        SpawnRequest {
            run_id: run.meta.id.clone(),
            dispatch_id,
            task_id: task.id.clone(),
            prompt,
            config: self.worker_agent(task),
            worktree: self.task_cwd(run, task),
            timeout_secs: task.timeout_secs,
            role: "worker",
            depth: run.meta.depth.saturating_add(1),
        }
    }

    fn task_cwd(&self, run: &Run, task: &Task) -> PathBuf {
        if !task.worktree.is_empty() {
            return PathBuf::from(&task.worktree);
        }
        if !run.meta.workspace.is_empty() {
            return PathBuf::from(&run.meta.workspace);
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }

    /// Create or reuse the task's own git worktree when the run has a repository.
    fn ensure_worktree(&self, run: &Run, task: &Task) -> Result<(PathBuf, String), String> {
        let Some(repo) = run.meta.repo.as_deref() else {
            return Ok((self.task_cwd(run, task), String::new()));
        };
        if !task.worktree.is_empty() && Path::new(&task.worktree).is_dir() {
            return Ok((PathBuf::from(&task.worktree), task.branch.clone()));
        }
        let branch = if task.branch.is_empty() {
            let clean: String = task
                .id
                .chars()
                .map(|ch| {
                    if ch.is_ascii_alphanumeric() || ch == '-' {
                        ch
                    } else {
                        '-'
                    }
                })
                .collect();
            format!("lumen-orchestrate-{}-{clean}", run.short_id())
        } else {
            task.branch.clone()
        };
        let name = format!("orchestrate-{}-{}", run.short_id(), task.id);
        let spec = CreateSpec {
            name: name.clone(),
            branch: branch.clone(),
            base: run.meta.base_branch.clone().unwrap_or_default(),
            fetch: false,
            sparse: Vec::new(),
            include_globs: Vec::new(),
            placement: Placement::default(),
            home: None,
        };
        let dest = worktree_scan::create(Path::new(repo), &spec)
            .map_err(|err| format!("worktree create failed: {err}"))?;
        Ok((dest, branch))
    }

    fn spawn_request(&mut self, request: SpawnRequest) -> Result<(), OrchestrationError> {
        if request.depth > self.config.max_worker_depth {
            return Err(format!(
                "worker nesting depth {} exceeds the limit {}",
                request.depth, self.config.max_worker_depth
            )
            .into());
        }
        let tx = self.tx.clone();
        let dispatch_id = request.dispatch_id.clone();
        let task_id = request.task_id.clone();
        self.live
            .insert(dispatch_id.clone(), request.run_id.clone());
        let depth = request.depth;
        let role = request.role;
        let run_id = request.run_id.clone();
        let data_dir = self.store.data_dir().to_path_buf();
        let worktree = request.worktree.to_string_lossy().into_owned();
        let store = Store::new(&data_dir);
        thread::spawn(move || {
            let env = AgentEnv::default()
                .set("LUMEN_PROMPT", request.prompt.clone())
                .set("LUMEN_ORCHESTRATION_ROLE", role)
                .set("LUMEN_ORCHESTRATION_RUN_ID", &run_id)
                .set("LUMEN_ORCHESTRATION_DATA_DIR", data_dir.to_string_lossy())
                .set("LUMEN_ORCHESTRATION_WORKTREE", &worktree)
                .set("LUMEN_ORCHESTRATION_DISPATCH_ID", &dispatch_id)
                .set("LUMEN_ORCHESTRATION_TASK_ID", &task_id)
                .set("LUMEN_ORCHESTRATION_DEPTH", depth.to_string());
            let timeout = if request.timeout_secs == 0 {
                None
            } else {
                Some(Duration::from_secs(request.timeout_secs))
            };
            let output = run_agent_until(
                &request.config,
                &request.prompt,
                Some(&request.worktree),
                &env,
                timeout,
                || store.cancel_requested(&run_id, &task_id),
            )
            .unwrap_or_else(|err| AgentOutput {
                code: None,
                stdout: String::new(),
                stderr: err,
                timed_out: false,
            });
            let _ = tx.send(Finished {
                run_id,
                dispatch_id,
                task_id,
                output,
            });
        });
        Ok(())
    }

    /// Remove passed tasks' clean worktrees when `worker_auto_release` is on. Dirty or missing
    /// worktrees are left alone (git refuses a dirty removal); a released path no longer exists,
    /// so the sweep is idempotent.
    fn release_passed_worktrees(&self, run: &Run) {
        if !self.config.worker_auto_release {
            return;
        }
        let Some(repo) = run.meta.repo.as_deref() else {
            return;
        };
        for task in &run.tasks {
            if task.state != TaskState::Passed || task.worktree.is_empty() {
                continue;
            }
            let path = Path::new(&task.worktree);
            if !path.is_dir() {
                continue;
            }
            let branch = (!task.branch.is_empty()).then_some(task.branch.as_str());
            // A worktree holding ignored files of its own waits for a person to remove it.
            if !worktree_scan::ignored_losses(path).is_ok_and(|lost| lost.is_empty()) {
                continue;
            }
            let _ = worktree_scan::remove_with_branch(Path::new(repo), path, branch, false, false);
        }
    }

    /// One driver step: collect finished agents, apply results, start gates, refresh ready tasks
    /// and dispatch new workers up to the concurrency limit.
    pub fn tick(&mut self, run_id: &str) -> Result<TickReport, OrchestrationError> {
        let finished_ids = self
            .drain_finished()?
            .into_iter()
            .filter_map(|(run, task)| (run == run_id).then_some(task))
            .collect();

        // Refresh ready/terminal tasks.
        self.refresh_and_persist(run_id)?;

        // Dispatch workers into free slots.
        let run = self.store.load_run(run_id)?;
        let slots = graph::free_slots(&run, self.config.max_concurrent);
        let ready = graph::next_ready(&run, slots);
        let mut dispatched = Vec::new();
        for task_id in ready {
            if self.dispatch_worker(run_id, &task_id)? {
                dispatched.push(task_id);
            }
        }
        let run = self.refresh_and_persist(run_id)?;
        self.release_passed_worktrees(&run);
        Ok(TickReport {
            run,
            dispatched,
            finished: finished_ids,
        })
    }

    /// Record what one finished agent process reported; returns the gates that follow.
    fn handle_finished(
        &mut self,
        finished: &Finished,
    ) -> Result<Option<Continuation>, OrchestrationError> {
        let run_id = finished.run_id.as_str();
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(&finished.task_id) else {
            return Ok(None);
        };
        if task.state == TaskState::Cancelled {
            return Ok(None);
        }
        // `done`, a gate answer or a recovery already closed this attempt: how its process
        // ended afterwards says nothing about the task, which may be running again.
        if task.dispatches.iter().any(|dispatch| {
            dispatch.id == finished.dispatch_id && dispatch.status != DispatchStatus::Running
        }) {
            return Ok(None);
        }
        let kind = task
            .dispatches
            .iter()
            .find(|dispatch| dispatch.id == finished.dispatch_id)
            .map(|dispatch| dispatch.kind)
            .unwrap_or(DispatchKind::Worker);
        if kind == DispatchKind::Reviewer {
            let (approved, summary) = parse_reviewer_result(&finished.output);
            let outcome = self.store.with_lock(|store| {
                let mut run = store.load_run(run_id)?;
                graph::finish_dispatch(
                    &mut run,
                    &finished.dispatch_id,
                    if approved {
                        DispatchStatus::Done
                    } else {
                        DispatchStatus::Failed
                    },
                    finished.output.code,
                    Some(summary.clone()),
                    now_secs(),
                );
                let outcome = graph::complete_gate(
                    &mut run,
                    &finished.task_id,
                    approved,
                    Some(summary),
                    now_secs(),
                );
                self.persist_outcome(store, run_id, &mut run, &finished.task_id, &outcome)?;
                Ok(outcome)
            })?;
            return Ok(continuation(run_id, &finished.task_id, outcome));
        }
        let (ok, summary) = parse_worker_result(&finished.output);
        if ok && task.state == TaskState::Running {
            let task = task.clone();
            let mail = self.take_mail(run_id, &task.id)?;
            if !mail.is_empty() {
                // Same dispatch, new process: the task stays running until the mail is handled.
                let request = self.worker_request(&run, &task, finished.dispatch_id.clone(), &mail);
                self.spawn_request(request)?;
                return Ok(None);
            }
        }
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            graph::finish_dispatch(
                &mut run,
                &finished.dispatch_id,
                if finished.output.timed_out {
                    DispatchStatus::Timeout
                } else if ok {
                    DispatchStatus::Exited
                } else {
                    DispatchStatus::Failed
                },
                finished.output.code,
                Some(summary.clone()),
                now_secs(),
            );
            let outcome =
                graph::complete_worker(&mut run, &finished.task_id, ok, Some(summary), now_secs());
            self.persist_outcome(store, run_id, &mut run, &finished.task_id, &outcome)?;
            Ok(outcome)
        })?;
        Ok(continuation(run_id, &finished.task_id, outcome))
    }

    /// Run tests gates, launch the next reviewer, or finish. `next` advances as gates are
    /// recorded, so a retry after a failed write repeats only the unrecorded one.
    fn continue_outcome(&mut self, next: &mut Continuation) -> Result<(), OrchestrationError> {
        let run_id = next.run_id.clone();
        let task_id = next.task_id.clone();
        loop {
            match &next.outcome {
                Outcome::Gate {
                    gate: GateSpec::Tests { command },
                    ..
                } => {
                    let (worktree, timeout) = {
                        let run = self.store.load_run(&run_id)?;
                        let task = run.task(&task_id).ok_or_else(|| unknown_task(&task_id))?;
                        (self.task_cwd(&run, task), task.timeout_secs)
                    };
                    let (passed, output) = run_gate_command(command, &worktree, timeout, || {
                        self.store.cancel_requested(&run_id, &task_id)
                    });
                    next.outcome = self.store.with_lock(|store| {
                        let mut run = store.load_run(&run_id)?;
                        let outcome = graph::complete_gate(
                            &mut run,
                            &task_id,
                            passed,
                            Some(output),
                            now_secs(),
                        );
                        self.persist_outcome(store, &run_id, &mut run, &task_id, &outcome)?;
                        Ok(outcome)
                    })?;
                }
                Outcome::Gate {
                    gate: GateSpec::Review { .. },
                    ..
                } => {
                    if let Some(req) = self.spawn_for_outcome(&run_id, &task_id, &next.outcome)? {
                        self.spawn_request(req)?;
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
    }

    fn dispatch_worker(&mut self, run_id: &str, task_id: &str) -> Result<bool, OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(task_id).cloned() else {
            return Ok(false);
        };
        let (worktree, branch) = match self.ensure_worktree(&run, &task) {
            Ok(pair) => pair,
            Err(err) => {
                self.store.with_lock(|store| {
                    let mut run = store.load_run(run_id)?;
                    let _ = graph::start_dispatch(
                        &mut run,
                        task_id,
                        DispatchKind::Worker,
                        &task.worktree,
                        &task.branch,
                        "",
                        &fresh_id("d"),
                        now_secs(),
                    );
                    let outcome = graph::complete_worker(
                        &mut run,
                        task_id,
                        false,
                        Some(err.clone()),
                        now_secs(),
                    );
                    self.persist_outcome(store, run_id, &mut run, task_id, &outcome)?;
                    Ok(())
                })?;
                let _ = err;
                return Ok(false);
            }
        };
        let agent = self.worker_agent(&task);
        let dispatch_id = fresh_id("d");
        let dispatch = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run.cancelled
                || run
                    .task(task_id)
                    .is_none_or(|task| task.state != TaskState::Ready)
            {
                return Ok(None);
            }
            let dispatch = graph::start_dispatch(
                &mut run,
                task_id,
                DispatchKind::Worker,
                &worktree.to_string_lossy(),
                &branch,
                &agent.program,
                &dispatch_id,
                now_secs(),
            );
            if let Some(task) = run.task(task_id) {
                store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
            }
            Ok(dispatch)
        })?;
        if dispatch.is_none() {
            return Ok(false);
        }
        let mail = self.take_mail(run_id, task_id)?;
        // Reload: the dispatch above recorded the worktree the prompt names.
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(task_id) else {
            return Ok(false);
        };
        let request = self.worker_request(&run, task, dispatch_id, &mail);
        self.spawn_request(request)?;
        Ok(true)
    }

    /// A worker asks for permission to do `action` (`lumen orchestrate permission request`).
    /// The request waits for an answer from the user or, when the setting allows it, a
    /// coordinator; the coordinator also gets a mailbox message so it notices.
    pub fn request_permission(
        &mut self,
        run_id: &str,
        task_id: &str,
        action: &str,
        reason: &str,
    ) -> Result<PermissionRequest, OrchestrationError> {
        let action = action.trim();
        if action.is_empty() {
            return Err("permission request needs --action".to_owned().into());
        }
        let coordinator_approvals = self.store.load_config().coordinator_approvals;
        self.store.with_lock(|store| {
            let run = store.load_run(run_id)?;
            if run.task(task_id).is_none() {
                return Err(unknown_task(task_id));
            }
            if run.permissions.len() >= MAX_PERMISSIONS {
                return Err(
                    format!("run already has {MAX_PERMISSIONS} permission requests").into(),
                );
            }
            let request = PermissionRequest {
                id: format!("p{}", run.permissions.len() + 1),
                run_id: run_id.to_owned(),
                task_id: task_id.to_owned(),
                action: truncate(action, 500),
                reason: truncate(reason.trim(), 1_000),
                status: PermissionStatus::Pending,
                decided_by: None,
                decision_reason: String::new(),
                created_at: now_secs(),
                decided_at: None,
            };
            store.append_event(
                run_id,
                &Event::PermissionRequested {
                    request: request.clone(),
                },
            )?;
            if coordinator_approvals {
                let message = Message {
                    id: run.next_message_id(),
                    run_id: run_id.to_owned(),
                    from: task_id.to_owned(),
                    to: "coordinator".to_owned(),
                    kind: MessageKind::Question,
                    subject: truncate(
                        &format!("permission {}: {}", request.id, request.action),
                        200,
                    ),
                    body: request.reason.clone(),
                    task_id: Some(task_id.to_owned()),
                    created_at: now_secs(),
                    read: false,
                    delivered: true,
                    held: false,
                };
                store.append_event(run_id, &Event::MessageAdded { message })?;
            }
            Ok(request)
        })
    }

    /// Answer a pending permission request. The first answer counts. A coordinator answer needs
    /// the "coordinators approve worker permissions" setting and a reason; a user answer needs
    /// neither. The asking worker's inbox receives the decision.
    pub fn decide_permission(
        &mut self,
        run_id: &str,
        id: &str,
        allow: bool,
        by: Decider,
        reason: &str,
    ) -> Result<PermissionRequest, OrchestrationError> {
        let reason = reason.trim();
        if by == Decider::Coordinator {
            if !self.store.load_config().coordinator_approvals {
                return Err(
                    "coordinator approvals are off; ask the user to answer this request"
                        .to_owned()
                        .into(),
                );
            }
            if reason.is_empty() {
                return Err("a coordinator answer needs --reason".to_owned().into());
            }
        }
        self.store.with_lock(|store| {
            let run = store.load_run(run_id)?;
            let Some(request) = run.permissions.iter().find(|known| known.id == id) else {
                return Err(OrchestrationError::NotFound(format!(
                    "unknown permission request '{id}'"
                )));
            };
            if request.status != PermissionStatus::Pending {
                let who = request.decided_by.map_or("someone", Decider::label);
                return Err(format!(
                    "permission request '{id}' was already {} by {who}",
                    request.status.label()
                )
                .into());
            }
            let at = now_secs();
            let reason = truncate(reason, 1_000);
            store.append_event(
                run_id,
                &Event::PermissionDecided {
                    id: id.to_owned(),
                    allowed: allow,
                    by,
                    reason: reason.clone(),
                    at,
                },
            )?;
            let message = Message {
                id: run.next_message_id(),
                run_id: run_id.to_owned(),
                from: by.label().to_owned(),
                to: request.task_id.clone(),
                kind: MessageKind::Answer,
                subject: format!(
                    "permission {id} {}",
                    if allow { "allowed" } else { "denied" }
                ),
                body: reason.clone(),
                task_id: Some(request.task_id.clone()),
                created_at: at,
                read: false,
                delivered: true,
                held: false,
            };
            store.append_event(run_id, &Event::MessageAdded { message })?;
            let mut decided = request.clone();
            decided.status = if allow {
                PermissionStatus::Allowed
            } else {
                PermissionStatus::Denied
            };
            decided.decided_by = Some(by);
            decided.decision_reason = reason;
            decided.decided_at = Some(at);
            Ok(decided)
        })
    }

    /// One permission request by id.
    pub fn permission(
        &self,
        run_id: &str,
        id: &str,
    ) -> Result<PermissionRequest, OrchestrationError> {
        self.store
            .load_run(run_id)?
            .permissions
            .into_iter()
            .find(|known| known.id == id)
            .ok_or_else(|| {
                OrchestrationError::NotFound(format!("unknown permission request '{id}'"))
            })
    }

    /// Resolve a review gate manually (`--approve` / `--reject`).
    pub fn gate_decision(
        &mut self,
        run_id: &str,
        task_id: &str,
        approved: bool,
        note: Option<&str>,
    ) -> Result<Run, OrchestrationError> {
        match self.record_gate(run_id, task_id, approved, note)? {
            (_, Some(next)) => self.resume(next),
            (run, None) => Ok(run),
        }
    }

    /// The quick half of [`Orchestrator::gate_decision`]; see [`Orchestrator::record_done`].
    pub fn record_gate(
        &mut self,
        run_id: &str,
        task_id: &str,
        approved: bool,
        note: Option<&str>,
    ) -> Result<(Run, Option<Continuation>), OrchestrationError> {
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id) else {
                return Err(unknown_task(task_id));
            };
            if !matches!(task.state, TaskState::Review | TaskState::Verifying) {
                return Err(OrchestrationError::Invalid(format!(
                    "task '{task_id}' is not waiting on a gate ({})",
                    task.state.label()
                )));
            }
            if task.state == TaskState::Review {
                graph::close_active_dispatch(&mut run, task_id, DispatchStatus::Done, now_secs());
            }
            let outcome = graph::complete_gate(
                &mut run,
                task_id,
                approved,
                note.map(str::to_owned),
                now_secs(),
            );
            self.persist_outcome(store, run_id, &mut run, task_id, &outcome)?;
            Ok(outcome)
        })?;
        self.recorded(run_id, task_id, outcome)
    }

    /// Cancel the whole run, or one task when `task_id` is given.
    pub fn cancel(
        &mut self,
        run_id: &str,
        task_id: Option<&str>,
    ) -> Result<Run, OrchestrationError> {
        // Before the log, which may be locked or full: running agents watch the mark.
        self.store.mark_cancelled(run_id, task_id)?;
        self.store.with_lock(|store| {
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
            Ok(run)
        })
    }

    /// Run a failed or cancelled task again. The next [`Orchestrator::tick`] dispatches it.
    pub fn retry(&mut self, run_id: &str, task_id: &str) -> Result<Run, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run.task(task_id).is_none() {
                return Err(unknown_task(task_id));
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

    /// Requeue tasks left active by a previous process (restart recovery from the store).
    pub fn recover(&mut self, run_id: &str) -> Result<Vec<String>, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let now = now_secs();
            let requeued = graph::recover(&mut run, now);
            if requeued.is_empty() {
                return Ok(requeued);
            }
            for id in &requeued {
                if let Some(task) = run.task(id) {
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                }
            }
            store.append_event(
                run_id,
                &Event::Recovery {
                    at: now,
                    requeued: requeued.clone(),
                },
            )?;
            graph::refresh_run_state(&mut run);
            store.append_event(
                run_id,
                &Event::RunUpdated {
                    state: run.state,
                    cancelled: run.cancelled,
                    at: now,
                },
            )?;
            Ok(requeued)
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
                        return Ok(run);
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

fn unknown_task(task_id: &str) -> OrchestrationError {
    OrchestrationError::NotFound(format!("unknown task '{task_id}'"))
}

/// `outcome` as owed work, when it names a gate.
fn continuation(run_id: &str, task_id: &str, outcome: Outcome) -> Option<Continuation> {
    matches!(outcome, Outcome::Gate { .. }).then(|| Continuation {
        run_id: run_id.to_owned(),
        task_id: task_id.to_owned(),
        outcome,
    })
}

/// Run a tests gate command (argv, no shell) in `cwd` with the task's timeout.
fn run_gate_command(
    command: &[String],
    cwd: &Path,
    timeout_secs: u64,
    stop: impl FnMut() -> bool,
) -> (bool, String) {
    let Some((program, args)) = command.split_first() else {
        return (false, "empty gate command".to_owned());
    };
    let config = crate::model::AgentConfig {
        program: program.clone(),
        args: args.to_vec(),
    };
    let timeout = if timeout_secs == 0 {
        None
    } else {
        Some(Duration::from_secs(timeout_secs))
    };
    match run_agent_until(&config, "", Some(cwd), &AgentEnv::default(), timeout, stop) {
        Ok(output) => {
            let mut text = output.stdout.trim().to_owned();
            let err = output.stderr.trim();
            if !err.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(err);
            }
            (output.ok(), truncate(&text, 2_000))
        }
        Err(err) => (false, err),
    }
}

/// Parse a worker's result from its stdout JSON (or its exit status).
pub fn parse_worker_result(output: &AgentOutput) -> (bool, String) {
    if output.timed_out {
        return (false, "worker timed out".to_owned());
    }
    if let Some(json) = crate::agent::extract_json(&output.stdout)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(json)
    {
        if let Some(status) = value.get("status").and_then(serde_json::Value::as_str) {
            let ok = matches!(
                status.trim().to_ascii_lowercase().as_str(),
                "ok" | "done" | "passed" | "success" | "succeeded" | "completed"
            );
            let summary = value
                .get("summary")
                .or_else(|| value.get("message"))
                .or_else(|| value.get("error"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            return (ok, summary);
        }
        if let Some(approved) = value.get("approved").and_then(serde_json::Value::as_bool) {
            let summary = value
                .get("summary")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            return (approved, summary);
        }
    }
    if output.ok() {
        let summary = output
            .stdout
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("done");
        (true, truncate(summary, 500))
    } else {
        let detail = if output.stderr.trim().is_empty() {
            output.stdout.trim()
        } else {
            output.stderr.trim()
        };
        (
            false,
            truncate(
                &format!(
                    "agent exited {}: {detail}",
                    output
                        .code
                        .map_or("without code".to_owned(), |c| c.to_string())
                ),
                500,
            ),
        )
    }
}

/// Parse a reviewer's decision: `{"approved": true|false, "summary": "..."}`.
pub fn parse_reviewer_result(output: &AgentOutput) -> (bool, String) {
    if output.timed_out {
        return (false, "reviewer timed out".to_owned());
    }
    if let Some(json) = crate::agent::extract_json(&output.stdout)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(json)
    {
        let approved = value
            .get("approved")
            .and_then(serde_json::Value::as_bool)
            .or_else(|| {
                value
                    .get("status")
                    .and_then(serde_json::Value::as_str)
                    .map(|status| {
                        matches!(
                            status.trim().to_ascii_lowercase().as_str(),
                            "approved" | "ok" | "passed" | "success"
                        )
                    })
            });
        if let Some(approved) = approved {
            let summary = value
                .get("summary")
                .or_else(|| value.get("notes"))
                .or_else(|| value.get("feedback"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_owned();
            return (approved, summary);
        }
    }
    let text = if output.stderr.trim().is_empty() {
        output.stdout.trim()
    } else {
        output.stderr.trim()
    };
    (
        false,
        truncate(&format!("reviewer gave no decision: {text}"), 500),
    )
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
            .send(Finished {
                run_id: run_id.clone(),
                dispatch_id: "d-1".to_owned(),
                task_id: "a".to_owned(),
                output: AgentOutput {
                    code: Some(0),
                    stdout: r#"{"status":"ok","summary":"built"}"#.to_owned(),
                    stderr: String::new(),
                    timed_out: false,
                },
            })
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
