//! Correction factors learned from measured messages.

use super::*;

/// Learned factor per kind on the wrapped part of the model: `(measured wrapped px, modelled
/// wrapped px)` summed over the messages measured so far.
#[derive(Clone, Copy, Default)]
pub(in crate::view::chat) struct Calibration {
    pub(super) sums: [(f64, f64); KINDS],
}

impl Calibration {
    /// Learn from a message measured at `chat_w`: `height` is its exact height.
    pub(in crate::view::chat) fn learn(
        &mut self,
        shape: &Shape,
        chat_w: f32,
        actions: bool,
        wraps: Wraps<'_>,
        height: f32,
    ) {
        let parts = shape.parts(chat_w, actions, wraps);
        if parts.wrapped < 1.0 {
            return;
        }
        let measured = (height - parts.fixed).max(0.0);
        // One odd message (a huge unbreakable token, a table that overflows) counts at most
        // twice its modelled size.
        let measured = measured.clamp(parts.wrapped * 0.5, parts.wrapped * 2.0);
        let sums = &mut self.sums[shape.kind().index()];
        sums.0 += f64::from(measured);
        sums.1 += f64::from(parts.wrapped);
    }

    /// The factor on the wrapped part for `kind` (1.0 until something was measured).
    pub(in crate::view::chat) fn scale(&self, kind: Kind) -> f32 {
        let (measured, modelled) = self.sums[kind.index()];
        (((measured + PRIOR_PX) / (modelled + PRIOR_PX)) as f32).clamp(SCALE_RANGE.0, SCALE_RANGE.1)
    }

    pub(in crate::view::chat) fn estimate(
        &self,
        shape: &Shape,
        chat_w: f32,
        actions: bool,
        wraps: Wraps<'_>,
    ) -> f32 {
        let parts = shape.parts(chat_w, actions, wraps);
        parts.fixed + parts.wrapped * self.scale(shape.kind())
    }
}
