//! A run and its metadata.

use serde::{Deserialize, Serialize};

use super::{Message, OrchestrationConfig, PermissionRequest, Task};

/// Run lifecycle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    #[default]
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl RunState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Run metadata stored in the first log record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMeta {
    pub id: String,
    pub goal: String,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub base_branch: Option<String>,
    #[serde(default)]
    pub workspace: String,
    pub created_at: u64,
    #[serde(default)]
    pub depth: u32,
    #[serde(default)]
    pub config: OrchestrationConfig,
}

/// Rebuilt run state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub meta: RunMeta,
    #[serde(default)]
    pub state: RunState,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub messages: Vec<Message>,
    /// Broadcast read state per recipient mailbox (direct messages use `Message::read`).
    #[serde(default)]
    pub mailbox_reads: std::collections::BTreeMap<String, Vec<String>>,
    /// Worker permission requests, oldest first.
    #[serde(default)]
    pub permissions: Vec<PermissionRequest>,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub cancelled: bool,
}

impl Run {
    pub fn new(meta: RunMeta) -> Self {
        Self {
            updated_at: meta.created_at,
            meta,
            state: RunState::Running,
            tasks: Vec::new(),
            messages: Vec::new(),
            mailbox_reads: std::collections::BTreeMap::new(),
            permissions: Vec::new(),
            cancelled: false,
        }
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id == id)
    }

    pub fn task_mut(&mut self, id: &str) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|task| task.id == id)
    }

    /// Short id used in branch and worktree names. It hashes the whole id: the last part of an id
    /// is a per-process counter, so every first run would otherwise get the same branch.
    pub fn short_id(&self) -> String {
        let mut short = lumen_common::hash::sha256_hex(self.meta.id.as_bytes());
        short.truncate(8);
        short
    }

    /// Next message id for this run.
    pub(crate) fn next_message_id(&self) -> String {
        format!("m{}", self.messages.len() + 1)
    }
}
