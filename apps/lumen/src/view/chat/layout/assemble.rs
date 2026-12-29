//! Builds the visible slice of the transcript.

use super::*;

impl TranscriptLayout {
    pub(super) fn assemble(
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
