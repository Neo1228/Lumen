//! What the thread waiting for an agent looks at: a cancellation, a closed dispatch, and a
//! permission it waits on.

use std::time::Instant;

use super::*;
use crate::agent::Watch;

impl Orchestrator {
    /// Stop on a cancellation, or once the agent has had its grace to leave after its dispatch
    /// was closed. While it waits on a permission its time does not run, and after
    /// `ask_wait_secs` it is ended so that its slot frees; the request stays open.
    pub(super) fn watch(&self, request: &SpawnRequest) -> impl FnMut() -> Watch + Send + 'static {
        let store = Store::new(self.store.data_dir());
        let (run_id, task_id) = (request.run_id.clone(), request.task_id.clone());
        let dispatch_id = request.dispatch_id.clone();
        let grace = self.done_grace;
        let ask_wait = self.config.ask_wait_secs;
        let mut closed_at: Option<Instant> = None;
        move || {
            if store.cancel_requested(&run_id, &task_id)
                || store.dispatch_cancelled(&run_id, &dispatch_id)
            {
                return Watch::Stop;
            }
            let looked = store.inspect_run(&run_id, |run| {
                let closed = run.task(&task_id).is_some_and(|task| {
                    task.dispatches.iter().any(|dispatch| {
                        dispatch.id == dispatch_id && dispatch.status != DispatchStatus::Running
                    })
                });
                let pending: Vec<(String, u64)> = run
                    .permissions
                    .iter()
                    .filter(|asked| {
                        asked.task_id == task_id && asked.status == PermissionStatus::Pending
                    })
                    .map(|asked| (asked.id.clone(), asked.created_at))
                    .collect();
                (closed, pending)
            });
            let Ok((closed, pending)) = looked else {
                return Watch::Go;
            };
            if closed && closed_at.get_or_insert_with(Instant::now).elapsed() >= grace {
                return Watch::Stop;
            }
            let Some((asked, since)) = pending
                .into_iter()
                .find(|(id, _)| store.is_waited(&run_id, id))
            else {
                return Watch::Go;
            };
            let waited = now_secs().saturating_sub(since);
            if closed || ask_wait == 0 || waited < ask_wait {
                return Watch::Waiting;
            }
            if park(&store, &run_id, &task_id, &dispatch_id, &asked).is_ok() {
                Watch::Stop
            } else {
                Watch::Waiting
            }
        }
    }
}

/// Note what the dispatch is ended to wait for, before it is ended.
fn park(
    store: &Store,
    run_id: &str,
    task_id: &str,
    dispatch_id: &str,
    asked: &str,
) -> Result<(), OrchestrationError> {
    store.with_lock(|store| {
        let mut run = store.load_run(run_id)?;
        let task = run.task_mut(task_id).ok_or_else(|| unknown_task(task_id))?;
        let dispatch = task
            .dispatches
            .iter_mut()
            .find(|dispatch| dispatch.id == dispatch_id)
            .ok_or_else(|| OrchestrationError::Corrupt("dispatch missing".to_owned()))?;
        dispatch.asked = Some(asked.to_owned());
        store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })?;
        // Without its mark the request is not taken for one a dead process left.
        store.forget_waiter(run_id, asked);
        Ok(())
    })
}

/// What the task's last ended process asked, and the answer, for the prompt of the next one.
pub(super) fn answered(run: &Run, task: &Task) -> String {
    let Some(asked) = task
        .dispatches
        .iter()
        .rev()
        .find_map(|dispatch| dispatch.asked.as_deref())
    else {
        return String::new();
    };
    let Some(request) = run
        .permissions
        .iter()
        .find(|request| request.id == asked && request.status != PermissionStatus::Pending)
    else {
        return String::new();
    };
    format!(
        "\nYou asked permission to: {}\nThe answer is: {}. {}\nYour earlier work is in your folder.\n",
        request.action,
        request.status.label(),
        request.decision_reason
    )
}
