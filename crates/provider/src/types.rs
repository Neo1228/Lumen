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
            "openai" => vec![Effort::Low, Effort::Medium, Effort::High],
            "ollama" => vec![Effort::Medium],
            acp if acp.starts_with("acp-") => vec![Effort::Medium],
            _ => Self::ALL.to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HarnessMode {
    Plan,
    Build,
    /// Build, with file edits allowed without asking; commands still ask.
    AcceptEdits,
    Full,
}

impl HarnessMode {
    pub const ALL: [HarnessMode; 4] = [
        HarnessMode::Plan,
        HarnessMode::Build,
        HarnessMode::AcceptEdits,
        HarnessMode::Full,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HarnessMode::Plan => "plan",
            HarnessMode::Build => "build",
            HarnessMode::AcceptEdits => "accept-edits",
            HarnessMode::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HarnessMode::Plan => "Plan",
            HarnessMode::Build => "Build",
            HarnessMode::AcceptEdits => "Accept edits",
            HarnessMode::Full => "Full",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "plan" | "read-only" | "readonly" => Some(HarnessMode::Plan),
            "build" | "workspace-write" => Some(HarnessMode::Build),
            "accept-edits" | "acceptedits" => Some(HarnessMode::AcceptEdits),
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
    /// The provider's id of this call: later events of the same call carry it (`""` when the
    /// protocol has none, and calls are then matched by name and detail).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// The `id` of the subagent call this call ran under (`""` for the main agent).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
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
    /// The `before` file was executable; only needed when the change removed it.
    pub executable: bool,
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

/// One selectable answer of an [`AgentQuestion`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// Optional preview (markdown or code) shown beside the option.
    #[serde(default)]
    pub preview: Option<String>,
}

/// A question an external agent asks the user (Claude `AskUserQuestion`, Codex
/// `item/tool/requestUserInput`, ACP elicitation forms).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentQuestion {
    /// Stable id inside one request (answers are keyed by it).
    pub id: String,
    /// Short label (about 12 characters) shown as the card tab.
    #[serde(default)]
    pub header: String,
    pub question: String,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    #[serde(default)]
    pub multi_select: bool,
    /// A free-text answer is allowed besides (or instead of) the options.
    #[serde(default)]
    pub allow_other: bool,
    /// The answer is a secret: never echoed into the transcript.
    #[serde(default)]
    pub secret: bool,
}

/// The user's answer to one [`AgentQuestion`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub id: String,
    /// The question text, echoed because some agents key answers by it.
    pub question: String,
    /// Selected option labels or the typed text; several for multi-select.
    pub answers: Vec<String>,
}

/// What an [`ApprovalRequest`] asks the user for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ApprovalKind {
    /// Run a tool call (the default).
    #[default]
    Tool,
    /// Review a plan the agent proposes before it starts working (`ExitPlanMode`, plan items).
    PlanReview { markdown: String },
    /// Answer one or more questions from the agent.
    Questions(Vec<AgentQuestion>),
}

/// Extra context a provider attaches to a tool approval: a sentence about what the call does, why
/// the agent asks (its permission-rule reason) and a path outside the allowed roots it needs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApprovalContext {
    /// What the call does, in the agent's words (`Bash` `description`).
    pub description: Option<String>,
    /// Why the call needs a decision (a permission rule or the agent's `reason`).
    pub reason: Option<String>,
    /// A directory or file the call needs access to beyond the workspace.
    pub blocked_path: Option<String>,
    /// The subagent that asks; `None` when the main agent does.
    pub subagent: Option<SubagentRef>,
}

/// Which subagent raised a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubagentRef {
    /// The id of the `task` row that runs it (the id that stops it).
    pub call: String,
    /// What tells it apart from its siblings: number, role and the start of its task.
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub tool: String,
    pub detail: String,
    pub preview: Option<ApprovalPreview>,
    pub kind: ApprovalKind,
    /// Label of the provider's "always allow" choice (such as `Always allow npm test`);
    /// `None` when the provider cannot remember a decision.
    pub always_label: Option<String>,
    /// Description, reason and needed path shown under the request.
    pub context: ApprovalContext,
}

impl ApprovalRequest {
    /// A plain tool-call approval.
    #[must_use]
    pub fn tool(tool: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            tool: tool.into(),
            detail: detail.into(),
            preview: None,
            kind: ApprovalKind::Tool,
            always_label: None,
            context: Default::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalDecision {
    Approve,
    Deny,
    /// Approve only the listed preview hunk ids (`f{file}.h{hunk}`).
    ApproveHunks(Vec<String>),
    /// Approve and let the provider remember the choice (its own scope, usually the session).
    ApproveAlways,
    /// Deny and tell the agent why (the free-text reply of the approval card).
    DenyWith(String),
    /// Answers to an [`ApprovalKind::Questions`] request.
    Answers(Vec<QuestionAnswer>),
}

impl ApprovalDecision {
    /// Whether the decision allows a tool call to run at all.
    #[must_use]
    pub fn is_approved(&self) -> bool {
        match self {
            Self::Approve | Self::ApproveAlways | Self::Answers(_) => true,
            Self::Deny | Self::DenyWith(_) => false,
            Self::ApproveHunks(ids) => !ids.is_empty(),
        }
    }

    /// The reason text of a denial, when the user gave one.
    #[must_use]
    pub fn feedback(&self) -> Option<&str> {
        match self {
            Self::DenyWith(text) if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        }
    }
}

/// Provider-side session of an external agent: the id the host stored after the previous turn
/// (read to resume) and the id the agent reported this turn (written back for the host).
#[derive(Debug, Default)]
pub struct AgentSession {
    id: std::sync::Mutex<Option<String>>,
    /// Cumulative session cost (USD) the agent had reported when the previous turn ended.
    /// ACP agents report the cost of the whole session, so a resumed turn charges only what
    /// it adds to this.
    cost: std::sync::Mutex<Option<f64>>,
    /// Subagent calls the user asked to stop, waiting for the driver to pick them up.
    stops: std::sync::Mutex<Vec<String>>,
}

impl AgentSession {
    #[must_use]
    pub fn new(id: Option<String>) -> Self {
        Self {
            id: std::sync::Mutex::new(id),
            cost: std::sync::Mutex::new(None),
            stops: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// A slot for a stored session, with the cumulative cost recorded after its last turn.
    #[must_use]
    pub fn resumed(id: Option<String>, cost: Option<f64>) -> Self {
        Self {
            id: std::sync::Mutex::new(id),
            cost: std::sync::Mutex::new(cost),
            stops: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The cumulative cost known at the start of this turn (`None` = never recorded).
    #[must_use]
    pub fn cost(&self) -> Option<f64> {
        self.cost.lock().ok().and_then(|guard| *guard)
    }

    pub fn set_cost(&self, cost: Option<f64>) {
        if let Ok(mut guard) = self.cost.lock() {
            *guard = cost;
        }
    }

    /// Ask the running turn to stop the subagent call `call`.
    pub fn request_stop(&self, call: &str) {
        if let Ok(mut guard) = self.stops.lock() {
            guard.push(call.to_owned());
        }
    }

    pub(crate) fn take_stops(&self) -> Vec<String> {
        self.stops
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default()
    }

    #[must_use]
    pub fn id(&self) -> Option<String> {
        self.id.lock().ok().and_then(|guard| guard.clone())
    }

    pub fn set_id(&self, id: Option<String>) {
        if let Ok(mut guard) = self.id.lock() {
            *guard = id;
        }
    }
}

pub type ApprovalHook = Arc<dyn Fn(ApprovalRequest) -> ApprovalDecision + Send + Sync>;

/// A hook that approves every tool call. Unattended callers that really want no prompts (the
/// user chose `Auto`) must pass this explicitly: a missing hook denies mutating tools.
#[must_use]
pub fn auto_approve_hook() -> ApprovalHook {
    Arc::new(|request| match request.kind {
        ApprovalKind::Tool => ApprovalDecision::Approve,
        _ => ApprovalDecision::Deny,
    })
}

/// A hook that denies every request.
#[must_use]
pub fn deny_all_hook() -> ApprovalHook {
    Arc::new(|_| ApprovalDecision::Deny)
}

#[derive(Clone)]
pub struct ChatRequest {
    pub provider: String,
    pub model: String,
    pub effort: Effort,
    pub mode: HarnessMode,
    pub cwd: PathBuf,
    /// Folders the agent may read and change besides `cwd`: the other repositories of a task.
    /// Each is checked with the same rules as `cwd`.
    pub extra_roots: Vec<PathBuf>,
    pub system: String,
    pub messages: Vec<ChatMessage>,
    pub cancel: Arc<AtomicBool>,
    pub approval: Option<ApprovalHook>,
    /// Resumable session of an external agent backend (Claude, Codex, ACP); `None` runs one-shot.
    pub agent_session: Option<Arc<AgentSession>>,
    /// Extra MCP servers supplied by the host (such as trusted local plugins).
    pub mcp_servers: Vec<crate::mcp::McpServerConfig>,
    /// Token caps for delegated work.
    pub budget: TokenBudget,
    /// A side request (summary, draft): the model gets no tools.
    pub side: bool,
}

/// Limits on delegated work. The token caps count input plus output; zero means no cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenBudget {
    /// This request is itself a subagent and stops at this many tokens.
    pub own: u64,
    /// Each subagent this turn starts stops at this many tokens.
    pub subagent: u64,
    /// Most subagents the built-in agent runs at once; zero means the default.
    pub parallel: usize,
}

#[cfg(test)]
impl ChatRequest {
    /// An empty plan-mode request for tests; override fields with struct update syntax.
    pub(crate) fn for_test() -> Self {
        Self {
            provider: String::new(),
            model: "m".into(),
            effort: Effort::High,
            mode: HarnessMode::Plan,
            cwd: std::env::temp_dir(),
            extra_roots: Vec::new(),
            system: String::new(),
            messages: Vec::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            approval: None,
            mcp_servers: Vec::new(),
            budget: Default::default(),
            agent_session: None,
            side: false,
        }
    }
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
            .field("extra_roots", &self.extra_roots)
            .field("system_bytes", &self.system.len())
            .field("messages", &self.messages.len())
            .field("approval", &self.approval.is_some())
            .field("agent_session", &self.agent_session.is_some())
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
