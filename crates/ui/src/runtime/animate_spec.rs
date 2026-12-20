//! The motion spec: the four durations, the easing curves and the named transitions every
//! timed effect uses.
//!
//! Positional motion stays on the springs ([`crate::motion`]); this module covers the timed
//! effects (colour fades, enter and exit, collapse, shimmer, spinner). Every transition
//! reports full progress at once under reduced motion, so a caller never branches on it.

use crate::geometry::Color;
use std::sync::{Mutex, OnceLock};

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

/// Settings shell enter (`settings-shell-enter`: 180 ms ease-out, opacity 0 and translateY(8px)).
pub(crate) const SETTINGS_SHELL_DURATION: f32 = 0.180;
/// Media stage image crossfade (`media-stage-crossfade`: 120 ms ease-out from opacity 0.28).
pub(crate) const MEDIA_CROSSFADE_DURATION: f32 = 0.120;
/// Compact agent expansion grid and content reveal (180 ms `cubic-bezier(0.16, 1, 0.3, 1)`).
pub(crate) const COMPACT_EXPANSION_DURATION: f32 = 0.180;
/// Contextual tour target ring loop (`contextual-tour-target-ring`: 1.8 s ease-out, infinite).
pub(crate) const TOUR_RING_PERIOD: f32 = 1.8;
/// Feature wall marquee loop (`feature-wall-marquee-flow`: 36 s linear, infinite).
pub(crate) const FEATURE_MARQUEE_PERIOD: f32 = 36.0;
/// Feature wall click ring (`feature-wall-click-ring`: 460 ms ease-out).
pub(crate) const FEATURE_CLICK_RING_DURATION: f32 = 0.460;
/// Feature wall received-message tint (`feature-wall-msg-pop`: 1100 ms ease-out).
pub(crate) const FEATURE_MSG_POP_DURATION: f32 = 1.100;
/// Feature wall child card enter (`feature-wall-child-card-in`: 260 ms ease-out).
pub(crate) const FEATURE_CHILD_CARD_DURATION: f32 = 0.260;
/// Onboarding launch demo loop (7 s, infinite).
pub(crate) const ONBOARDING_DEMO_PERIOD: f32 = 7.0;
/// Browser agent cursor glow breathe (`browser-agent-glow-breathe`: 2.4 s ease-in-out, infinite).
pub(crate) const BROWSER_GLOW_PERIOD: f32 = 2.4;
/// Sidebar fold and unfold (`sidebar-workspaces-fold` / `-unfold`: 180 ms SwiftOut).
pub(crate) const SIDEBAR_FOLD_DURATION: f32 = 0.180;
/// Agent board view-transition group move (260 ms `cubic-bezier(0.2, 0, 0, 1)`).
pub(crate) const BOARD_MOVE_DURATION: f32 = 0.260;
/// Agent board card enter (240 ms `cubic-bezier(0.2, 0, 0, 1)`).
pub(crate) const BOARD_CARD_IN_DURATION: f32 = 0.240;
/// Agent board card exit (180 ms `cubic-bezier(0.4, 0, 1, 1)`).
pub(crate) const BOARD_CARD_OUT_DURATION: f32 = 0.180;
/// Quiet turn leave whole animation (`native-chat-quiet-turn-leave`: 580 ms linear).
pub(crate) const QUIET_TURN_LEAVE_DURATION: f32 = 0.580;
/// Quiet turn leave fade phase (first 300 ms, ease).
pub(crate) const QUIET_TURN_FADE_DURATION: f32 = 0.300;
/// Quiet turn leave collapse phase (last 280 ms, `cubic-bezier(0.2, 0, 0, 1)`).
pub(crate) const QUIET_TURN_COLLAPSE_DURATION: f32 = 0.280;
/// Tab-entry caret full period (`tab-entry-caret`: 850 ms step-end, infinite).
pub(crate) const TAB_ENTRY_CARET_PERIOD: f32 = 0.850;

/// Loading shimmer sweep period.
pub const SHIMMER_PERIOD: f32 = 2.0;
/// Skeleton bar shimmer sweep period (the reference palette skeleton bar: 1.45 s).
pub const SKELETON_PERIOD: f32 = 1.45;
/// Strips that draw the skeleton shimmer gradient band.
pub const SWEEP_LAYERS: usize = 8;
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
    /// CSS keyword `ease-out`: `cubic-bezier(0, 0, 0.58, 1)` (raw keyframe animations).
    CssEaseOut,
    /// CSS keyword `ease-in`: `cubic-bezier(0.42, 0, 1, 1)` (raw keyframe animations).
    CssEaseIn,
    /// `cubic-bezier(0.22, 1, 0.36, 1)`: large surfaces (sheets, width changes).
    Emphasized,
    /// CSS keyword `ease-in-out`: `cubic-bezier(0.42, 0, 0.58, 1)` (skeleton sweep).
    CssEaseInOut,
    /// Tailwind `animate-pulse` curve: `cubic-bezier(0.4, 0, 0.6, 1)`.
    Pulse,
    /// Kanban sheet open curve: `cubic-bezier(0.16, 1, 0.3, 1)`.
    SwiftOut,
    /// Kanban sheet close curve: `cubic-bezier(0.7, 0, 0.84, 0)`.
    SwiftIn,
    /// Bottom subagent sheet curve: `cubic-bezier(0.2, 0.8, 0.2, 1)`.
    Sheet,
    /// Agent board view-transition curve: `cubic-bezier(0.2, 0, 0, 1)`.
    Board,
    /// CSS `steps(1, end)`: hold the start value of each segment and jump at its end.
    StepEnd,
}

impl Easing {
    const fn points(self) -> Option<[f32; 4]> {
        match self {
            Self::Linear => None,
            Self::Ease => Some([0.25, 0.1, 0.25, 1.0]),
            Self::EaseOut => Some([0.0, 0.0, 0.2, 1.0]),
            Self::EaseIn => Some([0.4, 0.0, 1.0, 1.0]),
            Self::CssEaseOut => Some([0.0, 0.0, 0.58, 1.0]),
            Self::CssEaseIn => Some([0.42, 0.0, 1.0, 1.0]),
            Self::EaseInOut => Some([0.4, 0.0, 0.2, 1.0]),
            Self::Emphasized => Some([0.22, 1.0, 0.36, 1.0]),
            Self::CssEaseInOut => Some([0.42, 0.0, 0.58, 1.0]),
            Self::Pulse => Some([0.4, 0.0, 0.6, 1.0]),
            Self::SwiftOut => Some([0.16, 1.0, 0.3, 1.0]),
            Self::SwiftIn => Some([0.7, 0.0, 0.84, 0.0]),
            Self::Sheet => Some([0.2, 0.8, 0.2, 1.0]),
            Self::Board => Some([0.2, 0.0, 0.0, 1.0]),
            Self::StepEnd => None,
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
        if matches!(self, Self::StepEnd) {
            return if t >= 1.0 { 1.0 } else { 0.0 };
        }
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
    /// Accordion and collapsible height (the disclosure chevron turn: 200 ms ease-in-out).
    pub const COLLAPSE: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
    /// Collapsible opening: height 0 to content, 200 ms ease-out (`collapsible-down`).
    pub const COLLAPSE_OPEN: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseOut);
    /// Collapsible closing: 180 ms ease-out (`collapsible-up`).
    pub const COLLAPSE_CLOSE: Transition = Transition::new(0.180, Easing::EaseOut);
    /// Update card entering: 200 ms ease-out, sliding from the right.
    pub const UPDATE_CARD_IN: Transition = Transition::new(DURATION_MEDIUM, Easing::CssEaseOut);
    /// Update card leaving: 150 ms ease-in fade.
    pub const UPDATE_CARD_OUT: Transition = Transition::new(DURATION_BASE, Easing::CssEaseIn);
    /// Kanban sheet opening: 300 ms `cubic-bezier(0.16, 1, 0.3, 1)` clip-path reveal.
    pub const KANBAN_IN: Transition = Transition::new(DURATION_SLOW, Easing::SwiftOut);
    /// Kanban sheet closing: 200 ms `cubic-bezier(0.7, 0, 0.84, 0)`.
    pub const KANBAN_OUT: Transition = Transition::new(DURATION_MEDIUM, Easing::SwiftIn);
    /// Skeleton shimmer sweep: 1.45 s ease-in-out.
    pub const SKELETON: Transition = Transition::new(super::SKELETON_PERIOD, Easing::CssEaseInOut);
    /// Toast slide in.
    pub const TOAST_IN: Transition = Transition::new(DURATION_MEDIUM, Easing::CssEaseOut);
    /// Toast slide out.
    pub const TOAST_OUT: Transition = Transition::new(DURATION_BASE, Easing::CssEaseIn);
    /// Determinate progress bar value change.
    pub const PROGRESS: Transition = Transition::new(DURATION_SLOW, Easing::EaseOut);
    /// Smooth scroll to an anchor.
    pub const SCROLL_TO: Transition = Transition::new(DURATION_MEDIUM, Easing::EaseInOut);
    /// Settings view shell enter: 180 ms ease-out (opacity 0 and translateY(8px) to settled).
    pub const SETTINGS_SHELL: Transition =
        Transition::new(super::SETTINGS_SHELL_DURATION, Easing::CssEaseOut);
    /// Media stage image swap crossfade: 120 ms ease-out.
    pub const MEDIA_CROSSFADE: Transition =
        Transition::new(super::MEDIA_CROSSFADE_DURATION, Easing::CssEaseOut);
    /// Compact agent expansion and content reveal: 180 ms `cubic-bezier(0.16, 1, 0.3, 1)`.
    pub const COMPACT_EXPANSION: Transition =
        Transition::new(super::COMPACT_EXPANSION_DURATION, Easing::SwiftOut);
    /// Feature wall click ring: 460 ms ease-out.
    pub const FEATURE_CLICK_RING: Transition =
        Transition::new(super::FEATURE_CLICK_RING_DURATION, Easing::CssEaseOut);
    /// Feature wall child card enter: 260 ms ease-out.
    pub const FEATURE_CHILD_CARD: Transition =
        Transition::new(super::FEATURE_CHILD_CARD_DURATION, Easing::CssEaseOut);
    /// Sidebar section fold and unfold: 180 ms `cubic-bezier(0.16, 1, 0.3, 1)`.
    pub const SIDEBAR_FOLD: Transition =
        Transition::new(super::SIDEBAR_FOLD_DURATION, Easing::SwiftOut);
    /// Agent board view-transition group move: 260 ms `cubic-bezier(0.2, 0, 0, 1)`.
    pub const BOARD_MOVE: Transition = Transition::new(super::BOARD_MOVE_DURATION, Easing::Board);
    /// Agent board card enter: 240 ms `cubic-bezier(0.2, 0, 0, 1)`.
    pub const BOARD_CARD_IN: Transition =
        Transition::new(super::BOARD_CARD_IN_DURATION, Easing::Board);
    /// Agent board card exit: 180 ms `cubic-bezier(0.4, 0, 1, 1)`.
    pub const BOARD_CARD_OUT: Transition =
        Transition::new(super::BOARD_CARD_OUT_DURATION, Easing::EaseIn);
    /// Quiet turn leave: 580 ms linear overall.
    pub const QUIET_TURN_LEAVE: Transition =
        Transition::new(super::QUIET_TURN_LEAVE_DURATION, Easing::Linear);
    /// Quiet turn leave fade: 300 ms ease.
    pub const QUIET_TURN_FADE: Transition =
        Transition::new(super::QUIET_TURN_FADE_DURATION, Easing::Ease);
    /// Quiet turn leave collapse: 280 ms `cubic-bezier(0.2, 0, 0, 1)`.
    pub const QUIET_TURN_COLLAPSE: Transition =
        Transition::new(super::QUIET_TURN_COLLAPSE_DURATION, Easing::Board);
    /// Contextual tour target ring loop: 1.8 s ease-out (repeating).
    pub const TOUR_RING: Transition = Transition::new(super::TOUR_RING_PERIOD, Easing::CssEaseOut);
    /// Feature wall marquee loop: 36 s linear (repeating).
    pub const FEATURE_MARQUEE: Transition =
        Transition::new(super::FEATURE_MARQUEE_PERIOD, Easing::Linear);
    /// Feature wall received-message tint and meta pulse: 1100 ms ease-out.
    pub const FEATURE_POP: Transition =
        Transition::new(super::FEATURE_MSG_POP_DURATION, Easing::CssEaseOut);
    /// Browser agent cursor glow breathe: 2.4 s ease-in-out (repeating).
    pub const BROWSER_GLOW: Transition =
        Transition::new(super::BROWSER_GLOW_PERIOD, Easing::CssEaseInOut);
    /// Onboarding launch demo stepped loop: 7 s `steps(1, end)` (repeating).
    pub const ONBOARDING_DEMO: Transition =
        Transition::new(super::ONBOARDING_DEMO_PERIOD, Easing::StepEnd);
    /// Onboarding launch demo cursor loop: 7 s ease-in-out (repeating).
    pub const ONBOARDING_CURSOR: Transition =
        Transition::new(super::ONBOARDING_DEMO_PERIOD, Easing::CssEaseInOut);
    /// Tab-entry caret loop: 850 ms `step-end` (repeating).
    pub const TAB_ENTRY_CARET: Transition =
        Transition::new(super::TAB_ENTRY_CARET_PERIOD, Easing::StepEnd);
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
    /// Slide as a fraction of the element's own width and height (CSS `translateX(100%)`).
    pub slide_fraction: (f32, f32),
    /// Fixed point of the scale and the slide, as fractions of the element's box.
    pub origin: (f32, f32),
    /// Reveal the element by clipping it from the right (CSS `clip-path: inset(0 100% 0 0)`).
    pub clip_x: bool,
    /// Reveal the element from the top downward (CSS `clip-path: inset(0 0 100% 0)` inverted).
    pub clip_y: bool,
    /// Scale the exit ends at (defaults to `scale` when `None`).
    pub exit_scale: Option<f32>,
    /// Slide the exit ends at, overriding `slide` (the element's own width and height fractions
    /// still apply). Useful when a list folds one way and unfolds the other.
    pub exit_slide: Option<(f32, f32)>,
    /// Separate fade transition on exit; when set the ghost fades to transparent over this
    /// transition instead of using the exit transition and [`Enter::alpha`].
    pub exit_fade: Option<Transition>,
    /// Fraction of the exit duration to wait before the clip/slide geometry starts collapsing.
    pub exit_collapse_delay: f32,
    /// Curve of the exit geometry phase when it differs from the exit transition.
    pub exit_collapse: Option<Transition>,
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
            slide_fraction: (0.0, 0.0),
            origin: (0.5, 0.5),
            clip_x: false,
            clip_y: false,
            exit_scale: None,
            exit_slide: None,
            exit_fade: None,
            exit_collapse_delay: 0.0,
            exit_collapse: None,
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

    /// Slide by a fraction of the element's own size (CSS percentage translation).
    #[must_use]
    pub const fn with_slide_fraction(mut self, fx: f32, fy: f32) -> Self {
        self.slide_fraction = (fx, fy);
        self
    }

    /// Reveal by clipping from the right as the enter progresses.
    #[must_use]
    pub const fn with_clip_x(mut self) -> Self {
        self.clip_x = true;
        self
    }

    /// Reveal from the top downward as the enter progresses (and collapse upward on exit).
    #[must_use]
    pub const fn with_clip_y(mut self) -> Self {
        self.clip_y = true;
        self
    }

    /// End the exit at `scale` instead of the enter's starting scale.
    #[must_use]
    pub const fn with_exit_scale(mut self, scale: f32) -> Self {
        self.exit_scale = Some(scale);
        self
    }

    /// End the exit at `slide` px away instead of the enter's starting slide.
    #[must_use]
    pub const fn with_exit_slide(mut self, dx: f32, dy: f32) -> Self {
        self.exit_slide = Some((dx, dy));
        self
    }

    /// Fade out over `fade` on exit (a separate phase from the overall exit transition).
    #[must_use]
    pub const fn with_exit_fade(mut self, fade: Transition) -> Self {
        self.exit_fade = Some(fade);
        self
    }

    /// Start the exit's clip and slide geometry only `delay` seconds into the exit, over
    /// `collapse`.
    #[must_use]
    pub const fn with_exit_collapse(mut self, delay: f32, collapse: Transition) -> Self {
        self.exit_collapse_delay = delay;
        self.exit_collapse = Some(collapse);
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

    /// Remaining opacity of the exit (1 at its start, 0 once faded), following
    /// [`Enter::exit_fade`] when set and the overall exit transition otherwise.
    #[must_use]
    pub fn exit_fade_progress(&self, elapsed: f32, reduce_motion: bool) -> f32 {
        let Some(exit) = self.exit else {
            return 0.0;
        };
        if reduce_motion {
            return 0.0;
        }
        match self.exit_fade {
            Some(fade) => 1.0 - fade.progress(elapsed, false),
            None => 1.0 - exit.progress(elapsed, false),
        }
    }

    /// Remaining geometry (clip and slide) of the exit (1 at its start, 0 collapsed), holding
    /// full until [`Enter::exit_collapse_delay`] then following [`Enter::exit_collapse`] or the
    /// exit transition.
    #[must_use]
    pub fn exit_geometry_progress(&self, elapsed: f32, reduce_motion: bool) -> f32 {
        let Some(exit) = self.exit else {
            return 0.0;
        };
        if reduce_motion {
            return 0.0;
        }
        let delay = self.exit_collapse_delay.max(0.0);
        if elapsed < delay {
            return 1.0;
        }
        let remaining = elapsed - delay;
        if let Some(collapse) = self.exit_collapse {
            return 1.0 - collapse.progress(remaining, false);
        }
        if delay > 0.0 {
            let duration = (exit.duration - delay).max(f32::EPSILON);
            return 1.0 - exit.easing.apply(remaining / duration);
        }
        1.0 - exit.progress(elapsed, false)
    }
}

/// One stop of a keyframed flash: `at` is the fraction of the duration, `alpha` the opacity
/// factor, `scale` about the element's centre, `dx`/`dy` a shift in px (plus the element's own
/// width and height fractions), and `color` an optional colour the element's paint mixes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlashStop {
    pub at: f32,
    pub alpha: f32,
    pub scale: f32,
    pub dx: f32,
    pub dy: f32,
    pub dx_fraction: f32,
    pub dy_fraction: f32,
    pub color: Option<Color>,
}

impl FlashStop {
    /// A stop at fraction `at` with opacity `alpha` and no transform.
    #[must_use]
    pub const fn new(at: f32, alpha: f32) -> Self {
        Self {
            at,
            alpha,
            scale: 1.0,
            dx: 0.0,
            dy: 0.0,
            dx_fraction: 0.0,
            dy_fraction: 0.0,
            color: None,
        }
    }

    /// Scale about the element's centre.
    #[must_use]
    pub const fn scaled(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Shift by `dx`/`dy` px.
    #[must_use]
    pub const fn shifted(mut self, dx: f32, dy: f32) -> Self {
        self.dx = dx;
        self.dy = dy;
        self
    }

    /// Shift by a fraction of the element's own width and height (CSS percentage translate).
    #[must_use]
    pub const fn shift_fraction(mut self, fx: f32, fy: f32) -> Self {
        self.dx_fraction = fx;
        self.dy_fraction = fy;
        self
    }

    /// Mix the element's painted colour towards `color` (CSS colour keyframes).
    #[must_use]
    pub const fn tinted(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }
}

/// Largest stop count of a const [`Flash`]'s inline stops (kept for API compatibility).
pub const FLASH_STOPS: usize = 4;

/// An immutable stop list shared behind a [`Flash`] pointer, so an element stays small. Lists
/// are interned: a helper building the same stops each frame reuses the same allocation.
#[derive(Debug, PartialEq)]
struct FlashSpec {
    stops: &'static [FlashStop],
    reduced_stop: Option<FlashStop>,
}

static EMPTY_SPEC: FlashSpec = FlashSpec {
    stops: &[],
    reduced_stop: None,
};

fn intern_spec(stops: Box<[FlashStop]>, reduced_stop: Option<FlashStop>) -> &'static FlashSpec {
    static POOL: OnceLock<Mutex<Vec<&'static FlashSpec>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(Vec::new()));
    let Ok(mut guard) = pool.lock() else {
        return Box::leak(Box::new(FlashSpec {
            stops: Box::leak(stops),
            reduced_stop,
        }));
    };
    if let Some(found) = guard
        .iter()
        .find(|spec| spec.reduced_stop == reduced_stop && spec.stops == &*stops)
    {
        return found;
    }
    let leaked: &'static FlashSpec = Box::leak(Box::new(FlashSpec {
        stops: Box::leak(stops),
        reduced_stop,
    }));
    guard.push(leaked);
    leaked
}

/// A keyframed flash on an element ([`crate::El::flash`]): an overlay ring, tint or demo element
/// animates through the stops over `duration`. Reduced motion holds the reduced stop when set and
/// the first stop otherwise, unless `reduced_animates` is set. A repeating flash loops forever on
/// the runtime clock and keeps the host animating while it is on screen.
#[derive(Clone, Copy, Debug)]
pub struct Flash {
    pub duration: f32,
    pub easing: Easing,
    pub reduced_animates: bool,
    /// Animate only the element's own fill/border, leaving its children untouched (a tint).
    pub own_paint: bool,
    /// Loop the keyframes forever (CSS `infinite`).
    pub repeat: bool,
    spec: &'static FlashSpec,
}

impl PartialEq for Flash {
    fn eq(&self, other: &Self) -> bool {
        self.duration == other.duration
            && self.easing == other.easing
            && self.reduced_animates == other.reduced_animates
            && self.own_paint == other.own_paint
            && self.repeat == other.repeat
            && *self.spec == *other.spec
    }
}

impl Flash {
    /// A flash of `duration` seconds with `easing` between its stops.
    #[must_use]
    pub const fn new(duration: f32, easing: Easing) -> Self {
        Self {
            duration,
            easing,
            reduced_animates: false,
            own_paint: false,
            repeat: false,
            spec: &EMPTY_SPEC,
        }
    }

    /// Append a stop.
    #[must_use]
    pub fn stop(self, at: f32, alpha: f32) -> Self {
        self.push(FlashStop::new(at, alpha))
    }

    /// Append a stop with a scale about the centre.
    #[must_use]
    pub fn stop_scaled(self, at: f32, alpha: f32, scale: f32) -> Self {
        self.push(FlashStop::new(at, alpha).scaled(scale))
    }

    /// Append a stop that also slides horizontally by `dx` px.
    #[must_use]
    pub fn stop_shifted(self, at: f32, alpha: f32, dx: f32) -> Self {
        self.push(FlashStop::new(at, alpha).shifted(dx, 0.0))
    }

    /// Append a fully specified stop ([`FlashStop`]).
    #[must_use]
    pub fn with_stop(self, stop: FlashStop) -> Self {
        self.push(stop)
    }

    fn push(self, stop: FlashStop) -> Self {
        let mut stops = self.spec.stops.to_vec();
        stops.push(stop);
        Self {
            spec: intern_spec(stops.into_boxed_slice(), self.spec.reduced_stop),
            ..self
        }
    }

    /// Let the flash animate under reduced motion instead of holding its first stop.
    #[must_use]
    pub const fn animates_reduced(mut self) -> Self {
        self.reduced_animates = true;
        self
    }

    /// Loop the keyframes forever (CSS `infinite`).
    #[must_use]
    pub const fn repeating(mut self) -> Self {
        self.repeat = true;
        self
    }

    /// Hold `stop` while reduced motion is on instead of the first stop.
    #[must_use]
    pub fn with_reduced_stop(self, stop: FlashStop) -> Self {
        Self {
            spec: intern_spec(self.spec.stops.into(), Some(stop)),
            ..self
        }
    }

    /// Stop shown under reduced motion, when one was set.
    #[must_use]
    pub const fn reduced_stop(&self) -> Option<FlashStop> {
        self.spec.reduced_stop
    }

    /// Number of keyframes.
    #[must_use]
    pub const fn stop_count(&self) -> usize {
        self.spec.stops.len()
    }

    /// Animate only the element's own paint (its fill and border), not its children.
    #[must_use]
    pub const fn own_paint(mut self) -> Self {
        self.own_paint = true;
        self
    }

    /// Interpolated stop at eased progress `t` (0..=1). The easing applies per keyframe segment,
    /// as CSS `animation-timing-function` does.
    #[must_use]
    pub fn value(&self, t: f32) -> FlashStop {
        let stops = self.spec.stops;
        let n = stops.len();
        if n == 0 {
            return FlashStop::new(0.0, 0.0);
        }
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        if t >= stops[n - 1].at {
            return stops[n - 1];
        }
        let mut index = 0usize;
        while index + 1 < n && stops[index + 1].at <= t {
            index += 1;
        }
        let (a, b) = (stops[index], stops[index + 1]);
        let span = (b.at - a.at).max(f32::EPSILON);
        let local = self.easing.apply((t - a.at) / span);
        let mix = |from: f32, to: f32| from + (to - from) * local;
        let color = match (a.color, b.color) {
            (Some(from), Some(to)) => Some(mix_color(from, to, local)),
            _ => None,
        };
        FlashStop {
            at: t,
            alpha: mix(a.alpha, b.alpha),
            scale: mix(a.scale, b.scale),
            dx: mix(a.dx, b.dx),
            dy: mix(a.dy, b.dy),
            dx_fraction: mix(a.dx_fraction, b.dx_fraction),
            dy_fraction: mix(a.dy_fraction, b.dy_fraction),
            color,
        }
    }

    /// Editor reveal flash: 1.2 s ease-out, opacity 0 -> 1 at 15% -> 0 (stays under reduced motion).
    #[must_use]
    pub fn editor_reveal() -> Self {
        Self::new(1.2, Easing::EaseOut)
            .stop(0.0, 0.0)
            .stop(0.15, 1.0)
            .stop(1.0, 0.0)
            .animates_reduced()
    }

    /// Pane focus rim flash: 1.5 s ease-out, opacity 1 -> 0.42 at 24% -> 0 at 46%.
    #[must_use]
    pub fn pane_focus_rim() -> Self {
        Self::new(1.5, Easing::EaseOut)
            .stop(0.0, 1.0)
            .stop(0.24, 0.42)
            .stop(0.46, 0.0)
            .stop(1.0, 0.0)
    }

    /// Workspace reveal glow: 1.5 s ease-out, opacity and scale through 24% and 60%.
    #[must_use]
    pub fn workspace_reveal() -> Self {
        Self::new(1.5, Easing::EaseOut)
            .stop_scaled(0.0, 1.0, 0.992)
            .stop_scaled(0.24, 0.72, 1.0)
            .stop_scaled(0.60, 0.28, 1.006)
            .stop_scaled(1.0, 0.0, 1.006)
    }

    /// Settings target highlight: 3 s ease-out, full for 60% then fade out.
    #[must_use]
    pub fn settings_target() -> Self {
        Self::new(3.0, Easing::EaseOut)
            .stop(0.0, 1.0)
            .stop(0.60, 1.0)
            .stop(1.0, 0.0)
    }

    /// Note attention: 900 ms ease-out, a ring and a 3 px nudge left at 35%.
    #[must_use]
    pub fn note_attention() -> Self {
        Self::new(0.9, Easing::EaseOut)
            .stop_shifted(0.0, 1.0, 0.0)
            .stop_shifted(0.35, 0.8, -3.0)
            .stop_shifted(1.0, 0.0, 0.0)
    }

    /// Chat composer glow: 2 s ease-out, full for 50% then fade.
    #[must_use]
    pub fn composer_glow() -> Self {
        Self::new(2.0, Easing::EaseOut)
            .stop(0.0, 1.0)
            .stop(0.50, 1.0)
            .stop(1.0, 0.0)
    }
}

fn mix_color(from: Color, to: Color, t: f32) -> Color {
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color::rgba(
        mix(from.r, to.r),
        mix(from.g, to.g),
        mix(from.b, to.b),
        mix(from.a, to.a),
    )
}
