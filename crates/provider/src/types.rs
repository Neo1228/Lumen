use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lumen_common::ToolStatus;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::agentproto::hosted::HostLink;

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

impl ToolActivity {
    #[must_use]
    pub fn kind(&self) -> ToolKind {
        ToolKind::of(&self.name)
    }
}

/// What a tool call does, whichever harness named it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    /// Writes workspace files.
    Edit,
    /// Runs a command.
    Command,
    /// Updates the task list.
    Todo,
    Other,
}

impl ToolKind {
    /// The one table of the names the built-in agent and the external harnesses report.
    #[must_use]
    pub fn of(name: &str) -> Self {
        match name {
            // Built-in agent; `edit` also covers ACP agents.
            "write_file" | "replace_in_file" | "apply_patch" | "edit"
            // Claude Code.
            | "Write" | "Edit" | "MultiEdit" | "NotebookEdit"
            // Codex.
            | "file_change" => Self::Edit,
            "run_command" | "Bash" | "shell" => Self::Command,
            "todo" | "TodoWrite" => Self::Todo,
            _ => Self::Other,
        }
    }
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

/// What one side of a file change held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileContent {
    /// The file did not exist.
    Absent,
    /// The whole file.
    Bytes(Vec<u8>),
    /// The file existed, but its bytes were not captured (too large, past a snapshot cap). It
    /// cannot be restored from this record and must never be deleted to undo the change.
    Unknown,
}

impl FileContent {
    /// The captured bytes; `None` when the file was absent or its bytes are unknown.
    #[must_use]
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            Self::Absent | Self::Unknown => None,
        }
    }
}

/// `None` is a file that did not exist.
impl From<Option<Vec<u8>>> for FileContent {
    fn from(bytes: Option<Vec<u8>>) -> Self {
        bytes.map_or(Self::Absent, Self::Bytes)
    }
}

/// One workspace file changed by an agent tool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    /// Workspace-relative path with `/` separators.
    pub path: String,
    pub before: FileContent,
    pub after: FileContent,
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
    /// Prompt tokens of the next [`Self::Usage`] that were written to the provider's cache
    /// (already included in its `input_tokens`, and priced into its cost).
    CacheWrite {
        tokens: u64,
    },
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
    /// Usage of a model other than the turn's own, after the user routed part of the turn to it.
    /// Counts like [`Self::Usage`]; hosts that never set [`crate::Routing`] never see it.
    RoutedUsage {
        model: String,
        purpose: crate::Purpose,
        input_tokens: u64,
        output_tokens: u64,
        cached_input_tokens: u64,
        cost_usd: f64,
    },
    Done {
        text: String,
    },
    Error(Failure),
}

/// Why a request failed, decided once by the code that saw the error.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FailureCause {
    /// A short rate-limit window; it lifts by itself.
    RateLimit,
    /// The plan's or account's allowance is spent.
    UsageLimit,
    /// Credentials were refused or are missing.
    Auth,
    /// The user or the host cancelled the request.
    Cancelled,
    /// The provider's server failed.
    Server,
    #[default]
    Other,
}

/// A failed request as hosts see it: the typed cause next to the text to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub cause: FailureCause,
    /// HTTP status, when the failure carried one.
    pub status: Option<u16>,
    pub message: String,
}

impl Failure {
    /// Classify a failure that arrives as text only (an agent CLI, a remote host, a transcript).
    /// A status is read only where the text names it as one, so digits in a request id or a crash
    /// report do not count; limit phrases count only when no other status contradicts them.
    #[must_use]
    pub fn from_text(message: impl Into<String>) -> Self {
        let message = message.into();
        let lower = message.to_ascii_lowercase();
        let status = stated_status(&lower);
        let cause = if lower == "cancelled" || lower == "request cancelled" {
            FailureCause::Cancelled
        } else if status == Some(402) || mentions_usage_limit(&lower) {
            FailureCause::UsageLimit
        } else {
            match status {
                Some(status) => cause_of_status(status),
                None if [
                    "rate limit",
                    "rate-limit",
                    "rate_limit",
                    "too many requests",
                ]
                .iter()
                .any(|phrase| lower.contains(phrase)) =>
                {
                    FailureCause::RateLimit
                }
                None => FailureCause::Other,
            }
        };
        Self {
            cause,
            status,
            message,
        }
    }
}

fn mentions_usage_limit(lower: &str) -> bool {
    ["usage limit", "usage_limit", "insufficient_quota", "quota"]
        .iter()
        .any(|phrase| lower.contains(phrase))
}

/// The status a message states as `HTTP 429`, `status 429`, `status: 429` or `code: 429`.
fn stated_status(lower: &str) -> Option<u16> {
    ["http ", "status ", "status: ", "code: "]
        .iter()
        .filter_map(|marker| {
            let at = lower.find(marker)? + marker.len();
            let digits: String = lower[at..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let status = digits.parse::<u16>().ok()?;
            (100..600).contains(&status).then_some((at, status))
        })
        .min_by_key(|(at, _)| *at)
        .map(|(_, status)| status)
}

fn cause_of_status(status: u16) -> FailureCause {
    match status {
        401 | 403 => FailureCause::Auth,
        402 => FailureCause::UsageLimit,
        429 => FailureCause::RateLimit,
        500..=599 => FailureCause::Server,
        _ => FailureCause::Other,
    }
}

impl From<&ProviderError> for Failure {
    fn from(err: &ProviderError) -> Self {
        let message = err.to_string();
        let (cause, status) = match err {
            ProviderError::Cancelled => (FailureCause::Cancelled, None),
            ProviderError::MissingKey(_) => (FailureCause::Auth, None),
            ProviderError::Status {
                status,
                message: body,
                ..
            } => {
                let spent = mentions_usage_limit(&body.to_ascii_lowercase());
                let cause = if spent {
                    FailureCause::UsageLimit
                } else {
                    cause_of_status(*status)
                };
                (cause, Some(*status))
            }
            ProviderError::Stream {
                status: Some(status),
                ..
            } => (cause_of_status(*status), Some(*status)),
            // Text the server or the harness reported: it may name the limit.
            ProviderError::Stream { .. } | ProviderError::Api(_) => {
                return Self::from_text(message);
            }
            // Everything else, a crash report included, is never read for limit phrases.
            _ => (FailureCause::Other, None),
        };
        Self {
            cause,
            status,
            message,
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::from_text(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self::from_text(message)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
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
    /// Set when some of the file's content cannot be drawn: a binary file, or one too large.
    /// The hunks then hold only what can be shown, and Allow needs a named acknowledgement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unseen: Option<Box<Unseen>>,
}

/// Why a file's content cannot be drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnseenWhy {
    /// Bytes that are not text.
    Binary,
    /// Text too large to diff.
    TooLarge,
    /// The current content could not be read.
    Unreadable,
    /// The agent asked for approval without saying what it changes.
    NotSent,
}

/// One side of a file that is not wholly drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnseenSide {
    /// Bytes.
    pub size: u64,
    /// SHA-256 of the bytes in hex; empty when the file is too large to hash.
    pub sha256: String,
}

/// What is known of a file whose content cannot be drawn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unseen {
    pub why: UnseenWhy,
    /// Media type, read from the first bytes.
    pub media: String,
    /// The file as it is now; `None` when it does not exist or could not be read.
    pub before: Option<UnseenSide>,
    /// The content the change would leave; `None` for a deletion or when the agent did not send it.
    pub after: Option<UnseenSide>,
}

/// Structured diff shown in an approval card and used for per-file/per-hunk decisions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalPreview {
    pub files: Vec<PreviewFile>,
    /// Preview lines were capped; apply still uses the full patch.
    pub truncated: bool,
    /// Where the whole change comes from when `truncated`. Not sent over a wire.
    #[serde(skip)]
    pub full: FullDiff,
}

impl ApprovalPreview {
    /// Every file and hunk of the change: this preview when nothing was cut, else the whole
    /// change, built on the first call. `None` when the rest cannot be obtained.
    #[must_use]
    pub fn complete(&self) -> Option<&Self> {
        if !self.truncated {
            return Some(self);
        }
        std::sync::LazyLock::force(&**self.full.0.as_ref()?).as_ref()
    }
}

/// The whole change behind a cut preview, built when someone asks for it. It is not part of the
/// preview's value: two previews that differ only here are equal.
#[derive(Clone, Default)]
pub struct FullDiff(Option<Arc<FullSource>>);

type FullSource = std::sync::LazyLock<
    Option<ApprovalPreview>,
    Box<dyn FnOnce() -> Option<ApprovalPreview> + Send>,
>;

impl FullDiff {
    /// `build` returns the uncut preview, with the hunk ids of the cut one for the hunks both hold.
    #[must_use]
    pub fn new(build: impl FnOnce() -> Option<ApprovalPreview> + Send + 'static) -> Self {
        Self(Some(Arc::new(std::sync::LazyLock::new(Box::new(build)))))
    }
}

impl std::fmt::Debug for FullDiff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "FullDiff(available)"
        } else {
            "FullDiff(none)"
        })
    }
}

impl PartialEq for FullDiff {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for FullDiff {}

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
    /// Type a secret the agent's next command needs. It goes into [`SecretAsk::slot`], never
    /// into the decision.
    Secret(SecretAsk),
    /// Do something only a person can do, then say it is done.
    ManualStep { instructions: String },
}

/// What a secret card asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretAsk {
    /// Environment variable the next command receives.
    pub name: String,
    /// Why the agent needs it, in its own words.
    pub reason: String,
    /// The variable holds the path of a private temporary file instead of the value.
    pub as_file: bool,
    /// Filled by the surface that asks the user, before it approves.
    pub slot: SecretSlot,
}

/// Where the typed value is handed from the card to the waiting tool call. It is not part of the
/// decision, which is shown, relayed and recorded.
#[derive(Clone, Default)]
pub struct SecretSlot(Arc<std::sync::Mutex<Option<lumen_common::secrets::Secret>>>);

impl SecretSlot {
    pub fn fill(&self, value: lumen_common::secrets::Secret) {
        *self.lock() = Some(value);
    }

    /// The value, which the slot no longer holds afterwards.
    #[must_use]
    pub fn take(&self) -> Option<lumen_common::secrets::Secret> {
        self.lock().take()
    }

    #[must_use]
    pub fn is_filled(&self) -> bool {
        self.lock().is_some()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<lumen_common::secrets::Secret>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl std::fmt::Debug for SecretSlot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretSlot")
    }
}

impl PartialEq for SecretSlot {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SecretSlot {}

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
    /// Set when the provider can take the request back; a host drops its card then.
    pub withdrawn: Option<Withdrawal>,
    /// Names of the secrets this call receives in its environment.
    pub secrets: Vec<String>,
    /// A person has to decide: a hook asked, or the call changed a protected file. No mode,
    /// saved rule or unattended hook approves it.
    pub explicit: bool,
    /// The command asks for the network, which the command sandbox closes.
    pub network: bool,
}

/// Shared mark that the provider no longer waits for an answer.
#[derive(Clone, Debug, Default)]
pub struct Withdrawal(Arc<AtomicBool>);

impl Withdrawal {
    pub fn withdraw(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn is_withdrawn(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl PartialEq for Withdrawal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Withdrawal {}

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
    /// Where this turn's agent may live so it outlives the app.
    host: std::sync::Mutex<Option<HostLink>>,
    /// The app is closing: a hosted agent is left running.
    leaving: AtomicBool,
    /// The host holds the turn, so it goes on without the app.
    held: AtomicBool,
    /// The protected files as they were when a hosted turn began, serialised.
    guard: std::sync::Mutex<Option<String>>,
    /// The host no longer had the start of a turn joined again.
    truncated: AtomicBool,
}

impl AgentSession {
    #[must_use]
    pub fn new(id: Option<String>) -> Self {
        Self::resumed(id, None)
    }

    /// A slot for a stored session, with the cumulative cost recorded after its last turn.
    #[must_use]
    pub fn resumed(id: Option<String>, cost: Option<f64>) -> Self {
        Self {
            id: std::sync::Mutex::new(id),
            cost: std::sync::Mutex::new(cost),
            ..Self::default()
        }
    }

    /// Offer the turn a host for its agent. Only agents spoken to over pipes use it.
    pub fn set_host(&self, link: HostLink) {
        if let Ok(mut guard) = self.host.lock() {
            *guard = Some(link);
        }
    }

    #[must_use]
    pub fn host(&self) -> Option<HostLink> {
        self.host.lock().ok().and_then(|guard| guard.clone())
    }

    /// The app is closing. Call it before cancelling the turn: a held agent then goes on.
    pub fn leave(&self) {
        self.leaving.store(true, Ordering::SeqCst);
    }

    #[must_use]
    pub fn leaving(&self) -> bool {
        self.leaving.load(Ordering::SeqCst)
    }

    /// Whether the host holds the turn, so closing the app leaves it running.
    #[must_use]
    pub fn held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    pub fn set_held(&self, held: bool) {
        self.held.store(held, Ordering::SeqCst);
    }

    /// Whether a turn joined again misses its oldest output.
    #[must_use]
    pub fn truncated(&self) -> bool {
        self.truncated.load(Ordering::SeqCst)
    }

    pub(crate) fn set_truncated(&self, truncated: bool) {
        self.truncated.store(truncated, Ordering::SeqCst);
    }

    pub(crate) fn guard(&self) -> Option<String> {
        self.guard.lock().ok().and_then(|guard| guard.clone())
    }

    pub(crate) fn set_guard(&self, value: Option<String>) {
        if let Ok(mut guard) = self.guard.lock() {
            *guard = value;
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
        ApprovalKind::Tool if !request.context.explicit => ApprovalDecision::Approve,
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

#[cfg(test)]
mod failure_tests {
    use super::*;

    fn cause(text: &str) -> FailureCause {
        Failure::from_text(text).cause
    }

    #[test]
    fn digits_and_crash_reports_are_not_rate_limits() {
        assert_eq!(
            cause("API error: HTTP 500: boom, request id req_8429f"),
            FailureCause::Server
        );
        assert_eq!(cause("job 4290 failed"), FailureCause::Other);
        let crash = ProviderError::Other("Codex exited unexpectedly: rate limit table".to_string());
        assert_eq!(Failure::from(&crash).cause, FailureCause::Other);
    }

    #[test]
    fn each_cause_is_read_from_its_status_or_the_adapters_own_text() {
        assert_eq!(cause("API error: HTTP 429: slow"), FailureCause::RateLimit);
        assert_eq!(cause("rate limit reached"), FailureCause::RateLimit);
        assert_eq!(cause("usage_limit_reached"), FailureCause::UsageLimit);
        assert_eq!(cause("API error: HTTP 402: x"), FailureCause::UsageLimit);
        assert_eq!(cause("HTTP 401: no"), FailureCause::Auth);
        assert_eq!(cause("Request cancelled"), FailureCause::Cancelled);
        let spent = ProviderError::Status {
            status: 429,
            message: "insufficient_quota".to_string(),
            retry_after: None,
        };
        let spent = Failure::from(&spent);
        assert_eq!(
            (spent.cause, spent.status),
            (FailureCause::UsageLimit, Some(429))
        );
    }

    #[test]
    fn every_harness_names_its_edit_tools() {
        for name in [
            "write_file",
            "edit",
            "Edit",
            "Write",
            "MultiEdit",
            "file_change",
        ] {
            assert_eq!(ToolKind::of(name), ToolKind::Edit, "{name}");
        }
        assert_eq!(ToolKind::of("Read"), ToolKind::Other);
    }
}
