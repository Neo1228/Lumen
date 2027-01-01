//! The per-message height memo and its invalidation.

use super::*;

/// Sweep threshold: ~16k messages x ~150 B.
pub(super) const CACHE_CAP: usize = 16_384;

/// Passes an entry may stay unused before an overflow sweep drops it.
pub(super) const KEEP_PASSES: u64 = 4;

/// The newest messages have their content read whole on every pass.
pub(super) const REREAD_TAIL: usize = 2;

/// Text up to this many bytes is read whole; of longer text only spread-out pieces are read.
pub(super) const WHOLE_TEXT: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Key {
    pub(super) session: u64,
    pub(super) index: usize,
    pub(super) width_bits: u32,
    pub(super) actions: bool,
}

pub(super) struct Entry {
    pub(super) fingerprint: u64,
    pub(super) wrap_sig: u64,
    /// `code.wrap` state keys of the message's fenced blocks, in block order.
    pub(super) code_keys: Box<[String]>,
    pub(super) heights: Rc<[f32]>,
    pub(super) used: u64,
}

#[derive(Default)]
pub(super) struct LayoutCache {
    pub(super) entries: HashMap<Key, Entry>,
    pub(super) pass: u64,
    pub(super) hits: u64,
    pub(super) misses: u64,
}

/// `(session, message)` to the message revision, the ledger revision and its claim count.
pub(super) type ClaimCounts = HashMap<(u64, usize), (u64, u64, usize)>;

thread_local! {
    pub(super) static CACHE: RefCell<LayoutCache> = RefCell::new(LayoutCache::default());
    pub(super) static CLAIMS: RefCell<ClaimCounts> = RefCell::new(HashMap::new());
}

/// Hit/miss accounting of the layout memo (per thread).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::view) struct CacheStats {
    pub(in crate::view) hits: u64,
    pub(in crate::view) misses: u64,
    pub(in crate::view) entries: usize,
}

#[cfg(test)]
pub(in crate::view) fn cache_stats() -> CacheStats {
    CACHE.with(|cache| {
        let cache = cache.borrow();
        CacheStats {
            hits: cache.hits,
            misses: cache.misses,
            entries: cache.entries.len(),
        }
    })
}

#[cfg(test)]
pub(in crate::view) fn cache_reset() {
    CACHE.with(|cache| *cache.borrow_mut() = LayoutCache::default());
    ANCHOR.with(|cell| cell.set(None));
    CLAIMS.with(|claims| claims.borrow_mut().clear());
    crate::view::chat::estimate::shapes_reset();
    crate::view::chat::window::memo_reset();
}

/// Forget what the estimator learned (tests that compare estimates start from the priors).
#[cfg(test)]
pub(in crate::view) fn calibration_reset() {
    CALIBRATION.with(|calibration| *calibration.borrow_mut() = Calibration::default());
}

/// Fold `text` into a revision: its address and length, then all of it when it is short or
/// `whole` is asked, else its ends and a word every sixteenth of the way.
pub(super) fn revise(seed: u64, text: &str, whole: bool) -> u64 {
    let hash = mix(mix(seed, text.as_ptr().addr() as u64), text.len() as u64);
    if whole || text.len() <= WHOLE_TEXT {
        return hash_str(hash, text);
    }
    let bytes = text.as_bytes();
    let (head, _) = bytes[..64].as_chunks::<8>();
    let (tail, _) = bytes[bytes.len() - 64..].as_chunks::<8>();
    let stride = (bytes.len() - 8) / 16;
    let spread = (1..16).filter_map(|step| bytes[step * stride..].first_chunk::<8>());
    head.iter()
        .chain(tail)
        .chain(spread)
        .fold(hash, |hash, word| mix(hash, u64::from_le_bytes(*word)))
}

/// What a message's heights were computed from, without reading a long history each frame.
pub(super) fn revision(msg: &Msg, expanded: bool, streaming: bool, whole: bool) -> u64 {
    let role = match msg.role {
        RoleKind::User => 1,
        RoleKind::Assistant => 2,
        RoleKind::System => 3,
    };
    let flags = u64::from(expanded)
        | u64::from(streaming) << 1
        | u64::from(msg.thought_secs.is_some()) << 2
        | u64::from(msg.error) << 3
        | role << 4
        | (msg.tools.len() as u64) << 8
        | (msg.images.len() as u64) << 40;
    let mut hash = mix(0xcbf2_9ce4_8422_2325, flags);
    hash = mix(hash, msg.worked_secs.map_or(0, |secs| 1 + u64::from(secs)));
    hash = mix(hash, msg.lead.map_or(0, |lead| 1 + lead as u64));
    hash = revise(hash, &msg.text, whole);
    hash = revise(hash, &msg.thought, whole);
    for tool in &msg.tools {
        for part in [
            &tool.name,
            &tool.detail,
            &tool.status,
            &tool.result,
            &tool.id,
            &tool.parent,
        ] {
            hash = revise(hash, part, whole);
        }
    }
    for decision in &msg.decisions {
        hash = revise(hash, &decision.tool, whole);
        hash = revise(hash, &decision.detail, whole);
        hash = mix(hash, u64::from(decision.allowed));
    }
    hash
}

/// Claim notes under reply `index`, asked of the ledger again only when the reply or the ledger
/// changed (asking hashes the whole reply).
pub(super) fn claim_count(
    state: &State,
    session: &Session,
    key: (u64, usize),
    revision: u64,
    ledger: u64,
) -> usize {
    CLAIMS.with(|claims| {
        let mut claims = claims.borrow_mut();
        if let Some(&(seen, at, count)) = claims.get(&key)
            && seen == revision
            && at == ledger
        {
            return count;
        }
        let count = session
            .messages
            .get(key.1)
            .map_or(0, |msg| state.evidence_claims(&session.id, &msg.text).len());
        if claims.len() >= CACHE_CAP {
            claims.clear();
        }
        claims.insert(key, (revision, ledger, count));
        count
    })
}

/// Current wrap toggle of every fenced block, and which diagrams have arrived: both change the
/// height of a block and are read each frame, as they live in `State`.
pub(super) fn wrap_signature(state: &State, code_keys: &[String]) -> u64 {
    let diagrams = if code_keys.is_empty() {
        0
    } else {
        state.mermaid_revision()
    };
    code_keys.iter().fold(diagrams, |sig, key| {
        mix(sig, 1 + u64::from(state.code_wrap(key)))
    })
}

/// `code.wrap` keys of the fenced blocks of an assistant message; the numbering mirrors
/// `build_markdown_items` (`block_seq` counts code blocks only).
pub(super) fn code_wrap_keys(
    state: &State,
    msg: &Msg,
    session: u64,
    ordinal: usize,
) -> Box<[String]> {
    if msg.role != RoleKind::Assistant || !msg.text.contains("```") {
        return Box::new([]);
    }
    state
        .markdown_blocks(&msg.text)
        .iter()
        .filter(|block| matches!(block, Block::Code { .. }))
        .enumerate()
        .map(|(seq, _)| code_block::wrap_key(session, ordinal, seq))
        .collect()
}

impl LayoutCache {
    pub(super) fn lookup(
        &mut self,
        key: Key,
        fingerprint: u64,
        state: &State,
    ) -> Option<Rc<[f32]>> {
        let pass = self.pass;
        if let Some(entry) = self.entries.get_mut(&key)
            && entry.fingerprint == fingerprint
            && entry.wrap_sig == wrap_signature(state, &entry.code_keys)
        {
            entry.used = pass;
            self.hits += 1;
            return Some(entry.heights.clone());
        }
        self.misses += 1;
        None
    }

    pub(super) fn insert(&mut self, key: Key, entry: Entry) {
        if self.entries.len() >= CACHE_CAP && !self.entries.contains_key(&key) {
            let floor = self.pass.saturating_sub(KEEP_PASSES);
            self.entries.retain(|_, entry| entry.used >= floor);
            if self.entries.len() >= CACHE_CAP {
                self.entries.clear();
            }
        }
        self.entries.insert(key, entry);
    }
}
