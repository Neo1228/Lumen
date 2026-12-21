//! Spinners: a deterministic frame sequence of the rotation, the shared clock, the host wake-ups
//! between steps and the idle and reduced-motion behaviour.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col};
use crate::geometry::Color;
use crate::runtime::{Cx, Env, Runtime, SPINNER_PERIOD, SPINNER_STEPS};
use std::f32::consts::{PI, TAU};

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/></svg>"#;

#[derive(Default)]
struct State {
    smooth: bool,
    none: bool,
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let mut root = col().w_full().h_full();
    if state.none {
        return root.child(El::icon(ICON, 12.0, Color::rgb(255, 255, 255)));
    }
    let spinner = |key: &'static str| {
        let icon = El::icon(ICON, 12.0, Color::rgb(255, 255, 255)).key(key);
        if state.smooth {
            icon.spin_steps(0)
        } else {
            icon.spin()
        }
    };
    root = root.child(spinner("a")).child(spinner("b"));
    root.child(El::icon(ICON, 12.0, Color::rgb(255, 255, 255)).rotate(PI / 2.0))
}

fn runtime(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    rt
}

fn angles(rt: &Runtime<State>) -> Vec<f32> {
    rt.scene().icons.iter().map(|icon| icon.rotation).collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn a_stepped_spinner_holds_each_of_twelve_angles_for_a_twelfth_of_a_turn() {
    assert_eq!(SPINNER_STEPS, 12);
    let mut rt = runtime(State::default());
    let step = SPINNER_PERIOD / f32::from(SPINNER_STEPS);
    let at = angles(&rt);
    assert!(near(at[0], 0.0) && near(at[1], 0.0), "t=0: {at:?}");
    assert!(
        near(at[2], PI / 2.0),
        "a static rotation is untouched: {at:?}"
    );
    // Just before the first step boundary the angle has not moved.
    rt.frame(step * 0.99);
    assert!(near(angles(&rt)[0], 0.0));
    // Crossing it lands the first of the twelve angles (30 degrees).
    rt.frame(step * 0.02);
    assert!(near(angles(&rt)[0], TAU / 12.0), "{:?}", angles(&rt));
    // Half a turn in: 180 degrees. The static icon still holds its own angle.
    rt.frame(SPINNER_PERIOD * 0.5 - step * 1.01);
    let half = angles(&rt);
    assert!(near(half[0], PI), "t=50%: {half:?}");
    assert!(near(half[2], PI / 2.0));
    // A full turn wraps back to the start angle.
    rt.frame(SPINNER_PERIOD * 0.5);
    assert!(near(angles(&rt)[0], 0.0), "t=100%: {:?}", angles(&rt));
}

#[test]
fn a_stepped_spinner_wakes_the_host_per_step_instead_of_every_frame() {
    let mut rt = runtime(State::default());
    assert!(!rt.animating(), "no continuous animation needs every frame");
    let step = f64::from(SPINNER_PERIOD) / f64::from(SPINNER_STEPS);
    let wait = rt.next_step_in().unwrap();
    assert!((wait - step).abs() < 1e-6, "{wait}");
    rt.frame(0.03);
    let wait = rt.next_step_in().unwrap();
    assert!((wait - (step - 0.03)).abs() < 1e-6, "{wait}");
    // Frames between two steps change nothing: no redraw churn.
    let revision = rt.scene_revision();
    assert!(!rt.frame(0.01));
    assert_eq!(rt.scene_revision(), revision);
    // A frame on a step boundary repaints exactly once.
    assert!(rt.frame(wait as f32 - 0.01 + 0.0005));
    assert_eq!(rt.scene_revision(), revision + 1);
}

#[test]
fn reduced_motion_holds_the_start_angle_and_never_wakes_the_host() {
    let mut rt = Runtime::new(State::default(), view, (200.0, 100.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    for _ in 0..30 {
        assert!(!rt.frame(0.05));
    }
    let at = angles(&rt);
    assert!(near(at[0], 0.0) && near(at[1], 0.0), "{at:?}");
    assert!(!rt.animating());
    assert!(rt.next_step_in().is_none());
}

fn pulse_view(_: &State, _: &mut Cx<State>) -> El {
    col()
        .w_full()
        .h_full()
        .child(El::icon(ICON, 12.0, Color::rgb(255, 255, 255)).key("keep"))
        .child(
            crate::el::el()
                .key("dot")
                .size_px(6.0, 6.0)
                .fill(Color::rgba(240, 177, 0, 200))
                .pulse_stepped(0.0),
        )
}

fn dot_alpha(rt: &Runtime<State>) -> u8 {
    let rect = rt.presented("dot").unwrap();
    rt.scene()
        .rects
        .iter()
        .find(|r| r.rect == rect)
        .unwrap()
        .fill
        .a
}

#[test]
fn a_stepped_pulse_walks_a_triangle_in_six_steps_a_second() {
    let mut rt = Runtime::new(State::default(), pulse_view, (100.0, 50.0), Env::default());
    rt.frame(0.0);
    assert_eq!(dot_alpha(&rt), 200, "t=0: full");
    assert!(!rt.animating(), "stepped: the host wakes per step");
    let step = rt.next_step_in().unwrap();
    assert!((step - 1.0 / 6.0).abs() < 1e-6, "{step}");
    // Within the first sixth nothing changes.
    rt.frame(0.1);
    assert_eq!(dot_alpha(&rt), 200);
    // One step down: 1 - 0.5 / 6.
    rt.frame(0.1);
    assert_eq!(dot_alpha(&rt), 183);
    // t = 1.0 s: the floor (half opacity); t = 1.5 s: halfway back up; t = 2.0 s: full again.
    rt.frame(0.8);
    assert_eq!(dot_alpha(&rt), 100, "t=1.0");
    rt.frame(0.5);
    assert_eq!(dot_alpha(&rt), 150, "t=1.5");
    rt.frame(0.5);
    assert_eq!(dot_alpha(&rt), 200, "t=2.0");
}
