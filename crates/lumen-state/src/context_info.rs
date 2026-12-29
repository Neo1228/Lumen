//! Context accounting and the Context panel data: tokens used against the model window, the
//! bounded project memory files, retained tool calls and session usage. Pure reads over state.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use lumen_provider::{
    Role, TokenCounter, TokenEncoding, input_budget, model_info, output_reserve,
    provider_count_available,
};

use crate::State;
use crate::chat_context::{
    MemoryFile, applies_shake, base_system_prompt, is_live_summary, live_start,
    pinned_memory_files, replay_content, replayed_images,
};
use crate::model::RoleKind;
use crate::types::PickerKind;
use crate::util::truncate_output;

/// Fixed allowance for skills and small system sections not loaded here.
const SYSTEM_OVERHEAD_TOKENS: usize = 128;
/// Longest first line preview of a memory file in the Context panel.
const MEMORY_PREVIEW_CHARS: usize = 96;
/// Bounded number of cached remote count results.
const REMOTE_CACHE_CAP: usize = 32;
/// How long a prompt rests unchanged before a provider is asked to count it: not once per
/// keystroke or streamed token.
const REMOTE_IDLE: Duration = Duration::from_millis(800);
/// Newest messages whose content is hashed on every pass: a stream rewrites its reply in place.
const REHASHED_TAIL: usize = 4;
/// A failed remote count for an unchanged prompt is not retried for this long.
const REMOTE_RETRY_AFTER: Duration = Duration::from_secs(60);
/// A failed vocabulary download is not retried for this long.
const VOCAB_RETRY_AFTER: Duration = Duration::from_secs(600);
/// Fixed per-image allowance used alongside text token counts.
const IMAGE_TOKENS: usize = 1_024;

/// Current context usage for the selected model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContextUsage {
    /// Input tokens the next turn carries (system, memory, history, draft).
    pub used_tokens: usize,
    /// The selected model's context window in tokens.
    pub window_tokens: usize,
    /// Tokens held back for the model's answer.
    pub output_reserve: usize,
    /// Input tokens available for system, memory, history and the prompt.
    pub input_budget: usize,
    /// Whole percent used, clamped to 0..=100 for bars; `used_tokens > window_tokens` can exceed
    /// the real ratio, which `over_budget` reports.
    pub percent: u8,
    pub over_budget: bool,
    /// True when the text count came from a tokenizer or a provider count endpoint.
    pub exact: bool,
}

impl ContextUsage {
    /// Localized `exact` / `estimated` quality word for the context indicator.
    pub fn quality(&self) -> String {
        crate::i18n::tr(if self.exact {
            "context.kind.exact"
        } else {
            "context.kind.estimated"
        })
    }

    /// Compact label for the composer footer (`12.3k / 128k · exact`).
    pub fn label(&self) -> String {
        format!(
            "{} / {} · {}",
            format_context_tokens(self.used_tokens),
            format_context_tokens(self.window_tokens),
            self.quality()
        )
    }
}

/// Memory file facts shown in the Context panel (no file text body).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryFileInfo {
    pub name: String,
    pub display: String,
    pub path: String,
    pub bytes: usize,
    pub chars: usize,
    pub truncated: bool,
    pub preview: String,
    /// Estimated tokens it adds to every request.
    pub tokens: usize,
    /// Changed since it was approved; the approved version is sent.
    pub changed: bool,
}

impl From<&MemoryFile> for MemoryFileInfo {
    fn from(file: &MemoryFile) -> Self {
        let first = file
            .text
            .lines()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("")
            .trim();
        Self {
            name: file.name.clone(),
            display: file.display.clone(),
            path: file.path.clone(),
            bytes: file.bytes,
            chars: file.text.chars().count(),
            truncated: file.truncated,
            preview: truncate_output(first, MEMORY_PREVIEW_CHARS),
            tokens: 0,
            changed: file.changed,
        }
    }
}

/// Everything the Context panel lists, computed once per session/model/draft shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ContextSummary {
    pub provider: String,
    pub model: String,
    pub model_label: String,
    pub family: String,
    pub usage: ContextUsage,
    pub system_tokens: usize,
    pub memory_tokens: usize,
    pub history_tokens: usize,
    pub draft_tokens: usize,
    pub messages: usize,
    pub compacted: bool,
    pub omitted: usize,
    pub tool_calls: usize,
    pub memory_files: Vec<MemoryFileInfo>,
    pub session_tokens: u64,
    pub session_cached_tokens: u64,
    pub session_cost: f64,
}

/// One row of the Context panel: a stable key, a label, the value text and whether it should be
/// drawn in the warning color (over budget / truncated).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextPanelRow {
    pub key: String,
    pub label: String,
    pub value: String,
    pub emphasis: bool,
}

/// Compact token count for tight footer labels: `842`, `12.3k`, `128k`.
pub fn format_context_tokens(tokens: usize) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    if tokens < 100_000 {
        let whole = tokens / 1_000;
        let tenth = (tokens % 1_000) / 100;
        if tenth == 0 {
            format!("{whole}k")
        } else {
            format!("{whole}.{tenth}k")
        }
    } else {
        let rounded = ((tokens + 500) / 1_000) * 1_000;
        format!("{}k", rounded / 1_000)
    }
}

struct CacheKey {
    session_id: String,
    message_count: usize,
    updated: u64,
    last_len: usize,
    provider: String,
    model: String,
    draft_len: usize,
    cwd: PathBuf,
    mode: lumen_provider::HarnessMode,
}

struct UsageCache {
    key: CacheKey,
    summary: ContextSummary,
}

/// What the shake marks of one chat save, recounted when the chat or the model changes.
struct ShakenCache {
    key: (String, usize, u64, String, String),
    totals: (usize, usize),
}

struct MemoryCache {
    cwd: PathBuf,
    files: Vec<MemoryFile>,
}

struct RemoteJob {
    key: u64,
    /// Which endpoint was asked, by [`endpoint_of`].
    endpoint: u64,
    /// The image allowance the count endpoint does not include, added to its answer.
    image_tokens: usize,
    rx: Receiver<Result<usize, String>>,
}

#[derive(Default)]
struct RemoteState {
    cache: HashMap<u64, usize>,
    failed: Option<(u64, Instant)>,
    /// Endpoints whose last count failed (offline, rate limited) and when: no prompt is counted
    /// there again until [`REMOTE_RETRY_AFTER`] passed.
    down: HashMap<u64, Instant>,
    inflight: Option<RemoteJob>,
    /// The uncounted prompt and since when it has been unchanged.
    waiting: Option<(u64, Instant)>,
    /// Count the next uncounted prompt without waiting (it was just sent).
    now: bool,
}

#[derive(Default)]
struct VocabState {
    inflight: Option<(TokenEncoding, Receiver<Result<(), String>>)>,
    failed: Option<(TokenEncoding, Instant)>,
}

/// State-private caches plus the manual compaction busy flag.
pub(crate) struct ContextState {
    pub(crate) compacting: bool,
    /// The provider, model and effort each chat's last turn went with (its prompt cache is
    /// theirs: a change of any of them makes the cached history unusable).
    pub(crate) sent_to: HashMap<String, (String, String, lumen_provider::Effort)>,
    shaken: RefCell<Option<ShakenCache>>,
    /// Attached files being written to the spill store before they leave their chats.
    pub(crate) detaching: Vec<crate::chat_shake::DetachJob>,
    /// A test holds this to stall the writes.
    #[cfg(test)]
    pub(crate) detach_gate: Arc<std::sync::Mutex<()>>,
    usage: RefCell<Option<UsageCache>>,
    message_counts: RefCell<MessageCounts>,
    memory: RefCell<Option<MemoryCache>>,
    tokens: RefCell<Option<Arc<TokenCounter>>>,
    remote: RefCell<RemoteState>,
    vocab: RefCell<VocabState>,
}

impl Default for ContextState {
    fn default() -> Self {
        Self {
            compacting: false,
            sent_to: HashMap::new(),
            shaken: RefCell::new(None),
            detaching: Vec::new(),
            #[cfg(test)]
            detach_gate: Arc::default(),
            usage: RefCell::new(None),
            message_counts: RefCell::default(),
            memory: RefCell::new(None),
            tokens: RefCell::new(None),
            remote: RefCell::new(RemoteState::default()),
            vocab: RefCell::new(VocabState::default()),
        }
    }
}

impl ContextState {
    pub(crate) fn invalidate(&self) {
        *self.usage.borrow_mut() = None;
        *self.memory.borrow_mut() = None;
        *self.shaken.borrow_mut() = None;
    }

    /// Shared token counter for this state's data directory.
    fn token_counter(&self, data_dir: &Path) -> Arc<TokenCounter> {
        let mut slot = self.tokens.borrow_mut();
        if let Some(counter) = slot.as_ref() {
            return Arc::clone(counter);
        }
        let counter = Arc::new(TokenCounter::new(data_dir.to_path_buf()));
        *slot = Some(Arc::clone(&counter));
        counter
    }

    /// True while a remote count or vocabulary download is running.
    pub(crate) fn has_inflight(&self) -> bool {
        let remote = self.remote.borrow();
        remote.inflight.is_some()
            || remote.waiting.is_some()
            || self.vocab.borrow().inflight.is_some()
    }

    /// True once the waiting prompt has rested long enough; it then counts as due, so a chat
    /// that is no longer counted remotely leaves nothing behind.
    fn remote_rested(&self) -> bool {
        let mut state = self.remote.borrow_mut();
        let rested = state.inflight.is_none()
            && state
                .waiting
                .is_some_and(|(_, since)| since.elapsed() >= REMOTE_IDLE);
        if rested {
            state.waiting = None;
            state.now = true;
        }
        rested
    }

    /// Whether to ask for this prompt's count now. `now` skips the wait; otherwise the prompt
    /// has to stay the same for [`REMOTE_IDLE`].
    fn remote_due(&self, key: u64, now: bool) -> bool {
        let mut state = self.remote.borrow_mut();
        let failed = state
            .failed
            .as_ref()
            .is_some_and(|(failed, at)| *failed == key && at.elapsed() < REMOTE_RETRY_AFTER);
        if failed {
            state.waiting = None;
            return false;
        }
        let since = match state.waiting {
            Some((known, since)) if known == key => since,
            _ => Instant::now(),
        };
        let due = state.inflight.is_none() && (now || since.elapsed() >= REMOTE_IDLE);
        state.waiting = (!due).then_some((key, since));
        due
    }

    /// True while the count endpoint of `(provider, model)` is left alone after a failure; no
    /// prompt stays waiting for it.
    fn remote_down(&self, provider: &str, model: &str) -> bool {
        let mut state = self.remote.borrow_mut();
        let down = state
            .down
            .get(&endpoint_of(provider, model))
            .is_some_and(|at| at.elapsed() < REMOTE_RETRY_AFTER);
        if down {
            state.waiting = None;
        }
        down
    }

    /// Poll background count/download jobs; true when a cache or vocabulary changed.
    fn poll_background(&self) -> bool {
        let remote = self.poll_remote();
        let vocab = self.poll_vocab();
        remote || vocab
    }

    fn poll_remote(&self) -> bool {
        let mut state = self.remote.borrow_mut();
        let Some(job) = state.inflight.as_ref() else {
            return false;
        };
        let outcome = match job.rx.try_recv() {
            Ok(result) => Some((job.key, result)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some((
                job.key,
                Err(crate::i18n::tr("korean.msg.token_count_worker_stopped")),
            )),
        };
        let Some((key, result)) = outcome else {
            return false;
        };
        let (images, endpoint) = state
            .inflight
            .take()
            .map_or((0, 0), |job| (job.image_tokens, job.endpoint));
        match result {
            Ok(tokens) if tokens > 0 => {
                if state.cache.len() >= REMOTE_CACHE_CAP {
                    state.cache.clear();
                }
                state.cache.insert(key, tokens.saturating_add(images));
                state.failed = None;
                state.down.remove(&endpoint);
                true
            }
            Ok(_) => false,
            Err(_) => {
                state.failed = Some((key, Instant::now()));
                state.down.insert(endpoint, Instant::now());
                false
            }
        }
    }

    fn poll_vocab(&self) -> bool {
        let mut state = self.vocab.borrow_mut();
        let Some((encoding, rx)) = state.inflight.as_ref() else {
            return false;
        };
        let encoding = *encoding;
        let outcome = match rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(crate::i18n::tr(
                "korean.msg.vocabulary_download_worker_stopped",
            ))),
        };
        let Some(result) = outcome else {
            return false;
        };
        state.inflight = None;
        match result {
            Ok(()) => {
                state.failed = None;
                true
            }
            Err(_) => {
                state.failed = Some((encoding, Instant::now()));
                false
            }
        }
    }

    fn start_vocab(&self, encoding: TokenEncoding, counter: Arc<TokenCounter>) {
        let mut state = self.vocab.borrow_mut();
        if state.inflight.is_some() {
            return;
        }
        if state
            .failed
            .as_ref()
            .is_some_and(|(failed, at)| *failed == encoding && at.elapsed() < VOCAB_RETRY_AFTER)
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(crate::i18n::inherit(move || {
            let _ = tx.send(
                counter
                    .ensure_vocab(encoding)
                    .map_err(|err| err.to_string()),
            );
        }));
        state.inflight = Some((encoding, rx));
    }

    fn cached_remote(&self, key: u64) -> Option<usize> {
        self.remote.borrow().cache.get(&key).copied()
    }

    fn start_remote(
        &self,
        key: u64,
        provider: String,
        model: String,
        (system, messages, image_tokens): (String, Vec<(Role, String)>, usize),
    ) {
        let mut state = self.remote.borrow_mut();
        let (tx, rx) = mpsc::channel();
        let endpoint = endpoint_of(&provider, &model);
        std::thread::spawn(crate::i18n::inherit(move || {
            let result =
                lumen_provider::count_remote_provider(&provider, &model, &system, &messages)
                    .map_err(|err| err.to_string());
            let _ = tx.send(result);
        }));
        state.inflight = Some(RemoteJob {
            key,
            endpoint,
            image_tokens,
            rx,
        });
    }
}

impl State {
    /// Bounded project memory files for the active workspace (cached per workspace).
    pub(crate) fn memory_files(&self) -> Vec<MemoryFile> {
        let cached = self.chat.context.memory.borrow();
        if let Some(cache) = cached.as_ref()
            && cache.cwd == self.ws.cwd
        {
            return cache.files.clone();
        }
        drop(cached);
        let files = pinned_memory_files(&self.ws.cwd, &self.content_pins());
        *self.chat.context.memory.borrow_mut() = Some(MemoryCache {
            cwd: self.ws.cwd.clone(),
            files: files.clone(),
        });
        files
    }

    /// Estimated context usage for the selected model and the active session.
    pub fn context_usage(&self) -> ContextUsage {
        // Read every frame by the composer ring: a hit must not clone the whole summary.
        self.cached_usage()
            .unwrap_or_else(|| self.context_summary().usage)
    }

    fn cached_usage(&self) -> Option<ContextUsage> {
        if self.chat.context.poll_background() {
            *self.chat.context.usage.borrow_mut() = None;
        }
        let session = self.active_session();
        let cached = self.chat.context.usage.borrow();
        let cache = cached.as_ref()?;
        self.context_key_matches(
            &cache.key,
            session,
            session.map_or(0, |s| s.messages.len()),
            session.map_or(0, |s| s.updated),
            last_len(session),
        )
        .then_some(cache.summary.usage)
    }

    /// Open the Context panel (composer footer chip, `/context`).
    pub fn open_context_panel(&mut self) {
        // Reload memory files and usage when the panel opens.
        self.chat.context.invalidate();
        self.set_picker(PickerKind::Context);
    }

    /// Rows shown in the Context panel for the active session and model.
    pub fn context_panel_rows(&self) -> Vec<ContextPanelRow> {
        let summary = self.context_summary();
        let usage = summary.usage;
        let mut rows = vec![
            ContextPanelRow {
                key: "context.used".into(),
                label: crate::i18n::tr_source("Context used"),
                value: crate::i18n::tr_with(
                    "korean.context.tokens",
                    &[
                        ("used", &format_context_tokens(usage.used_tokens)),
                        ("window", &format_context_tokens(usage.window_tokens)),
                        ("percent", &usage.percent),
                        ("quality", &usage.quality()),
                    ],
                ),
                emphasis: usage.over_budget,
            },
            ContextPanelRow {
                key: "context.budget".into(),
                label: crate::i18n::tr_source("Input budget"),
                value: crate::i18n::tr_with(
                    "korean.context.input_reserved_for_output",
                    &[
                        ("input", &format_context_tokens(usage.input_budget)),
                        ("reserved", &format_context_tokens(usage.output_reserve)),
                    ],
                ),
                emphasis: usage.over_budget,
            },
            ContextPanelRow {
                key: "context.breakdown".into(),
                label: crate::i18n::tr_source("Breakdown"),
                value: crate::i18n::tr_with(
                    "korean.context.system_memory_history_draft",
                    &[
                        ("system", &summary.system_tokens),
                        ("memory", &summary.memory_tokens),
                        ("history", &summary.history_tokens),
                        ("draft", &summary.draft_tokens),
                    ],
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.session".into(),
                label: crate::i18n::tr_source("Transcript"),
                value: {
                    let mut value = crate::i18n::tr_with(
                        "korean.context.messages_tool_calls",
                        &[
                            ("messages", &summary.messages),
                            ("calls", &summary.tool_calls),
                        ],
                    );
                    if summary.compacted {
                        value = crate::i18n::tr_with(
                            "korean.context.summary_pinned",
                            &[("base", &value)],
                        );
                    }
                    if summary.omitted > 0 {
                        value = crate::i18n::tr_with(
                            "korean.context.window_notes",
                            &[("base", &value), ("n", &summary.omitted)],
                        );
                    }
                    value
                },
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.usage".into(),
                label: crate::i18n::tr_source(&crate::i18n::tr("korean.msg.session_usage")),
                value: crate::i18n::tr_with(
                    "korean.context.tokens_cached",
                    &[
                        ("tokens", &summary.session_tokens),
                        ("cached", &summary.session_cached_tokens),
                        ("cost", &format!("{:.4}", summary.session_cost)),
                    ],
                ),
                emphasis: false,
            },
            ContextPanelRow {
                key: "context.model".into(),
                label: crate::i18n::tr_source("Model"),
                value: crate::i18n::tr_with(
                    "korean.context.family_window",
                    &[
                        ("model", &summary.model_label),
                        ("family", &summary.family),
                        ("window", &format_context_tokens(usage.window_tokens)),
                    ],
                ),
                emphasis: false,
            },
        ];
        let (tokens, messages) = self.shaken_totals_cached();
        if messages > 0 {
            rows.push(ContextPanelRow {
                key: "context.shaken".into(),
                label: crate::i18n::tr("shake.panel.label"),
                value: crate::i18n::tr_args(
                    "shake.panel.value",
                    &[
                        (
                            "tokens",
                            crate::i18n::Arg::Str(&format_context_tokens(tokens)),
                        ),
                        ("messages", crate::i18n::Arg::Usize(messages)),
                    ],
                ),
                emphasis: false,
            });
        }
        push_memory_rows(&mut rows, &summary.memory_files);
        rows
    }

    /// `(tokens saved, messages)` of the shake marks in force on the chat on screen.
    fn shaken_totals_cached(&self) -> (usize, usize) {
        let Some(session) = self.active_session() else {
            return (0, 0);
        };
        let key = (
            session.id.clone(),
            session.messages.len(),
            session.updated,
            self.models.provider.clone(),
            self.models.model.clone(),
        );
        if let Some(cache) = self.chat.context.shaken.borrow().as_ref()
            && cache.key == key
        {
            return cache.totals;
        }
        let totals = crate::chat_shake::shaken_totals(
            &session.messages,
            &self.models.provider,
            &self.models.model,
        );
        *self.chat.context.shaken.borrow_mut() = Some(ShakenCache { key, totals });
        totals
    }

    fn context_key_matches(
        &self,
        key: &CacheKey,
        session: Option<&crate::model::Session>,
        message_count: usize,
        updated: u64,
        last_len: usize,
    ) -> bool {
        key.session_id == session.map(|s| s.id.as_str()).unwrap_or("")
            && key.message_count == message_count
            && key.updated == updated
            && key.last_len == last_len
            && key.provider == self.models.provider
            && key.model == self.models.model
            && key.draft_len == self.composer.draft.len()
            && key.cwd == self.ws.cwd
            && key.mode == self.models.mode
    }

    /// Tick hook: poll background count/download jobs and drop the summary cache when one landed.
    pub(crate) fn drain_context_jobs(&mut self) -> bool {
        let changed = self.chat.context.poll_background();
        let rested = self.chat.context.remote_rested();
        if changed || rested {
            *self.chat.context.usage.borrow_mut() = None;
        }
        if rested {
            // Recounting the chat on screen starts the request.
            self.context_usage();
        }
        changed
    }

    /// The prompt just sent is counted without waiting for it to rest.
    pub(crate) fn count_sent_prompt(&mut self) {
        self.chat.context.remote.borrow_mut().now = true;
        *self.chat.context.usage.borrow_mut() = None;
        self.context_usage();
    }

    /// Context panel facts for the active session and selected model.
    pub fn context_summary(&self) -> ContextSummary {
        if self.chat.context.poll_background() {
            *self.chat.context.usage.borrow_mut() = None;
        }
        let session = self.active_session();
        let message_count = session.map_or(0, |s| s.messages.len());
        let updated = session.map_or(0, |s| s.updated);
        let last_len = last_len(session);
        if let Some(cache) = self.chat.context.usage.borrow().as_ref()
            && self.context_key_matches(&cache.key, session, message_count, updated, last_len)
        {
            return cache.summary.clone();
        }

        let info = model_info(&self.models.provider, &self.models.model);
        let window_tokens = info.context_window;
        let reserve = output_reserve(window_tokens);
        let budget = input_budget(window_tokens);
        let base = base_system_prompt(&self.ws.cwd, self.models.mode, self.goal());
        let memory = self.memory_files();
        let breakdown = self.token_breakdown(session, &base, &memory);
        let system_tokens = breakdown.system;
        let memory_tokens = breakdown.memory;
        let history_tokens = breakdown.history;
        let draft_tokens = breakdown.draft;
        let used_tokens = breakdown.used;
        let percent = ((used_tokens.saturating_mul(100)) / window_tokens.max(1)).min(100) as u8;
        let usage = ContextUsage {
            used_tokens,
            window_tokens,
            output_reserve: reserve,
            input_budget: budget,
            percent,
            over_budget: used_tokens > budget,
            exact: breakdown.exact,
        };

        let (
            messages,
            compacted,
            omitted,
            tool_calls,
            session_tokens,
            session_cached_tokens,
            session_cost,
        ) = match session {
            Some(session) => {
                let compacted = session.messages.iter().any(is_live_summary);
                let omitted = session
                    .messages
                    .iter()
                    .filter(|msg| crate::chat_context::is_context_marker(msg))
                    .count();
                let tool_calls = session.messages.iter().map(|msg| msg.tools.len()).sum();
                let tokens = session.messages.iter().map(|msg| msg.tokens).sum();
                let cached = session.messages.iter().map(|msg| msg.cached_tokens).sum();
                let cost = session.messages.iter().map(|msg| msg.cost_usd).sum::<f64>() + 0.0;
                (
                    session.messages.len(),
                    compacted,
                    omitted,
                    tool_calls,
                    tokens,
                    cached,
                    cost,
                )
            }
            None => (0, false, 0, 0, 0, 0, 0.0),
        };
        let summary = ContextSummary {
            provider: self.models.provider.clone(),
            model: self.models.model.clone(),
            model_label: self.model_label(),
            family: info.family.name().to_owned(),
            usage,
            system_tokens,
            memory_tokens,
            history_tokens,
            draft_tokens,
            messages,
            compacted,
            omitted,
            tool_calls,
            memory_files: memory
                .iter()
                .map(|file| MemoryFileInfo {
                    tokens: lumen_provider::estimate_tokens(
                        &self.models.provider,
                        &self.models.model,
                        &file.text,
                    ),
                    ..MemoryFileInfo::from(file)
                })
                .collect(),
            session_tokens,
            session_cached_tokens,
            session_cost,
        };
        *self.chat.context.usage.borrow_mut() = Some(UsageCache {
            key: CacheKey {
                session_id: session.map(|s| s.id.clone()).unwrap_or_default(),
                message_count,
                updated,
                last_len,
                provider: self.models.provider.clone(),
                model: self.models.model.clone(),
                draft_len: self.composer.draft.len(),
                cwd: self.ws.cwd.clone(),
                mode: self.models.mode,
            },
            summary: summary.clone(),
        });
        summary
    }
}

struct TokenParts {
    system: usize,
    memory: usize,
    history: usize,
    draft: usize,
    used: usize,
    exact: bool,
}

impl State {
    /// Token counts for the system prompt, memory files, replayable history and draft, using
    /// exact BPE or a provider endpoint when available.
    fn token_breakdown(
        &self,
        session: Option<&crate::model::Session>,
        base: &str,
        memory: &[MemoryFile],
    ) -> TokenParts {
        let counter = self.chat.context.token_counter(&self.host.data_dir);
        let exact_encoding = counter.encoding_for(&self.models.provider, &self.models.model);
        let exact_vocab = exact_encoding.is_some_and(|encoding| counter.vocab_ready(encoding));
        let count_tokens = |text: &str| {
            counter
                .count_text(&self.models.provider, &self.models.model, text)
                .tokens
        };
        let system = count_tokens(base).saturating_add(SYSTEM_OVERHEAD_TOKENS);
        let memory_tokens: usize = memory
            .iter()
            .map(|file| count_tokens(&file.text))
            .sum::<usize>()
            .saturating_add(memory.len() * 12);
        let mut counts = self.chat.context.message_counts.borrow_mut();
        let mut scope = DefaultHasher::new();
        (&self.models.provider, &self.models.model, exact_vocab).hash(&mut scope);
        session.map(|session| &session.id).hash(&mut scope);
        counts.reset_for(scope.finish());
        counts.begin(session.map_or((0, 0), |s| (s.messages.len(), s.updated)));
        let shake = applies_shake(&self.models.provider);
        // What the replayed history is made of, for the remote count's cache.
        let mut replayed = DefaultHasher::new();
        let history = session.map_or(0, |session| {
            // Rows a compaction summarized are not sent, so they do not count.
            session
                .messages
                .iter()
                .enumerate()
                .skip(live_start(&session.messages))
                .filter(|(_, msg)| !msg.error)
                .filter(|(_, msg)| match msg.role {
                    RoleKind::User => true,
                    RoleKind::Assistant => !msg.text.trim().is_empty() || !msg.tools.is_empty(),
                    RoleKind::System => is_live_summary(msg),
                })
                .map(|(index, msg)| {
                    let tail = index + REHASHED_TAIL >= session.messages.len();
                    let (hash, tokens) = counts.get_or_count(index, msg, tail, || {
                        count_tokens(&replay_content(msg, shake))
                    });
                    let images = replayed_images(msg, shake);
                    (msg.role as u8, hash, images).hash(&mut replayed);
                    tokens.saturating_add(images.saturating_mul(IMAGE_TOKENS))
                })
                .sum()
        });
        let draft = count_tokens(&self.composer.draft);
        let used = system
            .saturating_add(memory_tokens)
            .saturating_add(history)
            .saturating_add(draft);
        let mut parts = TokenParts {
            system,
            memory: memory_tokens,
            history,
            draft,
            used,
            exact: exact_vocab,
        };
        self.apply_remote_count(base, memory, replayed.finish(), &mut parts);
        self.maybe_autoload_vocab(&counter, exact_encoding, exact_vocab, parts.exact);
        parts
    }

    /// Replace the estimate with the provider's own count of this prompt when there is one. The
    /// prompt itself is built only when a count is requested.
    fn apply_remote_count(
        &self,
        base: &str,
        memory: &[MemoryFile],
        replayed: u64,
        parts: &mut TokenParts,
    ) {
        let now = std::mem::take(&mut self.chat.context.remote.borrow_mut().now);
        if parts.exact || !provider_count_available(&self.models.provider) {
            return;
        }
        if parts.history == 0 && self.composer.draft.trim().is_empty() {
            return;
        }
        let key = self.remote_key(base, memory, replayed);
        let Some(measured) = self.chat.context.cached_remote(key) else {
            let installed = self
                .models
                .providers
                .find(&self.models.provider, &self.models.model)
                .is_some_and(|spec| spec.available);
            if installed
                && !self
                    .chat
                    .context
                    .remote_down(&self.models.provider, &self.models.model)
                && self.chat.context.remote_due(key, now)
            {
                let prompt = self.remote_prompt(base, memory);
                if !prompt.1.is_empty() {
                    self.chat.context.start_remote(
                        key,
                        self.models.provider.clone(),
                        self.models.model.clone(),
                        prompt,
                    );
                }
            }
            return;
        };
        self.chat.context.remote.borrow_mut().waiting = None;
        let scaled = scale_breakdown(
            [parts.system, parts.memory, parts.history, parts.draft],
            parts.used,
            measured,
        );
        parts.system = scaled[0];
        parts.memory = scaled[1];
        parts.history = scaled[2];
        parts.draft = scaled[3];
        parts.used = measured;
        parts.exact = true;
    }

    fn maybe_autoload_vocab(
        &self,
        counter: &Arc<TokenCounter>,
        encoding: Option<TokenEncoding>,
        exact_vocab: bool,
        exact: bool,
    ) {
        if exact || exact_vocab {
            return;
        }
        let Some(encoding) = encoding else {
            return;
        };
        let installed = self
            .models
            .providers
            .find(&self.models.provider, &self.models.model)
            .is_some_and(|spec| spec.available);
        if installed {
            self.chat.context.start_vocab(encoding, Arc::clone(counter));
        }
    }

    /// Identifies the prompt a remote count would send, from hashes already at hand.
    fn remote_key(&self, base: &str, memory: &[MemoryFile], replayed: u64) -> u64 {
        let mut key = DefaultHasher::new();
        (
            &self.models.provider,
            &self.models.model,
            base,
            replayed,
            &self.composer.draft,
        )
            .hash(&mut key);
        for file in memory {
            (&file.display, &file.text).hash(&mut key);
        }
        key.finish()
    }

    /// System text and normalized user/assistant messages for a provider count endpoint,
    /// plus the fixed image-token allowance for the visible history.
    fn remote_prompt(
        &self,
        base: &str,
        memory: &[MemoryFile],
    ) -> (String, Vec<(Role, String)>, usize) {
        let mut system = base.to_owned();
        for file in memory {
            system.push_str(&format!(
                "\n\nWorkspace instructions from {}:\n{}",
                file.display, file.text
            ));
        }
        let mut messages: Vec<(Role, String)> = Vec::new();
        let mut image_tokens = 0usize;
        let shake = applies_shake(&self.models.provider);
        if let Some(session) = self.active_session() {
            for msg in session.messages.iter().skip(live_start(&session.messages)) {
                if msg.error {
                    continue;
                }
                let role = match msg.role {
                    RoleKind::User => Role::User,
                    RoleKind::Assistant if !msg.text.trim().is_empty() || !msg.tools.is_empty() => {
                        Role::Assistant
                    }
                    RoleKind::System if is_live_summary(msg) => Role::System,
                    _ => continue,
                };
                let content = replay_content(msg, shake);
                if content.trim().is_empty() {
                    continue;
                }
                image_tokens = image_tokens
                    .saturating_add(replayed_images(msg, shake).saturating_mul(IMAGE_TOKENS));
                push_remote_message(&mut messages, role, content);
            }
        }
        if !self.composer.draft.trim().is_empty() {
            push_remote_message(&mut messages, Role::User, self.composer.draft.clone());
        }
        (system, messages, image_tokens)
    }

    /// Calibrate the heuristic against measured provider input tokens from a completed turn.
    pub(crate) fn record_token_calibration(&self, measured_input: u64) {
        if measured_input == 0 || self.models.provider == "fake" {
            return;
        }
        let usage = self.context_summary().usage;
        if usage.exact {
            return;
        }
        let counter = self.chat.context.token_counter(&self.host.data_dir);
        if counter.record_measured(
            &self.models.provider,
            &self.models.model,
            usage.used_tokens,
            measured_input as usize,
        ) {
            *self.chat.context.message_counts.borrow_mut() = MessageCounts::default();
            *self.chat.context.usage.borrow_mut() = None;
        }
    }
}

/// Size of the newest message: what a stream grows between two summaries.
fn last_len(session: Option<&crate::model::Session>) -> usize {
    session
        .and_then(|s| s.messages.last())
        .map_or(0, |msg| msg.text.len() + msg.tools.len())
}

/// Token counts of the replayed messages, so a change recounts only what it touched. Row `i`
/// holds message `i` for the tokenizer and chat named by `scope`.
///
/// Hashing a long history on every keystroke costs more than the counting it saves, so a row
/// is trusted by its [`stamp`] while the chat keeps its length and update time; the newest rows
/// are always hashed.
#[derive(Default)]
pub(crate) struct MessageCounts {
    scope: u64,
    /// Message count and update time of the last pass.
    seen: (usize, u64),
    trusted: bool,
    rows: Vec<CountRow>,
}

#[derive(Clone, Copy, Default)]
struct CountRow {
    stamp: u64,
    hash: u64,
    tokens: usize,
}

impl MessageCounts {
    fn reset_for(&mut self, scope: u64) {
        if self.scope != scope {
            self.scope = scope;
            self.rows.clear();
        }
    }

    fn begin(&mut self, seen: (usize, u64)) {
        self.trusted = self.seen == seen;
        self.seen = seen;
    }

    /// `(content hash, tokens)` of message `index`; `rehash` forces reading its content.
    fn get_or_count(
        &mut self,
        index: usize,
        msg: &crate::model::Msg,
        rehash: bool,
        count: impl FnOnce() -> usize,
    ) -> (u64, usize) {
        let stamp = stamp(msg);
        let known = self.rows.get(index).copied();
        if let Some(row) = known
            && self.trusted
            && !rehash
            && row.stamp == stamp
        {
            return (row.hash, row.tokens);
        }
        let hash = replay_hash(msg);
        let tokens = match known {
            Some(row) if row.hash == hash => row.tokens,
            _ => count(),
        };
        if self.rows.len() <= index {
            self.rows.resize(index + 1, CountRow::default());
        }
        if let Some(row) = self.rows.get_mut(index) {
            *row = CountRow {
                stamp,
                hash,
                tokens,
            };
        }
        (hash, tokens)
    }
}

/// Where each thing [`replay_content`] reads lives and how long it is, without reading it: an
/// appended, replaced or newly marked part changes this.
fn stamp(msg: &crate::model::Msg) -> u64 {
    let mut hash = 1u64;
    let mut mix = |value: usize| {
        hash = (hash ^ value as u64)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            .rotate_left(29);
    };
    let mut text = |part: &str| {
        mix(part.as_ptr().addr());
        mix(part.len());
    };
    text(&msg.text);
    text(msg.attached.as_deref().unwrap_or_default());
    for tool in &msg.tools {
        for part in [
            &tool.name,
            &tool.detail,
            &tool.status,
            &tool.result,
            &tool.id,
            &tool.parent,
        ] {
            text(part);
        }
    }
    mix(msg.tools.len());
    mix(usize::from(msg.shake.tools) | usize::from(msg.shake.images) << 1);
    mix(msg.shake.blocks_over as usize);
    hash
}

/// Hash of everything [`replay_content`] reads. Four independent lanes over 32-byte blocks keep
/// it at memory speed for a transcript of many megabytes.
fn replay_hash(msg: &crate::model::Msg) -> u64 {
    let mut hash = hash_bytes(1, msg.text.as_bytes());
    // Only what is set is mixed in: a plain message keeps the hash it had.
    if let Some(attached) = &msg.attached {
        hash = hash_bytes(hash, attached.as_bytes());
    }
    if !msg.shake.is_none() {
        let mark = [u8::from(msg.shake.tools), u8::from(msg.shake.images)];
        hash = hash_bytes(hash, &mark);
        hash = hash_bytes(hash, &msg.shake.blocks_over.to_le_bytes());
    }
    for tool in &msg.tools {
        for part in [
            &tool.name,
            &tool.detail,
            &tool.status,
            &tool.result,
            &tool.id,
            &tool.parent,
        ] {
            hash = hash_bytes(hash, part.as_bytes());
        }
    }
    hash
}

fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
    const MUL: u64 = 0x9e37_79b9_7f4a_7c15;
    let step = |lane: u64, word: u64| (lane ^ word).wrapping_mul(MUL).rotate_left(29);
    let mut lanes = [seed, seed ^ MUL, seed.wrapping_add(MUL), !seed];
    let (blocks, rest) = bytes.as_chunks::<32>();
    for block in blocks {
        let (words, _) = block.as_chunks::<8>();
        for (lane, word) in lanes.iter_mut().zip(words) {
            *lane = step(*lane, u64::from_le_bytes(*word));
        }
    }
    let mut tail = [0u8; 32];
    for (to, from) in tail.iter_mut().zip(rest) {
        *to = *from;
    }
    let (words, _) = tail.as_chunks::<8>();
    for (lane, word) in lanes.iter_mut().zip(words) {
        *lane = step(*lane, u64::from_le_bytes(*word));
    }
    lanes
        .iter()
        .fold(step(seed, bytes.len() as u64), |hash, lane| {
            step(hash, *lane)
        })
}

fn endpoint_of(provider: &str, model: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    (provider, model).hash(&mut hash);
    hash.finish()
}

fn push_remote_message(messages: &mut Vec<(Role, String)>, role: Role, content: String) {
    if let Some((last_role, last_content)) = messages.last_mut()
        && *last_role == role
    {
        last_content.push_str("\n\n");
        last_content.push_str(&content);
        return;
    }
    messages.push((role, content));
}

/// Split a measured total across the four estimate buckets in proportion to their estimates.
fn scale_breakdown(parts: [usize; 4], total_est: usize, measured: usize) -> [usize; 4] {
    if total_est == 0 {
        return [measured, 0, 0, 0];
    }
    let mut out = [0usize; 4];
    let mut assigned = 0usize;
    for (index, part) in parts.iter().enumerate() {
        let scaled = part.saturating_mul(measured) / total_est;
        if let Some(slot) = out.get_mut(index) {
            *slot = scaled;
            assigned = assigned.saturating_add(scaled);
        }
    }
    if let Some((index, _)) = parts.iter().enumerate().max_by_key(|(_, value)| **value)
        && let Some(slot) = out.get_mut(index)
    {
        *slot = slot.saturating_add(measured.saturating_sub(assigned));
    }
    out
}

/// The Context panel rows for the project memory files.
fn push_memory_rows(rows: &mut Vec<ContextPanelRow>, files: &[MemoryFileInfo]) {
    if files.is_empty() {
        rows.push(ContextPanelRow {
            key: "context.memory.none".into(),
            label: crate::i18n::tr_source(&crate::i18n::tr("korean.msg.memory_files")),
            value: crate::i18n::tr(
                "korean.context.no_lumen_md_agents_md_or_claude_md_up_to_the_rep",
            ),
            emphasis: false,
        });
    } else {
        for (index, file) in files.iter().enumerate() {
            let mut value = crate::i18n::tr_with(
                "korean.context.bytes",
                &[("file", &file.display), ("bytes", &file.bytes)],
            );
            if file.truncated {
                value = crate::i18n::tr_with("korean.context.truncated", &[("base", &value)]);
            }
            value = crate::i18n::tr_with(
                "sidebar_home.pins.memory_cost",
                &[
                    ("base", &value),
                    ("tokens", &format_context_tokens(file.tokens)),
                ],
            );
            if file.changed {
                value = crate::i18n::tr_with("sidebar_home.pins.memory_held", &[("base", &value)]);
            }
            if !file.preview.is_empty() {
                value.push_str(&format!(" — {}", file.preview));
            }
            rows.push(ContextPanelRow {
                key: format!("context.memory.{index}"),
                label: crate::i18n::tr("korean.context.memory_file"),
                value,
                emphasis: file.truncated || file.changed,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> lumen_core::testutil::TestDir {
        lumen_core::testutil::TestDir::with_prefix("lumen-context", tag)
    }

    fn plant_o200k(dir: &Path) {
        let mut text = String::new();
        for b in 0..=255u16 {
            text.push_str(&format!(
                "{} {}\n",
                lumen_core::testutil::base64(&[b as u8]),
                b
            ));
        }
        text.push_str(&format!("{} 256\n", lumen_core::testutil::base64(b"hi")));
        let path = lumen_provider::vocab_path(TokenEncoding::O200k, dir);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn indicator_is_exact_when_the_vocabulary_is_installed_and_estimated_otherwise() {
        let dir = temp_dir("indicator-exact");
        plant_o200k(&dir);
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.models.provider = "opengateway".into();
        state.models.model = "gpt-5".into();
        state.composer.draft = "hi there".into();
        let summary = state.context_summary();
        assert!(
            summary.usage.exact,
            "installed o200k vocab gives exact count"
        );
        assert!(
            summary.usage.label().contains("exact"),
            "{}",
            summary.usage.label()
        );
        let rows = state.context_panel_rows();
        let used = rows
            .iter()
            .find(|row| row.key == "context.used")
            .expect("context.used row");
        assert!(used.value.contains("exact"), "{}", used.value);

        let other = temp_dir("indicator-estimated");
        let mut state = State::new_with_data_dir(other.to_path_buf());
        state.models.provider = "opengateway".into();
        state.models.model = "gpt-5".into();
        state.composer.draft = "hi there".into();
        let summary = state.context_summary();
        assert!(
            !summary.usage.exact,
            "missing vocab falls back to estimated"
        );
        assert!(
            summary.usage.label().contains("estimated"),
            "{}",
            summary.usage.label()
        );
    }

    #[test]
    fn remote_key_changes_with_model_text_and_history() {
        let dir = temp_dir("remote-key");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.models.provider = "anthropic".into();
        state.models.model = "claude-sonnet-5-6".into();
        let base = state.remote_key("sys", &[], 1);
        assert_eq!(base, state.remote_key("sys", &[], 1));
        assert_ne!(base, state.remote_key("other", &[], 1));
        assert_ne!(base, state.remote_key("sys", &[], 2), "history changed");
        state.composer.draft = "hello".into();
        assert_ne!(base, state.remote_key("sys", &[], 1));
        state.composer.draft.clear();
        state.models.model = "claude-opus-5-6".into();
        assert_ne!(base, state.remote_key("sys", &[], 1));
    }

    #[test]
    fn a_remote_count_waits_until_the_prompt_rests_or_is_sent() {
        let context = ContextState::default();
        assert!(!context.remote_due(1, false), "typing has not paused");
        assert!(context.has_inflight(), "the host keeps ticking until then");
        assert!(!context.remote_rested());
        // Another key: the wait starts over.
        assert!(!context.remote_due(2, false));
        let past = Instant::now().checked_sub(REMOTE_IDLE).unwrap();
        context.remote.borrow_mut().waiting = Some((2, past));
        assert!(context.remote_due(2, false));
        assert!(!context.has_inflight());
        // A sent prompt is counted at once, and a rested one leaves nothing waiting.
        assert!(context.remote_due(3, true));
        context.remote.borrow_mut().waiting = Some((4, past));
        assert!(context.remote_rested());
        assert!(!context.has_inflight());
        context.remote.borrow_mut().failed = Some((5, Instant::now()));
        assert!(
            !context.remote_due(5, true),
            "a failed prompt is left alone"
        );
        assert!(!context.has_inflight());
    }

    #[test]
    fn a_remote_count_leaves_compacted_rows_out() {
        let dir = temp_dir("remote-compacted");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.new_session();
        state.active_session_mut().unwrap().messages = vec![
            crate::model::Msg::user("summarized away"),
            crate::model::Msg::system(crate::chat_compact::pinned_summary("the summary")),
            crate::model::Msg::user("still sent"),
        ];
        let (_, messages, _) = state.remote_prompt("base", &[]);
        let prompt: String = messages.iter().map(|(_, text)| text.as_str()).collect();
        assert!(prompt.contains("the summary") && prompt.contains("still sent"));
        assert!(!prompt.contains("summarized away"), "{prompt}");
    }

    #[test]
    fn a_failed_count_endpoint_is_left_alone_for_every_prompt() {
        let context = ContextState::default();
        let (tx, rx) = mpsc::channel();
        tx.send(Err("offline".to_owned())).unwrap();
        context.remote.borrow_mut().inflight = Some(RemoteJob {
            key: 1,
            endpoint: endpoint_of("anthropic", "a"),
            image_tokens: 0,
            rx,
        });
        context.poll_background();
        context.remote.borrow_mut().waiting = Some((2, Instant::now()));
        assert!(context.remote_down("anthropic", "a"), "the next prompt too");
        assert!(!context.has_inflight(), "nothing stays waiting for it");
        assert!(
            !context.remote_down("anthropic", "b"),
            "another model is asked"
        );
    }

    /// The counts after any edit equal those of a state that never cached anything.
    #[test]
    fn cached_message_counts_match_a_fresh_count_after_edits() {
        let dir = temp_dir("counts-identical");
        let history: Vec<crate::model::Msg> = (0..12)
            .map(|i| {
                let mut msg = crate::model::Msg::assistant(format!("turn {i} reads a file"));
                msg.tools.push(lumen_core::session::ToolNote {
                    name: "read".into(),
                    detail: "read notes".into(),
                    status: "completed".into(),
                    result: "alpha beta ".repeat(40),
                    id: String::new(),
                    parent: String::new(),
                });
                msg
            })
            .collect();
        let count = |state: &State| {
            *state.chat.context.usage.borrow_mut() = None;
            state.context_summary().history_tokens
        };
        let state_with = |messages: &[crate::model::Msg]| {
            let mut state = State::new_with_data_dir(dir.to_path_buf());
            state.models.provider = "opengateway".into();
            state.models.model = "deepseek/deepseek-v4.1-flash-eco".into();
            state.chats.sessions[0].messages = messages.to_vec();
            state
        };
        let mut state = state_with(&history);
        let first = count(&state);
        // Early messages (outside the rehashed tail), edited without the chat saying so.
        state.chats.sessions[0].messages[1]
            .text
            .push_str(" and more words than before");
        state.chats.sessions[0].messages[2].tools[0].result = "gamma delta epsilon ".repeat(90);
        state.chats.sessions[0].messages[3].shake.tools = true;
        let edited = count(&state);
        assert_ne!(edited, first);
        assert_eq!(
            edited,
            count(&state_with(&state.chats.sessions[0].messages))
        );
        // The newest reply rewritten in place at the same length.
        let last = &mut state.chats.sessions[0].messages[11].tools[0].result;
        let len = last.len();
        last.clear();
        last.push_str(&"x".repeat(len));
        assert_eq!(
            count(&state),
            count(&state_with(&state.chats.sessions[0].messages))
        );
    }

    #[test]
    fn measured_usage_calibrates_the_heuristic_and_stays_estimated() {
        let dir = temp_dir("calibrate");
        let mut state = State::new_with_data_dir(dir.to_path_buf());
        state.models.provider = "opengateway".into();
        state.models.model = "deepseek/deepseek-v4.1-flash-eco".into();
        state.composer.draft = "word ".repeat(300);
        let before = state.context_summary();
        assert!(!before.usage.exact);
        let heuristic = before.usage.used_tokens;
        assert!(heuristic >= 200, "heuristic {heuristic}");
        state.record_token_calibration((heuristic * 2) as u64);
        let after = state.context_summary();
        assert!(!after.usage.exact);
        assert!(after.usage.used_tokens > before.usage.used_tokens);
        assert!(lumen_provider::TokenCalibration::path(&dir).exists());
    }
}
