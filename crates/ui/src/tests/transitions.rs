//! The motion spec and the runtime's timed fades: durations, easing, reduced motion.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el};
use crate::runtime::{
    Cx, DURATION_SLOW, Easing, Env, Runtime, SHIMMER_PERIOD, SPINNER_PERIOD, Transition, loop_phase,
};

#[derive(Default)]
struct State;

fn view(_: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full().child(
        el().key("btn")
            .focusable(true)
            .size_px(100.0, 40.0)
            .absolute(10.0, 10.0)
            .control()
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

/// The edge painted over a held target.
fn edge(rt: &Runtime<State>) -> Option<crate::geometry::Color> {
    let rect = rt.presented("btn").unwrap();
    rt.scene()
        .rects
        .iter()
        .find(|r| r.rect == rect && r.border_width > 0.0 && r.fill.a == 0)
        .map(|r| r.border_color)
}

#[test]
fn a_press_shows_in_its_own_frame_and_its_release_fades() {
    let mut rt = runtime();
    let settle = |rt: &mut Runtime<State>| {
        for _ in 0..20 {
            rt.frame(0.016);
        }
    };
    rt.pointer_move(20.0, 20.0);
    settle(&mut rt);
    assert_eq!(tint(&rt), 8);
    assert!(edge(&rt).is_none(), "a hover has no edge");
    rt.pointer_down(20.0, 20.0);
    rt.frame(0.0);
    assert_eq!(tint(&rt), 31, "the whole pressed layer, at once");
    assert_eq!(edge(&rt).unwrap().a, 255, "and its edge");
    rt.pointer_up(20.0, 20.0);
    rt.frame(0.016);
    rt.frame(0.048);
    let fading = tint(&rt);
    assert!((9..31).contains(&fading), "the release fades: {fading}");
    settle(&mut rt);
    assert_eq!(tint(&rt), 8);
    assert!(edge(&rt).is_none());
}

fn filled(_: &State, _: &mut Cx<State>) -> El {
    let button = |key: &str, y: f32, level: u8| {
        el().key(key)
            .focusable(true)
            .size_px(100.0, 40.0)
            .absolute(10.0, y)
            .fill(crate::geometry::Color::rgb(level, level, level))
            .control()
            .on_press(|_: &mut State| {})
    };
    col()
        .w_full()
        .h_full()
        .child(button("light", 10.0, 240))
        .child(button("dark", 60.0, 20))
}

/// A light button on a dark page and a dark one on a light page both answer a press: the layer
/// takes the colour its own fill needs, not the one of the theme.
#[test]
fn a_held_button_stands_out_from_its_own_fill() {
    for dark in [true, false] {
        for (key, level) in [("light", 240_u8), ("dark", 20)] {
            let mut rt = Runtime::new(State, filled, (300.0, 200.0), Env::default());
            rt.set_theme(dark);
            rt.frame(0.0);
            assert!(rt.press_key(key));
            rt.frame(0.0);
            let rect = rt.presented(key).unwrap();
            let held = rt
                .scene()
                .rects
                .iter()
                .find(|r| r.rect == rect && r.fill.a == 31)
                .unwrap();
            let want = if level > 128 { 0 } else { 255 };
            assert_eq!(held.fill.r, want, "{key} in dark={dark}");
            assert!(
                rt.scene()
                    .rects
                    .iter()
                    .any(|r| r.rect == rect && r.border_width > 0.0),
                "{key} has its edge"
            );
        }
    }
}

/// A container takes presses to move the focus; only a control answers with a layer.
#[test]
fn a_held_container_shows_no_layer() {
    fn pane(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("btn")
                .role("group")
                .size_px(100.0, 40.0)
                .absolute(10.0, 10.0)
                .on_press(|_: &mut State| {}),
        )
    }
    let mut rt = Runtime::new(State, pane, (300.0, 200.0), Env::default());
    rt.frame(0.0);
    let resting = rt.scene().rects.len();
    assert!(rt.press_key("btn"));
    rt.frame(0.0);
    rt.frame(1.0);
    assert_eq!(rt.scene().rects.len(), resting);
}
