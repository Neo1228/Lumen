//! Shared agent-platform contracts: IDs, specs, capabilities, policy decisions, runs, traces and costs.
//!
//! No filesystem, network or provider access. See the [crate layout](../../../docs/architecture/crates.md) and the [agent platform](../../../docs/architecture/agent-platform.md).

#![warn(unused_qualifications, rust_2018_idioms, unreachable_pub)]
#![warn(clippy::print_stdout)]
#![warn(missing_debug_implementations, redundant_imports)]
#![warn(
    clippy::map_err_ignore,
    clippy::clone_on_ref_ptr,
    clippy::allow_attributes_without_reason
)]

use std::fmt::{self, Display, Formatter};
use thiserror::Error;

macro_rules! ids {
    ($($id:ident => $prefix:literal),+ $(,)?) => {$(
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $id(pub u64);
        impl Display for $id {
            fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
                write!(f, concat!($prefix, "{:02}"), self.0)
            }
        }
    )+};
}

ids!(WorkspaceId => "W", AgentId => "A", SessionId => "S", RunId => "R", ApprovalId => "P");

/// Fixed-point USD. All budget comparisons happen in millionths of a dollar.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Usd(pub u64);

impl Display for Usd {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "${}.{:06}", self.0 / 1_000_000, self.0 % 1_000_000)
    }
}

#[derive(Clone, Debug)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub max_cost_usd: Usd,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentFramework {
    ClaudeCode,
    Codex,
    OpenCode,
    Native,
}

impl AgentFramework {
    pub const ALL: [Self; 4] = [Self::ClaudeCode, Self::Codex, Self::OpenCode, Self::Native];

    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Native => "native",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Capability(pub String);

impl From<&str> for Capability {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

#[derive(Clone, Debug)]
pub struct SandboxProfile {
    pub workspace_root: String,
    pub fs_read: Vec<String>,
    pub fs_write: Vec<String>,
    pub blocked_paths: Vec<String>,
    pub net_allow: Vec<String>,
    pub timeout_ms: u64,
    pub max_cost_usd: Usd,
}

#[derive(Clone, Debug)]
pub struct AgentSpec {
    pub id: AgentId,
    pub workspace_id: WorkspaceId,
    pub name: String,
    pub framework: AgentFramework,
    pub capabilities: Vec<Capability>,
    pub sandbox: SandboxProfile,
}

#[derive(Clone, Debug)]
pub struct RegistryCard {
    pub agent_id: AgentId,
    pub workspace_id: WorkspaceId,
    pub name: String,
    pub framework: AgentFramework,
    pub capabilities: Vec<Capability>,
}

impl From<&AgentSpec> for RegistryCard {
    fn from(spec: &AgentSpec) -> Self {
        Self {
            agent_id: spec.id,
            workspace_id: spec.workspace_id,
            name: spec.name.clone(),
            framework: spec.framework,
            capabilities: spec.capabilities.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Discovery<'a> {
    pub capability: Option<&'a str>,
    pub framework: Option<AgentFramework>,
}

impl Discovery<'_> {
    pub fn matches(self, card: &RegistryCard) -> bool {
        self.framework.is_none_or(|f| f == card.framework)
            && self
                .capability
                .is_none_or(|tag| card.capabilities.iter().any(|c| c.0 == tag))
    }
}

#[derive(Clone, Debug)]
pub struct Session {
    pub id: SessionId,
    pub workspace_id: WorkspaceId,
    pub agent_id: AgentId,
    pub skill: Capability,
    pub delegated_by: Option<SessionId>,
    /// Verified results only. Raw tool I/O never enters session context.
    pub memory: Vec<ToolKind>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunStatus {
    Running,
    AwaitingApproval,
    Completed,
    Cancelled,
    Stopped,
    BudgetExceeded,
    Failed,
}

impl RunStatus {
    pub fn active(self) -> bool {
        matches!(self, Self::Running | Self::AwaitingApproval)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "RUNNING",
            Self::AwaitingApproval => "WAITING",
            Self::Completed => "COMPLETE",
            Self::Cancelled => "CANCELLED",
            Self::Stopped => "STOPPED",
            Self::BudgetExceeded => "BUDGET",
            Self::Failed => "FAILED",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Run {
    pub id: RunId,
    pub session_id: SessionId,
    pub workspace_id: WorkspaceId,
    pub agent_id: AgentId,
    pub status: RunStatus,
    pub turns: u32,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ToolKind {
    ReadFile,
    WriteFile,
    HttpGet,
    Shell,
    SecretRead,
    Unknown,
}

impl ToolKind {
    pub const ALL: [Self; 6] = [
        Self::ReadFile,
        Self::WriteFile,
        Self::HttpGet,
        Self::Shell,
        Self::SecretRead,
        Self::Unknown,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::ReadFile => "read_file",
            Self::WriteFile => "write_file",
            Self::HttpGet => "http_get",
            Self::Shell => "shell",
            Self::SecretRead => "secret_read",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub enum ToolCall {
    ReadFile { path: String },
    WriteFile { path: String, content: String },
    HttpGet { url: String },
    Shell { command: String },
    SecretRead { name: String },
    Unknown { name: String },
}

impl ToolCall {
    pub fn kind(&self) -> ToolKind {
        match self {
            Self::ReadFile { .. } => ToolKind::ReadFile,
            Self::WriteFile { .. } => ToolKind::WriteFile,
            Self::HttpGet { .. } => ToolKind::HttpGet,
            Self::Shell { .. } => ToolKind::Shell,
            Self::SecretRead { .. } => ToolKind::SecretRead,
            Self::Unknown { .. } => ToolKind::Unknown,
        }
    }
}

// The audit surface accepts typed metadata, never arbitrary provider strings.
impl fmt::Debug for ToolCall {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{} [redacted]", self.kind().name())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PolicyDecision {
    Allow {
        rule: &'static str,
        reason: &'static str,
    },
    Deny {
        rule: &'static str,
        reason: &'static str,
    },
    Ask {
        rule: &'static str,
        reason: &'static str,
    },
}

impl PolicyDecision {
    pub fn rule(self) -> &'static str {
        match self {
            Self::Allow { rule, .. } | Self::Deny { rule, .. } | Self::Ask { rule, .. } => rule,
        }
    }

    pub fn reason(self) -> &'static str {
        match self {
            Self::Allow { reason, .. } | Self::Deny { reason, .. } | Self::Ask { reason, .. } => {
                reason
            }
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Allow { .. } => "ALLOW",
            Self::Deny { .. } => "DENY",
            Self::Ask { .. } => "ASK",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToolOutcome {
    Verified(&'static str),
    Pending(ApprovalId),
    Denied,
    Rejected,
    Failed(&'static str),
}

#[derive(Clone, Debug)]
pub struct ApprovalRequest {
    pub id: ApprovalId,
    pub workspace_id: WorkspaceId,
    pub agent_id: AgentId,
    pub run_id: RunId,
    pub turn: u32,
    pub tool: ToolKind,
    pub decision: PolicyDecision,
    pub summary: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TraceKind {
    Started,
    Tool {
        tool: ToolKind,
        decision: PolicyDecision,
        outcome: ToolOutcome,
    },
    Approved(ApprovalId),
    Rejected(ApprovalId),
    Finished(RunStatus),
}

#[derive(Clone, Debug)]
pub struct TraceEvent {
    pub sequence: u64,
    pub workspace_id: WorkspaceId,
    pub run_id: RunId,
    pub agent_id: AgentId,
    pub turn: u32,
    pub kind: TraceKind,
}

#[derive(Clone, Debug)]
pub struct CostRecord {
    pub workspace_id: WorkspaceId,
    pub agent_id: AgentId,
    pub run_id: RunId,
    pub turn: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: Usd,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum Error {
    #[error("unknown workspace, agent, session or run")]
    NotFound,
    #[error("invalid or duplicate platform configuration")]
    Configuration,
    #[error("agent is outside this workspace or lacks the requested skill")]
    Scope,
    #[error("run cannot advance while {0:?}")]
    Inactive(RunStatus),
    #[error("approval expired, already resolved or bound to another run")]
    InvalidApproval,
    #[error("emergency stop is latched")]
    Stopped,
    #[error("identifier or accounting limit reached")]
    Capacity,
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_identifiers_and_exact_dollars() {
        assert_eq!(format!("{} {}", RunId(7), SessionId(7)), "R07 S07");
        assert_eq!(Usd(1_002_003).to_string(), "$1.002003");
    }

    #[test]
    fn debug_does_not_log_untrusted_arguments() {
        let call = ToolCall::WriteFile {
            path: "private".into(),
            content: "canary".into(),
        };
        assert_eq!(format!("{call:?}"), "write_file [redacted]");
    }

    #[test]
    fn waiting_runs_can_still_be_cancelled() {
        assert!(RunStatus::AwaitingApproval.active());
        assert!(!RunStatus::BudgetExceeded.active());
        assert!(!RunStatus::Completed.active());
    }
}
