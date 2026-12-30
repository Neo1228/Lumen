//! Worker permission requests and who answered them.

use serde::{Deserialize, Serialize};

/// Who answered a permission request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum Decider {
    User,
    Coordinator,
    /// Nobody: the request's time ran out and it was denied.
    Timeout,
    /// Written by a newer Lumen; what was decided still stands.
    Other,
}

impl From<String> for Decider {
    fn from(label: String) -> Self {
        match label.as_str() {
            "user" => Self::User,
            "coordinator" => Self::Coordinator,
            "timeout" => Self::Timeout,
            _ => Self::Other,
        }
    }
}

/// How a decider is written to the run log. An earlier Lumen knows only `user` and
/// `coordinator`, and would drop the whole line (or the snapshot of the whole run) for any
/// other word. A time-out is therefore written as `coordinator`, which no person is, with
/// `timed_out` beside it.
pub(super) fn wire_decider(by: Decider) -> (Decider, bool) {
    match by {
        Decider::Timeout => (Decider::Coordinator, true),
        other => (other, false),
    }
}

pub(super) fn read_decider(by: Decider, timed_out: bool) -> Decider {
    if timed_out { Decider::Timeout } else { by }
}

/// The `decided_by` field of a [`PermissionRequest`].
mod request_decider {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Decider;

    #[derive(Serialize, Deserialize)]
    struct Wire {
        #[serde(default)]
        decided_by: Option<Decider>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        timed_out: bool,
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde `with` modules require a reference"
    )]
    pub(super) fn serialize<S: Serializer>(
        by: &Option<Decider>,
        out: S,
    ) -> Result<S::Ok, S::Error> {
        let (decided_by, timed_out) = by.map_or((None, false), |by| {
            let (by, timed_out) = super::wire_decider(by);
            (Some(by), timed_out)
        });
        Wire {
            decided_by,
            timed_out,
        }
        .serialize(out)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        input: D,
    ) -> Result<Option<Decider>, D::Error> {
        let wire = Wire::deserialize(input)?;
        Ok(wire
            .decided_by
            .map(|by| super::read_decider(by, wire.timed_out)))
    }
}

impl Decider {
    pub const fn label(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Coordinator => "coordinator",
            Self::Timeout => "timeout",
            Self::Other => "other",
        }
    }
}

/// Where a permission request stands. The first answer wins; later answers are rejected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    #[default]
    Pending,
    Allowed,
    Denied,
}

impl PermissionStatus {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Allowed => "allowed",
            Self::Denied => "denied",
        }
    }
}

/// A worker asking to do something its sandbox does not allow by default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRequest {
    pub id: String,
    pub run_id: String,
    /// Task whose worker asked.
    pub task_id: String,
    /// What the worker wants to do (a command, path or tool name).
    pub action: String,
    /// Why the worker needs it.
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub status: PermissionStatus,
    #[serde(flatten, with = "request_decider")]
    pub decided_by: Option<Decider>,
    /// The deciding party's reason; required from a coordinator.
    #[serde(default)]
    pub decision_reason: String,
    pub created_at: u64,
    #[serde(default)]
    pub decided_at: Option<u64>,
}
