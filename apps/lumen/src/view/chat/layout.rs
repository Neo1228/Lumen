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

mod anchor;
mod assemble;
mod cache;
mod measure;

use anchor::ANCHOR;
use anchor::{Reveal, anchored_scroll, line_top, record_anchor, reveal_scroll, scroll_top_of};
use cache::CACHE;
#[cfg(test)]
use cache::{CACHE_CAP, LayoutCache};
#[cfg(test)]
pub(in crate::view) use cache::{CacheStats, cache_reset, cache_stats, calibration_reset};
use cache::{Entry, Key, REREAD_TAIL, claim_count, code_wrap_keys, revision, wrap_signature};
#[cfg(test)]
use measure::CALIBRATION;
use measure::{Heights, Measure};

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
