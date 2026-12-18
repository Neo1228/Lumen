use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use lumen_common::ToolStatus;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Effort {
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Ultra,
    Persistent,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 8] = [
        Effort::Minimal,
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
        Effort::Ultra,
        Effort::Persistent,
        Effort::Max,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Minimal => "minimal",
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::XHigh => "xhigh",
            Effort::Ultra => "ultra",
            Effort::Persistent => "persistent",
            Effort::Max => "max",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Effort::Minimal => "Minimal",
            Effort::Low => "Low",
            Effort::Medium => "Medium",
            Effort::High => "High",
            Effort::XHigh => "XHigh",
            Effort::Ultra => "Ultra",
            Effort::Persistent => "Persistent",
            Effort::Max => "Max",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let normalized = s.trim().to_ascii_lowercase();
        let compact: String = normalized
            .chars()
            .filter(|c| *c != '-' && *c != '_' && *c != ' ')
            .collect();
        match compact.as_str() {
            "minimal" | "min" => Some(Effort::Minimal),
            "low" => Some(Effort::Low),
            "medium" | "med" => Some(Effort::Medium),
            "high" => Some(Effort::High),
            "xhigh" | "extrahigh" => Some(Effort::XHigh),
            "ultra" => Some(Effort::Ultra),
            "persistent" => Some(Effort::Persistent),
            "max" => Some(Effort::Max),
            _ => None,
        }
    }

    pub fn for_provider(provider: &str) -> Vec<Effort> {
        match provider {
            "opengateway" | "lumen-native" => vec![
                Effort::Minimal,
                Effort::Low,
                Effort::Medium,
                Effort::High,
                Effort::XHigh,
                Effort::Max,
            ],
            "codex-cli" => vec![
                Effort::Low,
                Effort::Medium,
                Effort::High,
                Effort::XHigh,
                Effort::Ultra,
                Effort::Persistent,
                Effort::Max,
            ],
            "claude-cli" => vec![Effort::Low, Effort::Medium, Effort::High, Effort::Max],
            "ollama" => vec![Effort::Medium],
            _ => Self::ALL.to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HarnessMode {
    Plan,
    Build,
    Full,
}

impl HarnessMode {
    pub const ALL: [HarnessMode; 3] = [HarnessMode::Plan, HarnessMode::Build, HarnessMode::Full];

    pub fn as_str(self) -> &'static str {
        match self {
            HarnessMode::Plan => "plan",
            HarnessMode::Build => "build",
            HarnessMode::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HarnessMode::Plan => "Plan",
            HarnessMode::Build => "Build",
            HarnessMode::Full => "Full",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "plan" | "read-only" | "readonly" => Some(HarnessMode::Plan),
            "build" | "workspace-write" => Some(HarnessMode::Build),
            "full" | "danger-full-access" => Some(HarnessMode::Full),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
    System,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::System => "system",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolActivity {
    pub name: String,
    pub detail: String,
    pub status: ToolStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    Status(String),
    Thought(String),
    Delta(String),
    Tool(ToolActivity),
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        cost_usd: f64,
    },
    Done {
        text: String,
    },
    Error(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    pub provider: String,
    pub provider_label: String,
    pub id: String,
    pub label: String,
    pub efforts: Vec<Effort>,
    pub available: bool,
    pub note: String,
    pub agentic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub tool: String,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approve,
    Deny,
}

pub type ApprovalHook = Arc<dyn Fn(ApprovalRequest) -> ApprovalDecision + Send + Sync>;

#[derive(Clone)]
pub struct ChatRequest {
    pub provider: String,
    pub model: String,
    pub effort: Effort,
    pub mode: HarnessMode,
    pub cwd: PathBuf,
    pub system: String,
    pub messages: Vec<ChatMessage>,
    pub cancel: Arc<AtomicBool>,
    pub approval: Option<ApprovalHook>,
    /// Extra MCP servers supplied by the host (such as trusted local plugins).
    pub mcp_servers: Vec<crate::mcp::McpServerConfig>,
}

impl std::fmt::Debug for ChatRequest {
    /// Message bodies and the system prompt are summarised (sizes only): they can hold secrets.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatRequest")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("effort", &self.effort)
            .field("mode", &self.mode)
            .field("cwd", &self.cwd)
            .field("system_bytes", &self.system.len())
            .field("messages", &self.messages.len())
            .field("approval", &self.approval.is_some())
            .field("mcp_servers", &self.mcp_servers.len())
            .finish_non_exhaustive()
    }
}

/// Why a provider call failed. Variants carry their source error (`Error::source`) and a typed
/// status where the retry policy needs one; `Display` keeps the wording users already see
/// (`HTTP error: …`, `API error: HTTP 429: …`), which hosts also parse for the status.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ProviderError {
    #[error("missing API key for {0}")]
    MissingKey(String),
    #[error("unknown or unavailable model {provider}/{model}: {reason}")]
    UnknownModel {
        provider: String,
        model: String,
        reason: String,
    },
    #[error("unsupported provider: {0}")]
    UnsupportedProvider(String),
    /// The request never produced a response (connect, TLS, timeout, ...).
    #[error("HTTP error: request failed: {0}")]
    Request(#[source] Box<ureq::Error>),
    /// The response arrived but its body could not be read.
    #[error("HTTP error: failed to read response body: {0}")]
    ReadBody(#[source] Box<ureq::Error>),
    /// The connection broke mid-stream.
    #[error("HTTP error: stream read failed: {0}")]
    StreamRead(#[source] std::io::Error),
    /// A failure a provider or harness reported as text (no status, never retried).
    #[error("API error: {0}")]
    Api(String),
    /// An error object inside an otherwise successful stream. `status` is the HTTP-style code
    /// the server put in it (`{"error":{"code":502,...}}`), when it did.
    #[error("API error: {message}")]
    Stream {
        message: String,
        status: Option<u16>,
    },
    /// A non-2xx HTTP response. `retry_after` is the server's `Retry-After` hint, if any.
    #[error("API error: HTTP {status}: {message}")]
    Status {
        status: u16,
        message: String,
        retry_after: Option<Duration>,
    },
    #[error("I/O error: {context}: {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
    /// A response that is not valid JSON.
    #[error("parse error: invalid JSON response: {0}")]
    Json(#[source] serde_json::Error),
    /// A stream that is not valid UTF-8.
    #[error("parse error: invalid UTF-8 in SSE stream")]
    Utf8(#[source] std::str::Utf8Error),
    /// A malformed or over-limit payload.
    #[error("parse error: {0}")]
    Parse(String),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

impl ProviderError {
    /// The server's `Retry-After` hint, when the failure carried one.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Status { retry_after, .. } => *retry_after,
            _ => None,
        }
    }
}
