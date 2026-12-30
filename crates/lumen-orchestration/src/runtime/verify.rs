//! The tick: finished agents, verification and dispatch.

use super::*;

impl Orchestrator {
    /// One driver step: collect finished agents, apply results, start gates, refresh ready tasks
    /// and dispatch new workers up to the concurrency limit.
    pub fn tick(&mut self, run_id: &str) -> Result<TickReport, OrchestrationError> {
        if !self.hold(run_id)? {
            // Driven elsewhere: only look.
            return Ok(TickReport {
                run: self.store.load_run(run_id)?,
                dispatched: Vec::new(),
                finished: Vec::new(),
            });
        }
        let finished_ids = self
            .drain_finished()?
            .into_iter()
            .filter_map(|(run, task)| (run == run_id).then_some(task))
            .collect();

        self.refresh_and_persist(run_id)?;
        self.queue_owed(run_id)?;
        self.drain_finished()?;
        self.refresh_and_persist(run_id)?;

        // Dispatch workers into free slots.
        let run = self.store.load_run(run_id)?;
        let slots = graph::free_slots(&run, self.config.max_concurrent);
        let ready = graph::next_ready(&run, slots);
        let mut dispatched = Vec::new();
        let mut held = None;
        for task_id in ready {
            match self.dispatch_worker(run_id, &task_id) {
                Ok(true) => dispatched.push(task_id),
                Ok(false) => {}
                Err(err @ (OrchestrationError::Full(_) | OrchestrationError::Untrusted(_))) => {
                    // Best effort: past the hard cap not even this can be written.
                    let _ = self.note_error(run_id, &task_id, &err);
                    held = Some(err);
                    break;
                }
                Err(err) => return Err(err),
            }
        }
        // With agents still running, the driver stays to collect them.
        if let Some(err) = held
            && self.idle(run_id)
        {
            return Err(err);
        }
        let run = self.refresh_and_persist(run_id)?;
        self.release_passed_worktrees(&run);
        Ok(TickReport {
            run,
            dispatched,
            finished: finished_ids,
        })
    }

    /// Say on the task why it was not dispatched. Writes nothing when it already says so.
    fn note_error(
        &self,
        run_id: &str,
        task_id: &str,
        err: &OrchestrationError,
    ) -> Result<(), OrchestrationError> {
        let why = err.to_string();
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run
                .task_mut(task_id)
                .filter(|task| task.error.as_deref() != Some(why.as_str()))
            else {
                return Ok(());
            };
            task.error = Some(why.clone());
            store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// Record what one finished agent process reported; returns the gates that follow.
    pub(super) fn handle_finished(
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
        if !is_active(&run, &finished.task_id, &finished.dispatch_id) {
            return Ok(None);
        }
        let kind = task
            .dispatches
            .iter()
            .find(|dispatch| dispatch.id == finished.dispatch_id)
            .map(|dispatch| dispatch.kind)
            .unwrap_or(DispatchKind::Worker);
        if kind == DispatchKind::Reviewer
            && let Some(spec) = task.current_spec().cloned()
        {
            return self.record_verification(finished, &spec);
        }
        if kind == DispatchKind::Reviewer {
            let (approved, summary) = parse_reviewer_result(&finished.output);
            let outcome = self.store.with_lock(|store| {
                let mut run = store.load_run(run_id)?;
                if !is_active(&run, &finished.task_id, &finished.dispatch_id) {
                    return Ok(Outcome::Idle);
                }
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
                Self::persist_outcome(store, run_id, &mut run, &finished.task_id)?;
                Ok(outcome)
            })?;
            return Ok(continuation(run_id, &finished.task_id, outcome));
        }
        let (ok, summary) = parse_worker_result(&finished.output);
        // In a folder that is no longer reviewed the mail stays unread and no process starts.
        let may_relaunch = self
            .check_trust(Path::new(&run.meta.workspace), &self.task_cwd(&run, task))
            .is_ok();
        if ok && task.state == TaskState::Running && may_relaunch {
            let task = task.clone();
            let mail = self.take_mail(run_id, &task.id)?;
            if !mail.is_empty() {
                // The task stays running until the mail is handled. Every process is its own
                // dispatch.
                let next = fresh_id("d");
                let relaunched = self.store.with_lock(|store| {
                    let mut run = store.load_run(run_id)?;
                    if !is_active(&run, &task.id, &finished.dispatch_id) {
                        return Ok(false);
                    }
                    if !graph::relaunch_dispatch(&mut run, &task.id, &next, now_secs()) {
                        return Ok(false);
                    }
                    graph::finish_dispatch(
                        &mut run,
                        &finished.dispatch_id,
                        DispatchStatus::Exited,
                        finished.output.code,
                        Some(summary.clone()),
                        now_secs(),
                    );
                    Self::persist_outcome(store, run_id, &mut run, &task.id)?;
                    Ok(true)
                })?;
                if relaunched {
                    self.step(DispatchStep::Recorded);
                    let request = self.worker_request(&run, &task, next, &mail);
                    self.spawn_request(request)?;
                }
                return Ok(None);
            }
        }
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !is_active(&run, &finished.task_id, &finished.dispatch_id) {
                return Ok(Outcome::Idle);
            }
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
            Self::persist_outcome(store, run_id, &mut run, &finished.task_id)?;
            Ok(outcome)
        })?;
        Ok(continuation(run_id, &finished.task_id, outcome))
    }

    /// Run the bound checks of a spec gate, then decide, or ask for the approvals it still
    /// needs.
    pub(super) fn judge_spec(
        &mut self,
        run_id: &str,
        task_id: &str,
        spec: &AcceptanceSpec,
    ) -> Result<Outcome, OrchestrationError> {
        let gated = self.gated(run_id, task_id)?;
        let mut results = Vec::new();
        for (number, criterion) in spec.numbered() {
            if criterion.check.is_empty() {
                continue;
            }
            let (passed, detail) = self.run_gate(run_id, task_id, &gated, &criterion.check);
            results.push(CriterionResult {
                number,
                passed,
                by: CriterionJudge::Check,
                detail,
                at: now_secs(),
            });
        }
        let run_workspace = self
            .store
            .inspect_run(run_id, |run| run.meta.workspace.clone())?;
        let (outcome, recorded, ask_session) = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id).filter(|task| {
                gated.holds(task)
                    && task.state == TaskState::Verifying
                    && task.current_spec() == Some(spec)
            }) else {
                self.clear_gate_run(store, run_id, task_id)?;
                return Ok((Outcome::Idle, false, false));
            };
            task.gate_run = None;
            task.criteria.clone_from(&results);
            let report = criteria_report(spec, &results);
            let failed = results.iter().any(|result| !result.passed);
            let mut ask_session = false;
            let outcome = if failed || spec.unbound().is_empty() {
                let outcome =
                    graph::complete_gate(&mut run, task_id, !failed, Some(report), now_secs());
                name_failed_criteria(&mut run, task_id);
                outcome
            } else {
                task.state = TaskState::Review;
                task.gate_output = Some(report);
                if spec.verify == SpecVerifier::Session {
                    self.check_trust(Path::new(&run_workspace), &gated.cwd)?;
                    let worktree = task.worktree.clone();
                    graph::start_dispatch(
                        &mut run,
                        task_id,
                        DispatchKind::Reviewer,
                        &worktree,
                        "",
                        &self.config.reviewer_agent.program,
                        &fresh_id("d"),
                        now_secs(),
                    );
                    ask_session = true;
                }
                Outcome::Idle
            };
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok((outcome, true, ask_session))
        })?;
        if recorded {
            self.record_criteria(run_id, task_id, spec, &results);
        }
        if ask_session {
            self.step(DispatchStep::Recorded);
            let request = self.reviewer_request(run_id, task_id, |_, run, task| {
                verifier_prompt(run, task, spec)
            })?;
            self.spawn_request(request)?;
        }
        Ok(outcome)
    }

    /// The answer of a spec gate's verification session: every criterion it was asked about has
    /// to be approved by number.
    pub(super) fn record_verification(
        &mut self,
        finished: &Finished,
        spec: &AcceptanceSpec,
    ) -> Result<Option<Continuation>, OrchestrationError> {
        let run_id = finished.run_id.as_str();
        let task_id = finished.task_id.as_str();
        let results = parse_verification(&finished.output, &spec.unbound());
        let approved = results.iter().all(|result| result.passed);
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !is_active(&run, task_id, &finished.dispatch_id) {
                return Ok(Outcome::Idle);
            }
            graph::finish_dispatch(
                &mut run,
                &finished.dispatch_id,
                if approved {
                    DispatchStatus::Done
                } else {
                    DispatchStatus::Failed
                },
                finished.output.code,
                None,
                now_secs(),
            );
            let Some(task) = run.task_mut(task_id) else {
                return Ok(Outcome::Idle);
            };
            merge_judgements(task, &results);
            let report = criteria_report(spec, &task.criteria);
            let outcome =
                graph::complete_gate(&mut run, task_id, approved, Some(report), now_secs());
            name_failed_criteria(&mut run, task_id);
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok(outcome)
        })?;
        self.record_criteria(run_id, task_id, spec, &results);
        Ok(continuation(run_id, task_id, outcome))
    }

    pub(super) fn record_criteria(
        &self,
        run_id: &str,
        task_id: &str,
        spec: &AcceptanceSpec,
        results: &[CriterionResult],
    ) {
        let judged: Vec<Judged<'_>> = results
            .iter()
            .filter_map(|result| {
                let index = usize::try_from(result.number).ok()?.checked_sub(1)?;
                Some(Judged {
                    criterion: spec.criteria.get(index)?,
                    result,
                })
            })
            .collect();
        ledger::record(
            self.store.data_dir(),
            run_id,
            task_id,
            &judged,
            self.host.as_deref(),
        );
    }

    /// Run tests and spec checks, launch the next reviewer, or finish. `next` advances as gates
    /// are recorded, so a retry after a failed write repeats only the unrecorded one.
    pub(super) fn continue_outcome(
        &mut self,
        next: &mut Continuation,
    ) -> Result<(), OrchestrationError> {
        let run_id = next.run_id.clone();
        let task_id = next.task_id.clone();
        loop {
            match &next.outcome {
                Outcome::Gate {
                    index,
                    gate: GateSpec::Tests { command },
                } => {
                    let gated = self.gated(&run_id, &task_id)?;
                    if gated.index != *index {
                        return Ok(());
                    }
                    let (passed, output) = self.run_gate(&run_id, &task_id, &gated, command);
                    next.outcome = self.store.with_lock(|store| {
                        let mut run = store.load_run(&run_id)?;
                        // A result counts only for the attempt and gate it ran for.
                        if !run.task(&task_id).is_some_and(|task| {
                            gated.holds(task) && task.state == TaskState::Verifying
                        }) {
                            self.clear_gate_run(store, &run_id, &task_id)?;
                            return Ok(Outcome::Idle);
                        }
                        if let Some(task) = run.task_mut(&task_id) {
                            task.gate_run = None;
                        }
                        let outcome = graph::complete_gate(
                            &mut run,
                            &task_id,
                            passed,
                            Some(output),
                            now_secs(),
                        );
                        Self::persist_outcome(store, &run_id, &mut run, &task_id)?;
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
                Outcome::Gate {
                    gate: GateSpec::Spec(spec),
                    ..
                } => {
                    let spec = spec.clone();
                    next.outcome = self.judge_spec(&run_id, &task_id, &spec)?;
                }
                _ => return Ok(()),
            }
        }
    }

    pub(super) fn dispatch_worker(
        &mut self,
        run_id: &str,
        task_id: &str,
    ) -> Result<bool, OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(task_id).cloned() else {
            return Ok(false);
        };
        // One live process per task: an earlier one has to be gone first.
        if self.live_task(run_id, task_id) {
            return Ok(false);
        }
        if !Self::end_processes(&task) {
            let why = OrchestrationError::Invalid(
                "waiting: an earlier process of this task may still run".to_owned(),
            );
            self.note_error(run_id, task_id, &why)?;
            return Ok(false);
        }
        let (worktree, branch) = match self.ensure_worktree(&run, &task) {
            Ok(pair) => pair,
            Err(err) => {
                self.store.with_lock(|store| {
                    let mut run = store.load_run(run_id)?;
                    if run
                        .task(task_id)
                        .is_none_or(|task| task.state != TaskState::Ready)
                    {
                        return Ok(());
                    }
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
                    graph::complete_worker(&mut run, task_id, false, Some(err), now_secs());
                    Self::persist_outcome(store, run_id, &mut run, task_id)
                })?;
                return Ok(false);
            }
        };
        // The folder the agent starts in, which may hold what another agent left there.
        self.check_trust(Path::new(&run.meta.workspace), &worktree)?;
        let agent = self.worker_agent(&task);
        let dispatch_id = fresh_id("d");
        let limit = self.config.max_concurrent;
        let dispatch = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run.cancelled
                || graph::free_slots(&run, limit) == 0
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
        self.step(DispatchStep::Recorded);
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

    /// The attempt and gate a gate command runs for.
    fn gated(&self, run_id: &str, task_id: &str) -> Result<Gated, OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        let task = run.task(task_id).ok_or_else(|| unknown_task(task_id))?;
        Ok(Gated {
            dispatch: Gated::worker_of(task),
            index: task.gate_index as usize,
            cwd: self.task_cwd(&run, task),
            timeout_secs: task.timeout_secs,
        })
    }

    /// Run one gate command, noting its process so that it can be ended if this driver dies.
    fn run_gate(
        &self,
        run_id: &str,
        task_id: &str,
        gated: &Gated,
        command: &[String],
    ) -> (bool, String) {
        run_check(
            self.store.data_dir(),
            command,
            &gated.cwd,
            gated.timeout_secs,
            |pid| {
                let gate_run = GateRun {
                    pid,
                    pid_started: lumen_common::proc::process_start(pid),
                    host: lumen_common::proc::machine_id().to_owned(),
                };
                // Best effort: an unrecorded command still runs under this driver.
                let _ = self.store.with_lock(|store| {
                    let mut run = store.load_run(run_id)?;
                    let task = run.task_mut(task_id).ok_or_else(|| unknown_task(task_id))?;
                    task.gate_run = Some(gate_run);
                    store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
                });
            },
            || {
                self.store.cancel_requested(run_id, task_id)
                    || gated
                        .dispatch
                        .as_deref()
                        .is_some_and(|id| self.store.dispatch_cancelled(run_id, id))
            },
        )
    }

    /// Drop the record of a gate command whose result no longer counts.
    fn clear_gate_run(
        &self,
        store: &Store,
        run_id: &str,
        task_id: &str,
    ) -> Result<(), OrchestrationError> {
        let mut run = store.load_run(run_id)?;
        let Some(task) = run.task_mut(task_id).filter(|task| task.gate_run.is_some()) else {
            return Ok(());
        };
        task.gate_run = None;
        store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
    }
}

/// Whether the dispatch is the task's running one.
fn is_active(run: &Run, task_id: &str, dispatch_id: &str) -> bool {
    run.task(task_id).is_some_and(|task| {
        task.dispatches.iter().any(|dispatch| {
            dispatch.id == dispatch_id && dispatch.status == DispatchStatus::Running
        })
    })
}

struct Gated {
    /// The worker dispatch whose work is judged.
    dispatch: Option<String>,
    index: usize,
    cwd: PathBuf,
    timeout_secs: u64,
}

impl Gated {
    fn worker_of(task: &Task) -> Option<String> {
        task.dispatches
            .iter()
            .rev()
            .find(|dispatch| dispatch.kind == DispatchKind::Worker)
            .map(|dispatch| dispatch.id.clone())
    }

    fn holds(&self, task: &Task) -> bool {
        task.gate_index as usize == self.index && Self::worker_of(task) == self.dispatch
    }
}
