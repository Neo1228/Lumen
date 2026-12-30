//! The records of a run's JSONL log and how they replay.

use serde::{Deserialize, Serialize};

use super::permission::{read_decider, wire_decider};
use super::{Decider, Message, PermissionRequest, PermissionStatus, Run, RunMeta, RunState, Task};

/// One line of a run's JSONL log.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    RunCreated {
        meta: RunMeta,
    },
    TaskAdded {
        task: Task,
    },
    TaskUpdated {
        task: Task,
    },
    MessageAdded {
        message: Message,
    },
    MessagesRead {
        ids: Vec<String>,
    },
    MessagesReadBy {
        agent: String,
        ids: Vec<String>,
    },
    RunUpdated {
        state: RunState,
        cancelled: bool,
        at: u64,
    },
    Recovery {
        at: u64,
        requeued: Vec<String>,
    },
    PermissionRequested {
        request: PermissionRequest,
    },
    PermissionDecided {
        id: String,
        allowed: bool,
        #[serde(flatten, with = "event_decider")]
        by: Decider,
        #[serde(default)]
        reason: String,
        at: u64,
    },
    /// What an agent cost, added to the run's running total.
    Spent {
        micro_usd: u64,
        at: u64,
    },
    /// The whole run at the time the log was compacted; follows its `RunCreated` record.
    Snapshot {
        run: Box<Run>,
    },
}

/// Apply one log record to the in-memory run. Unknown or stale records are ignored.
pub fn apply_event(run: &mut Run, event: Event) {
    match event {
        Event::Snapshot { run: snapshot } => *run = *snapshot,
        Event::RunCreated { meta } => {
            let created = meta.created_at;
            *run = Run::new(meta);
            run.updated_at = created;
        }
        Event::TaskAdded { task } => {
            if !run.tasks.iter().any(|known| known.id == task.id) {
                run.tasks.push(task);
            }
        }
        Event::TaskUpdated { task } => {
            if let Some(slot) = run.tasks.iter_mut().find(|known| known.id == task.id) {
                *slot = task;
            }
        }
        Event::MessageAdded { message } => {
            if !run.messages.iter().any(|known| known.id == message.id) {
                run.messages.push(message);
            }
        }
        Event::MessagesRead { ids } => {
            for message in &mut run.messages {
                if ids.iter().any(|id| id == &message.id) {
                    message.read = true;
                }
            }
        }
        Event::MessagesReadBy { agent, ids } => {
            let reads = run.mailbox_reads.entry(agent).or_default();
            for id in ids {
                if !reads.contains(&id) {
                    reads.push(id);
                }
            }
        }
        Event::RunUpdated {
            state,
            cancelled,
            at,
        } => {
            run.state = state;
            run.cancelled = cancelled;
            run.updated_at = at;
        }
        Event::Spent { micro_usd, at } => {
            run.spent = run.spent.saturating_add(micro_usd);
            run.updated_at = at;
        }
        Event::Recovery { at, .. } => {
            run.updated_at = at;
        }
        Event::PermissionRequested { request } => {
            if !run.permissions.iter().any(|known| known.id == request.id) {
                run.updated_at = request.created_at;
                run.permissions.push(request);
            }
        }
        Event::PermissionDecided {
            id,
            allowed,
            by,
            reason,
            at,
        } => {
            // First answer counts: a decided request never changes again.
            if let Some(request) = run
                .permissions
                .iter_mut()
                .find(|known| known.id == id && known.status == PermissionStatus::Pending)
            {
                request.status = if allowed {
                    PermissionStatus::Allowed
                } else {
                    PermissionStatus::Denied
                };
                request.decided_by = Some(by);
                request.decision_reason = reason;
                request.decided_at = Some(at);
                run.updated_at = at;
            }
        }
    }
}

/// The `by` field of a [`Event::PermissionDecided`] record.
mod event_decider {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Decider;

    #[derive(Serialize, Deserialize)]
    struct Wire {
        by: Decider,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde `with` modules require a reference"
    )]
    pub(super) fn serialize<S: Serializer>(by: &Decider, out: S) -> Result<S::Ok, S::Error> {
        let (by, timed_out) = super::wire_decider(*by);
        Wire { by, timed_out }.serialize(out)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Decider, D::Error> {
        let wire = Wire::deserialize(input)?;
        Ok(super::read_decider(wire.by, wire.timed_out))
    }
}
