//! One agent launch for a task.

use lumen_common::proc::ProcessStart;
use serde::{Deserialize, Serialize};

/// One dispatch attempt of a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DispatchStatus {
    #[default]
    Running,
    Exited,
    Done,
    Failed,
    Timeout,
    Interrupted,
    Cancelled,
}

/// What kind of agent a dispatch runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DispatchKind {
    #[default]
    Worker,
    Reviewer,
}

/// One agent launch for a task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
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
    /// When the process `pid` started, to tell it from a later one with its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid_started: Option<ProcessStart>,
    /// Hash of the key this dispatch's process holds; the key itself is never stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_hash: Option<String>,
    /// The agent runs inside the driver's own process, so it has no pid and ends with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_process: bool,
    /// For an agent inside the driver's process: the driver's pid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<u32>,
    /// The permission request this process was ended to wait for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<String>,
    /// Its driver quit cleanly while it ran, so losing it counts against nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quit: bool,
    /// The computer the process runs on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub host: String,
    #[serde(default)]
    pub result: Option<String>,
}

/// The process of a gate command that is running, kept so that it can be ended when the driver
/// dies under it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateRun {
    pub pid: u32,
    #[serde(default)]
    pub pid_started: Option<ProcessStart>,
    #[serde(default)]
    pub host: String,
}
