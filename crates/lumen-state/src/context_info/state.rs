use super::*;

pub(super) struct CacheKey {
    pub(super) session_id: String,
    pub(super) message_count: usize,
    pub(super) updated: u64,
    pub(super) last_len: usize,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) draft_len: usize,
    pub(super) cwd: PathBuf,
    pub(super) mode: lumen_provider::HarnessMode,
}

pub(super) struct UsageCache {
    pub(super) key: CacheKey,
    pub(super) summary: ContextSummary,
}

/// What the shake marks of one chat save, recounted when the chat or the model changes.
pub(super) struct ShakenCache {
    pub(super) key: (String, usize, u64, String, String),
    pub(super) totals: (usize, usize),
}

pub(super) struct MemoryCache {
    pub(super) cwd: PathBuf,
    pub(super) files: Vec<MemoryFile>,
}

pub(super) struct RemoteJob {
    pub(super) key: u64,
    /// Which endpoint was asked, by [`endpoint_of`].
    pub(super) endpoint: u64,
    /// The image allowance the count endpoint does not include, added to its answer.
    pub(super) image_tokens: usize,
    pub(super) rx: Receiver<Result<usize, String>>,
}

#[derive(Default)]
pub(super) struct RemoteState {
    pub(super) cache: HashMap<u64, usize>,
    pub(super) failed: Option<(u64, Instant)>,
    /// Endpoints whose last count failed (offline, rate limited) and when: no prompt is counted
    /// there again until [`REMOTE_RETRY_AFTER`] passed.
    pub(super) down: HashMap<u64, Instant>,
    pub(super) inflight: Option<RemoteJob>,
    /// The uncounted prompt and since when it has been unchanged.
    pub(super) waiting: Option<(u64, Instant)>,
    /// Count the next uncounted prompt without waiting (it was just sent).
    pub(super) now: bool,
}

#[derive(Default)]
pub(super) struct VocabState {
    pub(super) inflight: Option<(TokenEncoding, Receiver<Result<(), String>>)>,
    pub(super) failed: Option<(TokenEncoding, Instant)>,
}

/// State-private caches plus the manual compaction busy flag.
pub(crate) struct ContextState {
    pub(crate) compacting: bool,
    /// The provider, model and effort each chat's last turn went with (its prompt cache is
    /// theirs: a change of any of them makes the cached history unusable).
    pub(crate) sent_to: HashMap<String, (String, String, lumen_provider::Effort)>,
    pub(super) shaken: RefCell<Option<ShakenCache>>,
    /// Attached files being written to the spill store before they leave their chats.
    pub(crate) detaching: Vec<crate::chat_shake::DetachJob>,
    /// A test holds this to stall the writes.
    #[cfg(test)]
    pub(crate) detach_gate: Arc<std::sync::Mutex<()>>,
    pub(super) usage: RefCell<Option<UsageCache>>,
    pub(super) message_counts: RefCell<MessageCounts>,
    pub(super) memory: RefCell<Option<MemoryCache>>,
    pub(super) tokens: RefCell<Option<Arc<TokenCounter>>>,
    pub(super) remote: RefCell<RemoteState>,
    pub(super) vocab: RefCell<VocabState>,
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
    pub(super) fn token_counter(&self, data_dir: &Path) -> Arc<TokenCounter> {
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
    pub(super) fn remote_rested(&self) -> bool {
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
    pub(super) fn remote_due(&self, key: u64, now: bool) -> bool {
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
    pub(super) fn remote_down(&self, provider: &str, model: &str) -> bool {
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
    pub(super) fn poll_background(&self) -> bool {
        let remote = self.poll_remote();
        let vocab = self.poll_vocab();
        remote || vocab
    }

    pub(super) fn poll_remote(&self) -> bool {
        let mut state = self.remote.borrow_mut();
        let Some(job) = state.inflight.as_ref() else {
            return false;
        };
        let outcome = match job.rx.try_recv() {
            Ok(result) => Some((job.key, result)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some((
                job.key,
                Err(lumen_i18n::tr("korean.msg.token_count_worker_stopped")),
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

    pub(super) fn poll_vocab(&self) -> bool {
        let mut state = self.vocab.borrow_mut();
        let Some((encoding, rx)) = state.inflight.as_ref() else {
            return false;
        };
        let encoding = *encoding;
        let outcome = match rx.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(lumen_i18n::tr(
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

    pub(super) fn start_vocab(&self, encoding: TokenEncoding, counter: Arc<TokenCounter>) {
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
        // Unbounded: one vocabulary per load.
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(lumen_i18n::inherit(move || {
            let _ = tx.send(
                counter
                    .ensure_vocab(encoding)
                    .map_err(|err| err.to_string()),
            );
        }));
        state.inflight = Some((encoding, rx));
    }

    pub(super) fn cached_remote(&self, key: u64) -> Option<usize> {
        self.remote.borrow().cache.get(&key).copied()
    }

    pub(super) fn start_remote(
        &self,
        key: u64,
        provider: String,
        model: String,
        (system, messages, image_tokens): (String, Vec<(Role, String)>, usize),
    ) {
        let mut state = self.remote.borrow_mut();
        // Unbounded: one count per request.
        let (tx, rx) = mpsc::channel();
        let endpoint = endpoint_of(&provider, &model);
        std::thread::spawn(lumen_i18n::inherit(move || {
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

    pub(super) fn cached_usage(&self) -> Option<ContextUsage> {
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

    pub(super) fn context_key_matches(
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
            && key.mode == self.models.mode()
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
        let base = base_system_prompt(&self.ws.cwd, self.models.mode(), self.goal());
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
                mode: self.models.mode(),
            },
            summary: summary.clone(),
        });
        summary
    }
}
