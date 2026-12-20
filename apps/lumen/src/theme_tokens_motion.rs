//! Motion tokens: the four durations in milliseconds and seconds, tied to the UI crate's motion
//! spec so a view never hard-codes a duration.
//!
//! The runtime applies the timed effects itself (hover, press, focus ring, scrollbars, fill
//! fades, loading pulses). These tokens are for view code that sizes a delay or labels a
//! duration, and for the design-token documentation.

#![allow(
    dead_code,
    reason = "design tokens for view code and docs; tied to the motion spec by the tests below"
)]

use std::cell::Cell;

thread_local! {
    static REDUCED: Cell<bool> = const { Cell::new(false) };
}

/// Mirror the effective Reduce Motion setting for view code that swaps a moving mark for a still
/// one (a spinner becomes a full ring or an hourglass). The runtime holds loops still by itself.
pub(crate) fn set_reduced(on: bool) {
    REDUCED.with(|cell| cell.set(on));
}

/// Whether views should draw the still variant of a moving mark.
pub(crate) fn reduced() -> bool {
    REDUCED.with(Cell::get)
}

/// 100 ms: quick feedback.
pub(crate) const FAST_MS: u32 = 100;
/// 150 ms: hover and press tint, focus ring, scrollbar, popover enter and exit.
pub(crate) const BASE_MS: u32 = 150;
/// 200 ms: dialog enter, accordion, sidebar collapse, tab switch, toast enter.
pub(crate) const MEDIUM_MS: u32 = 200;
/// 300 ms: sheet open, progress value change.
pub(crate) const SLOW_MS: u32 = 300;
/// 120 ms: media stage image crossfade.
pub(crate) const MEDIA_CROSSFADE_MS: u32 = 120;
/// 180 ms: settings shell enter, compact agent expansion, sidebar fold/unfold, board card exit.
pub(crate) const QUICK_OUT_MS: u32 = 180;
/// 240 ms: agent board card enter.
pub(crate) const BOARD_CARD_IN_MS: u32 = 240;
/// 260 ms: feature wall child card enter, agent board group move.
pub(crate) const BOARD_MOVE_MS: u32 = 260;
/// 280 ms: quiet turn leave collapse phase.
pub(crate) const QUIET_LEAVE_COLLAPSE_MS: u32 = 280;
/// 460 ms: feature wall click ring.
pub(crate) const CLICK_RING_MS: u32 = 460;
/// 580 ms: quiet turn leave overall.
pub(crate) const QUIET_LEAVE_MS: u32 = 580;
/// 850 ms: tab-entry caret full blink period.
pub(crate) const TAB_ENTRY_CARET_MS: u32 = 850;
/// 1100 ms: feature wall received-message tint and meta pulse.
pub(crate) const FEATURE_POP_MS: u32 = 1100;
/// 1800 ms: contextual tour target ring loop.
pub(crate) const TOUR_RING_MS: u32 = 1800;
/// 2400 ms: browser agent cursor glow breathe.
pub(crate) const BROWSER_GLOW_MS: u32 = 2400;
/// 36 s: feature wall marquee loop.
pub(crate) const FEATURE_MARQUEE_MS: u32 = 36_000;
/// 7 s: onboarding launch demo loop.
pub(crate) const ONBOARDING_DEMO_MS: u32 = 7000;

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_framework::{DURATION_BASE, DURATION_FAST, DURATION_MEDIUM, DURATION_SLOW};

    #[test]
    fn millisecond_tokens_match_the_ui_motion_spec() {
        for (ms, secs) in [
            (FAST_MS, DURATION_FAST),
            (BASE_MS, DURATION_BASE),
            (MEDIUM_MS, DURATION_MEDIUM),
            (SLOW_MS, DURATION_SLOW),
        ] {
            assert!(
                (ms as f32 / 1000.0 - secs).abs() < 1e-6,
                "{ms} ms vs {secs} s"
            );
        }
    }

    #[test]
    fn high_contrast_flag_switches_the_active_tokens_per_thread() {
        let normal = crate::theme_tokens::tokens().border;
        crate::theme_tokens::set_high_contrast(true);
        crate::theme_tokens::set_dark(true);
        let hc = crate::theme_tokens::tokens();
        assert_eq!(hc.background, lumen_framework::Color::rgb(0, 0, 0));
        assert_eq!(hc.border, lumen_framework::Color::rgb(255, 255, 255));
        crate::theme_tokens::set_high_contrast(false);
        assert_eq!(crate::theme_tokens::tokens().border, normal);
    }
}
