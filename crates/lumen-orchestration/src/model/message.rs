//! The mailbox between the agents of a run.

use serde::{Deserialize, Serialize};

/// Message kinds carried by the local mailbox.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    #[default]
    Status,
    Dispatch,
    WorkerDone,
    Handoff,
    Question,
    Answer,
    Review,
    Gate,
    Note,
}

impl MessageKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dispatch" => Self::Dispatch,
            "worker_done" | "done" => Self::WorkerDone,
            "handoff" => Self::Handoff,
            "question" => Self::Question,
            "answer" => Self::Answer,
            "review" => Self::Review,
            "gate" => Self::Gate,
            "note" => Self::Note,
            _ => Self::Status,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Dispatch => "dispatch",
            Self::WorkerDone => "worker_done",
            Self::Handoff => "handoff",
            Self::Question => "question",
            Self::Answer => "answer",
            Self::Review => "review",
            Self::Gate => "gate",
            Self::Note => "note",
        }
    }
}

/// One mailbox message between two agents of a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub run_id: String,
    pub from: String,
    pub to: String,
    #[serde(default)]
    pub kind: MessageKind,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub task_id: Option<String>,
    pub created_at: u64,
    #[serde(default)]
    pub read: bool,
    /// False when the message is held because the recipient is terminal or unavailable.
    #[serde(default = "default_true")]
    pub delivered: bool,
    /// True when delivery was held rather than handed to an active recipient.
    #[serde(default)]
    pub held: bool,
    /// The message this one answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// What the sender named it, so that sending it again adds nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Said again within a few minutes: kept for the record, delivered to nobody.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeat: bool,
}

impl Message {
    /// The number in the id `m<n>`, which grows with every message of a run.
    pub(crate) fn number(&self) -> Option<u64> {
        self.id.strip_prefix('m')?.parse().ok()
    }
}

fn default_true() -> bool {
    true
}
