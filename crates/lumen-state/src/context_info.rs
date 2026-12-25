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
use crate::chat_context::{MemoryFile, base_system_prompt, load_memory_files, replay_content};
use crate::model::{RoleKind, is_compact_summary};
use crate::types::PickerKind;
use crate::util::truncate_output;

/// Fixed allowance for skills and small system sections not loaded here.
const SYSTEM_OVERHEAD_TOKENS: usize = 128;
/// Longest first line preview of a memory file in the Context panel.
const MEMORY_PREVIEW_CHARS: usize = 96;
/// Bounded number of cached remote count results.
const REMOTE_CACHE_CAP: usize = 32;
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

struct MemoryCache {
    cwd: PathBuf,
    files: Vec<MemoryFile>,
}

struct RemoteJob {
    key: u64,
    rx: Receiver<Result<usize, String>>,
}

#[derive(Default)]
struct RemoteState {
    cache: HashMap<u64, usize>,
    failed: Option<(u64, Instant)>,
    inflight: Option<RemoteJob>,
}

#[derive(Default)]
struct VocabState {
    inflight: Option<(TokenEncoding, Receiver<Result<(), String>>)>,
    failed: Option<(TokenEncoding, Instant)>,
}

/// State-private caches plus the manual compaction busy flag.
pub(crate) struct ContextState {
    pub(crate) compacting: bool,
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
        self.remote.borrow().inflight.is_some() || self.vocab.borrow().inflight.is_some()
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
        state.inflight = None;
        match result {
            Ok(tokens) if tokens > 0 => {
                if state.cache.len() >= REMOTE_CACHE_CAP {
                    state.cache.clear();
                }
                state.cache.insert(key, tokens);
                state.failed = None;
                true
            }
            Ok(_) => false,
            Err(_) => {
                state.failed = Some((key, Instant::now()));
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
        system: String,
        messages: Vec<(Role, String)>,
    ) {
        let mut state = self.remote.borrow_mut();
        if state.cache.contains_key(&key) || state.inflight.is_some() {
            return;
        }
        if state
            .failed
            .as_ref()
            .is_some_and(|(failed, at)| *failed == key && at.elapsed() < REMOTE_RETRY_AFTER)
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(crate::i18n::inherit(move || {
            let result =
                lumen_provider::count_remote_provider(&provider, &model, &system, &messages)
                    .map_err(|err| err.to_string());
            let _ = tx.send(result);
        }));
        state.inflight = Some(RemoteJob { key, rx });
    }
}

impl State {
    /// Bounded project memory files for the active workspace (cached per workspace).
    pub(crate) fn memory_files(&self) -> Vec<MemoryFile> {
        let cached = self.context.memory.borrow();
        if let Some(cache) = cached.as_ref()
            && cache.cwd == self.cwd
        {
            return cache.files.clone();
        }
        drop(cached);
        let files = load_memory_files(&self.cwd);
        *self.context.memory.borrow_mut() = Some(MemoryCache {
            cwd: self.cwd.clone(),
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
        if self.context.poll_background() {
            *self.context.usage.borrow_mut() = None;
        }
        let session = self.active_session();
        let cached = self.context.usage.borrow();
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
        self.context.invalidate();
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
        push_memory_rows(&mut rows, &summary.memory_files);
        rows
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
            && key.provider == self.provider
            && key.model == self.model
            && key.draft_len == self.draft.len()
            && key.cwd == self.cwd
            && key.mode == self.mode
    }

    /// Tick hook: poll background count/download jobs and drop the summary cache when one landed.
    pub(crate) fn drain_context_jobs(&mut self) -> bool {
        let changed = self.context.poll_background();
        if changed {
            *self.context.usage.borrow_mut() = None;
        }
        changed
    }

    /// Context panel facts for the active session and selected model.
    pub fn context_summary(&self) -> ContextSummary {
        if self.context.poll_background() {
            *self.context.usage.borrow_mut() = None;
        }
        let session = self.active_session();
        let message_count = session.map_or(0, |s| s.messages.len());
        let updated = session.map_or(0, |s| s.updated);
        let last_len = last_len(session);
        if let Some(cache) = self.context.usage.borrow().as_ref()
            && self.context_key_matches(&cache.key, session, message_count, updated, last_len)
        {
            return cache.summary.clone();
        }

        let info = model_info(&self.provider, &self.model);
        let window_tokens = info.context_window;
        let reserve = output_reserve(window_tokens);
        let budget = input_budget(window_tokens);
        let base = base_system_prompt(&self.cwd, self.mode, self.goal());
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
                let compacted = session
                    .messages
                    .iter()
                    .any(|msg| msg.role == RoleKind::System && is_compact_summary(&msg.text));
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
            provider: self.provider.clone(),
            model: self.model.clone(),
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
            memory_files: memory.iter().map(MemoryFileInfo::from).collect(),
            session_tokens,
            session_cached_tokens,
            session_cost,
        };
        *self.context.usage.borrow_mut() = Some(UsageCache {
            key: CacheKey {
                session_id: session.map(|s| s.id.clone()).unwrap_or_default(),
                message_count,
                updated,
                last_len,
                provider: self.provider.clone(),
                model: self.model.clone(),
                draft_len: self.draft.len(),
                cwd: self.cwd.clone(),
                mode: self.mode,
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
        let counter = self.context.token_counter(&self.data_dir);
        let exact_encoding = counter.encoding_for(&self.provider, &self.model);
        let exact_vocab = exact_encoding.is_some_and(|encoding| counter.vocab_ready(encoding));
        let count_tokens =
            |text: &str| counter.count_text(&self.provider, &self.model, text).tokens;
        let system = count_tokens(base).saturating_add(SYSTEM_OVERHEAD_TOKENS);
        let memory_tokens: usize = memory
            .iter()
            .map(|file| count_tokens(&file.text))
            .sum::<usize>()
            .saturating_add(memory.len() * 12);
        let mut counts = self.context.message_counts.borrow_mut();
        let mut scope = DefaultHasher::new();
        (&self.provider, &self.model, exact_vocab).hash(&mut scope);
        counts.reset_for(scope.finish());
        let history = session.map_or(0, |session| {
            session
                .messages
                .iter()
                .enumerate()
                .filter(|(_, msg)| !msg.error)
                .filter(|(_, msg)| match msg.role {
                    RoleKind::User => true,
                    RoleKind::Assistant => !msg.text.trim().is_empty() || !msg.tools.is_empty(),
                    RoleKind::System => {
                        !msg.text.trim().is_empty() && is_compact_summary(&msg.text)
                    }
                })
                .map(|(index, msg)| {
                    counts
                        .get_or_count(index, replay_hash(msg), || {
                            count_tokens(&replay_content(msg))
                        })
                        .saturating_add(msg.images.len().saturating_mul(IMAGE_TOKENS))
                })
                .sum()
        });
        let draft = count_tokens(&self.draft);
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
        self.apply_remote_count(base, memory, &mut parts);
        self.maybe_autoload_vocab(&counter, exact_encoding, exact_vocab, parts.exact);
        parts
    }

    fn apply_remote_count(&self, base: &str, memory: &[MemoryFile], parts: &mut TokenParts) {
        if parts.exact || !provider_count_available(&self.provider) {
            return;
        }
        let (system, messages, image_tokens) = self.remote_prompt(base, memory);
        if messages.is_empty() {
            return;
        }
        let key = remote_fingerprint(&self.provider, &self.model, &system, &messages);
        let measured = self.context.cached_remote(key).or_else(|| {
            let installed = self
                .providers
                .find(&self.provider, &self.model)
                .is_some_and(|spec| spec.available);
            if installed {
                self.context.start_remote(
                    key,
                    self.provider.clone(),
                    self.model.clone(),
                    system,
                    messages,
                );
            }
            None
        });
        let Some(measured) = measured else {
            return;
        };
        let measured = measured.saturating_add(image_tokens);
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
            .providers
            .find(&self.provider, &self.model)
            .is_some_and(|spec| spec.available);
        if installed {
            self.context.start_vocab(encoding, Arc::clone(counter));
        }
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
        if let Some(session) = self.active_session() {
            for msg in &session.messages {
                if msg.error {
                    continue;
                }
                let role = match msg.role {
                    RoleKind::User => Role::User,
                    RoleKind::Assistant if !msg.text.trim().is_empty() || !msg.tools.is_empty() => {
                        Role::Assistant
                    }
                    RoleKind::System
                        if !msg.text.trim().is_empty() && is_compact_summary(&msg.text) =>
                    {
                        Role::System
                    }
                    _ => continue,
                };
                let content = replay_content(msg);
                if content.trim().is_empty() {
                    continue;
                }
                image_tokens =
                    image_tokens.saturating_add(msg.images.len().saturating_mul(IMAGE_TOKENS));
                push_remote_message(&mut messages, role, content);
            }
        }
        if !self.draft.trim().is_empty() {
            push_remote_message(&mut messages, Role::User, self.draft.clone());
        }
        (system, messages, image_tokens)
    }

    /// Calibrate the heuristic against measured provider input tokens from a completed turn.
    pub(crate) fn record_token_calibration(&self, measured_input: u64) {
        if measured_input == 0 || self.provider == "fake" {
            return;
        }
        let usage = self.context_summary().usage;
        if usage.exact {
            return;
        }
        let counter = self.context.token_counter(&self.data_dir);
        if counter.record_measured(
            &self.provider,
            &self.model,
            usage.used_tokens,
            measured_input as usize,
        ) {
            *self.context.message_counts.borrow_mut() = MessageCounts::default();
            *self.context.usage.borrow_mut() = None;
        }
    }
}

/// Size of the newest message: what a stream grows between two summaries.
fn last_len(session: Option<&crate::model::Session>) -> usize {
    session
        .and_then(|s| s.messages.last())
        .map_or(0, |msg| msg.text.len() + msg.tools.len())
}

/// Token counts of the replayed messages, so a stream delta recounts only the message it grew.
/// Row `i` holds message `i`'s content hash and count for the tokenizer named by `scope`.
#[derive(Default)]
pub(crate) struct MessageCounts {
    scope: u64,
    rows: Vec<(u64, usize)>,
}

impl MessageCounts {
    fn reset_for(&mut self, scope: u64) {
        if self.scope != scope {
            self.scope = scope;
            self.rows.clear();
        }
    }

    fn get_or_count(&mut self, index: usize, hash: u64, count: impl FnOnce() -> usize) -> usize {
        match self.rows.get(index) {
            Some((known, tokens)) if *known == hash => *tokens,
            _ => {
                let tokens = count();
                if self.rows.len() <= index {
                    self.rows.resize(index + 1, (0, 0));
                }
                if let Some(row) = self.rows.get_mut(index) {
                    *row = (hash, tokens);
                }
                tokens
            }
        }
    }
}

/// Hash of everything [`replay_content`] reads. Four independent lanes over 32-byte blocks keep
/// it at memory speed for a transcript of many megabytes.
fn replay_hash(msg: &crate::model::Msg) -> u64 {
    let mut hash = hash_bytes(1, msg.text.as_bytes());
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

fn remote_fingerprint(
    provider: &str,
    model: &str,
    system: &str,
    messages: &[(Role, String)],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    provider.hash(&mut hasher);
    model.hash(&mut hasher);
    system.hash(&mut hasher);
    messages.len().hash(&mut hasher);
    for (role, content) in messages {
        role.as_str().hash(&mut hasher);
        content.hash(&mut hasher);
    }
    hasher.finish()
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
            if !file.preview.is_empty() {
                value.push_str(&format!(" — {}", file.preview));
            }
            rows.push(ContextPanelRow {
                key: format!("context.memory.{index}"),
                label: crate::i18n::tr("korean.context.memory_file"),
                value,
                emphasis: file.truncated,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lumen-context-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn b64(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let a = chunk[0];
            let b = *chunk.get(1).unwrap_or(&0);
            let c = *chunk.get(2).unwrap_or(&0);
            out.push(ALPHABET[(a >> 2) as usize] as char);
            out.push(ALPHABET[(((a & 0x03) << 4) | (b >> 4)) as usize] as char);
            out.push(if chunk.len() > 1 {
                ALPHABET[(((b & 0x0f) << 2) | (c >> 6)) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                ALPHABET[(c & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn plant_o200k(dir: &Path) {
        let mut text = String::new();
        for b in 0..=255u16 {
            text.push_str(&format!("{} {}\n", b64(&[b as u8]), b));
        }
        text.push_str(&format!("{} 256\n", b64(b"hi")));
        let path = lumen_provider::vocab_path(TokenEncoding::O200k, dir);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn indicator_is_exact_when_the_vocabulary_is_installed_and_estimated_otherwise() {
        let dir = temp_dir("indicator-exact");
        plant_o200k(&dir);
        let mut state = State::new_with_data_dir(dir.clone());
        state.provider = "opengateway".into();
        state.model = "gpt-5".into();
        state.draft = "hi there".into();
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
        let mut state = State::new_with_data_dir(other.clone());
        state.provider = "opengateway".into();
        state.model = "gpt-5".into();
        state.draft = "hi there".into();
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
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }

    #[test]
    fn remote_fingerprint_changes_with_text_and_roles() {
        let messages = vec![(Role::User, "hello".to_string())];
        let base = remote_fingerprint("anthropic", "claude-sonnet-4-5", "sys", &messages);
        assert_eq!(
            base,
            remote_fingerprint("anthropic", "claude-sonnet-4-5", "sys", &messages)
        );
        assert_ne!(
            base,
            remote_fingerprint("anthropic", "claude-opus-4", "sys", &messages)
        );
        assert_ne!(
            base,
            remote_fingerprint(
                "anthropic",
                "claude-sonnet-4-5",
                "other",
                &[(Role::Assistant, "hello".to_string())]
            )
        );
    }
    #[test]
    fn measured_usage_calibrates_the_heuristic_and_stays_estimated() {
        let dir = temp_dir("calibrate");
        let mut state = State::new_with_data_dir(dir.clone());
        state.provider = "opengateway".into();
        state.model = "deepseek/deepseek-v4.1-flash-eco".into();
        state.draft = "word ".repeat(300);
        let before = state.context_summary();
        assert!(!before.usage.exact);
        let heuristic = before.usage.used_tokens;
        assert!(heuristic >= 200, "heuristic {heuristic}");
        state.record_token_calibration((heuristic * 2) as u64);
        let after = state.context_summary();
        assert!(!after.usage.exact);
        assert!(after.usage.used_tokens > before.usage.used_tokens);
        assert!(lumen_provider::TokenCalibration::path(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
