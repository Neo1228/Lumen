#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::{El, col, el, text};
use crate::geometry::{Color, Size, motion};
use crate::runtime::{Cx, Env, Runtime};
use crate::theme::{Theme, tok, type_};

#[test]
fn runtime_click_flips_state_and_spring_moves_knob() {
    #[derive(Default)]
    struct State {
        on: bool,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        let t = Theme::dark();
        let label = text(if s.on { "Lights on" } else { "Lights off" })
            .font(type_::TITLE)
            .color(t.text);
        let knob = el()
            .key("knob")
            .size(Size::Fixed(18.0), Size::Fixed(18.0))
            .radius(9.0)
            .fill(t.knob)
            .absolute(if s.on { 18.0 } else { 2.0 }, 2.0)
            .motion(motion::SNAPPY);
        let switch = el()
            .key("switch")
            .role("switch")
            .label("Lights")
            .checked(s.on)
            .focusable(true)
            .size(Size::Fixed(38.0), Size::Fixed(22.0))
            .radius(11.0)
            .fill(if s.on {
                tok::accent(0, true)
            } else {
                t.control_off
            })
            .motion(motion::SNAPPY)
            .on_press(|s: &mut State| s.on = !s.on)
            .child(knob);
        col()
            .w_full()
            .h_full()
            .center()
            .gap(16.0)
            .fill(t.bg)
            .child(label)
            .child(switch)
    }

    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut rt = Runtime::new(State::default(), view, (320.0, 200.0), env);
    rt.frame(0.0);
    let off = rt.presented("knob").map(|r| r.x).unwrap_or(0.0);
    let (x, y) = rt.find("switch").unwrap_or((0.0, 0.0));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..6 {
        rt.frame(1.0 / 60.0);
    }
    assert!(rt.state().on);
    let mid = rt.presented("knob").map(|r| r.x).unwrap_or(0.0);
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let on = rt.presented("knob").map(|r| r.x).unwrap_or(0.0);
    assert!(
        off < mid && mid < on,
        "knob travels: {off} -> {mid} -> {on}"
    );
    assert!(
        (on - off - 16.0).abs() < 0.01,
        "lands 16px over: {on} - {off}"
    );
}

#[test]
fn idle_frame_does_not_rebuild_scene() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col()
            .w_full()
            .h_full()
            .fill(Theme::dark().bg)
            .child(El::text("idle", 14.0, Theme::dark().text))
    }
    let mut rt = Runtime::new(
        State,
        view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let revision = rt.scene_revision();
    assert!(!rt.is_dirty());
    for _ in 0..5 {
        assert!(!rt.frame(1.0 / 60.0));
        assert!(!rt.is_dirty());
        assert_eq!(rt.scene_revision(), revision);
    }
}

#[test]
fn backdrop_motion_updates_y_and_syncs_tracks() {
    #[derive(Default)]
    struct State {
        open: bool,
    }
    fn view(s: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full().child(
            el().key("sheet")
                .backdrop(10.0, if s.open { 80.0 } else { 20.0 })
                .size_px(40.0, 30.0)
                .fill(Color::rgb(1, 2, 3))
                .motion(motion::SNAPPY),
        )
    }
    let mut rt = Runtime::new(
        State::default(),
        view,
        (100.0, 100.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let rect = rt
        .scene()
        .rects
        .iter()
        .find(|rect| rect.fill == Color::rgb(1, 2, 3))
        .expect("backdrop rect");
    assert_eq!(rect.rect.y, 20.0);
    rt.state_mut().open = true;
    rt.frame(1.0 / 60.0);
    let moved = rt
        .scene()
        .rects
        .iter()
        .find(|rect| rect.fill == Color::rgb(1, 2, 3))
        .expect("backdrop rect")
        .rect
        .y;
    assert!(moved > 20.0 && moved <= 80.0, "backdrop moved to {moved}");
}

#[test]
fn resize_with_same_size_does_not_rebuild_scene() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full()
    }
    let mut rt = Runtime::new(
        State,
        view,
        (100.0, 80.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    let revision = rt.scene_revision();
    rt.resize(100.0, 80.0);
    assert_eq!(rt.scene_revision(), revision);
    rt.resize(120.0, 80.0);
    assert_ne!(rt.scene_revision(), revision);
    assert_eq!(rt.size(), (120.0, 80.0));
}

#[test]
fn frame_ignores_non_finite_and_negative_dt() {
    #[derive(Default)]
    struct State;
    fn view(_: &State, _: &mut Cx<State>) -> El {
        col().w_full().h_full()
    }
    let mut rt = Runtime::new(
        State,
        view,
        (40.0, 40.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    let time = rt.time();
    assert!(!rt.frame(f32::NAN));
    assert!(!rt.frame(f32::INFINITY));
    assert!(!rt.frame(-1.0));
    assert_eq!(rt.time(), time);
}

#[test]
fn set_scale_marks_dirty_only_on_real_change() {
    #[derive(Default)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        El::column()
    }
    let mut rt = Runtime::new(St, view, (100.0, 100.0), Env::default());
    rt.frame(0.0);
    assert!(!rt.is_dirty());
    rt.set_scale(1.0);
    rt.set_scale(f32::NAN);
    rt.set_scale(-1.0);
    assert!(!rt.is_dirty());
    rt.set_scale(2.0);
    assert!(rt.is_dirty());
    assert_eq!(rt.env().scale, 2.0);
}

fn tree_view(_: &(), _: &mut Cx<()>) -> El {
    col()
        .size(Size::Fixed(120.0), Size::Fixed(60.0))
        .gap(4.0)
        .child(
            El::text("hello", 13.0, Color::rgb(1, 2, 3))
                .key("greeting")
                .role("label"),
        )
        .child(el().key("button").on_press(|_: &mut ()| {}))
}

#[test]
fn debug_tree_is_not_built_per_frame_but_matches_build_scene_on_demand() {
    let mut runtime = Runtime::new((), tree_view, (200.0, 100.0), Env::default());
    // The hot path leaves the dump empty; it is produced on first read.
    assert!(runtime.scene().tree.is_empty());
    let dump = runtime.tree_text().to_owned();
    assert!(dump.contains("Text \"hello\" key=greeting"), "{dump}");
    let expected =
        crate::scene::build_scene(&tree_view(&(), &mut Cx::new(runtime.theme())), 200.0, 100.0);
    assert_eq!(dump, expected.tree);
    // A rebuild invalidates the memo.
    runtime.resize(300.0, 150.0);
    runtime.frame(0.0);
    assert_ne!(runtime.tree_text(), dump);
}
