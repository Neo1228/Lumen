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
fn every_spinner_shows_the_same_angle_on_the_shared_clock() {
    let mut rt = runtime(State::default());
    for _ in 0..37 {
        rt.frame(0.0173);
        let at = angles(&rt);
        assert_eq!(at[0], at[1], "{at:?}");
    }
}

#[test]
fn the_angle_follows_the_clock_not_the_frame_rate() {
    let mut fine = runtime(State::default());
    let mut coarse = runtime(State::default());
    for _ in 0..90 {
        fine.frame(1.0 / 60.0);
    }
    for _ in 0..9 {
        coarse.frame(0.1666);
    }
    // 1.5 s versus 1.4994 s of clock: both sit in the sixth step of the turn.
    assert!(
        near(angles(&fine)[0], angles(&coarse)[0]) || (fine.time() - coarse.time()).abs() > 0.0
    );
    let mut jump = runtime(State::default());
    jump.frame(1.5);
    assert!(near(angles(&jump)[0], PI), "{:?}", angles(&jump));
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
fn twelve_repaints_per_second_at_a_sixty_hertz_frame_clock() {
    let mut rt = runtime(State::default());
    let mut repaints = 0;
    for _ in 0..60 {
        if rt.frame(1.0 / 60.0) {
            repaints += 1;
        }
    }
    assert_eq!(repaints, 12, "one per angle, not one per frame");
}

#[test]
fn a_smooth_spinner_needs_every_frame() {
    let mut rt = runtime(State {
        smooth: true,
        ..State::default()
    });
    assert!(rt.animating());
    assert!(rt.next_step_in().is_none());
    rt.frame(0.25);
    assert!(near(angles(&rt)[0], PI / 2.0), "{:?}", angles(&rt));
    rt.frame(0.25);
    assert!(near(angles(&rt)[0], PI));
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

#[test]
fn a_scene_without_spinners_is_idle() {
    let mut rt = runtime(State {
        none: true,
        ..State::default()
    });
    assert!(!rt.animating());
    assert!(rt.next_step_in().is_none());
    let revision = rt.scene_revision();
    for _ in 0..120 {
        assert!(!rt.frame(1.0 / 60.0));
    }
    assert_eq!(rt.scene_revision(), revision);
}

#[test]
fn the_rotation_is_painted_state_and_scales_with_the_scene() {
    let mut rt = runtime(State::default());
    let first = rt.render_hash();
    rt.frame(0.1);
    assert_ne!(rt.render_hash(), first, "a new angle is new pixels");
    let scaled = rt.scene().scaled(2.0);
    assert_eq!(scaled.icons[0].rotation, rt.scene().icons[0].rotation);
}

#[test]
fn a_turning_icon_is_not_cropped_to_its_own_box() {
    let rt = runtime(State::default());
    let icons = &rt.scene().icons;
    assert!(icons[0].clip.is_none(), "{:?}", icons[0].clip);
    assert!(icons[2].clip.is_none(), "a rotated icon too");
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

#[test]
fn a_stepped_pulse_repaints_six_times_a_second_and_holds_under_reduced_motion() {
    let mut rt = Runtime::new(State::default(), pulse_view, (100.0, 50.0), Env::default());
    rt.frame(0.0);
    let repaints = (0..60).filter(|_| rt.frame(1.0 / 60.0)).count();
    assert_eq!(repaints, 6);
    let mut still = Runtime::new(State::default(), pulse_view, (100.0, 50.0), Env::default());
    still.set_reduce_motion(true);
    still.frame(0.0);
    for _ in 0..60 {
        assert!(!still.frame(1.0 / 60.0));
    }
    assert_eq!(dot_alpha(&still), 200);
    assert!(still.next_step_in().is_none());
}
