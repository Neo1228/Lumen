//! Motion in the app: the idle window costs nothing, spinners turn on the shared clock, the
//! switch thumb slides, and reduced motion holds everything still.

mod reference;

use super::*;
use crate::view::widgets::{loading_pane, progress_fill, switch_control};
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

fn skeleton_view(_: &State, _: &mut Cx<State>) -> El {
    col()
        .size(Size::Fixed(420.0), Size::Fixed(220.0))
        .child(loading_pane("Loading", 420.0, 200.0))
}

#[test]
fn loading_skeletons_sweep_a_highlight_band_and_hold_still_when_reduced() {
    let mut runtime = Runtime::new(
        quiet_state("skeleton-sweep"),
        skeleton_view,
        (420.0, 220.0),
        Env::default(),
    );
    runtime.frame(0.0);
    assert_eq!(runtime.scene().sweeps.len(), 3, "three skeleton bars");
    assert!(runtime.animating(), "the sweep needs frames");
    let peak_alpha = |rt: &Runtime<State>| -> u8 {
        let sweep = rt.scene().sweeps[0];
        (0..lumen_framework::SWEEP_LAYERS as u32)
            .filter_map(|n| {
                let p = &rt.scene().rects[(sweep.first + n) as usize];
                let clip = p.clip?;
                let over = p.rect.x + p.rect.w > sweep.rect.x + 0.001
                    && p.rect.x < sweep.rect.x + sweep.rect.w - 0.001;
                (clip.w > 0.001 && over).then_some(p.fill.a)
            })
            .max()
            .unwrap_or(0)
    };
    // At t = 0 the band is off the left edge: nothing brighter than the base bar.
    assert_eq!(peak_alpha(&runtime), 0);
    // At half the 1.45 s period the band covers the bar and peaks at the 7% foreground.
    runtime.frame(0.725);
    assert_eq!(peak_alpha(&runtime), 18);
    let mut still = Runtime::new(
        quiet_state("skeleton-still"),
        skeleton_view,
        (420.0, 220.0),
        Env::default(),
    );
    still.set_reduce_motion(true);
    still.frame(0.0);
    for _ in 0..10 {
        assert!(!still.frame(0.1));
    }
    assert_eq!(peak_alpha(&still), 0, "plain bar under reduced motion");
    assert!(!still.animating());
}

struct Progress(f32);

fn progress_view(state: &Progress, _: &mut Cx<Progress>) -> El {
    col().size(Size::Fixed(240.0), Size::Fixed(40.0)).child(
        row()
            .size(Size::Fixed(200.0), Size::Fixed(6.0))
            .radius(3.0)
            .clip_rounded()
            .child(progress_fill(
                "progress.fill",
                200.0,
                state.0,
                6.0,
                Color::rgb(90, 160, 250),
            )),
    )
}

fn fill_x(rt: &Runtime<Progress>) -> f32 {
    rt.scene()
        .rects
        .iter()
        .find(|r| r.fill == Color::rgb(90, 160, 250))
        .map(|r| r.rect.x)
        .unwrap()
}

#[test]
fn a_progress_fill_glides_between_values_and_snaps_when_reduced() {
    let mut runtime = Runtime::new(Progress(40.0), progress_view, (240.0, 40.0), Env::default());
    runtime.frame(0.0);
    assert!(
        (fill_x(&runtime) + 160.0).abs() < 0.05,
        "{}",
        fill_x(&runtime)
    );
    runtime.state_mut().0 = 120.0;
    runtime.frame(0.016);
    let early = fill_x(&runtime);
    assert!(runtime.animating(), "the spring is moving");
    assert!(early > -160.0 && early < -80.0, "{early}");
    runtime.frame(0.05);
    let mid = fill_x(&runtime);
    assert!(mid > early, "{early} -> {mid}");
    for _ in 0..60 {
        runtime.frame(0.016);
    }
    assert!(
        (fill_x(&runtime) + 80.0).abs() < 0.05,
        "{}",
        fill_x(&runtime)
    );
    assert!(!runtime.animating());
    // Reduced motion lands at once.
    let mut still = Runtime::new(Progress(40.0), progress_view, (240.0, 40.0), Env::default());
    still.set_reduce_motion(true);
    still.frame(0.0);
    still.state_mut().0 = 120.0;
    still.frame(0.016);
    assert!((fill_x(&still) + 80.0).abs() < 0.05, "{}", fill_x(&still));
    assert!(!still.animating());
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
