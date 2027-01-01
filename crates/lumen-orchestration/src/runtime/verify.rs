//! The tick: finished agents, verification and dispatch.

use super::capacity::Share;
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
        // Quitting: what was just ended stays as recorded, for a resume to take up.
        if quit::closed(self.store.data_dir()) {
            return Ok(TickReport {
                run: self.store.load_run(run_id)?,
                dispatched: Vec::new(),
                finished: finished_ids,
            });
        }
        self.settle_lost(run_id)?;
        self.queue_owed(run_id)?;
        self.drain_finished()?;
        self.refresh_and_persist(run_id)?;

        // Dispatch workers into free slots.
        let run = self.store.load_run(run_id)?;
        let slots = graph::free_slots(&run, self.concurrency(&run));
        let ready = graph::next_ready(&run, slots);
        let mut dispatched = Vec::new();
        let mut held = None;
        for task_id in ready {
            match self.dispatch_worker(run_id, &task_id) {
                Ok(true) => dispatched.push(task_id),
                Ok(false) => {}
                Err(err @ OrchestrationError::Full(_)) => {
                    // Best effort: past the hard cap not even this can be written.
                    let _ = self.note_error(run_id, &task_id, &err);
                    held = Some(err);
                    break;
                }
                Err(err) => return Err(err),
            }
        }
        self.leave_queue(run_id);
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

    /// How many tasks of `run` may work at once: what it was started with, so that another
    /// driver keeps to it. A nested run was lowered to its parent's at the start.
    pub(super) fn concurrency(&self, run: &Run) -> u32 {
        run.meta.config.max_concurrent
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
        // Also of an attempt that no longer counts: what it used is used.
        self.keep_report(finished)?;
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(&finished.task_id) else {
            return Ok(None);
        };
        // `done`, a gate answer or a recovery already closed this attempt: how its process
        // ended afterwards says nothing about the task, which may be running again.
        if task.state == TaskState::Cancelled
            || !is_active(&run, &finished.task_id, &finished.dispatch_id)
        {
            return Ok(None);
        }
        if finished.output.usage.is_some_and(|usage| usage.capped) {
            self.stopped_at_cap(finished)?;
            return Ok(None);
        }
        let dispatch = task
            .dispatches
            .iter()
            .find(|dispatch| dispatch.id == finished.dispatch_id);
        if let Some(asked) = dispatch.and_then(|dispatch| dispatch.asked.as_deref()) {
            return self.park(finished, asked).map(|()| None);
        }
        // Ended because this process quits: not a result. The dispatch stays as noted. So
        // does one that failed while Lumen is being stopped, whoever stopped it, and one that
        // exited 0 then without saying how the work went (see below).
        let stopping = quit::closed(self.store.data_dir());
        if finished.ticket.as_ref().is_some_and(Ticket::ended)
            || (stopping && !finished.output.ok())
        {
            return Ok(None);
        }
        let kind = dispatch.map_or(DispatchKind::Worker, |dispatch| dispatch.kind);
        // A limit or a sign-in is neither the work's fault nor a passing fault of the machinery.
        if let Some(limit) = finished.output.blocked
            && !finished.output.ok()
        {
            return self.hold_for_limit(finished, limit.until);
        }
        if kind == DispatchKind::Reviewer {
            return self.handle_review(finished, task.current_spec(), stopping);
        }
        let report = match worker_report(&finished.output, run.meta.config.worker_kind) {
            Ok(report) => report,
            Err(_) if stopping => return Ok(None),
            Err(why) => return self.fail_dispatch(finished, &why),
        };
        let (ok, summary) = report;
        // While stopping, a clean exit of a command proves nothing: only a status the agent
        // wrote counts. `lumen orchestrate done` closed the attempt before this. A provider
        // turn that no quit ended (see above) ran to its end, and writes no status.
        let complete = run.meta.config.worker_kind == AgentKind::Provider
            || stated_report(&finished.output).is_some();
        if stopping && !(ok && complete) {
            return Ok(None);
        }
        // In a folder that is no longer reviewed the mail stays unread and no process starts.
        let may_relaunch = graph::may_start(&run, task, now_secs())
            && self
                .check_trust(Path::new(&run.meta.workspace), &self.task_cwd(&run, task))
                .is_ok();
        // Whatever it answered, the agent had what its prompt held.
        self.mail_was_read(run_id, &task.id, &finished.dispatch_id)?;
        if ok
            && task.state == TaskState::Running
            && may_relaunch
            && task.mail_relaunches < mail::MAX_MAIL_RELAUNCHES
        {
            let task = task.clone();
            if self.has_mail(run_id, &task.id)?
                && self.relaunch_for_mail(finished, &task, &summary)?
            {
                return Ok(None);
            }
        }
        let status = if finished.output.timed_out {
            DispatchStatus::Timeout
        } else if ok {
            DispatchStatus::Exited
        } else {
            DispatchStatus::Failed
        };
        let taken = finished.taken.clone();
        let outcome = self.close_dispatch(finished, status, Some(&summary), |run| {
            results::report(run, &finished.task_id, ok, Some(summary.clone()), taken)
        })?;
        Ok(continuation(run_id, &finished.task_id, outcome))
    }

    /// Start the task again for the mail that arrived while its agent ran. The task stays
    /// running until the mail is handled, and every process is its own dispatch. `false` when
    /// it cannot be: the report is then applied as it is.
    fn relaunch_for_mail(
        &mut self,
        finished: &Finished,
        task: &Task,
        summary: &str,
    ) -> Result<bool, OrchestrationError> {
        let run_id = finished.run_id.as_str();
        let next = fresh_id("d");
        let kind = self.store.load_run(run_id)?.meta.config.worker_kind;
        let in_process = kind == AgentKind::Provider;
        let program = self.worker_agent(task).program;
        let capped = self.takes_cost_cap(kind, &program);
        let Some(ticket) = quit::enter(self.store.data_dir()) else {
            return Ok(false);
        };
        let relaunched = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !is_active(&run, &task.id, &finished.dispatch_id)
                || !graph::relaunch_dispatch(&mut run, &task.id, &next, now_secs())
            {
                return Ok(false);
            }
            graph::finish_dispatch(
                &mut run,
                &finished.dispatch_id,
                DispatchStatus::Exited,
                finished.output.code,
                Some(summary.to_owned()),
                now_secs(),
            );
            graph::set_in_process(&mut run, &task.id, &next, in_process);
            let Share::Reserve(reserved) = self.share(&run, &program, capped)? else {
                return Ok(false);
            };
            graph::set_reserved(&mut run, &task.id, &next, reserved, !capped);
            if let Some(task) = run.task_mut(&task.id) {
                task.mail_relaunches = task.mail_relaunches.saturating_add(1);
            }
            Self::persist_outcome(store, run_id, &mut run, &task.id)?;
            Ok(true)
        })?;
        if relaunched {
            self.step(DispatchStep::Recorded);
            let mail = self.carry_mail(run_id, &task.id, &next)?;
            let run = self.store.load_run(run_id)?;
            let request = self.worker_request(&run, task, next, &mail);
            self.spawn_request(request, ticket)?;
        }
        Ok(relaunched)
    }

    /// The process was ended to wait for an answer: not a result, and not a failure.
    fn park(&self, finished: &Finished, asked: &str) -> Result<(), OrchestrationError> {
        let (run_id, task_id) = (finished.run_id.as_str(), finished.task_id.as_str());
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !is_active(&run, task_id, &finished.dispatch_id) {
                return Ok(());
            }
            let open = run
                .permissions
                .iter()
                .any(|request| request.id == asked && request.status == PermissionStatus::Pending);
            graph::park_task(&mut run, task_id, open, now_secs());
            Self::persist_outcome(store, run_id, &mut run, task_id)
        })
    }

    /// Close the dispatch that reported and apply what it means, all inside the store lock, if
    /// it still is the task's running one.
    fn close_dispatch(
        &self,
        finished: &Finished,
        status: DispatchStatus,
        summary: Option<&str>,
        apply: impl FnOnce(&mut Run) -> Outcome,
    ) -> Result<Outcome, OrchestrationError> {
        let run_id = finished.run_id.as_str();
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !is_active(&run, &finished.task_id, &finished.dispatch_id) {
                return Ok(Outcome::Idle);
            }
            graph::finish_dispatch(
                &mut run,
                &finished.dispatch_id,
                status,
                finished.output.code,
                summary.map(str::to_owned),
                now_secs(),
            );
            let outcome = apply(&mut run);
            Self::persist_outcome(store, run_id, &mut run, &finished.task_id)?;
            Ok(outcome)
        })
    }

    /// Every task of the agent program waits for the limit's time, or for a person.
    fn hold_for_limit(
        &self,
        finished: &Finished,
        until: Option<u64>,
    ) -> Result<Option<Continuation>, OrchestrationError> {
        let why = finished.output.stderr.trim().to_owned();
        self.close_dispatch(finished, DispatchStatus::Failed, Some(&why), |run| {
            let failure = Failure::Blocked {
                until,
                program_wide: true,
            };
            graph::fail_task(run, &finished.task_id, &failure, &why, now_secs());
            Outcome::Idle
        })?;
        Ok(None)
    }

    /// An agent that gave no answer: infrastructure, so the step is tried again later.
    fn fail_dispatch(
        &self,
        finished: &Finished,
        why: &str,
    ) -> Result<Option<Continuation>, OrchestrationError> {
        self.close_dispatch(finished, DispatchStatus::Failed, Some(why), |run| {
            graph::fail_task(
                run,
                &finished.task_id,
                &Failure::Infrastructure,
                why,
                now_secs(),
            );
            Outcome::Idle
        })?;
        Ok(None)
    }

    /// What a reviewer, or the verification session of a spec gate, decided. A verification
    /// session has to approve every criterion it was asked about by number. While Lumen is
    /// being stopped (`stopping`), only an approval counts: the review is asked again.
    fn handle_review(
        &mut self,
        finished: &Finished,
        spec: Option<&AcceptanceSpec>,
        stopping: bool,
    ) -> Result<Option<Continuation>, OrchestrationError> {
        let (run_id, task_id) = (finished.run_id.as_str(), finished.task_id.as_str());
        let Some(spec) = spec else {
            let (approved, summary) = parse_reviewer_result(&finished.output);
            if stopping && approved != Some(true) {
                return Ok(None);
            }
            let Some(approved) = approved else {
                return self.fail_dispatch(finished, &summary);
            };
            let status = if approved {
                DispatchStatus::Done
            } else {
                DispatchStatus::Failed
            };
            let outcome = self.close_dispatch(finished, status, Some(&summary), |run| {
                let summary = Some(summary.clone());
                graph::complete_gate(run, task_id, approved, summary, now_secs())
            })?;
            return Ok(continuation(run_id, task_id, outcome));
        };
        let results = parse_verification(&finished.output, &spec.unbound());
        let approved = results
            .as_ref()
            .is_some_and(|results| results.iter().all(|result| result.passed));
        if stopping && !approved {
            return Ok(None);
        }
        let Some(results) = results else {
            return self.fail_dispatch(finished, "the verification session gave no judgement");
        };
        let status = if approved {
            DispatchStatus::Done
        } else {
            DispatchStatus::Failed
        };
        let outcome = self.close_dispatch(finished, status, None, |run| {
            let Some(task) = run.task_mut(task_id) else {
                return Outcome::Idle;
            };
            merge_judgements(task, &results);
            let report = criteria_report(spec, &task.criteria);
            let outcome = graph::complete_gate(run, task_id, approved, Some(report), now_secs());
            name_failed_criteria(run, task_id);
            outcome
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

    /// Start what `next` owes: the commands of a gate, or its reviewer.
    pub(super) fn continue_outcome(
        &mut self,
        next: &Continuation,
    ) -> Result<(), OrchestrationError> {
        let Outcome::Gate { index, gate } = &next.outcome else {
            return Ok(());
        };
        match gate {
            GateSpec::Tests { .. } => self.start_gate(&next.run_id, &next.task_id, *index),
            GateSpec::Spec(spec) => {
                let state = self.store.inspect_run(&next.run_id, |run| {
                    run.task(&next.task_id).map(|task| task.state)
                })?;
                match state {
                    Some(TaskState::Verifying) => {
                        self.start_gate(&next.run_id, &next.task_id, *index)
                    }
                    Some(TaskState::Review) if spec.verify == SpecVerifier::Session => {
                        self.launch_reviewer(&next.run_id, &next.task_id, *index)
                    }
                    _ => Ok(()),
                }
            }
            GateSpec::Review { .. } => self.launch_reviewer(&next.run_id, &next.task_id, *index),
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
        if !graph::may_start(&run, &task, now_secs()) {
            return Ok(false);
        }
        // Nothing of the task starts while a command of an agent's plan is unseen.
        if self.hold_for_commands(run_id, &task)? {
            return Ok(false);
        }
        // One live process per task: an earlier one has to be gone first.
        if self.live_task(run_id, task_id) || !self.clear_to_start(run_id, &task)? {
            return Ok(false);
        }
        let Some(made) = self.worktree_for(&run, &task) else {
            self.wait_for_worktree(run_id, task_id)?;
            return Ok(false);
        };
        let results::Start {
            dir: worktree,
            branch,
            commit: start,
            conflicts,
        } = match made {
            Ok(made) => made,
            Err(problem) => {
                let (failure, err, conflicted) = match problem {
                    results::StartProblem::Conflict { why, files } => (
                        Failure::Blocked {
                            until: None,
                            program_wide: false,
                        },
                        why,
                        files,
                    ),
                    results::StartProblem::Other(why) => (Failure::Infrastructure, why, Vec::new()),
                };
                self.store.with_lock(|store| {
                    let mut run = store.load_run(run_id)?;
                    if run
                        .task(task_id)
                        .is_none_or(|task| task.state != TaskState::Ready)
                    {
                        return Ok(());
                    }
                    let now = now_secs();
                    if let Some(task) = run.task_mut(task_id) {
                        task.conflicts = conflicted;
                    }
                    graph::fail_task(&mut run, task_id, &failure, &err, now);
                    Self::persist_outcome(store, run_id, &mut run, task_id)
                })?;
                return Ok(false);
            }
        };
        // The folder the agent starts in, which may hold what another agent left there.
        if self
            .check_trust(Path::new(&run.meta.workspace), &worktree)
            .is_err()
        {
            // Where it would have run is kept: the review is of that folder.
            self.hold_back(run_id, task_id, HOLD_UNTRUSTED, |task| {
                task.worktree = worktree.to_string_lossy().into_owned();
                task.branch.clone_from(&branch);
            })?;
            return Ok(false);
        }
        if !self.claim_folder(&run, task_id, &worktree)? {
            self.wait_for_folder(run_id, task_id)?;
            return Ok(false);
        }
        let Some(slot) = self.claim_slot(&run, false)? else {
            self.wait_for_slot(run_id, task_id)?;
            self.keep_folders(&run);
            return Ok(false);
        };
        let Some(ticket) = quit::enter(self.store.data_dir()) else {
            return Ok(false);
        };
        let dispatch_id = fresh_id("d");
        let launch = WorkerLaunch {
            dispatch_id: &dispatch_id,
            agent: self.worker_agent(&task).program,
            worktree: &worktree,
            branch: &branch,
            start,
            conflicts,
        };
        match self.record_worker(run_id, task_id, launch)? {
            Recorded::Yes => {}
            refused => {
                if refused == Recorded::OverBudget {
                    self.wait_for_budget(run_id, task_id)?;
                }
                self.keep_folders(&self.store.load_run(run_id)?);
                return Ok(false);
            }
        }
        self.step(DispatchStep::Recorded);
        let mail = self.carry_mail(run_id, task_id, &dispatch_id)?;
        // Reload: the dispatch above recorded the worktree the prompt names.
        let run = self.store.load_run(run_id)?;
        let Some(task) = run.task(task_id) else {
            return Ok(false);
        };
        let mut request = self.worker_request(&run, task, dispatch_id, &mail);
        request.slot = Some(slot);
        self.spawn_request(request, ticket)?;
        Ok(true)
    }

    /// Record the dispatch of a worker, if the task still may start and the budget allows.
    fn record_worker(
        &self,
        run_id: &str,
        task_id: &str,
        launch: WorkerLaunch<'_>,
    ) -> Result<Recorded, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let kind = run.meta.config.worker_kind;
            let in_process = kind == AgentKind::Provider;
            if run.cancelled
                || graph::free_slots(&run, self.concurrency(&run)) == 0
                || run.task(task_id).is_none_or(|task| {
                    task.state != TaskState::Ready || !graph::may_start(&run, task, now_secs())
                })
            {
                return Ok(Recorded::No);
            }
            let capped = self.takes_cost_cap(kind, &launch.agent);
            let Share::Reserve(reserved) = self.share(&run, &launch.agent, capped)? else {
                return Ok(Recorded::OverBudget);
            };
            let started = graph::start_dispatch(
                &mut run,
                task_id,
                DispatchKind::Worker,
                &launch.worktree.to_string_lossy(),
                launch.branch,
                &launch.agent,
                launch.dispatch_id,
                now_secs(),
            );
            graph::set_in_process(&mut run, task_id, launch.dispatch_id, in_process);
            graph::set_reserved(&mut run, task_id, launch.dispatch_id, reserved, !capped);
            if let Some(task) = run.task_mut(task_id) {
                task.start_commit = launch.start;
                task.conflicts = launch.conflicts;
                // The last attempt's result says nothing about this one.
                task.result = None;
                task.error = None;
                store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
            }
            Ok(if started.is_some() {
                Recorded::Yes
            } else {
                Recorded::No
            })
        })
    }
}

/// What a worker dispatch is recorded with.
struct WorkerLaunch<'a> {
    dispatch_id: &'a str,
    agent: String,
    worktree: &'a Path,
    branch: &'a str,
    start: Option<String>,
    conflicts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recorded {
    Yes,
    No,
    OverBudget,
}

/// Whether the dispatch is the task's running one.
fn is_active(run: &Run, task_id: &str, dispatch_id: &str) -> bool {
    run.task(task_id).is_some_and(|task| {
        task.dispatches.iter().any(|dispatch| {
            dispatch.id == dispatch_id && dispatch.status == DispatchStatus::Running
        })
    })
}
