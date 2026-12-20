//! The motion spec: the four durations, the easing curves and the named transitions every
//! timed effect uses.
//!
//! Positional motion stays on the springs ([`crate::motion`]); this module covers the timed
//! effects (colour fades, enter and exit, collapse, shimmer, spinner). Every transition
//! reports full progress at once under reduced motion, so a caller never branches on it.

/// 100 ms: press feedback, hover fade-in, tooltip and popover exit.
pub const DURATION_FAST: f32 = 0.100;
/// 150 ms: hover fade-out, focus ring, scrollbar thumb, popover and toast exit.
pub const DURATION_BASE: f32 = 0.150;
/// 200 ms: popover/menu/dialog enter, accordion, sidebar collapse, tab switch, toast enter.
pub const DURATION_MEDIUM: f32 = 0.200;
/// 300 ms: sheet open, progress bar value changes.
pub const DURATION_SLOW: f32 = 0.300;

/// Loading shimmer sweep period.
pub const SHIMMER_PERIOD: f32 = 2.0;
/// Spinner: one full turn.
pub const SPINNER_PERIOD: f32 = 1.0;
/// Angles per turn of a stepped spinner: 12 steps a second at [`SPINNER_PERIOD`].
pub const SPINNER_STEPS: u8 = 12;
/// `spin` value of a spinner that turns smoothly instead of in steps.
pub const SPIN_SMOOTH: u8 = 255;
/// Idle time after the last scroll or pointer activity before an overlay scrollbar fades out.
pub const SCROLLBAR_IDLE: f32 = 1.2;

/// A CSS-style cubic Bézier easing curve through (0,0) and (1,1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// Constant speed (spinner, shimmer).
    Linear,
    /// `cubic-bezier(0, 0, 0.2, 1)`: entering elements decelerate into place.
    EaseOut,
    /// `cubic-bezier(0.4, 0, 1, 1)`: leaving elements accelerate away.
    EaseIn,
    /// `cubic-bezier(0.4, 0, 0.2, 1)`: state changes in place (the default of utility CSS).
    EaseInOut,
    /// `cubic-bezier(0.22, 1, 0.36, 1)`: large surfaces (sheets, width changes).
    Emphasized,
}

impl Easing {
    const fn points(self) -> Option<[f32; 4]> {
        match self {
            Self::Linear => None,
            Self::EaseOut => Some([0.0, 0.0, 0.2, 1.0]),
            Self::EaseIn => Some([0.4, 0.0, 1.0, 1.0]),
            Self::EaseInOut => Some([0.4, 0.0, 0.2, 1.0]),
            Self::Emphasized => Some([0.22, 1.0, 0.36, 1.0]),
        }
    }

    /// Eased value for linear progress `t` (clamped to 0..=1).
    #[must_use]
    pub fn apply(self, t: f32) -> f32 {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let Some([x1, y1, x2, y2]) = self.points() else {
            return t;
        };
        if t <= 0.0 || t >= 1.0 {
            return t;
        }
        let bezier = |a: f32, b: f32, s: f32| {
            let inv = 1.0 - s;
            3.0 * inv * inv * s * a + 3.0 * inv * s * s * b + s * s * s
        };
        // Solve x(s) = t by bisection: x is monotonic for control x in 0..=1.
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if bezier(x1, x2, mid) < t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        bezier(y1, y2, 0.5 * (lo + hi)).clamp(0.0, 1.0)
    }
}

/// A duration with an easing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    /// Seconds.
    pub duration: f32,
    pub easing: Easing,
}

impl Transition {
    #[must_use]
    pub const fn new(duration: f32, easing: Easing) -> Self {
        Self { duration, easing }
    }

    /// Eased progress `elapsed` seconds in. Reduced motion (or a zero duration) is complete.
    #[must_use]
    pub fn progress(self, elapsed: f32, reduce_motion: bool) -> f32 {
        if reduce_motion || self.duration <= 0.0 {
            return 1.0;
        }
        self.easing.apply(elapsed / self.duration)
    }

    /// Value between `from` and `to` after `elapsed` seconds.
    #[must_use]
    pub fn mix(self, from: f32, to: f32, elapsed: f32, reduce_motion: bool) -> f32 {
        from + (to - from) * self.progress(elapsed, reduce_motion)
    }
}

/// Named transitions: one per interaction, so a duration is never picked ad hoc.
pub mod transitions {
    use super::{DURATION_BASE, DURATION_FAST, DURATION_MEDIUM, DURATION_SLOW, Easing, Transition};

    /// Hover tint appearing.
    pub const HOVER_IN: Transition = Transition::new(DURATION_FAST, Easing::EaseOut);
    /// Hover tint leaving.
    pub const HOVER_OUT: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Press tint.
    pub const PRESS: Transition = Transition::new(DURATION_FAST, Easing::EaseOut);
    /// Focus ring in and out.
    pub const FOCUS_RING: Transition = Transition::new(DURATION_BASE, Easing::EaseOut);
    /// Scrollbar thumb between rest, hover and drag, and its idle fade.
    pub const SCROLLBAR: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Popover, menu, select and tooltip enter.
    pub const POPOVER_IN: Transition = Transition::new(DURATION_BASE, Easing::EaseOut);
    /// Popover, menu, select and tooltip exit.
    pub const POPOVER_OUT: Transition = Transition::new(DURATION_FAST, Easing::EaseIn);
    /// Dialog enter.
    pub const DIALOG_IN: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseOut);
    /// Dialog exit.
    pub const DIALOG_OUT: Transition = Transition::new(DURATION_BASE, Easing::EaseIn);
    /// Sheet or drawer open.
    pub const SHEET_IN: Transition = Transition::new(DURATION_SLOW, Easing::Emphasized);
    /// Tab content switch and indicator slide.
    pub const TAB_SWITCH: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
    /// Sidebar collapse and expand.
    pub const SIDEBAR: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
    /// Accordion and collapsible height.
    pub const COLLAPSE: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
    /// Toast slide in.
    pub const TOAST_IN: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseOut);
    /// Toast slide out.
    pub const TOAST_OUT: Transition = Transition::new(DURATION_BASE, Easing::EaseIn);
    /// Determinate progress bar value change.
    pub const PROGRESS: Transition = Transition::new(DURATION_SLOW, Easing::EaseOut);
    /// Smooth scroll to an anchor.
    pub const SCROLL_TO: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
}

/// Repeating phase in 0..1 for a looping effect `time` seconds into a `period`.
/// Reduced motion holds the start phase: a still shimmer and a still spinner.
#[must_use]
pub fn loop_phase(time: f64, period: f32, reduce_motion: bool) -> f32 {
    if reduce_motion || period <= 0.0 || !time.is_finite() {
        return 0.0;
    }
    (time.max(0.0) / f64::from(period)).fract() as f32
}
