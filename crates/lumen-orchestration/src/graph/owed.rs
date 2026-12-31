//! What may start, and what a failure or a lost process does to a task.

use super::{DispatchStatus, fail_attempt};
use crate::model::{Blocked, Failure, Run, Task, TaskState, clip};

/// Infrastructure failures in a row after which a task waits for a person.
pub const MAX_INFRA_FAILURES: u32 = 8;
/// Lost processes after which a task fails.
pub const MAX_INTERRUPTIONS: u32 = 3;
const FIRST_DELAY_SECS: u64 = 5;
/// The longest wait between two tries. A time further ahead than this counts as passed, so a
/// clock set back does not hold a task.
pub const MAX_DELAY_SECS: u64 = 300;
/// How much of a failure the next attempt is told.
pub const FEEDBACK_HEAD_CHARS: usize = 2_000;
pub const FEEDBACK_TAIL_CHARS: usize = 6_000;

/// Why a task waits whose process was ended while a permission was unanswered.
pub const WAITING_FOR_ANSWER: &str = "needs you: waiting for the answer to a permission request";

/// The wait before try `failures + 1`: 5 s, doubling to 5 minutes.
#[must_use]
pub fn retry_delay_secs(failures: u32) -> u64 {
    let doubled = FIRST_DELAY_SECS.saturating_mul(1 << failures.saturating_sub(1).min(16));
    doubled.min(MAX_DELAY_SECS)
}

/// Whether a block has lifted by itself: its time came.
fn lifted(blocked: &Blocked, now: u64) -> bool {
    blocked.until.is_some_and(|until| until <= now)
}

/// Whether the task waits: blocked, or between two tries.
#[must_use]
pub fn waits(task: &Task, now: u64) -> bool {
    let blocked = task
        .blocked
        .as_ref()
        .is_some_and(|blocked| !lifted(blocked, now));
    let delayed = task
        .not_before
        .is_some_and(|at| at > now && at <= now.saturating_add(MAX_DELAY_SECS));
    blocked || delayed
}

/// The one rule for starting a process for `task`, a worker's or a reviewer's. Slots are
/// counted apart.
#[must_use]
pub fn may_start(run: &Run, task: &Task, now: u64) -> bool {
    // A block on a whole agent program holds every task that would run it.
    let program_held = run.tasks.iter().any(|other| {
        other.agent == task.agent
            && other
                .blocked
                .as_ref()
                .is_some_and(|blocked| blocked.program_wide && !lifted(blocked, now))
    });
    !run.cancelled && !waits(task, now) && !program_held
}

/// A worker attempt that did not count goes back to wait for another one.
fn refund_worker(task: &mut Task) {
    if task.state == TaskState::Running {
        task.attempts = task.attempts.saturating_sub(1);
        task.state = TaskState::Ready;
        task.gate_index = 0;
    }
}

fn close_active(task: &mut Task, status: DispatchStatus, now: u64) {
    if let Some(dispatch) = task.active_dispatch_mut() {
        dispatch.status = status;
        dispatch.finished_at = Some(now);
    }
}

/// Apply a failure of the given class to an unfinished task. Only a failure of the work costs a
/// worker attempt. The others keep what is done: a gate or reviewer is tried again alone.
pub fn fail_task(run: &mut Run, task_id: &str, failure: &Failure, reason: &str, now: u64) {
    let Some(task) = run.task_mut(task_id) else {
        return;
    };
    if task.state.is_terminal() {
        return;
    }
    close_active(task, DispatchStatus::Failed, now);
    task.error = Some(crate::model::truncate(reason.trim(), 400));
    match failure {
        Failure::Work => {
            task.feedback = Some(clip(reason, FEEDBACK_HEAD_CHARS, FEEDBACK_TAIL_CHARS));
            task.infra_failures = 0;
            let _ = fail_attempt(task);
        }
        Failure::Infrastructure => {
            refund_worker(task);
            task.infra_failures = task.infra_failures.saturating_add(1);
            if task.infra_failures >= MAX_INFRA_FAILURES {
                task.blocked = Some(Blocked {
                    reason: format!(
                        "needs you: {MAX_INFRA_FAILURES} infrastructure failures in a row, last: {}",
                        crate::model::truncate(reason.trim(), 300)
                    ),
                    until: None,
                    program_wide: false,
                });
                task.not_before = None;
            } else {
                task.not_before = Some(now.saturating_add(retry_delay_secs(task.infra_failures)));
            }
        }
        Failure::Blocked {
            until,
            program_wide,
        } => {
            refund_worker(task);
            task.blocked = Some(Blocked {
                reason: crate::model::truncate(reason.trim(), 400),
                until: *until,
                program_wide: *program_wide,
            });
        }
    }
}

/// Hold a task until a person, or the condition itself, lifts it. Nothing is counted.
pub fn hold_task(run: &mut Run, task_id: &str, reason: &str) -> bool {
    let Some(task) = run.task_mut(task_id) else {
        return false;
    };
    if task.state.is_terminal()
        || task
            .blocked
            .as_ref()
            .is_some_and(|blocked| blocked.reason == reason)
    {
        return false;
    }
    task.blocked = Some(Blocked {
        reason: reason.to_owned(),
        until: None,
        program_wide: false,
    });
    true
}

/// The process of the task's running dispatch is gone without a result. A worker goes back to
/// wait and keeps its attempt; a review is asked again. The third time the task fails.
pub fn interrupt_task(run: &mut Run, task_id: &str, now: u64) {
    let Some(task) = run.task_mut(task_id) else {
        return;
    };
    // A driver that quit cleanly lost nothing by accident.
    let clean = task.active_dispatch().is_some_and(|dispatch| dispatch.quit);
    close_active(task, DispatchStatus::Interrupted, now);
    if !clean {
        task.interruptions = task.interruptions.saturating_add(1);
    }
    refund_worker(task);
    if task.interruptions >= MAX_INTERRUPTIONS {
        task.state = TaskState::Failed;
        task.error = Some(format!(
            "interrupted {MAX_INTERRUPTIONS} times: the process ended without a result"
        ));
    } else {
        task.error = Some("interrupted: the process ended without a result".to_owned());
    }
}

/// The process was ended to wait for an answer: nothing is counted, and with the request
/// still open the task waits for it, holding no slot.
pub(crate) fn park_task(run: &mut Run, task_id: &str, open: bool, now: u64) {
    let Some(task) = run.task_mut(task_id) else {
        return;
    };
    close_active(task, DispatchStatus::Interrupted, now);
    refund_worker(task);
    if open {
        task.blocked = Some(Blocked {
            reason: WAITING_FOR_ANSWER.to_owned(),
            until: None,
            program_wide: false,
        });
    }
}

/// Forget what held a task back, as a person's retry or resume does. The feedback stays.
pub(crate) fn clear_holds(task: &mut Task) {
    task.blocked = None;
    task.not_before = None;
    task.infra_failures = 0;
    task.interruptions = 0;
    task.cap_stops = 0;
    task.gate_run = None;
}
