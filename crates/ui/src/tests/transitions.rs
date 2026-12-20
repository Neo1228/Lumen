//! The motion spec and the runtime's timed fades: durations, easing, reduced motion.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el};
use crate::runtime::{
    Cx, DURATION_BASE, DURATION_FAST, DURATION_MEDIUM, DURATION_SLOW, Easing, Env, Runtime,
    SCROLLBAR_IDLE, SHIMMER_PERIOD, SPINNER_PERIOD, Transition, loop_phase, transitions,
};

#[derive(Default)]
struct State;

fn view(_: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full().child(
        el().key("btn")
            .focusable(true)
            .size_px(100.0, 40.0)
            .absolute(10.0, 10.0)
            .on_press(|_: &mut State| {}),
    )
}

fn runtime() -> Runtime<State> {
    let mut rt = Runtime::new(State, view, (300.0, 200.0), Env::default());
    rt.frame(0.0);
    rt
}

/// Alpha of the hover/press tint over `btn` (0 when none is painted).
fn tint(rt: &Runtime<State>) -> u8 {
    let rect = rt.presented("btn").unwrap();
    rt.scene()
        .rects
        .iter()
        .filter(|r| r.rect == rect && r.border_width == 0.0)
        .map(|r| r.fill.a)
        .max()
        .unwrap_or(0)
}

#[test]
fn the_four_durations_are_100_150_200_300_ms() {
    assert_eq!(DURATION_FAST, 0.100);
    assert_eq!(DURATION_BASE, 0.150);
    assert_eq!(DURATION_MEDIUM, 0.200);
    assert_eq!(DURATION_SLOW, 0.300);
}

#[test]
fn every_named_transition_uses_a_spec_duration() {
    let all = [
        transitions::HOVER_IN,
        transitions::HOVER_OUT,
        transitions::PRESS,
        transitions::FOCUS_RING,
        transitions::SCROLLBAR,
        transitions::POPOVER_IN,
        transitions::POPOVER_OUT,
        transitions::DIALOG_IN,
        transitions::DIALOG_OUT,
        transitions::SHEET_IN,
        transitions::SHEET_OUT,
        transitions::TAB_SWITCH,
        transitions::SIDEBAR,
        transitions::COLLAPSE,
        transitions::TOAST_IN,
        transitions::TOAST_OUT,
        transitions::PROGRESS,
        transitions::SCROLL_TO,
    ];
    for transition in all {
        assert!(
            [DURATION_FAST, DURATION_BASE, DURATION_MEDIUM, DURATION_SLOW]
                .contains(&transition.duration),
            "{transition:?}"
        );
    }
}

#[test]
fn easings_start_at_zero_end_at_one_and_never_go_backwards() {
    for easing in [
        Easing::Linear,
        Easing::Ease,
        Easing::EaseOut,
        Easing::EaseIn,
        Easing::EaseInOut,
        Easing::Emphasized,
    ] {
        assert_eq!(easing.apply(0.0), 0.0, "{easing:?}");
        assert!((easing.apply(1.0) - 1.0).abs() < 1e-4, "{easing:?}");
        let mut last = 0.0;
        for step in 0..=100 {
            let value = easing.apply(step as f32 / 100.0);
            assert!(value + 1e-4 >= last, "{easing:?} at {step}");
            last = value;
        }
    }
    assert!(Easing::EaseOut.apply(0.5) > 0.5);
    assert!(Easing::EaseIn.apply(0.5) < 0.5);
    assert_eq!(Easing::Linear.apply(0.25), 0.25);
    assert_eq!(Easing::EaseOut.apply(f32::NAN), 1.0);
}

#[test]
fn reduced_motion_completes_every_transition_at_once() {
    let t = Transition::new(DURATION_SLOW, Easing::Emphasized);
    assert_eq!(t.progress(0.0, true), 1.0);
    assert_eq!(t.mix(2.0, 10.0, 0.0, true), 10.0);
    assert!(t.progress(0.0, false) < 0.01);
    assert_eq!(t.progress(DURATION_SLOW, false), 1.0);
    assert_eq!(loop_phase(0.7, 1.5, true), 0.0);
    assert!((loop_phase(0.75, 1.5, false) - 0.5).abs() < 1e-4);
    assert_eq!(SHIMMER_PERIOD, 2.0);
    assert_eq!(SPINNER_PERIOD, 1.0);
}

#[test]
fn hover_tint_fades_in_over_the_base_duration() {
    let mut rt = runtime();
    rt.pointer_move(20.0, 20.0);
    rt.frame(0.016);
    let first = tint(&rt);
    assert!(first < 8, "starts below the target, got {first}");
    assert!(rt.animating());
    // 150 ms ease-in-out: a slow start, so compare 48 ms with 96 ms.
    rt.frame(0.032);
    let early = tint(&rt);
    rt.frame(0.048);
    let second = tint(&rt);
    assert!(
        second > early && second < 8,
        "{first} -> {early} -> {second}"
    );
    for _ in 0..10 {
        rt.frame(0.016);
    }
    assert_eq!(tint(&rt), 8);
    assert!(!rt.animating());
}

#[test]
fn hover_tint_fades_out_instead_of_vanishing() {
    let mut rt = runtime();
    rt.pointer_move(20.0, 20.0);
    rt.frame(0.0);
    assert_eq!(tint(&rt), 8, "a zero-length frame settles");
    rt.pointer_move(250.0, 150.0);
    for _ in 0..4 {
        rt.frame(0.016);
    }
    let mid = tint(&rt);
    assert!(mid > 0 && mid < 8, "mid fade {mid}");
    for _ in 0..12 {
        rt.frame(0.016);
    }
    assert_eq!(tint(&rt), 0);
    assert!(!rt.animating());
}

#[test]
fn press_tint_is_stronger_than_hover() {
    let mut rt = runtime();
    rt.pointer_move(20.0, 20.0);
    rt.pointer_down(20.0, 20.0);
    for _ in 0..12 {
        rt.frame(0.016);
    }
    assert_eq!(tint(&rt), 20);
}

#[test]
fn reduced_motion_paints_the_tint_on_the_first_frame() {
    let mut rt = runtime();
    rt.set_reduce_motion(true);
    rt.pointer_move(20.0, 20.0);
    rt.frame(0.016);
    assert_eq!(tint(&rt), 8);
    assert!(!rt.animating());
    rt.pointer_move(250.0, 150.0);
    rt.frame(0.016);
    assert_eq!(tint(&rt), 0);
}

#[test]
fn focus_ring_fades_in_and_lands_at_full_strength() {
    let mut rt = runtime();
    let ring = |rt: &Runtime<State>| {
        rt.scene()
            .rects
            .iter()
            .filter(|r| r.border_width > 0.0)
            .map(|r| r.border_color.a)
            .max()
            .unwrap_or(0)
    };
    rt.frame(0.016);
    assert!(rt.focus_key_by_key("btn"));
    rt.frame(0.016);
    let first = ring(&rt);
    for _ in 0..12 {
        rt.frame(0.016);
    }
    let last = ring(&rt);
    assert!(first < last, "{first} < {last}");
    assert_eq!(last, 128);
}

#[test]
fn a_dropped_long_frame_finishes_a_fade() {
    let mut rt = runtime();
    rt.pointer_move(20.0, 20.0);
    rt.frame(0.016);
    rt.frame(1.0);
    rt.frame(0.016);
    assert_eq!(tint(&rt), 8);
    assert!(!rt.animating());
}

#[test]
fn scrollbar_idle_constant_is_above_the_slowest_duration() {
    let (idle, slow) = (SCROLLBAR_IDLE, DURATION_SLOW);
    assert!(idle > slow);
}

fn scroller(_: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full().child(
        crate::el::row()
            .key("scroller")
            .scroll_x()
            .size_px(100.0, 40.0)
            .scroll_content_width(300.0)
            .child(el().size_px(300.0, 20.0)),
    )
}

fn thumb_alpha(rt: &Runtime<State>) -> u8 {
    let thumb = rt.scroll_region("scroller").unwrap().thumb.unwrap();
    rt.scene()
        .rects
        .iter()
        .filter(|r| r.rect == thumb)
        .map(|r| r.fill.a)
        .max()
        .unwrap_or(0)
}

#[test]
fn scrollbar_thumbs_stay_visible_unless_autohide_is_on() {
    let mut rt = Runtime::new(State, scroller, (300.0, 200.0), Env::default());
    rt.frame(0.0);
    assert!(thumb_alpha(&rt) > 0);
    for _ in 0..200 {
        rt.frame(0.05);
    }
    assert!(thumb_alpha(&rt) > 0);
}

#[test]
fn autohide_fades_idle_thumbs_and_scrolling_wakes_them() {
    let mut rt = Runtime::new(State, scroller, (300.0, 200.0), Env::default());
    rt.set_scrollbar_autohide(true);
    rt.frame(0.0);
    let shown = thumb_alpha(&rt);
    assert!(shown > 0);
    // Idle past the delay and the fade.
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(thumb_alpha(&rt), 0, "hidden after {SCROLLBAR_IDLE}s idle");
    assert!(!rt.animating());
    // A scroll wakes it, then it fades again.
    rt.set_scroll_x("scroller", 50.0);
    rt.frame(0.016);
    assert!(thumb_alpha(&rt) > 0);
    for _ in 0..60 {
        rt.frame(0.05);
    }
    assert_eq!(thumb_alpha(&rt), 0);
}

#[test]
fn autohide_never_hides_under_reduced_motion_timing_but_snaps() {
    let mut rt = Runtime::new(State, scroller, (300.0, 200.0), Env::default());
    rt.set_reduce_motion(true);
    rt.set_scrollbar_autohide(true);
    rt.frame(0.0);
    assert!(thumb_alpha(&rt) > 0);
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(thumb_alpha(&rt), 0, "reduced motion hides without easing");
}

#[test]
fn thumb_color_eases_to_the_hover_state() {
    let mut rt = Runtime::new(State, scroller, (300.0, 200.0), Env::default());
    rt.frame(0.0);
    let rest = thumb_alpha(&rt);
    let thumb = rt.scroll_region("scroller").unwrap().thumb.unwrap();
    rt.pointer_move(thumb.x + 2.0, thumb.y + 1.0);
    rt.frame(0.016);
    rt.frame(0.016);
    let mid = thumb_alpha(&rt);
    for _ in 0..12 {
        rt.frame(0.016);
    }
    let hover = thumb_alpha(&rt);
    assert!(rest <= mid && mid < hover, "{rest} {mid} {hover}");
}

fn skeleton(_: &State, _: &mut Cx<State>) -> El {
    col()
        .w_full()
        .h_full()
        .child(
            el().key("a")
                .size_px(100.0, 10.0)
                .fill(crate::geometry::Color::rgba(200, 200, 200, 200))
                .pulse(0.0),
        )
        .child(
            el().key("b")
                .size_px(100.0, 10.0)
                .fill(crate::geometry::Color::rgba(200, 200, 200, 200))
                .pulse(0.5),
        )
}

fn fill_alpha(rt: &Runtime<State>, key: &str) -> u8 {
    let rect = rt.presented(key).unwrap();
    rt.scene()
        .rects
        .iter()
        .find(|r| r.rect == rect)
        .map(|r| r.fill.a)
        .unwrap()
}

#[test]
fn pulse_breathes_between_the_floor_and_full_and_offsets_by_phase() {
    let mut rt = Runtime::new(State, skeleton, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    assert_eq!(fill_alpha(&rt, "a"), 200, "clock 0: fully opaque");
    assert_eq!(fill_alpha(&rt, "b"), 100, "half a period later: the floor");
    assert!(rt.animating());
    rt.frame(1.0);
    let (a, b) = (fill_alpha(&rt, "a"), fill_alpha(&rt, "b"));
    assert!((98..=102).contains(&a), "{a}");
    assert!((198..=200).contains(&b), "{b}");
}

#[test]
fn pulse_holds_still_under_reduced_motion() {
    let mut rt = Runtime::new(State, skeleton, (200.0, 100.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    rt.frame(0.4);
    assert_eq!(fill_alpha(&rt, "a"), 200);
    assert_eq!(fill_alpha(&rt, "b"), 200);
    assert!(!rt.animating());
}

struct Flag(bool);

fn flagged(state: &Flag, _: &mut Cx<Flag>) -> El {
    col().w_full().h_full().child(
        el().key("chip")
            .size_px(50.0, 20.0)
            .fill(if state.0 {
                crate::geometry::Color::rgba(255, 255, 255, 40)
            } else {
                crate::geometry::Color::TRANSPARENT
            })
            .fade_fill(),
    )
}

fn chip_alpha(rt: &Runtime<Flag>) -> u8 {
    let rect = rt.presented("chip").unwrap();
    rt.scene()
        .rects
        .iter()
        .find(|r| r.rect == rect)
        .map(|r| r.fill.a)
        .unwrap()
}

#[test]
fn fade_fill_eases_a_view_driven_fill_change() {
    let mut rt = Runtime::new(Flag(false), flagged, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    assert_eq!(chip_alpha(&rt), 0);
    rt.state_mut().0 = true;
    rt.frame(0.016);
    rt.frame(0.016);
    rt.frame(0.016);
    let mid = chip_alpha(&rt);
    assert!(mid > 0 && mid < 40, "{mid}");
    assert!(rt.animating());
    for _ in 0..12 {
        rt.frame(0.016);
    }
    assert_eq!(chip_alpha(&rt), 40);
    assert!(!rt.animating());
}

#[test]
fn fade_fill_is_immediate_under_reduced_motion_and_on_settled_frames() {
    let mut rt = Runtime::new(Flag(false), flagged, (200.0, 100.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    rt.state_mut().0 = true;
    rt.frame(0.016);
    assert_eq!(chip_alpha(&rt), 40);
    let mut rt = Runtime::new(Flag(false), flagged, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    rt.state_mut().0 = true;
    rt.frame(0.0);
    assert_eq!(chip_alpha(&rt), 40);
}

#[test]
fn the_overlay_transitions_match_the_reference_durations_and_curves() {
    // Popover, menu and tooltip: 150 ms, the CSS `ease` keyword, both ways.
    assert_eq!(
        transitions::POPOVER_IN,
        Transition::new(0.150, Easing::Ease)
    );
    assert_eq!(transitions::POPOVER_OUT, transitions::POPOVER_IN);
    // Dialog: 200 ms both ways. Sheet: 300 ms in, 200 ms out, ease-in-out.
    assert_eq!(transitions::DIALOG_IN, Transition::new(0.200, Easing::Ease));
    assert_eq!(transitions::DIALOG_OUT, transitions::DIALOG_IN);
    assert_eq!(
        transitions::SHEET_IN,
        Transition::new(0.300, Easing::EaseInOut)
    );
    assert_eq!(
        transitions::SHEET_OUT,
        Transition::new(0.200, Easing::EaseInOut)
    );
    // Colour transitions: Tailwind's 150 ms ease-in-out, hover in and out alike.
    assert_eq!(transitions::HOVER_IN, transitions::HOVER_OUT);
    assert_eq!(transitions::PRESS, transitions::HOVER_IN);
    assert_eq!(transitions::FOCUS_RING, transitions::HOVER_IN);
    // CSS `ease` rises faster than ease-in-out early on and meets both ends.
    assert!(Easing::Ease.apply(0.25) > Easing::EaseInOut.apply(0.25));
    assert_eq!(Easing::Ease.apply(0.0), 0.0);
    assert_eq!(Easing::Ease.apply(1.0), 1.0);
}
