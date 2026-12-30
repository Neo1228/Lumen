//! Messages, completion reports and persistence of a run.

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
    pub(super) fn take_mail(
        &mut self,
        run_id: &str,
        task_id: &str,
    ) -> Result<String, OrchestrationError> {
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
            self.take_result(run_id, task_id)?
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
