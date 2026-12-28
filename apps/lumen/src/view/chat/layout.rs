//! Virtualised transcript layout (`perf-profile-first`: the transcript was 99 % of a dirty frame).
//!
//! Every dirty frame used to build an `El` subtree for *every* message and throw ~98 % away.
//! Now a frame has two phases:
//!
//! 1. **measure**: per message, the heights of its items come from a memo (`LayoutCache`); only a
//!    message whose layout inputs changed is built (and measured) again.
//! 2. **slice**: `El` nodes are built only for the messages that intersect the viewport, then cut
//!    at item granularity by the exact rule the full build used (`push_visible_item`), so the
//!    produced tree, offsets, keys and a11y labels are identical to the full build.
//!
//! ## What a memo entry is keyed and validated by (invalidation rules)
//!
//! Heights are a pure function of the inputs below; hover, theme, colours and focus never change a
//! height (they only recolour or reveal glyphs), so they are *not* part of the key.
//!
//! | input | where |
//! |---|---|
//! | session id, message index | key |
//! | chat width (`f32` bits) | key |
//! | row actions present (interactive pane, not busy, not streaming, non-empty) | key |
//! | role, text, thought, tools, decisions, images, turn timings | revision (see [`revision`]) |
//! | expanded details of the message, streaming flag | fingerprint |
//! | wrap toggle of each fenced code block of the message | `wrap_sig`, re-read per frame |
//!
//! A frame does not read every message: a message's revision is where its strings live, how long
//! they are and a few of their bytes, so appending, replacing or editing one changes it at a
//! cost that does not grow with the history. The newest messages are read whole (a stream may
//! rewrite them in place). There is no font-scale setting: text measurement is a pure function of
//! the embedded fonts, so it needs no key.
//!
//! The memo is thread-local, like the measure cache of `lumen_render`: `view()` runs on one
//! thread and `State` stays a plain data type. Entries are replaced in place (same key), stale
//! keys (old widths, deleted sessions) are swept when the map overflows.

use crate::markdown::Block;
use crate::state::{Msg, RoleKind, Session};
use crate::view::chat::code_block;
use crate::view::chat::estimate::{Calibration, Shape, shape_of};
use crate::view::chat::select;
use crate::view::chat::window::{Span, hash_str, memo_pass, mix};
use crate::view::chat::{
    MessageCtx, message_ctx, message_has_actions, message_items, push_visible_item, tail_items,
};
use crate::view::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Sweep threshold: ~16k messages x ~150 B.
const CACHE_CAP: usize = 16_384;
/// Passes an entry may stay unused before an overflow sweep drops it.
const KEEP_PASSES: u64 = 4;
/// The newest messages have their content read whole on every pass.
const REREAD_TAIL: usize = 2;
/// Text up to this many bytes is read whole; of longer text only spread-out pieces are read.
const WHOLE_TEXT: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    session: u64,
    index: usize,
    width_bits: u32,
    actions: bool,
}

struct Entry {
    fingerprint: u64,
    wrap_sig: u64,
    /// `code.wrap` state keys of the message's fenced blocks, in block order.
    code_keys: Box<[String]>,
    heights: Rc<[f32]>,
    used: u64,
}

#[derive(Default)]
struct LayoutCache {
    entries: HashMap<Key, Entry>,
    pass: u64,
    hits: u64,
    misses: u64,
}

/// `(session, message)` to the message revision, the ledger revision and its claim count.
type ClaimCounts = HashMap<(u64, usize), (u64, u64, usize)>;

thread_local! {
    static CACHE: RefCell<LayoutCache> = RefCell::new(LayoutCache::default());
    static CLAIMS: RefCell<ClaimCounts> = RefCell::new(HashMap::new());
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

/// What the estimator says for every message of the session at `chat_w`, with what it has
/// learned so far (the memo is ignored: the numbers are the pure estimates).
#[cfg(test)]
pub(in crate::view) fn estimate_all(
    state: &State,
    session: &Session,
    session_index: usize,
    chat_w: f32,
) -> Vec<f32> {
    let measure = Measure::new(state, session, session_index, chat_w);
    let calibration = CALIBRATION.with(|calibration| *calibration.borrow());
    (0..session.messages.len())
        .map(|index| measure.estimate(&calibration, &measure.shape(index), index))
        .collect()
}

/// Fold `text` into a revision: its address and length, then all of it when it is short or
/// `whole` is asked, else its ends and a word every sixteenth of the way.
fn revise(seed: u64, text: &str, whole: bool) -> u64 {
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
fn revision(msg: &Msg, expanded: bool, streaming: bool, whole: bool) -> u64 {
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
fn claim_count(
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

/// Current wrap toggle of every fenced block (read each frame: it lives in `State`).
fn wrap_signature(state: &State, code_keys: &[String]) -> u64 {
    code_keys
        .iter()
        .fold(0, |sig, key| mix(sig, 1 + u64::from(state.code_wrap(key))))
}

/// `code.wrap` keys of the fenced blocks of an assistant message; the numbering mirrors
/// `build_markdown_items` (`block_seq` counts code blocks only).
fn code_wrap_keys(state: &State, msg: &Msg, session: u64, ordinal: usize) -> Box<[String]> {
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
    fn lookup(&mut self, key: Key, fingerprint: u64, state: &State) -> Option<Rc<[f32]>> {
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

    fn insert(&mut self, key: Key, entry: Entry) {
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

/// What of the transcript is on screen: viewport height, how far it is scrolled up from the
/// bottom, and (when text is selectable) the window position of the column's content box.
#[derive(Clone, Copy)]
pub(in crate::view) struct SliceWindow {
    pub view_h: f32,
    pub scroll_up: f32,
    pub origin: Option<(f32, f32)>,
}

struct Slot {
    index: usize,
    start: f32,
    end: f32,
    /// The height is an estimate, not a measurement.
    #[cfg(test)]
    estimated: bool,
}

/// Heights of a whole transcript (memoised) plus its cheap trailing items.
pub(in crate::view) struct TranscriptLayout {
    slots: Vec<Slot>,
    tail: Vec<(f32, El)>,
    tail_start: f32,
    total: f32,
    /// Messages whose height is an estimate (none unless the transcript is long).
    #[cfg(test)]
    estimated: usize,
}

// ---- estimated heights ------------------------------------------------------------------------
//
// A width change (window drag) or a cold start used to shape every message of the session before
// the first frame: 1.2 s for 600 messages. Messages far from the viewport only matter for the
// total (scrollbar, wheel extent) and the position of what is on screen, so a transcript of more
// than `ESTIMATE_MIN_MESSAGES` messages measures exactly only the messages within
// `margin` of the viewport, plus every message the memo already knows, and estimates the rest.
// Estimates get replaced by exact heights as the user scrolls toward them; the first visible row
// is anchored so the replacement does not move what is on screen (`ScrollAnchor`).
//
// This is how Zed's `gpui::List` works (unmeasured items take an estimated height until they
// are laid out), and what virtualised chat lists in other editors do.
//
// The estimate itself lives in `estimate.rs` (per-kind structural model, learned factor per kind).
// What keeps the view still while estimates turn exact is the anchor, not the margin: the margin
// only decides how much is measured ahead of the viewport (the wheel walk tests pass with no
// margin at all). The anchor is recorded at the bottom too, because the first wheel step up from
// a pinned transcript opens a window whose measuring moves the total.

/// Transcripts up to this many messages are measured exactly, whatever the scroll position: the
/// estimate path never changes how a short chat looks.
const ESTIMATE_MIN_MESSAGES: usize = 48;
/// Exact heights reach this far above and below the viewport (at least `MARGIN_MIN`).
const MARGIN_VIEWS: f32 = 1.5;
const MARGIN_MIN: f32 = 600.0;
/// Rounds of "measure what entered the window, then re-place the window" before giving up and
/// measuring just the viewport.
const SETTLE_ROUNDS: usize = 6;

/// Where the first visible message was last frame, so a replaced estimate, a change of width or
/// a reply that shrank moves nothing on screen. Valid only for the same session.
#[derive(Clone, Copy)]
struct ScrollAnchor {
    session: u64,
    width_bits: u32,
    messages: usize,
    /// Distance from the bottom the transcript was scrolled to.
    scroll: f32,
    /// First visible message, how far into it the viewport top was, and how tall it was.
    message: usize,
    offset: f32,
    height: f32,
}

thread_local! {
    static CALIBRATION: RefCell<Calibration> = RefCell::new(Calibration::default());
    static ANCHOR: std::cell::Cell<Option<ScrollAnchor>> = const { std::cell::Cell::new(None) };
}

/// How the transcript's scroll position is found for a frame.
#[derive(Clone, Copy)]
pub(in crate::view) enum ScrollSource {
    /// The live chat: the state owns the position and follows the first visible row.
    Tracked,
    /// A read-only pane: this distance from the bottom, nothing recorded.
    Fixed(f32),
}

/// A laid-out transcript and the scroll position (distance from the bottom) it settled on.
pub(in crate::view) struct Resolved {
    pub(in crate::view) layout: TranscriptLayout,
    pub(in crate::view) scroll_up: f32,
}

/// Heights of one message as measured so far.
#[derive(Clone)]
enum Heights {
    Exact(Rc<[f32]>),
    /// Not measured: the message's shape and the height it models to now.
    Estimate(Rc<Shape>, f32),
}

/// What decides a message's memo entry and its estimate.
#[derive(Clone, Copy)]
struct MsgKey {
    key: Key,
    fingerprint: u64,
    /// Prompts and replies before this message (see [`code_block::Owner`]).
    ordinal: usize,
    expanded: bool,
    streaming: bool,
}

/// Per-frame measuring context: the memo keys of every message and what is known of its height.
struct Measure<'a> {
    state: &'a State,
    session: &'a Session,
    session_index: usize,
    chat_w: f32,
    ctx: MessageCtx,
    session_hash: u64,
    keys: Vec<MsgKey>,
    heights: Vec<Heights>,
}

impl<'a> Measure<'a> {
    fn new(state: &'a State, session: &'a Session, session_index: usize, chat_w: f32) -> Self {
        let ctx = message_ctx(state, session, session_index);
        CACHE.with(|cache| cache.borrow_mut().pass += 1);
        memo_pass();
        let session_hash = hash_str(0, &session.id);
        let ledger = state.evidence_claims_revision(&session.id);
        let open = state.open_details_of(&session.id);
        let diffs = u64::from(state.turn_diffs_shown());
        let tail = session.messages.len().saturating_sub(REREAD_TAIL);
        let mut key_buf = String::new();
        // The active find match opens what would hide it, which changes that message's height.
        let found = state
            .chat_find_active()
            .filter(|_| session_index == state.active_index());
        let mut keys = Vec::with_capacity(session.messages.len());
        let mut ordinal = 0;
        for (index, msg) in session.messages.iter().enumerate() {
            let streaming = state.streaming() == Some((session_index, index));
            let expanded = match msg.role {
                RoleKind::Assistant => {
                    use std::fmt::Write as _;
                    key_buf.clear();
                    let _ = write!(key_buf, "{}:{index}", session.id);
                    state.is_detail_expanded(&key_buf)
                }
                RoleKind::User => {
                    use std::fmt::Write as _;
                    key_buf.clear();
                    let _ = write!(key_buf, "user-message:{}:{index}", session.id);
                    state.is_detail_expanded(&key_buf)
                }
                RoleKind::System => false,
            };
            let found = found
                .filter(|(at, _)| *at == index)
                .map(|(_, offset)| offset);
            let expanded = expanded || msg.role == RoleKind::User && found.is_some();
            let key = Key {
                session: session_hash,
                index,
                width_bits: chat_w.to_bits(),
                actions: message_has_actions(msg, streaming, &ctx),
            };
            let checkpoint = state.turn_checkpoint(&session.id, index);
            let changes = checkpoint.map_or(0, |_| {
                mix(
                    crate::view::chat::rollup::signature(state, &session.id, index),
                    diffs,
                )
            });
            let mut fingerprint = revision(msg, expanded, streaming, index >= tail);
            // Claim notes under a reply change its height.
            if ledger != 0 && msg.role == RoleKind::Assistant && !streaming {
                let claims =
                    claim_count(state, session, (session_hash, index), fingerprint, ledger);
                fingerprint = mix(fingerprint, claims as u64);
            }
            keys.push(MsgKey {
                key,
                fingerprint: mix(
                    mix(fingerprint, changes),
                    mix(
                        open.get(&index).copied().unwrap_or(0),
                        found.map_or(0, |offset| 1 + offset as u64),
                    ),
                ),
                ordinal,
                expanded,
                streaming,
            });
            ordinal += usize::from(msg.role != RoleKind::System);
        }
        Self {
            state,
            session,
            session_index,
            chat_w,
            ctx,
            session_hash,
            keys,
            heights: Vec::new(),
        }
    }

    /// The memoised heights of message `index`, if it was measured at this width.
    fn memoised(&self, index: usize) -> Option<Rc<[f32]>> {
        let MsgKey {
            key, fingerprint, ..
        } = self.keys[index];
        CACHE.with(|cache| cache.borrow_mut().lookup(key, fingerprint, self.state))
    }

    /// Build message `index` and memoise its heights.
    fn build(&self, index: usize) -> Rc<[f32]> {
        let MsgKey {
            key, fingerprint, ..
        } = self.keys[index];
        let msg = &self.session.messages[index];
        let items = message_items(
            self.state,
            self.session,
            self.session_index,
            self.chat_w,
            index,
            &self.ctx,
            Span::NONE,
        );
        let heights: Rc<[f32]> = items.heights().into();
        let code_keys =
            code_wrap_keys(self.state, msg, self.session_hash, self.keys[index].ordinal);
        let entry = Entry {
            fingerprint,
            wrap_sig: wrap_signature(self.state, &code_keys),
            code_keys,
            heights: heights.clone(),
            used: CACHE.with(|cache| cache.borrow().pass),
        };
        CACHE.with(|cache| cache.borrow_mut().insert(key, entry));
        // A reply still growing says nothing settled about its kind, and scanning its shape
        // would cost its whole length on every token.
        if self.keys[index].streaming {
            return heights;
        }
        let total: f32 = heights.iter().sum();
        let shape = self.shape(index);
        CALIBRATION.with(|calibration| {
            calibration.borrow_mut().learn(
                &shape,
                self.chat_w,
                key.actions,
                &|key| self.state.code_wrap(key),
                total,
            );
        });
        heights
    }

    fn shape(&self, index: usize) -> Rc<Shape> {
        let key = self.keys[index];
        let pass = CACHE.with(|cache| cache.borrow().pass);
        shape_of(
            self.session_hash,
            index,
            key.fingerprint,
            &self.session.messages[index],
            (key.ordinal, key.expanded, key.streaming),
            pass,
        )
    }

    /// What the estimator says of message `index` at this width.
    fn estimate(&self, calibration: &Calibration, shape: &Shape, index: usize) -> f32 {
        calibration.estimate(shape, self.chat_w, self.keys[index].key.actions, &|key| {
            self.state.code_wrap(key)
        })
    }

    fn exact(&self, index: usize) -> Rc<[f32]> {
        self.memoised(index).unwrap_or_else(|| self.build(index))
    }

    /// Every message exact (the memo where it has the message).
    fn all_exact(&mut self) {
        self.heights = (0..self.keys.len())
            .map(|index| Heights::Exact(self.exact(index)))
            .collect();
    }

    /// The memo's messages exact, the others estimated.
    fn memo_or_estimate(&mut self) {
        let calibration = CALIBRATION.with(|calibration| *calibration.borrow());
        self.heights = (0..self.keys.len())
            .map(|index| match self.memoised(index) {
                Some(heights) => Heights::Exact(heights),
                // Laying out the growing reply costs what it gained; estimating it would scan
                // all of it.
                None if self.keys[index].streaming => Heights::Exact(self.build(index)),
                None => {
                    let shape = self.shape(index);
                    let height = self.estimate(&calibration, &shape, index);
                    Heights::Estimate(shape, height)
                }
            })
            .collect();
    }

    /// Estimates again with what the measuring since then taught the calibration.
    fn reestimate(&mut self) {
        let calibration = CALIBRATION.with(|calibration| *calibration.borrow());
        let (chat_w, keys, state) = (self.chat_w, &self.keys, self.state);
        for (index, heights) in self.heights.iter_mut().enumerate() {
            if let Heights::Estimate(shape, height) = heights {
                *height = calibration.estimate(shape, chat_w, keys[index].key.actions, &|key| {
                    state.code_wrap(key)
                });
            }
        }
    }

    /// Item offsets of every message, left to right like the full build, and the total.
    fn slots(&self) -> (Vec<Slot>, f32) {
        let mut slots = Vec::with_capacity(self.heights.len());
        let mut acc = 0.0_f32;
        for (index, heights) in self.heights.iter().enumerate() {
            let start = acc;
            match heights {
                Heights::Exact(items) => {
                    for height in items.iter() {
                        acc += *height;
                    }
                }
                Heights::Estimate(_, height) => acc += *height,
            }
            slots.push(Slot {
                index,
                start,
                end: acc,
                #[cfg(test)]
                estimated: matches!(heights, Heights::Estimate(..)),
            });
        }
        (slots, acc)
    }

    fn estimated_count(&self) -> usize {
        self.heights
            .iter()
            .filter(|heights| matches!(heights, Heights::Estimate(..)))
            .count()
    }

    /// Make every estimated message that touches `[from, to)` exact. True when any was.
    fn measure_range(&mut self, slots: &[Slot], from: f32, to: f32) -> bool {
        let mut any = false;
        for slot in slots {
            if slot.end <= from {
                continue;
            }
            if slot.start >= to {
                break;
            }
            if matches!(self.heights[slot.index], Heights::Estimate(..)) {
                self.heights[slot.index] = Heights::Exact(self.exact(slot.index));
                any = true;
            }
        }
        any
    }
}

/// Viewport top in transcript coordinates for a scroll distance from the bottom.
fn scroll_top_of(total: f32, view_h: f32, scroll: f32) -> f32 {
    let max_scroll = (total - view_h).max(0.0);
    (total - view_h - scroll).clamp(0.0, max_scroll)
}

/// Space kept above a revealed message so it does not touch the pane edge.
const REVEAL_CONTEXT: f32 = 24.0;
/// Space kept above a revealed line inside a message: clear of the find bar.
const REVEAL_LINE_CONTEXT: f32 = 64.0;

/// What a reveal has to bring into view: a message, and the line of it that holds the match
/// (else how far into the message the match is, by character count).
#[derive(Clone, Copy)]
struct Reveal {
    msg: usize,
    line: Option<f32>,
    frac: f32,
}

/// How far into message `msg` the line holding char `offset` of its plain text is drawn. Builds
/// the whole message, since only a drawn line knows where it sits.
fn line_top(
    state: &State,
    session: &Session,
    session_index: usize,
    chat_w: f32,
    msg: usize,
    offset: usize,
) -> Option<f32> {
    let ctx = message_ctx(state, session, session_index);
    select::set_enabled(true);
    let items = message_items(state, session, session_index, chat_w, msg, &ctx, Span::ALL);
    let lines = select::take_stash();
    select::set_enabled(false);
    let line = lines
        .iter()
        .filter(|line| line.start + line.len > offset)
        .min_by_key(|line| line.start)?;
    Some(items.heights().iter().take(line.item).sum::<f32>() + line.dy)
}

/// Distance from the bottom that puts the revealed line (else the message) just below the
/// viewport top.
fn reveal_scroll(slots: &[Slot], total: f32, view_h: f32, reveal: Reveal) -> f32 {
    let Some(slot) = slots.get(reveal.msg) else {
        return 0.0;
    };
    let top = match reveal.line {
        Some(line) => slot.start + line - REVEAL_LINE_CONTEXT,
        None => slot.start + (slot.end - slot.start) * reveal.frac - REVEAL_CONTEXT,
    };
    (total - view_h - top.max(0.0)).clamp(0.0, (total - view_h).max(0.0))
}

/// Where (distance from the bottom) the transcript must be scrolled so the message that was at
/// the top of the viewport last frame is still there, given the heights now. `peek` is the
/// position the state holds: last frame's, plus whatever the user scrolled since. After a change
/// of width the text has wrapped again, so the same share of the message stays above the top.
fn anchored_scroll(
    anchor: &ScrollAnchor,
    width_bits: u32,
    slots: &[Slot],
    total: f32,
    view_h: f32,
    peek: f32,
) -> f32 {
    let Some(slot) = slots.get(anchor.message) else {
        return peek;
    };
    let offset = if anchor.width_bits == width_bits {
        anchor.offset
    } else {
        anchor.offset / anchor.height.max(1.0) * (slot.end - slot.start)
    };
    let moved = peek - anchor.scroll;
    let top = slot.start + offset - moved;
    let wanted = total - view_h - top;
    // Rounding noise must not move the scene every frame.
    if (wanted - peek).abs() < 0.01 {
        peek
    } else {
        wanted.clamp(0.0, (total - view_h).max(0.0))
    }
}

/// Remember the first visible message of this frame (the revealed one while revealing).
fn record_anchor(
    layout: &TranscriptLayout,
    session: u64,
    chat_w: f32,
    view_h: f32,
    scroll: f32,
    messages: usize,
    revealed: Option<usize>,
) {
    // Recorded at the bottom too: the first wheel step up from a pinned transcript must find
    // its row by message, not by the distance from the bottom, because the window it opens above
    // can still replace estimates and move the total.
    let top = scroll_top_of(layout.total, view_h, scroll);
    let message = revealed
        .unwrap_or_else(|| layout.slots.partition_point(|slot| slot.end <= top))
        .min(layout.slots.len().saturating_sub(1));
    let (start, height) = layout
        .slots
        .get(message)
        .map_or((0.0, 0.0), |slot| (slot.start, slot.end - slot.start));
    ANCHOR.with(|cell| {
        cell.set(Some(ScrollAnchor {
            session,
            width_bits: chat_w.to_bits(),
            messages,
            scroll,
            message,
            offset: top - start,
            height,
        }));
    });
}

impl TranscriptLayout {
    fn assemble(
        slots: Vec<Slot>,
        mut acc: f32,
        tail: Vec<(f32, El)>,
        #[cfg_attr(not(test), allow(unused_variables))] estimated: usize,
    ) -> Self {
        let tail_start = acc;
        for (height, _) in &tail {
            acc += *height;
        }
        Self {
            slots,
            tail,
            tail_start,
            total: acc,
            #[cfg(test)]
            estimated,
        }
    }

    /// Item heights of every message, building only the messages the memo misses (the reference
    /// the estimating path is tested against; production goes through `resolve`).
    #[cfg(test)]
    pub(in crate::view) fn measure(
        state: &State,
        session: &Session,
        session_index: usize,
        chat_w: f32,
    ) -> Self {
        let mut measure = Measure::new(state, session, session_index, chat_w);
        measure.all_exact();
        let (slots, acc) = measure.slots();
        Self::assemble(slots, acc, tail_items(state, session, chat_w), 0)
    }

    /// Phase 1 for a frame: the layout and the scroll position it settled on. Short transcripts
    /// are measured whole (exactly what `measure` plus `anchored_chat_scroll` gave); long ones
    /// measure the window around the viewport and estimate the rest.
    pub(in crate::view) fn resolve(
        state: &State,
        session: &Session,
        session_index: usize,
        chat_w: f32,
        view_h: f32,
        source: ScrollSource,
    ) -> Resolved {
        Self::resolve_with_reveal(state, session, session_index, chat_w, view_h, source, None)
    }

    /// [`Self::resolve`] with a message reveal request `(message index, char offset)` owned by
    /// this frame: the target message is measured exactly even when the transcript would still
    /// estimate it, and the scroll settles so the match sits just below the viewport top.
    pub(in crate::view) fn resolve_with_reveal(
        state: &State,
        session: &Session,
        session_index: usize,
        chat_w: f32,
        view_h: f32,
        source: ScrollSource,
        reveal: Option<(usize, usize)>,
    ) -> Resolved {
        let reveal =
            reveal
                .filter(|(msg, _)| *msg < session.messages.len())
                .map(|(msg, offset)| {
                    let len = state
                        .message_plain_text(msg)
                        .map(|text| text.chars().count())
                        .or_else(|| session.messages.get(msg).map(|m| m.text.chars().count()))
                        .unwrap_or(0);
                    // A message revealed from its start is brought up as a whole.
                    let line = (offset > 0)
                        .then(|| line_top(state, session, session_index, chat_w, msg, offset))
                        .flatten();
                    let frac = if len == 0 {
                        0.0
                    } else {
                        (offset.min(len) as f32 / len as f32).clamp(0.0, 1.0)
                    };
                    Reveal { msg, line, frac }
                });
        let count = session.messages.len();
        let mut measure = Measure::new(state, session, session_index, chat_w);
        let session_hash = hash_str(0, &session.id);
        let anchor = ANCHOR
            .with(std::cell::Cell::get)
            .filter(|anchor| anchor.session == session_hash && anchor.messages <= count);
        // The user's position as of the last frame (distance from the bottom).
        let peek = match source {
            ScrollSource::Tracked => state.chat_scroll_peek(&session.id),
            ScrollSource::Fixed(scroll) => scroll,
        };
        let anchored = matches!(source, ScrollSource::Tracked) && peek > 0.5;
        if count <= ESTIMATE_MIN_MESSAGES {
            measure.all_exact();
            let (slots, acc) = measure.slots();
            let layout = Self::assemble(slots, acc, tail_items(state, session, chat_w), 0);
            let scroll_up = match (source, reveal, anchor) {
                (ScrollSource::Tracked, Some(reveal), _) => {
                    reveal_scroll(&layout.slots, layout.total, view_h, reveal)
                }
                (ScrollSource::Tracked, None, Some(anchor)) if anchored => {
                    let scroll = anchored_scroll(
                        &anchor,
                        chat_w.to_bits(),
                        &layout.slots,
                        layout.total,
                        view_h,
                        peek,
                    );
                    state.pin_chat_scroll(&session.id, layout.total, view_h, scroll)
                }
                (ScrollSource::Tracked, None, _) => {
                    state.anchored_chat_scroll(&session.id, layout.total, view_h)
                }
                (ScrollSource::Fixed(scroll), ..) => scroll.min((layout.total - view_h).max(0.0)),
            };
            if matches!(source, ScrollSource::Tracked) {
                let revealed = reveal.map(|reveal| reveal.msg);
                record_anchor(
                    &layout,
                    session_hash,
                    chat_w,
                    view_h,
                    scroll_up,
                    count,
                    revealed,
                );
            }
            return Resolved { layout, scroll_up };
        }
        measure.memo_or_estimate();
        // A requested message is measured exactly even when it lies far from the viewport, so
        // its slot (and the scroll target computed from it) is real, not an estimate.
        if let Some(Reveal { msg, .. }) = reveal
            && matches!(measure.heights.get(msg), Some(Heights::Estimate(..)))
        {
            measure.heights[msg] = Heights::Exact(measure.exact(msg));
        }
        let margin = (view_h * MARGIN_VIEWS).max(MARGIN_MIN);
        let tail = tail_items(state, session, chat_w);
        let tail_total = tail.iter().map(|(height, _)| *height).sum::<f32>();
        let mut scroll = peek;
        let (mut slots, mut acc);
        let mut round = 0;
        loop {
            (slots, acc) = measure.slots();
            let total = acc + tail_total;
            if let Some(reveal) = reveal {
                scroll = reveal_scroll(&slots, total, view_h, reveal);
            } else if anchored && let Some(anchor) = anchor {
                scroll = anchored_scroll(&anchor, chat_w.to_bits(), &slots, total, view_h, peek);
            }
            let top = scroll_top_of(total, view_h, scroll);
            round += 1;
            let (from, to) = if round > SETTLE_ROUNDS {
                (top, top + view_h)
            } else {
                (top - margin, top + view_h + margin)
            };
            if !measure.measure_range(&slots, from, to) || round > SETTLE_ROUNDS {
                break;
            }
            measure.reestimate();
        }
        (slots, acc) = measure.slots();
        let estimated = measure.estimated_count();
        let layout = Self::assemble(slots, acc, tail, estimated);
        let max_scroll = (layout.total - view_h).max(0.0);
        let scroll_up = match (source, reveal) {
            (ScrollSource::Tracked, Some(reveal)) => {
                reveal_scroll(&layout.slots, layout.total, view_h, reveal)
            }
            (ScrollSource::Tracked, None) if anchored && anchor.is_some() => {
                state.pin_chat_scroll(&session.id, layout.total, view_h, scroll)
            }
            (ScrollSource::Tracked, None) => {
                state.anchored_chat_scroll(&session.id, layout.total, view_h)
            }
            (ScrollSource::Fixed(scroll), _) => scroll.min(max_scroll),
        };
        if matches!(source, ScrollSource::Tracked) {
            let revealed = reveal.map(|reveal| reveal.msg);
            record_anchor(
                &layout,
                session_hash,
                chat_w,
                view_h,
                scroll_up,
                count,
                revealed,
            );
        }
        Resolved { layout, scroll_up }
    }

    pub(in crate::view) fn total(&self) -> f32 {
        self.total
    }

    /// Messages whose height is still an estimate.
    #[cfg(test)]
    pub(in crate::view) fn estimated(&self) -> usize {
        self.estimated
    }

    /// The message at transcript coordinate `top` and how far into it `top` is.
    #[cfg(test)]
    pub(in crate::view) fn locate(&self, top: f32) -> (usize, f32) {
        let slot = self
            .slots
            .partition_point(|slot| slot.end <= top)
            .min(self.slots.len().saturating_sub(1));
        (slot, top - self.slot_start(slot))
    }

    /// Whether message `index` is still an estimate.
    #[cfg(test)]
    pub(in crate::view) fn is_estimated(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(|slot| slot.estimated)
    }

    /// Height of message `index` as laid out.
    #[cfg(test)]
    pub(in crate::view) fn slot_height(&self, index: usize) -> f32 {
        self.slots
            .get(index)
            .map_or(0.0, |slot| slot.end - slot.start)
    }

    #[cfg(test)]
    pub(in crate::view) fn slot_start(&self, index: usize) -> f32 {
        self.slots.get(index).map_or(0.0, |slot| slot.start)
    }

    /// Top of the viewport (transcript coordinates) for a scroll distance from the bottom.
    pub(in crate::view) fn scroll_top(&self, view_h: f32, scroll_up: f32) -> f32 {
        scroll_top_of(self.total, view_h, scroll_up)
    }

    /// Phase 2: build the messages that touch the viewport and cut them at item granularity.
    /// With an `origin` (window position of the column's content box) the drawn text lines are
    /// reported to the state for selection and the selected spans are painted.
    pub(in crate::view) fn slice(
        self,
        state: &State,
        session: &Session,
        session_index: usize,
        chat_w: f32,
        window: SliceWindow,
    ) -> Vec<El> {
        let SliceWindow {
            view_h,
            scroll_up,
            origin,
        } = window;
        let total = self.total;
        let max_scroll = (total - view_h).max(0.0);
        let scroll_top = (total - view_h - scroll_up).clamp(0.0, max_scroll);
        let visible_end = scroll_top + view_h;
        let ctx = message_ctx(state, session, session_index);
        let mut children: Vec<El> = Vec::new();
        let mut lines = Vec::new();
        select::set_enabled(origin.is_some());
        'messages: for slot in &self.slots {
            if slot.end <= scroll_top + 0.5 {
                continue;
            }
            if slot.start >= visible_end - 0.5 {
                break;
            }
            let span = Span::new(scroll_top - slot.start, visible_end - slot.start);
            let items = message_items(
                state,
                session,
                session_index,
                chat_w,
                slot.index,
                &ctx,
                span,
            );
            if let Some(origin) = origin {
                let mut starts = Vec::with_capacity(items.len());
                let mut at = slot.start;
                for height in items.heights() {
                    starts.push(at);
                    at += *height;
                }
                lines.extend(select::place(
                    &select::take_stash(),
                    &starts,
                    origin,
                    scroll_top,
                    visible_end,
                ));
            }
            let mut acc = slot.start;
            for (height, element) in items.into_each() {
                // An item that was not built lies outside the viewport: it only takes room.
                let Some(element) = element else {
                    if acc >= visible_end - 0.5 {
                        break 'messages;
                    }
                    acc += height;
                    continue;
                };
                if !push_visible_item(
                    &mut children,
                    &mut acc,
                    (height, element),
                    chat_w,
                    scroll_top,
                    visible_end,
                ) {
                    break 'messages;
                }
            }
        }
        select::set_enabled(false);
        if origin.is_some() {
            state.report_selectable_lines(lines);
        }
        let mut acc = self.tail_start;
        for item in self.tail {
            if !push_visible_item(
                &mut children,
                &mut acc,
                item,
                chat_w,
                scroll_top,
                visible_end,
            ) {
                break;
            }
        }
        children
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(used: u64) -> Entry {
        Entry {
            fingerprint: 0,
            wrap_sig: 0,
            code_keys: Box::new([]),
            heights: Rc::from([]),
            used,
        }
    }

    fn key(session: u64, width: u32) -> Key {
        Key {
            session,
            index: 0,
            width_bits: width,
            actions: false,
        }
    }

    #[test]
    fn layout_cache_drops_stale_entries_at_the_cap() {
        let mut cache = LayoutCache {
            pass: 1,
            ..LayoutCache::default()
        };
        for i in 0..CACHE_CAP {
            cache.insert(key(i as u64, 0), entry(1));
        }
        assert_eq!(cache.entries.len(), CACHE_CAP);
        cache.pass = 20;
        cache.insert(key(CACHE_CAP as u64, 0), entry(20));
        assert_eq!(cache.entries.len(), 1, "only the current pass survived");

        // Entries all used in the current pass cannot be retained past the cap: the
        // cache starts over bounded rather than growing.
        for i in 0..CACHE_CAP {
            cache.insert(key(1_000_000 + i as u64, 0), entry(20));
        }
        cache.insert(key(9_999_999, 0), entry(20));
        assert!(
            cache.entries.len() <= CACHE_CAP,
            "{} entries after overflow",
            cache.entries.len()
        );
    }

    #[test]
    fn layout_cache_stays_bounded_over_a_hundred_widths_and_five_hundred_sessions() {
        let mut cache = LayoutCache::default();
        for session in 0..500u64 {
            cache.pass = session;
            for width in 0..100u32 {
                for index in 0..2usize {
                    cache.insert(
                        Key {
                            session,
                            index,
                            width_bits: width,
                            actions: false,
                        },
                        entry(session),
                    );
                }
            }
            assert!(
                cache.entries.len() <= CACHE_CAP,
                "session {session}: {} entries",
                cache.entries.len()
            );
        }
    }
}
