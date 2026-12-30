//! Which agent CLI a role runs, and how.

use serde::{Deserialize, Serialize};

/// How one agent CLI is invoked: `program args... <prompt>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfig {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl AgentConfig {
    pub fn new(program: impl Into<String>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.program.trim().is_empty()
    }
}

/// How a role's agent is run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", from = "String")]
pub enum AgentKind {
    /// `program args... <prompt>`, started directly. Nothing screens what it does.
    #[default]
    Command,
    /// A turn of the provider `program` names, through Lumen's own safety checks: administrator
    /// policy, gates, approvals, usage and the evidence ledger.
    Provider,
}

impl From<String> for AgentKind {
    /// A kind a newer Lumen wrote reads as the gated one, never as an ungated command.
    fn from(kind: String) -> Self {
        if kind == "command" {
            Self::Command
        } else {
            Self::Provider
        }
    }
}

impl AgentKind {
    /// What settings and command output call this kind.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Command => "command: ungated",
            Self::Provider => "provider: gated",
        }
    }
}

/// Roles that pick an agent CLI from settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentRole {
    Coordinator,
    Worker,
    Reviewer,
}

impl AgentRole {
    pub const ALL: [Self; 3] = [Self::Coordinator, Self::Worker, Self::Reviewer];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Coordinator => "coordinator",
            Self::Worker => "worker",
            Self::Reviewer => "reviewer",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Coordinator => "Coordinator agent",
            Self::Worker => "Worker agent",
            Self::Reviewer => "Reviewer agent",
        }
    }
}
