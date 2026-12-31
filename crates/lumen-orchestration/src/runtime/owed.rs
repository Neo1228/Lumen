//! What a run owes, read from its stored state: lost processes, holds that can lift, gates and
//! reviewers.

use lumen_common::proc::{GroupState, group_state, machine_id};

use super::commands::HOLD_COMMANDS;
use super::*;

/// The folder a process would start in has an open review.
pub(super) const HOLD_UNTRUSTED: &str =
    "needs you: the folder has not been reviewed; review it in Lumen's folder trust screen";
/// An earlier process of the task may run, and cannot be told apart from another one.
pub(super) const HOLD_PROCESS: &str =
    "needs you: an earlier process of this task may still run; end it, then resume";
/// A gate command lost its driver, and may have done part of its work.
const HOLD_GATE: &str =
    "needs you: a gate command was cut off; resume to run it again, or reject the gate";
/// A dispatch whose process was never recorded.
const UNRECORDED: &str = "an agent may still run: resume to confirm that it does not";

/// What became of the process of a dispatch this engine did not start.
enum Fate {
    Gone,
    Running,
    /// Only a person can tell.
    Unsure,
}

fn fate(dispatch: &Dispatch) -> Fate {
    if dispatch.host != machine_id() {
        return Fate::Unsure;
    }
    // It ran inside the driver that had the lock, which is over.
    if dispatch.in_process {
        return Fate::Gone;
    }
    let Some(pid) = dispatch.pid else {
        return Fate::Unsure;
    };
    match group_state(pid, dispatch.pid_started.as_ref()) {
        GroupState::Gone => Fate::Gone,
        GroupState::Running | GroupState::Unknown => Fate::Running,
    }
}

/// Whether the request the task's last ended process waits on is still open.
fn unanswered(run: &Run, task: &Task) -> bool {
    let asked = task
        .dispatches
        .iter()
        .rev()
        .find_map(|dispatch| dispatch.asked.as_deref());
    run.permissions.iter().any(|request| {
        Some(request.id.as_str()) == asked && request.status == PermissionStatus::Pending
    })
}

impl Orchestrator {
    /// Hold a task until a person or the condition itself lifts it.
    pub(super) fn hold_back(
        &self,
        run_id: &str,
        task_id: &str,
        reason: &str,
        also: impl FnOnce(&mut Task),
    ) -> Result<(), OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if !graph::hold_task(&mut run, task_id, reason) {
                return Ok(());
            }
            let Some(task) = run.task_mut(task_id) else {
                return Ok(());
            };
            also(task);
            store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    /// Deal with what earlier drivers lost and lift the holds whose cause is gone. Only the
    /// driver calls this, and nothing it starts itself is touched.
    pub(super) fn settle_lost(&mut self, run_id: &str) -> Result<(), OrchestrationError> {
        let run = self.store.load_run(run_id)?;
        if run.read_only {
            return Ok(());
        }
        for task in &run.tasks {
            if task.state.is_terminal()
                || self.live_task(run_id, &task.id)
                || self.queued(run_id, &task.id)
            {
                continue;
            }
            let lifted = match task.blocked.as_ref().map(|blocked| blocked.reason.as_str()) {
                Some(HOLD_UNTRUSTED) => self
                    .check_trust(Path::new(&run.meta.workspace), &self.task_cwd(&run, task))
                    .is_ok(),
                Some(HOLD_PROCESS) => !Self::still_runs(task, |_| true),
                Some(why) if why.starts_with(HOLD_COMMANDS) => {
                    task.unapproved_commands(&run.meta.config).is_empty()
                }
                Some(graph::WAITING_FOR_ANSWER) => !unanswered(&run, task),
                _ => false,
            };
            if lifted {
                self.update_task(run_id, &task.id, |task| task.blocked = None)?;
            }
            if let Some(dispatch) = task.active_dispatch() {
                match fate(dispatch) {
                    Fate::Gone => self.interrupt(run_id, &task.id, &dispatch.id)?,
                    // It may still report through `done`.
                    Fate::Running => {}
                    Fate::Unsure => self.update_task(run_id, &task.id, |task| {
                        task.error = Some(UNRECORDED.to_owned());
                    })?,
                }
            } else if task.gate_run.is_some() && !Self::still_runs(task, |_| false) {
                if task.state == TaskState::Verifying {
                    self.hold_back(run_id, &task.id, HOLD_GATE, |task| task.gate_run = None)?;
                } else {
                    // The gate was decided meanwhile: nothing is left to ask.
                    self.update_task(run_id, &task.id, |task| task.gate_run = None)?;
                }
            }
        }
        Ok(())
    }

    fn update_task(
        &self,
        run_id: &str,
        task_id: &str,
        change: impl FnOnce(&mut Task),
    ) -> Result<(), OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            let Some(task) = run.task_mut(task_id) else {
                return Ok(());
            };
            let before = task.clone();
            change(task);
            if *task == before {
                return Ok(());
            }
            store.append_event(run_id, &Event::TaskUpdated { task: task.clone() })
        })
    }

    fn interrupt(
        &self,
        run_id: &str,
        task_id: &str,
        dispatch_id: &str,
    ) -> Result<(), OrchestrationError> {
        self.store.with_lock(|store| {
            let mut run = store.load_run(run_id)?;
            if run
                .task(task_id)
                .and_then(Task::active_dispatch)
                .is_none_or(|dispatch| dispatch.id != dispatch_id)
            {
                return Ok(());
            }
            // Ended to wait for an answer, by a driver that did not see it leave.
            let task = run.task(task_id);
            if task
                .and_then(Task::active_dispatch)
                .is_some_and(|dispatch| dispatch.asked.is_some())
            {
                let open = task.is_some_and(|task| unanswered(&run, task));
                graph::park_task(&mut run, task_id, open, now_secs());
            } else {
                graph::interrupt_task(&mut run, task_id, now_secs());
            }
            Self::persist_outcome(store, run_id, &mut run, task_id)
        })
    }

    fn queued(&self, run_id: &str, task_id: &str) -> bool {
        self.backlog.iter().any(|owed| match owed {
            Owed::Finished(finished) => finished.run_id == run_id && finished.task_id == task_id,
            Owed::GateDone(done) => done.run_id == run_id && done.task_id == task_id,
            Owed::Gate(next) => next.run_id == run_id && next.task_id == task_id,
        })
    }

    /// Queue the gates and reviewers the stored state says are owed and nothing works on.
    pub(super) fn queue_owed(&mut self, run_id: &str) -> Result<(), OrchestrationError> {
        if !self.locks.contains_key(run_id) || quit::closed(self.store.data_dir()) {
            return Ok(());
        }
        let run = self.store.load_run(run_id)?;
        if run.read_only {
            return Ok(());
        }
        let now = now_secs();
        for task in &run.tasks {
            // A gate that was cut off is not run again by itself.
            if self.queued(run_id, &task.id)
                || task.gate_run.is_some()
                || self.live_task(run_id, &task.id)
                || !graph::may_start(&run, task, now)
            {
                continue;
            }
            let Some(gate) = task.gates.get(task.gate_index as usize) else {
                continue;
            };
            let owed = match (task.state, gate) {
                (TaskState::Verifying, GateSpec::Tests { .. } | GateSpec::Spec(_)) => true,
                (TaskState::Review, GateSpec::Review { .. }) => task.active_dispatch().is_none(),
                (TaskState::Review, GateSpec::Spec(spec)) => {
                    spec.verify == SpecVerifier::Session && task.active_dispatch().is_none()
                }
                _ => false,
            };
            // What the last step left running has to be gone first.
            if !owed || Self::still_runs(task, |_| true) {
                continue;
            }
            self.backlog.push_back(Owed::Gate(Continuation {
                run_id: run_id.to_owned(),
                task_id: task.id.clone(),
                outcome: Outcome::Gate {
                    index: task.gate_index as usize,
                    gate: gate.clone(),
                },
            }));
        }
        Ok(())
    }
}
