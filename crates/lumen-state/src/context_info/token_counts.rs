use super::*;

pub(super) struct TokenParts {
    pub(super) system: usize,
    pub(super) memory: usize,
    pub(super) history: usize,
    pub(super) draft: usize,
    pub(super) used: usize,
    pub(super) exact: bool,
}

/// Size of the newest message: what a stream grows between two summaries.
pub(super) fn last_len(session: Option<&crate::model::Session>) -> usize {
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
    pub(super) scope: u64,
    /// Message count and update time of the last pass.
    pub(super) seen: (usize, u64),
    pub(super) trusted: bool,
    pub(super) rows: Vec<CountRow>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct CountRow {
    pub(super) stamp: u64,
    pub(super) hash: u64,
    pub(super) tokens: usize,
}

impl MessageCounts {
    pub(super) fn reset_for(&mut self, scope: u64) {
        if self.scope != scope {
            self.scope = scope;
            self.rows.clear();
        }
    }

    pub(super) fn begin(&mut self, seen: (usize, u64)) {
        self.trusted = self.seen == seen;
        self.seen = seen;
    }

    /// `(content hash, tokens)` of message `index`; `rehash` forces reading its content.
    pub(super) fn get_or_count(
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
pub(super) fn stamp(msg: &crate::model::Msg) -> u64 {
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
pub(super) fn replay_hash(msg: &crate::model::Msg) -> u64 {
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

pub(super) fn hash_bytes(seed: u64, bytes: &[u8]) -> u64 {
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

pub(super) fn endpoint_of(provider: &str, model: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    (provider, model).hash(&mut hash);
    hash.finish()
}

impl State {
    /// Token counts for the system prompt, memory files, replayable history and draft, using
    /// exact BPE or a provider endpoint when available.
    pub(super) fn token_breakdown(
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
                    tokens
                        .saturating_add(images.saturating_mul(IMAGE_TOKENS))
                        .saturating_add(crate::chat_context::reasoning_tokens(msg, shake))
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
    pub(super) fn apply_remote_count(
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

    pub(super) fn maybe_autoload_vocab(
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
    pub(super) fn remote_key(&self, base: &str, memory: &[MemoryFile], replayed: u64) -> u64 {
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
    pub(super) fn remote_prompt(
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
