#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::{El, col, el, text};
use crate::geometry::{Size, motion};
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
