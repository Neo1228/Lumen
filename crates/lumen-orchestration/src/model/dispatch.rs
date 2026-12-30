//! One agent launch for a task.

use serde::{Deserialize, Serialize};

/// One dispatch attempt of a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchStatus {
    Running,
    Exited,
    Done,
    Failed,
    Timeout,
    Interrupted,
    Cancelled,
}

/// What kind of agent a dispatch runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchKind {
    Worker,
    Reviewer,
}

/// One agent launch for a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispatch {
    pub id: String,
    pub task_id: String,
    pub kind: DispatchKind,
    pub agent: String,
    pub worktree: String,
    pub attempt: u32,
    pub status: DispatchStatus,
    pub started_at: u64,
    #[serde(default)]
    pub finished_at: Option<u64>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub result: Option<String>,
}
