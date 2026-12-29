//! Spawn requests and worktrees for workers and reviewers.

use super::*;

impl Orchestrator {
    /// Persist a task snapshot, run state, and any dispatch created for a gate outcome.
    pub(super) fn persist_outcome(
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
    pub(super) fn spawn_for_outcome(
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
            dispatch_id: dispatch.id.clone(),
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

    pub(super) fn spawn_request(
        &mut self,
        request: SpawnRequest,
    ) -> Result<(), OrchestrationError> {
        if request.depth > self.config.max_worker_depth {
            return Err(format!(
                "worker nesting depth {} exceeds the limit {}",
                request.depth, self.config.max_worker_depth
            )
            .into());
        }
        let provider = match request.kind {
            AgentKind::Command => None,
            AgentKind::Provider => Some(self.host.clone()),
        };
        let permission_wait = self.permission_wait;
        let mut request = request;
        if provider.is_some() {
            // Its shell does not get the run's environment: the engine reads the answer.
            request.prompt.push_str(
                "\nDo not run `lumen orchestrate done`: end your answer with a short summary, the engine reads it.\n",
            );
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
            let stop = || store.cancel_requested(&run_id, &task_id);
            let output = match &provider {
                None => run_agent_until(
                    &request.config,
                    &request.prompt,
                    Some(&request.worktree),
                    &env,
                    timeout,
                    stop,
                ),
                Some(None) => Err(
                    "this process cannot run provider agents; set the agent kind to command"
                        .to_owned(),
                ),
                Some(Some(host)) => {
                    let (provider, model) = provider_of(&request.config);
                    let cancel = Arc::new(AtomicBool::new(false));
                    let task = ProviderTask {
                        provider,
                        model,
                        prompt: request.prompt.clone(),
                        cwd: request.worktree.clone(),
                        data_dir: data_dir.clone(),
                        run_id: run_id.clone(),
                        task_id: task_id.clone(),
                        approve: permission_queue(
                            data_dir.clone(),
                            run_id.clone(),
                            task_id.clone(),
                            Arc::clone(&cancel),
                            permission_wait,
                        ),
                        cancel,
                    };
                    Ok(run_provider(host.as_ref(), &task, timeout, stop))
                }
            }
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
