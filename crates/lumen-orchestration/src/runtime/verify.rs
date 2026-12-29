//! The tick: finished agents, verification and dispatch.

use super::*;

impl Orchestrator {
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
        if kind == DispatchKind::Reviewer
            && let Some(spec) = task.current_spec().cloned()
        {
            return self.record_verification(finished, &spec);
        }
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

    /// Run the bound checks of a spec gate, then decide, or ask for the approvals it still
    /// needs.
    pub(super) fn judge_spec(
        &mut self,
        run_id: &str,
        task_id: &str,
        spec: &AcceptanceSpec,
    ) -> Result<Outcome, OrchestrationError> {
        let (worktree, timeout) = {
            let run = self.store.load_run(run_id)?;
            let task = run.task(task_id).ok_or_else(|| unknown_task(task_id))?;
            (self.task_cwd(&run, task), task.timeout_secs)
        };
        let mut results = Vec::new();
        for (number, criterion) in spec.numbered() {
            if criterion.check.is_empty() {
                continue;
            }
            let (passed, detail) = run_check(
                self.store.data_dir(),
                &criterion.check,
                &worktree,
                timeout,
                || self.store.cancel_requested(run_id, task_id),
            );
            results.push(CriterionResult {
                number,
                passed,
                by: CriterionJudge::Check,
                detail,
                at: now_secs(),
            });
        }
        let (outcome, recorded, ask_session) = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id).filter(|task| {
                task.state == TaskState::Verifying && task.current_spec() == Some(spec)
            }) else {
                return Ok((Outcome::Idle, false, false));
            };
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
            self.persist_outcome(store, run_id, &mut run, task_id, &outcome)?;
            Ok((outcome, true, ask_session))
        })?;
        if recorded {
            self.record_criteria(run_id, task_id, spec, &results);
        }
        if ask_session {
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
            self.persist_outcome(store, run_id, &mut run, task_id, &outcome)?;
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
                    gate: GateSpec::Tests { command },
                    ..
                } => {
                    let (worktree, timeout) = {
                        let run = self.store.load_run(&run_id)?;
                        let task = run.task(&task_id).ok_or_else(|| unknown_task(&task_id))?;
                        (self.task_cwd(&run, task), task.timeout_secs)
                    };
                    let (passed, output) =
                        run_check(self.store.data_dir(), command, &worktree, timeout, || {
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
}
