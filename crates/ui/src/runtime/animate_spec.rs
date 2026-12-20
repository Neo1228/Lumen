//! The motion spec: the four durations, the easing curves and the named transitions every
//! timed effect uses.
//!
//! Positional motion stays on the springs ([`crate::motion`]); this module covers the timed
//! effects (colour fades, enter and exit, collapse, shimmer, spinner). Every transition
//! reports full progress at once under reduced motion, so a caller never branches on it.

/// 100 ms: quick feedback (the one `duration-100` of the reference).
pub const DURATION_FAST: f32 = 0.100;
/// 150 ms: hover and press tint, focus ring, scrollbar thumb, popover enter and exit.
pub const DURATION_BASE: f32 = 0.150;
/// 200 ms: popover/menu/dialog enter, accordion, sidebar collapse, tab switch, toast enter.
pub const DURATION_MEDIUM: f32 = 0.200;
/// 300 ms: sheet open, progress bar value changes.
pub const DURATION_SLOW: f32 = 0.300;

/// 400 ms: a toast of the stack sliding in or out.
const DURATION_TOAST_STACK: f32 = 0.400;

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
    /// `cubic-bezier(0.25, 0.1, 0.25, 1)`: the CSS `ease` keyword, the default of keyframe
    /// animations (popover, tooltip and dialog enter and exit).
    Ease,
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
            Self::Ease => Some([0.25, 0.1, 0.25, 1.0]),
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
    use super::{DURATION_BASE, DURATION_MEDIUM, DURATION_SLOW, Easing, Transition};

    /// Hover tint appearing (`transition-colors`: 150 ms, ease-in-out, both ways).
    pub const HOVER_IN: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Hover tint leaving.
    pub const HOVER_OUT: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Press tint (the same `transition-colors`).
    pub const PRESS: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Focus ring in and out (`transition-[color,box-shadow]`).
    pub const FOCUS_RING: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Scrollbar thumb between rest, hover and drag, and its idle fade.
    pub const SCROLLBAR: Transition = Transition::new(DURATION_BASE, Easing::EaseInOut);
    /// Popover, menu, select and tooltip enter (150 ms, CSS `ease`).
    pub const POPOVER_IN: Transition = Transition::new(DURATION_BASE, Easing::Ease);
    /// Popover, menu, select and tooltip exit (the same 150 ms, CSS `ease`).
    pub const POPOVER_OUT: Transition = Transition::new(DURATION_BASE, Easing::Ease);
    /// Dialog enter (200 ms, CSS `ease`).
    pub const DIALOG_IN: Transition = Transition::new(DURATION_MEDIUM, Easing::Ease);
    /// Dialog exit (200 ms, CSS `ease`).
    pub const DIALOG_OUT: Transition = Transition::new(DURATION_MEDIUM, Easing::Ease);
    /// Sheet or drawer open (300 ms ease-in-out).
    pub const SHEET_IN: Transition = Transition::new(DURATION_SLOW, Easing::EaseInOut);
    /// Sheet or drawer close (200 ms ease-in-out).
    pub const SHEET_OUT: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
    /// A toast of the stack sliding in or out (400 ms, the stack library's curve).
    pub const TOAST_STACK: Transition =
        Transition::new(super::DURATION_TOAST_STACK, Easing::Emphasized);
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

/// How an element enters and leaves: a fade with an optional scale about a point and an optional
/// slide, over a [`Transition`] each way ([`crate::El::enter`]). Every primitive painted inside the
/// element takes part; hit targets stay where the element settles.
///
/// The runtime tracks an element by [`Enter::id`]. A new id starts the enter; an id that vanishes
/// from the view plays the exit (when there is one) on a copy of what was last painted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enter {
    /// Identity across frames: a hash of the element key, or of a name shared by a group.
    pub id: u64,
    /// Enter transition.
    pub enter: Transition,
    /// Exit transition; `None` removes the element at once.
    pub exit: Option<Transition>,
    /// Opacity at the start of the enter and the end of the exit.
    pub alpha: f32,
    /// Scale at the start of the enter and the end of the exit (1 is none).
    pub scale: f32,
    /// Slide at the start of the enter and the end of the exit, in px.
    pub slide: (f32, f32),
    /// Fixed point of the scale and the slide, as fractions of the element's box.
    pub origin: (f32, f32),
}

impl Enter {
    /// A fade for the element with `id` (see [`Enter::id_of`]) over `enter`; no exit.
    #[must_use]
    pub const fn fade(id: u64, enter: Transition) -> Self {
        Self {
            id,
            enter,
            exit: None,
            alpha: 0.0,
            scale: 1.0,
            slide: (0.0, 0.0),
            origin: (0.5, 0.5),
        }
    }

    /// Stable id of a key (FNV-1a), the same on every frame and every run.
    #[must_use]
    pub const fn id_of(key: &str) -> u64 {
        let bytes = key.as_bytes();
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut i = 0;
        while i < bytes.len() {
            hash ^= bytes[i] as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
            i += 1;
        }
        hash
    }

    /// Play `exit` when the element goes away.
    #[must_use]
    pub const fn with_exit(mut self, exit: Transition) -> Self {
        self.exit = Some(exit);
        self
    }

    /// Start (and end) at `scale` about `origin`.
    #[must_use]
    pub const fn with_scale(mut self, scale: f32, origin: (f32, f32)) -> Self {
        self.scale = scale;
        self.origin = origin;
        self
    }

    /// Start (and end) `slide` px away.
    #[must_use]
    pub const fn with_slide(mut self, dx: f32, dy: f32) -> Self {
        self.slide = (dx, dy);
        self
    }

    /// Start (and end) at opacity `alpha`.
    #[must_use]
    pub const fn with_alpha(mut self, alpha: f32) -> Self {
        self.alpha = alpha;
        self
    }

    /// How far (0 = start, 1 = settled) the enter is `elapsed` seconds in.
    #[must_use]
    pub fn enter_progress(&self, elapsed: f32, reduce_motion: bool) -> f32 {
        self.enter.progress(elapsed, reduce_motion)
    }

    /// How far (1 = settled, 0 = gone) the exit is `elapsed` seconds in.
    #[must_use]
    pub fn exit_progress(&self, elapsed: f32, reduce_motion: bool) -> f32 {
        self.exit
            .map_or(0.0, |exit| 1.0 - exit.progress(elapsed, reduce_motion))
    }
}
