//! Redraws a window asks for while what it shows holds still: a scrollbar waiting to fade and
//! a flash holding one look wake at their next change, not once a frame.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el};
use crate::geometry::Color;
use crate::runtime::{Cx, Easing, Env, Flash, Runtime};

/// Non-`Copy` view state: the flash the box plays, if any.
struct Scene(Option<Flash>);

fn view(state: &Scene, _: &mut Cx<Scene>) -> El {
    let mut tile = el()
        .key("tile")
        .size_px(40.0, 20.0)
        .fill(Color::rgb(200, 0, 0));
    if let Some(flash) = state.0 {
        tile = tile.flash(flash);
    }
    let rows = col()
        .key("list")
        .size_px(100.0, 40.0)
        .scroll_x()
        .scroll_content_width(300.0)
        .child(el().size_px(300.0, 20.0));
    col().w_full().h_full().child(rows).child(tile)
}

fn runtime(flash: Option<Flash>) -> Runtime<Scene> {
    let mut rt = Runtime::new(Scene(flash), view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    rt
}

/// Redraws a host asks for over `seconds` of no input: one per display refresh while the
/// runtime animates, else one at the time it names, else none.
fn redraws(rt: &mut Runtime<Scene>, seconds: f64) -> usize {
    let end = rt.time() + seconds;
    let mut count = 0;
    while rt.time() < end {
        let wait = if rt.animating() {
            1.0 / 60.0
        } else if let Some(wait) = rt.next_timed_in() {
            wait.max(0.001)
        } else {
            break;
        };
        rt.frame(wait as f32);
        count += 1;
    }
    count
}

#[test]
fn an_idle_scrollbar_asks_for_no_redraw_before_it_fades() {
    let mut rt = runtime(None);
    rt.set_scrollbar_autohide(true);
    rt.frame(0.0);
    let with_thumb = rt.scene().rects.len();
    let count = redraws(&mut rt, 5.0);
    assert_eq!(
        rt.scene().rects.len(),
        with_thumb - 1,
        "the thumb faded out"
    );
    // One wake when the idle time is over, then the 150 ms fade.
    assert!(count <= 14, "{count} redraws for one idle fade");
}

#[test]
fn a_flash_holding_one_look_sleeps_until_it_changes() {
    let held = Flash::new(3.0, Easing::Linear)
        .stop(0.0, 1.0)
        .stop(0.6, 1.0)
        .stop(1.0, 0.0);
    let mut rt = runtime(Some(held));
    let count = redraws(&mut rt, 5.0);
    // One wake at the end of the 1.8 s hold, then 1.2 s of fading.
    assert!(
        count <= 80,
        "{count} redraws for a flash that holds 60% of its time"
    );
    assert!(!rt.animating(), "the flash is over");
}

#[test]
fn a_stepped_caret_flash_wakes_once_per_step() {
    let caret = Flash::new(0.85, Easing::StepEnd)
        .stop(0.0, 1.0)
        .stop(0.5, 0.0)
        .stop(1.0, 1.0)
        .repeating();
    let mut rt = runtime(Some(caret));
    let count = redraws(&mut rt, 1.7);
    assert!(count <= 6, "{count} redraws for four changes of look");
}
