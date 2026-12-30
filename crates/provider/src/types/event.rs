use super::*;
use lumen_core::session::ToolRound;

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
    /// The tool calls and results of an assistant turn, sent before `content` as the structured
    /// calls the model made. Empty for agents that only take text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<ToolRound>,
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
    /// A call that changes something ran with nobody asked and no approval hook consulted. `by`
    /// is what allowed it (`full_access` or `computer_setting`). Only the built-in agent knows
    /// this; an external agent reports nothing it did not ask about.
    AutoApproved {
        tool: String,
        detail: String,
        by: &'static str,
    },
    /// A round of the built-in agent's tool calls ended: what to keep so later turns send them
    /// back as calls and results. Not sent for a subagent.
    ToolRound(ToolRound),
    /// A file tool call completed and changed a workspace file.
    FileChange(FileChange),
    /// Prompt tokens of the next [`Self::Usage`] that were written to the provider's cache
    /// (already included in its `input_tokens`, and priced into its cost).
    CacheWrite {
        tokens: u64,
    },
    /// The model request about to be sent cannot reuse the cache of the conversation's previous
    /// one. `prefix` is the version of its tool definitions and system prompt: it changes exactly
    /// when their bytes do. Sent by the adapters that build their own prompts, never for a side
    /// request or a subagent.
    CacheBreak {
        cause: crate::CacheBreakCause,
        prefix: String,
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

pub(super) type FullSource = std::sync::LazyLock<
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
