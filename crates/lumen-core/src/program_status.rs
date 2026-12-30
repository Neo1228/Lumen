//! Program Status Protocol (OSC 7501) records: what a program reports about itself. The stream
//! scanner lives in `lumen-terminal`; these types are what its consumers read.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A program's self-reported state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

impl ProgramState {
    pub const ALL: [Self; 5] = [
        Self::Idle,
        Self::Working,
        Self::Done,
        Self::Blocked,
        Self::Error,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Done => "done",
            Self::Blocked => "blocked",
            Self::Error => "error",
        }
    }

    /// The state named by its wire spelling.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == value)
    }
}

/// Why a program is blocked. Approvals and questions belong to the running turn; a sign-in or
/// unnamed block outlives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

impl BlockedKind {
    pub const ALL: [Self; 3] = [Self::Permission, Self::Question, Self::Auth];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::Question => "question",
            Self::Auth => "auth",
        }
    }

    /// The kind named by its wire spelling.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// True for blocks scoped to the running turn (`permission`, `question`).
    pub const fn is_turn_scoped(self) -> bool {
        matches!(self, Self::Permission | Self::Question)
    }
}

/// The state a report carries: one of the five states or `clear` (drop the record).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReportedState {
    State(ProgramState),
    Clear,
}

/// One validated status report for the root record or a child id beneath it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramStatusReport {
    /// `None` addresses the root record; children use `/`-separated id segments.
    pub id: Option<String>,
    pub state: ReportedState,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

impl ProgramStatusReport {
    /// True while this state may carry `progress`.
    pub fn carries_progress(&self) -> bool {
        matches!(
            self.state,
            ReportedState::State(ProgramState::Working | ProgramState::Blocked)
        )
    }
}

/// Everything in a PTY stream that touches OSC 7501 records or ends their lifetime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramStatusEvent {
    Query,
    Report(ProgramStatusReport),
    /// A new shell prompt (`OSC 133 ; A`) ends the running program's records.
    PromptStart,
    /// A full terminal reset (`ESC c`) ends them too.
    FullReset,
}

impl fmt::Display for ProgramState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Display for BlockedKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
