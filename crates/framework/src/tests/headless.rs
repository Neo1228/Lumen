#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, Cx, El, Env, Runtime, Size, col, el, motion, text, tok, type_};

use crate::app::AppSpec;
use crate::headless::pump_ticks;

#[derive(Default)]
struct State {
    on: bool,
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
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
        .size(Size::Fixed(38.0), Size::Fixed(22.0))
        .radius(11.0)
        .fill(if s.on {
            tok::accent(0, true)
        } else {
            t.control_off
        })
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

#[test]
fn headless_scene_has_tree_and_hit() {
    let env = Env {
        system_dark: true,
        scale: 1.0,
    };
    let mut rt = Runtime::new(State::default(), view, (320.0, 200.0), env);
    rt.frame(0.0);
    assert!(rt.tree_text().contains("key=switch"));
    assert!(rt.find("switch").is_some());
}

#[test]
fn pump_ticks_runs_until_idle_and_rebuilds() {
    #[derive(Default)]
    struct Pending {
        remaining: u8,
    }
    fn pending_view(s: &Pending, _: &mut Cx<Pending>) -> El {
        El::text(
            if s.remaining == 0 { "done" } else { "busy" },
            14.0,
            Color::rgb(255, 255, 255),
        )
    }
    fn tick(s: &mut Pending) -> bool {
        s.remaining = s.remaining.saturating_sub(1);
        s.remaining > 0
    }
    let spec = AppSpec::new("pending", (120.0, 60.0), Pending::default, pending_view).on_tick(tick);
    let mut rt = Runtime::new(
        Pending { remaining: 3 },
        pending_view,
        (120.0, 60.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    assert_eq!(rt.state().remaining, 3);
    pump_ticks(&spec, &mut rt);
    assert_eq!(rt.state().remaining, 0);
    assert!(!rt.is_dirty());
    assert!(rt.tree_text().contains("Text \"done\""));
}

mod scroll_script {}
