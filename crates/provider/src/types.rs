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
pub struct ImageAttachment {
    /// Display name shown in the composer chip (file name, or "pasted image").
    #[serde(default)]
    pub name: String,
    /// MIME type (`image/png`, `image/jpeg`, `image/gif` or `image/webp`).
    pub media_type: String,
    /// Standard padded base64 of the image bytes.
    pub data: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    /// Inline images sent with this message as vision content blocks.
    #[serde(default)]
    pub images: Vec<ImageAttachment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolActivity {
    pub name: String,
    pub detail: String,
    pub status: ToolStatus,
    /// Bounded tool output when the call finished (`""` while running or unknown).
    pub result: String,
}

/// Rate-limit, retry and request-id headers captured from the provider's HTTP response.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseHeaders {
    /// Remaining requests/tokens in the current window, when the provider sent it.
    #[serde(default)]
    pub rate_limit_remaining: Option<u64>,
    /// Window limit paired with `rate_limit_remaining`, when sent.
    #[serde(default)]
    pub rate_limit_limit: Option<u64>,
    /// Unix time (seconds) when the current window resets, when derivable.
    #[serde(default)]
    pub rate_limit_reset: Option<u64>,
    /// `Retry-After` in seconds, when sent.
    #[serde(default)]
    pub retry_after_secs: Option<u64>,
    /// Provider request id for support tickets, when sent.
    #[serde(default)]
    pub request_id: Option<String>,
}

impl ResponseHeaders {
    /// True when the response carried none of the tracked headers.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rate_limit_remaining.is_none()
            && self.rate_limit_limit.is_none()
            && self.rate_limit_reset.is_none()
            && self.retry_after_secs.is_none()
            && self.request_id.is_none()
    }
}

/// One workspace file changed by an agent tool: bytes before and after (`None` means absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Workspace-relative path with `/` separators.
    pub path: String,
    pub before: Option<Vec<u8>>,
    pub after: Option<Vec<u8>>,
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatEvent {
    Status(String),
    Thought(String),
    Delta(String),
    Tool(ToolActivity),
    /// A file tool call completed and changed a workspace file.
    FileChange(FileChange),
    /// Rate-limit/retry/request-id headers from a provider HTTP response.
    ResponseHeaders(ResponseHeaders),
    /// A context compaction finished with `summary`; hosts that showed a pinned placeholder
    /// replace it with the summary. Providers do not emit this event.
    Compacted {
        summary: String,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        /// Prompt tokens served from the provider's cache (included in `input_tokens`).
        cached_input_tokens: u64,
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

impl ModelSpec {
    /// In-tree context window for this model (tokens).
    pub fn context_window(&self) -> usize {
        crate::model_table::context_window(&self.provider, &self.id)
    }

    /// In-tree tokenizer family and prices for this model.
    pub fn model_info(&self) -> crate::model_table::ModelInfo {
        crate::model_table::model_info(&self.provider, &self.id)
    }
}

/// Kind of file change in an approval preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
}

/// A line of a preview hunk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewLine {
    pub kind: ChangeKindLine,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

/// Which side of a preview hunk a line belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKindLine {
    Context,
    Added,
    Removed,
}

/// One hunk of an approval preview. `id` is stable for one preview (`f0.h1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewHunk {
    pub id: String,
    pub header: String,
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub lines: Vec<PreviewLine>,
}

/// One file of an approval preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewFile {
    pub path: String,
    pub kind: ChangeKind,
    /// Content hash of the file the preview was computed from (`None` when it does not exist).
    pub base_hash: Option<String>,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<PreviewHunk>,
}

/// Structured diff shown in an approval card and used for per-file/per-hunk decisions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalPreview {
    pub files: Vec<PreviewFile>,
    /// Preview lines were capped; apply still uses the full patch.
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub tool: String,
    pub detail: String,
    pub preview: Option<ApprovalPreview>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approve,
    Deny,
    /// Approve only the listed preview hunk ids (`f{file}.h{hunk}`).
    ApproveHunks(Vec<String>),
}

impl ApprovalDecision {
    /// Whether the decision allows a tool call to run at all.
    #[must_use]
    pub fn is_approved(&self) -> bool {
        match self {
            Self::Approve => true,
            Self::Deny => false,
            Self::ApproveHunks(ids) => !ids.is_empty(),
        }
    }

    /// Whether selected hunk `id` is approved. `Approve` approves every hunk.
    #[must_use]
    pub fn allows_hunk(&self, id: &str) -> bool {
        match self {
            Self::Approve => true,
            Self::Deny => false,
            Self::ApproveHunks(ids) => ids.iter().any(|selected| selected == id),
        }
    }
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
