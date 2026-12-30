//! Completion reports and persistence of a run.

use super::*;

impl Orchestrator {
    /// Refresh ready/terminal states and persist every changed task.
    pub(super) fn refresh_and_persist(&self, run_id: &str) -> Result<Run, OrchestrationError> {
        let run = self.persist_derived(run_id)?;
        // A task that just ended lets its folder go at once, whoever drives the next step.
        self.keep_folders(&run);
        Ok(run)
    }

    fn persist_derived(&self, run_id: &str) -> Result<Run, OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run.read_only {
                return Ok(run);
            }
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
        self.record_done_from(run_id, task_id, None, ok, summary)
    }

    /// [`Orchestrator::record_done`] for a report that names the dispatch it comes from: it
    /// counts only while that dispatch is the task's running one.
    pub fn record_done_from(
        &mut self,
        run_id: &str,
        task_id: &str,
        dispatch_id: Option<&str>,
        ok: bool,
        summary: Option<&str>,
    ) -> Result<(Run, Option<Continuation>), OrchestrationError> {
        let stale = |run: &Run| {
            dispatch_id.is_some_and(|id| {
                !run.task(task_id).is_some_and(|task| {
                    task.dispatches.iter().any(|dispatch| {
                        dispatch.id == id && dispatch.status == DispatchStatus::Running
                    })
                })
            })
        };
        let refused = || {
            OrchestrationError::Invalid(format!(
                "the report names a dispatch of task '{task_id}' that is no longer active"
            ))
        };
        if stale(&self.store.load_run(run_id)?) {
            return Err(refused());
        }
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
        let taken = if ok {
            results::take_result(&self.store, run_id, task_id)?
        } else {
            results::Taken::Nothing
        };
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if stale(&run) {
                return Err(refused());
            }
            let outcome = results::report(&mut run, task_id, ok, summary.map(str::to_owned), taken);
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok(outcome)
        })?;
        self.recorded(run_id, task_id, outcome)
    }

    pub(super) fn recorded(
        &self,
        run_id: &str,
        task_id: &str,
        outcome: Outcome,
    ) -> Result<(Run, Option<Continuation>), OrchestrationError> {
        let run = self.refresh_and_persist(run_id)?;
        Ok((run, continuation(run_id, task_id, outcome)))
    }
}
