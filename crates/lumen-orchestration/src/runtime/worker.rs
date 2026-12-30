//! Spawn requests and worktrees for workers and reviewers.

use std::time::Instant;

use super::*;
use crate::model::task_name;

impl Orchestrator {
    /// Persist a task snapshot and the run state after an outcome.
    pub(super) fn persist_outcome(
        store: &Store,
        run_id: &str,
        run: &mut Run,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        let mut events = Vec::with_capacity(2);
        if let Some(task) = run.task(task_id) {
            events.push(Event::TaskUpdated { task: task.clone() });
        }
        graph::refresh_run_state(run);
        events.push(Event::RunUpdated {
            state: run.state,
            cancelled: run.cancelled,
            at: now_secs(),
        });
        // One write: a task never moves on without its run state.
        store.append_events(run_id, &events)
    }

    /// Record a reviewer dispatch for the review gate `index` the task waits at, and build its
    /// launch. `None` when the task has moved on or a reviewer runs already.
    pub(super) fn spawn_for_outcome(
        &self,
        run_id: &str,
        task_id: &str,
        outcome: &Outcome,
    ) -> Result<Option<SpawnRequest>, OrchestrationError> {
        let Outcome::Gate {
            index,
            gate: GateSpec::Review { prompt },
        } = outcome
        else {
            return Ok(None);
        };
        let run = self.store.load_run(run_id)?;
        let task = run.task(task_id).ok_or_else(|| unknown_task(task_id))?;
        self.check_trust(Path::new(&run.meta.workspace), &self.task_cwd(&run, task))?;
        let agent = self.config.reviewer_agent.program.clone();
        let recorded = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task(task_id).filter(|task| {
                task.state == TaskState::Review
                    && task.gate_index as usize == *index
                    && task
                        .dispatches
                        .iter()
                        .all(|dispatch| dispatch.status != DispatchStatus::Running)
            }) else {
                return Ok(false);
            };
            let worktree = task.worktree.clone();
            graph::start_dispatch(
                &mut run,
                task_id,
                DispatchKind::Reviewer,
                &worktree,
                "",
                &agent,
                &fresh_id("d"),
                now_secs(),
            );
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok(true)
        })?;
        if !recorded {
            return Ok(None);
        }
        self.step(DispatchStep::Recorded);
        self.reviewer_request(run_id, task_id, |engine, run, task| {
            engine.reviewer_prompt(run, task, prompt)
        })
        .map(Some)
    }

    /// The launch of the reviewer dispatch that `task_id` has running, with its prompt.
    pub(super) fn reviewer_request(
        &self,
        run_id: &str,
        task_id: &str,
        prompt: impl FnOnce(&Self, &Run, &Task) -> String,
    ) -> Result<SpawnRequest, OrchestrationError> {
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
        let prompt = prompt(self, &run, task);
        Ok(SpawnRequest {
            run_id: run_id.to_owned(),
            dispatch_id: dispatch.id,
            task_id: task.id.clone(),
            prompt,
            config: reviewer,
            worktree: self.task_cwd(&run, task),
            timeout_secs: task.timeout_secs,
            role: "reviewer",
            depth: run.meta.depth.saturating_add(1),
            kind: self.config.reviewer_kind,
        })
    }

    pub(super) fn reviewer_agent(&self, _task: &Task) -> crate::model::AgentConfig {
        self.config.reviewer_agent.clone()
    }

    pub(super) fn reviewer_prompt(&self, run: &Run, task: &Task, extra: &str) -> String {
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

    pub(super) fn worker_prompt(&self, run: &Run, task: &Task) -> String {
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
            "{}\n\nGoal: {}\n\nTask {}: {}\n{}\n{}\nDependencies:\n{}\n\nYou work in {}. When finished, report with: {done}\nRead messages with: {inbox}\nSend messages with: {send}\n",
            self.config.coordinator_prompt.trim(),
            run.meta.goal,
            task.id,
            task.title,
            task.prompt,
            acceptance_brief(task),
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

    pub(super) fn worker_agent(&self, task: &Task) -> crate::model::AgentConfig {
        let mut agent = self.config.worker_agent.clone();
        if !task.agent.is_empty() {
            agent.program = task.agent.clone();
        }
        agent
    }

    /// The worker launch for `task`, with `mail` appended to its prompt.
    pub(super) fn worker_request(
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
            kind: self.config.worker_kind,
            config: self.worker_agent(task),
            worktree: self.task_cwd(run, task),
            timeout_secs: task.timeout_secs,
            role: "worker",
            depth: run.meta.depth.saturating_add(1),
        }
    }

    pub(super) fn task_cwd(&self, run: &Run, task: &Task) -> PathBuf {
        if !task.worktree.is_empty() {
            return PathBuf::from(&task.worktree);
        }
        if !run.meta.workspace.is_empty() {
            return PathBuf::from(&run.meta.workspace);
        }
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }

    /// Create or reuse the task's own git worktree when the run has a repository.
    pub(super) fn ensure_worktree(
        &self,
        run: &Run,
        task: &Task,
    ) -> Result<(PathBuf, String), String> {
        let Some(repo) = run.meta.repo.as_deref() else {
            return Ok((self.task_cwd(run, task), String::new()));
        };
        if !task.worktree.is_empty() && Path::new(&task.worktree).is_dir() {
            return Ok((PathBuf::from(&task.worktree), task.branch.clone()));
        }
        let folder = task_name(&task.id);
        let branch = if task.branch.is_empty() {
            format!("lumen-orchestrate-{}-{folder}", run.short_id())
        } else {
            task.branch.clone()
        };
        let name = format!("orchestrate-{}-{folder}", run.short_id());
        let spec = CreateSpec {
            name,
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

    /// The environment an agent of this dispatch gets.
    fn agent_env(&self, request: &SpawnRequest) -> AgentEnv {
        AgentEnv::default()
            .set("LUMEN_PROMPT", request.prompt.clone())
            .set("LUMEN_ORCHESTRATION_ROLE", request.role)
            .set("LUMEN_ORCHESTRATION_RUN_ID", &request.run_id)
            .set(
                "LUMEN_ORCHESTRATION_DATA_DIR",
                self.store.data_dir().to_string_lossy(),
            )
            .set(
                "LUMEN_ORCHESTRATION_WORKTREE",
                request.worktree.to_string_lossy(),
            )
            .set("LUMEN_ORCHESTRATION_DISPATCH_ID", &request.dispatch_id)
            .set("LUMEN_ORCHESTRATION_TASK_ID", &request.task_id)
            .set("LUMEN_ORCHESTRATION_DEPTH", request.depth.to_string())
    }

    /// What the thread waiting for an agent asks: stop on a cancellation, or once the agent has
    /// had its grace to leave after its dispatch was closed.
    fn stop_check(&self, request: &SpawnRequest) -> impl FnMut() -> bool + Send + 'static {
        let store = Store::new(self.store.data_dir());
        let (run_id, task_id) = (request.run_id.clone(), request.task_id.clone());
        let dispatch_id = request.dispatch_id.clone();
        let grace = self.done_grace;
        let mut closed_at: Option<Instant> = None;
        move || {
            if store.cancel_requested(&run_id, &task_id)
                || store.dispatch_cancelled(&run_id, &dispatch_id)
            {
                return true;
            }
            let closed = store.inspect_run(&run_id, |run| {
                run.task(&task_id).is_some_and(|task| {
                    task.dispatches.iter().any(|dispatch| {
                        dispatch.id == dispatch_id && dispatch.status != DispatchStatus::Running
                    })
                })
            });
            closed.unwrap_or(false) && closed_at.get_or_insert_with(Instant::now).elapsed() >= grace
        }
    }

    /// Note which process runs the dispatch, before anything waits for it.
    fn record_process(&self, request: &SpawnRequest, pid: u32) -> Result<(), OrchestrationError> {
        let started = lumen_common::proc::process_start(pid);
        self.store.with_lock(|store| {
            let mut run = store.load_run(&request.run_id)?;
            let task = run
                .task_mut(&request.task_id)
                .ok_or_else(|| unknown_task(&request.task_id))?;
            let dispatch = task
                .dispatches
                .iter_mut()
                .find(|dispatch| dispatch.id == request.dispatch_id)
                .ok_or_else(|| OrchestrationError::Corrupt("dispatch missing".to_owned()))?;
            dispatch.pid = Some(pid);
            dispatch.pid_started = started;
            store.append_event(&request.run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// Start the agent of a recorded dispatch on this thread, record its process, and hand it
    /// to a thread that waits for it. What goes wrong is reported as the agent's result.
    pub(super) fn spawn_request(
        &mut self,
        mut request: SpawnRequest,
    ) -> Result<(), OrchestrationError> {
        let Some(lock) = self.locks.get(&request.run_id).cloned() else {
            return Err("only the driver of a run starts its agents"
                .to_owned()
                .into());
        };
        if request.kind == AgentKind::Provider {
            // Its shell does not get the run's environment: the engine reads the answer.
            request.prompt.push_str(
                "\nDo not run `lumen orchestrate done`: end your answer with a short summary, the engine reads it.\n",
            );
        }
        self.live.insert(
            request.dispatch_id.clone(),
            (request.run_id.clone(), request.task_id.clone()),
        );
        let tx = self.tx.clone();
        let report = Finished {
            run_id: request.run_id.clone(),
            dispatch_id: request.dispatch_id.clone(),
            task_id: request.task_id.clone(),
            output: failed_output(String::new()),
        };
        let fail = |report: Finished, why: String| {
            let _ = self.tx.send(Finished {
                output: failed_output(why),
                ..report
            });
        };
        if request.depth > self.config.max_worker_depth {
            let why = format!(
                "worker nesting depth {} exceeds the limit {}",
                request.depth, self.config.max_worker_depth
            );
            fail(report, why);
            return Ok(());
        }
        let timeout =
            (request.timeout_secs != 0).then(|| Duration::from_secs(request.timeout_secs));
        let stop = self.stop_check(&request);
        let env = self.agent_env(&request);
        match request.kind {
            AgentKind::Command => {
                let launched = match launch_agent(
                    &request.config,
                    &request.prompt,
                    Some(&request.worktree),
                    &env,
                ) {
                    Ok(launched) => launched,
                    Err(why) => {
                        fail(report, why);
                        return Ok(());
                    }
                };
                self.step(DispatchStep::Spawned);
                if let Err(err) = self.record_process(&request, launched.id()) {
                    // Unrecorded, it could not be ended after a crash.
                    let _ = launched.wait(None, || true);
                    fail(report, err.to_string());
                    return Ok(());
                }
                self.step(DispatchStep::PidRecorded);
                thread::spawn(move || {
                    let output = launched.wait(timeout, stop);
                    drop(lock);
                    let _ = tx.send(Finished { output, ..report });
                });
            }
            AgentKind::Provider => {
                let Some(host) = self.host.clone() else {
                    let why = "this process cannot run provider agents; set the agent kind to \
                               command";
                    fail(report, why.to_owned());
                    return Ok(());
                };
                let data_dir = self.store.data_dir().to_path_buf();
                let permission_wait = self.permission_wait;
                thread::spawn(move || {
                    let (provider, model) = provider_of(&request.config);
                    let cancel = Arc::new(AtomicBool::new(false));
                    let task = ProviderTask {
                        provider,
                        model,
                        prompt: request.prompt,
                        cwd: request.worktree,
                        data_dir: data_dir.clone(),
                        run_id: request.run_id.clone(),
                        task_id: request.task_id.clone(),
                        approve: permission_queue(
                            data_dir,
                            request.run_id,
                            request.task_id,
                            Arc::clone(&cancel),
                            permission_wait,
                        ),
                        cancel,
                    };
                    let output = run_provider(host.as_ref(), &task, timeout, stop);
                    drop(lock);
                    let _ = tx.send(Finished { output, ..report });
                });
            }
        }
        self.step(DispatchStep::HandedOver);
        Ok(())
    }

    /// Remove passed tasks' clean worktrees when `worker_auto_release` is on. Dirty or missing
    /// worktrees are left alone (git refuses a dirty removal); a released path no longer exists,
    /// so the sweep is idempotent.
    pub(super) fn release_passed_worktrees(&self, run: &Run) {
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
}

/// The result of an agent that did not run.
fn failed_output(why: String) -> AgentOutput {
    AgentOutput {
        code: None,
        stdout: String::new(),
        stderr: why,
        timed_out: false,
    }
}
