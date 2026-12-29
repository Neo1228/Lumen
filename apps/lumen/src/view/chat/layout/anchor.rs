//! Scroll anchoring and reveal positions.

use super::*;

thread_local! {
    pub(super) static ANCHOR: std::cell::Cell<Option<ScrollAnchor>> = const { std::cell::Cell::new(None) };
}

/// Viewport top in transcript coordinates for a scroll distance from the bottom.
pub(super) fn scroll_top_of(total: f32, view_h: f32, scroll: f32) -> f32 {
    let max_scroll = (total - view_h).max(0.0);
    (total - view_h - scroll).clamp(0.0, max_scroll)
}

/// Space kept above a revealed message so it does not touch the pane edge.
pub(super) const REVEAL_CONTEXT: f32 = 24.0;

/// Space kept above a revealed line inside a message: clear of the find bar.
pub(super) const REVEAL_LINE_CONTEXT: f32 = 64.0;

/// What a reveal has to bring into view: a message, and the line of it that holds the match
/// (else how far into the message the match is, by character count).
#[derive(Clone, Copy)]
pub(super) struct Reveal {
    pub(super) msg: usize,
    pub(super) line: Option<f32>,
    pub(super) frac: f32,
}

/// How far into message `msg` the line holding char `offset` of its plain text is drawn. Builds
/// the whole message, since only a drawn line knows where it sits.
pub(super) fn line_top(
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
pub(super) fn reveal_scroll(slots: &[Slot], total: f32, view_h: f32, reveal: Reveal) -> f32 {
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
pub(super) fn anchored_scroll(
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
pub(super) fn record_anchor(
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
