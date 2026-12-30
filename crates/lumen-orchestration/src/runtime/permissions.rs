//! Permission requests and gates.

use super::*;

impl Orchestrator {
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
        self.file_permission(run_id, task_id, action, reason, false)
            .map(|(request, _)| request)
    }

    /// [`Self::request_permission`] for an asker that now blocks until it is answered. Keep the
    /// [`PermissionWaiter`] while waiting: should the process die, the request is no longer
    /// listed and can no longer be allowed.
    pub fn request_permission_and_wait(
        &mut self,
        run_id: &str,
        task_id: &str,
        action: &str,
        reason: &str,
    ) -> Result<(PermissionRequest, PermissionWaiter), OrchestrationError> {
        let (request, waiter) = self.file_permission(run_id, task_id, action, reason, true)?;
        let waiter = waiter.ok_or_else(|| {
            OrchestrationError::Invalid("cannot mark the request as waited for".to_owned())
        })?;
        Ok((request, waiter))
    }

    pub(super) fn file_permission(
        &mut self,
        run_id: &str,
        task_id: &str,
        action: &str,
        reason: &str,
        waits: bool,
    ) -> Result<(PermissionRequest, Option<PermissionWaiter>), OrchestrationError> {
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
            // The process that follows a parked one asks again: the decision is for exactly
            // that request, and only for that process.
            let answered = run.task(task_id).and_then(|task| {
                let previous = task.dispatches.len().checked_sub(2)?;
                let asked = task.dispatches.get(previous)?.asked.as_deref()?;
                run.permissions.iter().find(|request| {
                    request.id == asked
                        && request.action == action
                        && request.status != PermissionStatus::Pending
                })
            });
            if let Some(request) = answered {
                let waiter = if waits {
                    Some(store.hold_permission_waiter(run_id, &request.id)?)
                } else {
                    None
                };
                return Ok((request.clone(), waiter));
            }
            let waiting = run.permissions.iter().filter(|request| {
                request.status == PermissionStatus::Pending
                    && !store.is_abandoned(run_id, &request.id)
            });
            let refusal = if action.len() > MAX_ACTION_BYTES {
                Some(format!(
                    "the request is too long to show in full ({} bytes, at most \
                     {MAX_ACTION_BYTES}); split it into shorter steps",
                    action.len()
                ))
            } else if waiting.count() >= MAX_PENDING_PERMISSIONS {
                Some(format!(
                    "{MAX_PENDING_PERMISSIONS} permission requests of this run are already \
                     waiting for an answer"
                ))
            } else {
                None
            };
            if let Some(why) = refusal {
                // Otherwise only the worker learns of it, as a plain denial.
                let message = Message {
                    id: run.next_message_id(),
                    run_id: run_id.to_owned(),
                    from: task_id.to_owned(),
                    to: "coordinator".to_owned(),
                    kind: MessageKind::Note,
                    subject: truncate(&format!("permission refused: {action}"), 200),
                    body: why.clone(),
                    task_id: Some(task_id.to_owned()),
                    created_at: now_secs(),
                    read: false,
                    delivered: true,
                    held: false,
                };
                store.append_event(run_id, &Event::MessageAdded { message })?;
                return Err(why.into());
            }
            // Numbers are never used twice, also after answered requests were compacted away.
            let last = run
                .permissions
                .iter()
                .filter_map(|known| known.id.strip_prefix('p')?.parse::<u64>().ok())
                .max()
                .unwrap_or(0);
            let request = PermissionRequest {
                id: format!("p{}", last + 1),
                run_id: run_id.to_owned(),
                task_id: task_id.to_owned(),
                action: action.to_owned(),
                reason: truncate(reason.trim(), 1_000),
                status: PermissionStatus::Pending,
                decided_by: None,
                decision_reason: String::new(),
                created_at: now_secs(),
                decided_at: None,
            };
            // Marked before the request can be seen, so it never looks abandoned.
            let waiter = if waits {
                Some(store.hold_permission_waiter(run_id, &request.id)?)
            } else {
                None
            };
            store.append_event(
                run_id,
                &Event::PermissionRequested {
                    request: request.clone(),
                },
            )?;
            if coordinator_approvals {
                let subject = format!("permission {}: {}", request.id, request.action);
                let mut body = request.reason.clone();
                if subject.chars().count() > 200 {
                    body.push_str(
                        "\n(The action above is cut: read the whole of it with \
                         orchestrate_permissions before answering.)",
                    );
                }
                let message = Message {
                    id: run.next_message_id(),
                    run_id: run_id.to_owned(),
                    from: task_id.to_owned(),
                    to: "coordinator".to_owned(),
                    kind: MessageKind::Question,
                    subject: truncate(&subject, 200),
                    body,
                    task_id: Some(task_id.to_owned()),
                    created_at: now_secs(),
                    read: false,
                    delivered: true,
                    held: false,
                };
                store.append_event(run_id, &Event::MessageAdded { message })?;
            }
            Ok((request, waiter))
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
            // A yes for work that was stopped would let a call run after the cancel.
            if allow
                && (run.cancelled
                    || run.task(&request.task_id).is_some_and(|task| {
                        matches!(task.state, TaskState::Cancelled | TaskState::Failed)
                    }))
            {
                return Err(format!(
                    "permission request '{id}' belongs to a task that was stopped"
                )
                .into());
            }
            // A yes nobody will receive must not be reported as applied.
            if allow
                && request.status == PermissionStatus::Pending
                && store.is_abandoned(run_id, id)
            {
                let why = "denied: the process that asked has stopped";
                store.append_event(
                    run_id,
                    &Event::PermissionDecided {
                        id: id.to_owned(),
                        allowed: false,
                        by: Decider::Timeout,
                        reason: why.to_owned(),
                        at: now_secs(),
                    },
                )?;
                return Err(format!(
                    "permission request '{id}' is no longer waiting: the process that asked has \
                     stopped"
                )
                .into());
            }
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

    /// Resolve a review gate, or the criteria of a spec gate that wait for approval, manually
    /// (`--approve` / `--reject`).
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
        let mut judged: Option<(AcceptanceSpec, Vec<CriterionResult>)> = None;
        let outcome = self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id) else {
                return Err(unknown_task(task_id));
            };
            if task.state == TaskState::Passed
                && let Some(result) = task.result.as_mut()
                && result.holds().is_some()
            {
                if !approved {
                    return Err(OrchestrationError::Invalid(format!(
                        "the result of task '{task_id}' is kept: cancel the tasks that depend \
                         on it to refuse it"
                    )));
                }
                result.accepted = true;
                store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
                return Ok(Outcome::Idle);
            }
            if !matches!(task.state, TaskState::Review | TaskState::Verifying) {
                return Err(OrchestrationError::Invalid(format!(
                    "task '{task_id}' is not waiting on a gate ({})",
                    task.state.label()
                )));
            }
            let mut report = note.map(str::to_owned);
            // An approval never stands in for a check: those must have passed first.
            if let Some(spec) = task.current_spec().cloned() {
                let checked = spec.numbered().all(|(number, criterion)| {
                    criterion.check.is_empty()
                        || task.judgement(number).is_some_and(|result| result.passed)
                });
                if task.state != TaskState::Review || !checked {
                    return Err(OrchestrationError::Invalid(format!(
                        "the checks of task '{task_id}' have not all passed yet"
                    )));
                }
                let results: Vec<CriterionResult> = spec
                    .unbound()
                    .into_iter()
                    .map(|number| CriterionResult {
                        number,
                        passed: approved,
                        by: CriterionJudge::Person,
                        detail: truncate(note.unwrap_or_default(), 1_000),
                        at: now_secs(),
                    })
                    .collect();
                merge_judgements(task, &results);
                report = Some(criteria_report(&spec, &task.criteria));
                judged = Some((spec, results));
            }
            if task.state == TaskState::Review {
                graph::close_active_dispatch(&mut run, task_id, DispatchStatus::Done, now_secs());
            }
            let outcome = graph::complete_gate(&mut run, task_id, approved, report, now_secs());
            if judged.is_some() {
                name_failed_criteria(&mut run, task_id);
            }
            Self::persist_outcome(store, run_id, &mut run, task_id)?;
            Ok(outcome)
        })?;
        if let Some((spec, results)) = judged {
            self.record_criteria(run_id, task_id, &spec, &results);
        }
        self.recorded(run_id, task_id, outcome)
    }
}
