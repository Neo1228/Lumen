//! Eased icon rotation: a disclosure chevron turning over 200 ms, at the start, middle and end.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col};
use crate::geometry::Color;
use crate::runtime::{Cx, DURATION_MEDIUM, Env, Runtime};
use std::f32::consts::FRAC_PI_2;

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m9 18 6-6-6-6"/></svg>"#;

#[derive(Default)]
struct State {
    open: bool,
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    col().w_full().h_full().child(
        El::icon(ICON, 16.0, Color::rgb(255, 255, 255))
            .key("chev")
            .rotate_eased(if state.open { FRAC_PI_2 } else { 0.0 }),
    )
}

fn angle(rt: &Runtime<State>) -> f32 {
    rt.scene().icons[0].rotation
}

fn runtime(open: bool) -> Runtime<State> {
    let mut rt = Runtime::new(State { open }, view, (100.0, 100.0), Env::default());
    rt.frame(0.0);
    rt
}

#[test]
fn the_first_frame_shows_the_angle_at_once() {
    assert_eq!(angle(&runtime(true)), FRAC_PI_2);
    assert_eq!(angle(&runtime(false)), 0.0);
    assert!(!runtime(true).animating());
}

#[test]
fn the_chevron_turns_over_the_medium_duration_and_lands_exactly() {
    assert_eq!(DURATION_MEDIUM, 0.2);
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    rt.frame(0.0001);
    assert!(angle(&rt) < 0.01, "t=0: {}", angle(&rt));
    assert!(rt.animating());
    rt.frame(0.1);
    let mid = angle(&rt);
    assert!(mid > 0.2 && mid < FRAC_PI_2 - 0.2, "t=50%: {mid}");
    rt.frame(0.1);
    assert_eq!(angle(&rt), FRAC_PI_2, "t=100%");
    rt.frame(0.016);
    assert!(!rt.animating());
}

#[test]
fn reversing_mid_flight_continues_from_the_shown_angle() {
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    rt.frame(0.0001);
    rt.frame(0.1);
    let mid = angle(&rt);
    rt.state_mut().open = false;
    rt.frame(0.0001);
    assert!(
        (angle(&rt) - mid).abs() < 0.05,
        "no jump: {} vs {mid}",
        angle(&rt)
    );
    rt.frame(0.25);
    assert_eq!(angle(&rt), 0.0);
}

#[test]
fn reduced_motion_turns_at_once() {
    let mut rt = Runtime::new(State::default(), view, (100.0, 100.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    rt.state_mut().open = true;
    rt.frame(0.016);
    assert_eq!(angle(&rt), FRAC_PI_2);
    assert!(!rt.animating());
}

#[test]
fn a_settled_chevron_costs_no_repaints() {
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    for _ in 0..30 {
        rt.frame(0.016);
    }
    let revision = rt.scene_revision();
    for _ in 0..60 {
        assert!(!rt.frame(1.0 / 60.0));
    }
    assert_eq!(rt.scene_revision(), revision);
}
