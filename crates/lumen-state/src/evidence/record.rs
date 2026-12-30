use super::*;

/// One line of a ledger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EvidenceRecord {
    pub ts: u64,
    #[serde(flatten)]
    pub item: EvidenceItem,
}

/// Serde skips a zero count, so earlier rows keep their bytes.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde passes a reference"
)]
pub(super) fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EvidenceItem {
    /// A prompt that started a turn.
    Prompt {
        text: String,
        provider: String,
        model: String,
    },
    /// A tool call that ended. `command` is set for calls that ran a command line; `checks`
    /// says what it tested or built, and `passed` is `None` when that cannot be told.
    Tool {
        name: String,
        detail: String,
        status: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        command: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<i32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        checks: Vec<CheckKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        passed: Option<bool>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        output: String,
        /// The subagent call this ran under.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        parent: String,
    },
    /// A workspace file a tool or command changed.
    File {
        path: String,
        added: u32,
        removed: u32,
        /// The file changed while the turn ran but no tool reported writing it, so another
        /// program may have (see [`lumen_provider::record::TurnFile::during_turn`]).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        during_turn: bool,
    },
    /// The user's answer to an approval request.
    Approval {
        tool: String,
        detail: String,
        allowed: bool,
        /// Where the answer came from (`local`, `phone`, `timeout` …); empty when unknown.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        by: String,
    },
    /// Tokens and cost of one model; `purpose` is `turn`, `explore`, `compaction` …
    Usage {
        model: String,
        purpose: String,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        #[serde(default, skip_serializing_if = "is_zero")]
        cache_write_tokens: u64,
        cost_usd: f64,
    },
    /// A request that could not reuse the prompt cache; `cause` and `prefix` are the
    /// provider's names for why and for the tools and system prompt sent.
    CacheBreak {
        cause: String,
        prefix: String,
        model: String,
    },
    /// A turn's end and the judgement of what its reply claimed.
    Reply {
        ok: bool,
        digest: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        claims: Vec<Claim>,
    },
    /// An acceptance criterion of an orchestration task was judged, by its check `command` or by
    /// `by` (`person`, `session`). The engine writes these into the run's own ledger.
    Criterion {
        run: String,
        task: String,
        number: u32,
        text: String,
        #[serde(default)]
        command: String,
        passed: bool,
        by: String,
        #[serde(default)]
        output: String,
    },
}

impl EvidenceItem {
    /// What this record means for later claims.
    pub(super) fn act(&self) -> Option<Act> {
        match self {
            Self::Tool {
                command,
                checks,
                passed,
                ..
            } if !checks.is_empty() => Some(Act::Check {
                kinds: checks.clone(),
                result: match passed {
                    Some(true) => RunResult::Passed,
                    Some(false) => RunResult::Failed,
                    None => RunResult::Unclear,
                },
                command: command.clone(),
            }),
            Self::Tool { name, status, .. }
                if ToolKind::of(name) == ToolKind::Edit
                    && ToolStatus::parse(status) == ToolStatus::Done =>
            {
                Some(Act::Edit)
            }
            Self::File { .. } => Some(Act::Edit),
            _ => None,
        }
    }
}

/// Numbers [`SessionCache::revision`]; never handed out twice, so a reloaded cache differs.
pub(super) static CLAIMS_REVISION: AtomicU64 = AtomicU64::new(1);

/// What is kept in memory of one chat's ledger, enough to judge and mark replies.
#[derive(Debug, Default)]
pub(super) struct SessionCache {
    pub(super) acts: Vec<Act>,
    /// The claims of each reply the record does not fully back up, by the digest of its text.
    pub(super) claims: HashMap<u64, Vec<Claim>>,
    /// Renewed whenever `claims` changes.
    pub(super) revision: u64,
    pub(super) bytes: u64,
    pub(super) records: usize,
}

impl SessionCache {
    pub(super) fn add(&mut self, record: &EvidenceRecord, line_bytes: u64) {
        if let Some(act) = record.item.act() {
            self.acts.push(act);
        }
        if let EvidenceItem::Reply { digest, claims, .. } = &record.item {
            if claims.iter().any(|claim| claim.verdict != Verdict::Proven) {
                self.claims.insert(*digest, claims.clone());
                self.revision = CLAIMS_REVISION.fetch_add(1, Ordering::Relaxed);
            } else if self.claims.remove(digest).is_some() {
                self.revision = CLAIMS_REVISION.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.bytes += line_bytes;
        self.records += 1;
    }
}

#[derive(Debug, Default)]
pub(crate) struct EvidenceState {
    /// Read lazily: the transcript asks for claims while it draws.
    pub(super) cache: RefCell<HashMap<String, SessionCache>>,
    /// The chat the Evidence page shows, with its records.
    pub(super) page: Option<(String, Vec<EvidenceRecord>)>,
    /// Arguments of a `/spawn` agent's running calls.
    pub(super) running: HashMap<(u32, String), String>,
    /// The model each `/spawn` agent was started with.
    pub(super) agent_models: HashMap<u32, String>,
    pub(super) write_failed: bool,
    /// Spend and file records not yet taken by [`State::take_turn_records`].
    pub(super) feed: std::collections::VecDeque<serde_json::Value>,
}

impl EvidenceState {
    /// Deletes of an earlier run can no longer be undone: their ledgers go now.
    pub(crate) fn new(data_dir: &Path) -> Self {
        purge_deleted(data_dir);
        lumen_provider::record::prune_restore_points(data_dir);
        services::install();
        Self::default()
    }
}
