//! Per-message measuring: memo, estimate or exact build.

use super::*;

thread_local! {
    pub(super) static CALIBRATION: RefCell<Calibration> = RefCell::new(Calibration::default());
}

/// Heights of one message as measured so far.
#[derive(Clone)]
pub(super) enum Heights {
    Exact(Rc<[f32]>),
    /// Not measured: the message's shape and the height it models to now.
    Estimate(Rc<Shape>, f32),
}

/// What decides a message's memo entry and its estimate.
#[derive(Clone, Copy)]
pub(super) struct MsgKey {
    pub(super) key: Key,
    pub(super) fingerprint: u64,
    /// Prompts and replies before this message (see [`code_block::Owner`]).
    pub(super) ordinal: usize,
    pub(super) expanded: bool,
    pub(super) streaming: bool,
}

/// Per-frame measuring context: the memo keys of every message and what is known of its height.
pub(super) struct Measure<'a> {
    pub(super) state: &'a State,
    pub(super) session: &'a Session,
    pub(super) session_index: usize,
    pub(super) chat_w: f32,
    pub(super) ctx: MessageCtx,
    pub(super) session_hash: u64,
    pub(super) keys: Vec<MsgKey>,
    pub(super) heights: Vec<Heights>,
}

impl<'a> Measure<'a> {
    pub(super) fn new(
        state: &'a State,
        session: &'a Session,
        session_index: usize,
        chat_w: f32,
    ) -> Self {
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
    pub(super) fn memoised(&self, index: usize) -> Option<Rc<[f32]>> {
        let MsgKey {
            key, fingerprint, ..
        } = self.keys[index];
        CACHE.with(|cache| cache.borrow_mut().lookup(key, fingerprint, self.state))
    }

    /// Build message `index` and memoise its heights.
    pub(super) fn build(&self, index: usize) -> Rc<[f32]> {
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

    pub(super) fn shape(&self, index: usize) -> Rc<Shape> {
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
    pub(super) fn estimate(&self, calibration: &Calibration, shape: &Shape, index: usize) -> f32 {
        calibration.estimate(shape, self.chat_w, self.keys[index].key.actions, &|key| {
            self.state.code_wrap(key)
        })
    }

    pub(super) fn exact(&self, index: usize) -> Rc<[f32]> {
        self.memoised(index).unwrap_or_else(|| self.build(index))
    }

    /// Every message exact (the memo where it has the message).
    pub(super) fn all_exact(&mut self) {
        self.heights = (0..self.keys.len())
            .map(|index| Heights::Exact(self.exact(index)))
            .collect();
    }

    /// The memo's messages exact, the others estimated.
    pub(super) fn memo_or_estimate(&mut self) {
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
    pub(super) fn reestimate(&mut self) {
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
    pub(super) fn slots(&self) -> (Vec<Slot>, f32) {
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

    pub(super) fn estimated_count(&self) -> usize {
        self.heights
            .iter()
            .filter(|heights| matches!(heights, Heights::Estimate(..)))
            .count()
    }

    /// Make every estimated message that touches `[from, to)` exact. True when any was.
    pub(super) fn measure_range(&mut self, slots: &[Slot], from: f32, to: f32) -> bool {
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
