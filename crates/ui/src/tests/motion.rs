//! Springs through the runtime: frame slicing must not change where they land.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col};
use crate::geometry::{Color, motion};
use crate::runtime::{Cx, Env, MOTION_STEP_MAX, Runtime};

struct Target(f32);

fn view(state: &Target, _: &mut Cx<Target>) -> El {
    col().w_full().h_full().child(
        El::row()
            .key("slider")
            .size_px(20.0, 20.0)
            .fill(Color::rgb(5, 5, 5))
            .absolute(state.0, 10.0)
            .motion(motion::SNAPPY),
    )
}

fn runtime() -> Runtime<Target> {
    let mut rt = Runtime::new(Target(0.0), view, (400.0, 100.0), Env::default());
    rt.frame(0.0);
    rt
}

fn x_of(rt: &Runtime<Target>) -> f32 {
    rt.presented("slider").unwrap().x
}

#[test]
fn a_dropped_frame_lands_where_sixty_small_frames_do() {
    let mut smooth = runtime();
    let mut dropped = runtime();
    smooth.state_mut().0 = 300.0;
    dropped.state_mut().0 = 300.0;
    smooth.frame(0.0);
    dropped.frame(0.0);
    for _ in 0..12 {
        smooth.frame(1.0 / 60.0);
    }
    // The same 0.2 s as four slow frames (a stalled compositor): each is within the physics
    // step bound, so none of the time is lost.
    for _ in 0..4 {
        dropped.frame(MOTION_STEP_MAX);
    }
    assert!(
        (x_of(&smooth) - x_of(&dropped)).abs() < 0.05,
        "{} vs {}",
        x_of(&smooth),
        x_of(&dropped)
    );
    assert!(x_of(&smooth) > 0.0 && x_of(&smooth) < 400.0);
}

#[test]
fn a_very_long_stall_settles_without_overshooting_to_infinity() {
    let mut rt = runtime();
    rt.state_mut().0 = 300.0;
    rt.frame(0.0);
    for _ in 0..40 {
        rt.frame(5.0);
        assert!(x_of(&rt).is_finite());
    }
    assert!((x_of(&rt) - 300.0).abs() < 0.01);
    assert!(!rt.animating());
}

#[test]
fn an_idle_gap_advances_the_clock_in_full_but_the_spring_by_one_bounded_step() {
    let mut rt = runtime();
    let start = rt.time();
    // Ten idle seconds, then the target moves: the first frame of the transition carries the
    // whole gap as its dt.
    rt.frame(10.0);
    rt.state_mut().0 = 300.0;
    rt.frame(10.0);
    assert!(
        (rt.time() - start - 20.0).abs() < 1e-6,
        "the clock is real time"
    );
    let after_gap = x_of(&rt);
    assert!(
        after_gap > 0.0 && after_gap < 299.0,
        "the transition is not skipped by the idle gap: {after_gap}"
    );
    let mut stepped = runtime();
    stepped.state_mut().0 = 300.0;
    stepped.frame(MOTION_STEP_MAX);
    assert!(
        (after_gap - x_of(&stepped)).abs() < 0.001,
        "one bounded step: {after_gap} vs {}",
        x_of(&stepped)
    );
}

#[test]
fn reduced_motion_snaps_springs_to_their_target() {
    let mut rt = runtime();
    rt.state_mut().0 = 300.0;
    rt.set_reduce_motion(true);
    rt.frame(1.0 / 60.0);
    assert_eq!(x_of(&rt), 300.0);
    assert!(!rt.animating());
}
