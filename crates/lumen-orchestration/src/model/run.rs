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

/// The log format this build writes: format 2 lives in `events.v2.jsonl`.
pub const RUN_FORMAT: u32 = 2;

const fn first_format() -> u32 {
    1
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
    #[serde(default = "first_format")]
    pub format: u32,
    /// The dispatch whose agent started this run, as `run/task/dispatch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The commit of the base branch when the run started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_commit: Option<String>,
}

impl Default for RunMeta {
    /// An unnamed run of this build's format.
    fn default() -> Self {
        Self {
            id: String::new(),
            goal: String::new(),
            repo: None,
            base_branch: None,
            workspace: String::new(),
            created_at: 0,
            depth: 0,
            config: OrchestrationConfig::default(),
            format: RUN_FORMAT,
            parent: None,
            base_commit: None,
        }
    }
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
    /// What the run's agents cost so far, in millionths of a US dollar. A running total, so it
    /// does not change when records are pruned.
    #[serde(default)]
    pub spent: u64,
    /// A newer Lumen wrote into the log: the run can be read and not changed. Set on replay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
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
            spent: 0,
            read_only: false,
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
        // Read messages are pruned: ids continue from the highest, never from the count.
        let last = self.messages.iter().filter_map(Message::number).max();
        format!("m{}", last.unwrap_or(0) + 1)
    }
}
