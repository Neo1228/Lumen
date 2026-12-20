//! Motion in the app: the idle window costs nothing, spinners turn on the shared clock, the
//! switch thumb slides, and reduced motion holds everything still.

use super::*;
use crate::view::widgets::{disclosure_chevron, loading_pane, switch_control};
use lumen_framework::Cx;
use std::cell::Cell;

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
}

fn quiet_state(name: &str) -> State {
    let dir = temp_dir(name);
    State::new_with_data_dir(dir.to_path_buf())
}

fn loading_view(_: &State, _: &mut Cx<State>) -> El {
    col()
        .size(Size::Fixed(400.0), Size::Fixed(200.0))
        .child(loading_pane("Loading", 400.0, 120.0))
}

fn switch_view(state: &State, _: &mut Cx<State>) -> El {
    col()
        .size(Size::Fixed(200.0), Size::Fixed(60.0))
        .child(switch_control(
            state,
            "test.switch",
            "Switch",
            ON.with(Cell::get),
            |_, _| {},
        ))
}

fn chevron_view(_: &State, _: &mut Cx<State>) -> El {
    col()
        .size(Size::Fixed(100.0), Size::Fixed(40.0))
        .child(disclosure_chevron(
            "test.chev",
            ON.with(Cell::get),
            12.0,
            Color::rgb(9, 9, 9),
        ))
}

fn spinner_angles(runtime: &Runtime<State>) -> Vec<f32> {
    runtime
        .scene()
        .icons
        .iter()
        .map(|icon| icon.rotation)
        .collect()
}

#[test]
fn the_idle_window_is_not_animating_and_repaints_nothing() {
    let mut runtime = Runtime::new(quiet_state("idle"), view, (1512.0, 948.0), Env::default());
    runtime.frame(0.0);
    assert!(!runtime.animating(), "nothing moves on the default scene");
    assert!(runtime.next_step_in().is_none(), "no stepped loop either");
    assert!(runtime.scene().spinners.is_empty());
    // The composer caret blinks (every 530 ms) and nothing else: three seconds of 60 Hz frames
    // repaint only on its flips.
    let revision = runtime.scene_revision();
    let repaints = (0..180).filter(|_| runtime.frame(1.0 / 60.0)).count();
    assert!(
        repaints <= 6,
        "{repaints} repaints in 3 s: only the caret may blink"
    );
    assert_eq!(runtime.scene_revision() - revision, repaints as u64);
    // With motion reduced the caret stays solid: not one repaint.
    let mut still = Runtime::new(
        quiet_state("idle-still"),
        view,
        (1512.0, 948.0),
        Env::default(),
    );
    still.set_reduce_motion(true);
    still.frame(0.0);
    let revision = still.scene_revision();
    for _ in 0..180 {
        assert!(!still.frame(1.0 / 60.0));
    }
    assert_eq!(still.scene_revision(), revision, "no idle repaint churn");
    assert!(!still.animating() && still.next_step_in().is_none());
}

#[test]
fn a_loading_pane_spins_in_twelve_steps_and_wakes_the_host_twelve_times_a_second() {
    crate::theme_tokens::motion::set_reduced(false);
    let mut runtime = Runtime::new(
        quiet_state("spin"),
        loading_view,
        (400.0, 200.0),
        Env::default(),
    );
    runtime.frame(0.0);
    assert_eq!(runtime.scene().spinners.len(), 1);
    let (index, steps) = runtime.scene().spinners[0];
    assert_eq!(steps, lumen_framework::SPINNER_STEPS);
    let angle = |rt: &Runtime<State>| rt.scene().icons[index as usize].rotation;
    assert_eq!(angle(&runtime), 0.0, "t=0");
    assert!(!runtime.animating(), "stepped: not a frame loop");
    let wait = runtime.next_step_in().unwrap();
    assert!((wait - 1.0 / 12.0).abs() < 1e-6);
    runtime.frame(0.5 + 0.001);
    assert!(
        (angle(&runtime) - std::f32::consts::PI).abs() < 1e-4,
        "t=50%: {}",
        angle(&runtime)
    );
    let repaints = (0..60).filter(|_| runtime.frame(1.0 / 60.0)).count();
    assert!(
        (11..=13).contains(&repaints),
        "{repaints} repaints in one second"
    );
}

#[test]
fn a_loading_pane_shows_an_hourglass_that_never_turns_under_reduced_motion() {
    crate::theme_tokens::motion::set_reduced(true);
    let mut runtime = Runtime::new(
        quiet_state("still"),
        loading_view,
        (400.0, 200.0),
        Env::default(),
    );
    runtime.set_reduce_motion(true);
    runtime.frame(0.0);
    assert!(runtime.scene().spinners.is_empty(), "no turning mark");
    for _ in 0..30 {
        assert!(!runtime.frame(0.05) || runtime.animating());
    }
    assert!(spinner_angles(&runtime).iter().all(|angle| *angle == 0.0));
    crate::theme_tokens::motion::set_reduced(false);
}

#[test]
fn the_switch_thumb_glides_between_its_two_rests() {
    ON.with(|on| on.set(false));
    let mut runtime = Runtime::new(
        quiet_state("switch"),
        switch_view,
        (200.0, 60.0),
        Env::default(),
    );
    runtime.frame(0.0);
    let off = runtime.presented("test.switch.thumb").unwrap().x;
    assert!(!runtime.animating());
    ON.with(|on| on.set(true));
    runtime.mark_dirty();
    runtime.frame(0.016);
    let early = runtime.presented("test.switch.thumb").unwrap().x;
    assert!(runtime.animating(), "the spring is moving");
    runtime.frame(0.07);
    let mid = runtime.presented("test.switch.thumb").unwrap().x;
    assert!(early > off && early < mid, "{off} < {early} < {mid}");
    for _ in 0..40 {
        runtime.frame(0.016);
    }
    let on = runtime.presented("test.switch.thumb").unwrap().x;
    assert!((on - off - 16.0).abs() < 0.05, "travel {}", on - off);
    assert!(!runtime.animating(), "at rest again");
}

#[test]
fn the_switch_thumb_lands_at_once_under_reduced_motion() {
    ON.with(|on| on.set(false));
    let mut runtime = Runtime::new(
        quiet_state("switch-still"),
        switch_view,
        (200.0, 60.0),
        Env::default(),
    );
    runtime.set_reduce_motion(true);
    runtime.frame(0.0);
    let off = runtime.presented("test.switch.thumb").unwrap().x;
    ON.with(|on| on.set(true));
    runtime.mark_dirty();
    runtime.frame(0.016);
    runtime.frame(0.016);
    let on = runtime.presented("test.switch.thumb").unwrap().x;
    assert!((on - off - 16.0).abs() < 0.05);
    assert!(!runtime.animating());
}

#[test]
fn a_disclosure_chevron_turns_over_two_hundred_milliseconds() {
    ON.with(|on| on.set(false));
    let mut runtime = Runtime::new(
        quiet_state("chev"),
        chevron_view,
        (100.0, 40.0),
        Env::default(),
    );
    runtime.frame(0.0);
    assert_eq!(runtime.scene().icons[0].rotation, 0.0);
    ON.with(|on| on.set(true));
    runtime.mark_dirty();
    runtime.frame(0.0001);
    assert!(runtime.scene().icons[0].rotation < 0.01);
    runtime.frame(0.1);
    let mid = runtime.scene().icons[0].rotation;
    assert!(mid > 0.1 && mid < std::f32::consts::FRAC_PI_2, "{mid}");
    runtime.frame(0.11);
    assert_eq!(
        runtime.scene().icons[0].rotation,
        std::f32::consts::FRAC_PI_2
    );
}
