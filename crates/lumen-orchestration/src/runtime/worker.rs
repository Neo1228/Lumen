//! Spawn requests and worktrees for workers and reviewers.

use std::fmt::Write as _;

use super::capacity::Share;
use super::mail::quoted;
use super::verdict_schema;
use super::*;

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

    /// Start the reviewer the gate `index` waits for: a review gate's, or the verification
    /// session of a spec gate. Nothing happens when the task has moved on, waits, or has one.
    pub(super) fn launch_reviewer(
        &mut self,
        run_id: &str,
        task_id: &str,
        index: usize,
    ) -> Result<(), OrchestrationError> {
        let waiting = |run: &Run| {
            run.task(task_id).is_some_and(|task| {
                task.state == TaskState::Review
                    && task.gate_index as usize == index
                    && task.active_dispatch().is_none()
                    && graph::may_start(run, task, now_secs())
            })
        };
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(task_id).filter(|_| waiting(&run)) else {
            return Ok(());
        };
        let cwd = self.task_cwd(&run, task);
        if self
            .check_trust(Path::new(&run.meta.workspace), &cwd)
            .is_err()
        {
            return self.hold_back(run_id, task_id, HOLD_UNTRUSTED, |_| {});
        }
        if self.live_task(run_id, task_id) || !self.clear_to_start(run_id, task)? {
            return Ok(());
        }
        if !self.claim_folder(&run, task_id, &cwd)? {
            return Ok(());
        }
        let Some(slot) = self.claim_slot(&run, true)? else {
            return Ok(());
        };
        let Some(ticket) = quit::enter(self.store.data_dir(), run_id) else {
            return Ok(());
        };
        let gate = task.gates.get(index).cloned();
        let agent = self.config.reviewer_agent.program.clone();
        let kind = run.meta.config.reviewer_kind;
        let in_process = kind == AgentKind::Provider;
        let dispatch_id = fresh_id("d");
        let recorded = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !waiting(&run) {
                return Ok(false);
            }
            let capped = self.takes_cost_cap(kind, &agent);
            let Share::Reserve(reserved) = self.share(&run, &agent, capped)? else {
                return Ok(false);
            };
            let worktree = run
                .task(task_id)
                .map(|task| task.worktree.clone())
                .unwrap_or_default();
            graph::start_dispatch(
                &mut run,
                task_id,
                DispatchKind::Reviewer,
                &worktree,
                "",
                &agent,
                &dispatch_id,
                now_secs(),
            );
            graph::set_in_process(&mut run, task_id, &dispatch_id, in_process);
            graph::set_reserved(&mut run, task_id, &dispatch_id, reserved, !capped);
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok(true)
        })?;
        if !recorded {
            return Ok(());
        }
        self.step(DispatchStep::Recorded);
        let mut request =
            self.reviewer_request(run_id, task_id, |engine, run, task| match &gate {
                Some(GateSpec::Spec(spec)) => verifier_prompt(run, task, spec),
                Some(GateSpec::Review { prompt }) => engine.reviewer_prompt(run, task, prompt),
                _ => engine.reviewer_prompt(run, task, ""),
            })?;
        if request.kind == AgentKind::Command {
            let schema = match &gate {
                Some(GateSpec::Spec(_)) => verdict_schema::criteria_schema(),
                _ => verdict_schema::review_schema(),
            };
            let folder = self.store.run_dir(run_id)?;
            verdict_schema::require(&mut request.config, &schema, &folder);
        }
        request.slot = Some(slot);
        self.spawn_request(request, ticket)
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
        let prompt = prompt(self, &run, task) + &answered(&run, task);
        Ok(SpawnRequest {
            slot: None,
            run_id: run_id.to_owned(),
            dispatch_id: dispatch.id,
            task_id: task.id.clone(),
            prompt,
            config: reviewer,
            worktree: self.task_cwd(&run, task),
            timeout_secs: task.timeout_secs,
            role: "reviewer",
            depth: run.meta.depth.saturating_add(1),
            kind: run.meta.config.reviewer_kind,
        })
    }

    pub(super) fn reviewer_agent(&self, _task: &Task) -> crate::model::AgentConfig {
        self.config.reviewer_agent.clone()
    }

    pub(super) fn reviewer_prompt(&self, run: &Run, task: &Task, extra: &str) -> String {
        // The work is committed: the worktree shows no changes of its own.
        let changes = task
            .result
            .as_ref()
            .map(|result| {
                format!(
                    "The work is in your folder's commit; see it with `git diff {} {}`.\n",
                    result.start, result.commit
                )
            })
            .unwrap_or_default();
        format!(
            "{}\n\nYou are the reviewer for task '{}' of run {}.\nGoal: {}\nWorker summary: {}\n{changes}{}\nInspect the worktree and answer with one JSON object: {{\"approved\":true|false,\"summary\":\"...\"}}.",
            self.config.reviewer_prompt.trim(),
            task.id,
            run.meta.id,
            run.meta.goal,
            quoted(&task.id, task.summary.as_deref().unwrap_or("(none)")),
            extra.trim()
        )
    }

    pub(super) fn worker_prompt(&self, run: &Run, task: &Task) -> String {
        let deps = dependency_brief(run, task);
        let mut results = String::new();
        if task.resolve_conflicts && !task.conflicts.is_empty() {
            results.push_str(&format!(
                "\nThe results you build on conflict. Resolve the conflict markers in these \
                 files before anything else: {}\n",
                task.conflicts.join(", ")
            ));
        }
        let lumen = running_binary();
        let inbox = format!(
            "{lumen} orchestrate inbox --run {} --agent {}",
            run.meta.id, task.id
        );
        let send = format!(
            "{lumen} orchestrate send --run {} --from {} --to coordinator --subject \"...\" --body \"...\"",
            run.meta.id, task.id
        );
        let done = format!(
            "{lumen} orchestrate done --run {} --task {} --status ok --summary \"...\"",
            run.meta.id, task.id
        );
        let feedback = task
            .feedback
            .as_ref()
            .map(|text| {
                // It holds output of code an agent wrote.
                let text = quoted("the last attempt", text);
                format!("The previous attempt failed:\n{text}\n")
            })
            .unwrap_or_default();
        format!(
            "{}\n\nGoal: {}\n\nTask {}: {}\n{}\n{}{feedback}\nDependencies:\n{deps}\n{results}\nYou work in {}. When finished, report with: {done}\nRead messages with: {inbox}\nSend messages with: {send}\n",
            self.config.worker_prompt.trim(),
            run.meta.goal,
            task.id,
            task.title,
            task.prompt,
            acceptance_brief(task),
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
        prompt.push_str(&answered(run, task));
        if !mail.is_empty() {
            prompt.push_str("\nUnread messages for you:\n");
            prompt.push_str(mail);
        }
        SpawnRequest {
            slot: None,
            run_id: run.meta.id.clone(),
            dispatch_id,
            task_id: task.id.clone(),
            prompt,
            kind: run.meta.config.worker_kind,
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
            // A folder an agent pointed elsewhere is left for a person, and no git runs in it.
            if !path.is_dir() || snapshot::holds_repositories(Path::new(repo), path) {
                continue;
            }
            // A worktree holding ignored files of its own waits for a person to remove it.
            if !worktree_scan::ignored_losses(path).is_ok_and(|lost| lost.is_empty()) {
                continue;
            }
            let _ = worktree_scan::remove_for_run(Path::new(repo), path);
        }
    }
}

/// What the task's dependencies came to, as its worker is told.
fn dependency_brief(run: &Run, task: &Task) -> String {
    let mut text = String::new();
    for dependency in task.deps.iter().filter_map(|id| run.task(id)) {
        let summary = dependency.summary.as_deref().unwrap_or("done");
        let _ = writeln!(text, "{}", quoted(&dependency.id, summary));
        let Some(result) = &dependency.result else {
            continue;
        };
        let shown: Vec<&str> = result.files.iter().take(30).map(String::as_str).collect();
        let _ = writeln!(
            text,
            "Its branch: {} ({} files changed: {})",
            dependency.branch,
            result.file_count,
            shown.join(", "),
        );
        if !result.ignored.is_empty() {
            let _ = writeln!(
                text,
                "Ignored files it left in {}, which your folder does not have: {}",
                dependency.worktree,
                result.ignored.join(", ")
            );
        }
    }
    if text.is_empty() {
        "(none)".to_owned()
    } else {
        text.trim_end().to_owned()
    }
}

/// The Lumen that drives the run, as an agent's shell can call it: not whatever `lumen` is on
/// its `PATH`.
fn running_binary() -> String {
    let Ok(path) = std::env::current_exe() else {
        return "lumen".to_owned();
    };
    let path = path.to_string_lossy();
    if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        lumen_common::proc::shell_word(&path)
    }
}
