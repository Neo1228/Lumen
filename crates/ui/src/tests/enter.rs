//! Enter and exit motion: a deterministic frame sequence at the start, middle and end of each
//! transition, the exit ghost, reduced motion and the idle runtime afterwards.

#![allow(clippy::unwrap_used, reason = "tests unwrap")]

use crate::el::{El, col, el};
use crate::geometry::{Color, Rect};
use crate::runtime::{Cx, Easing, Enter, Env, Runtime, Transition};

const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/></svg>"#;
const IN: Transition = Transition::new(0.2, Easing::Linear);
const OUT: Transition = Transition::new(0.1, Easing::Linear);

#[derive(Default)]
struct State {
    open: bool,
}

fn spec() -> Enter {
    Enter::fade(Enter::id_of("pop"), IN)
        .with_exit(OUT)
        .with_scale(0.5, (0.0, 0.0))
        .with_slide(0.0, 10.0)
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let root = col().w_full().h_full().child(
        el().key("page")
            .size_px(50.0, 50.0)
            .fill(Color::rgb(9, 9, 9)),
    );
    if !state.open {
        return root;
    }
    root.child(
        col()
            .key("pop")
            .size_px(100.0, 60.0)
            .absolute(20.0, 40.0)
            .fill(Color::rgba(200, 100, 50, 200))
            .radius(8.0)
            .enter(spec())
            .child(El::text("hi", 14.0, Color::rgba(255, 255, 255, 255)).fit_content())
            .child(El::icon(ICON, 16.0, Color::rgba(255, 255, 255, 100))),
    )
}

fn runtime(open: bool) -> Runtime<State> {
    let mut rt = Runtime::new(State { open }, view, (300.0, 200.0), Env::default());
    rt.frame(0.0);
    rt
}

/// The popover rect, its text alpha, and its icon alpha.
fn pop(rt: &Runtime<State>) -> (Rect, u8, u8, u8) {
    let scene = rt.scene();
    let rect = scene
        .rects
        .iter()
        .find(|r| r.fill.r == 200)
        .expect("popover rect");
    let text = scene.texts.iter().find(|t| t.content == "hi").unwrap();
    let icon = scene.icons.first().unwrap();
    (rect.rect, rect.fill.a, text.color.a, icon.color.a)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn the_first_scene_shows_the_element_settled() {
    let rt = runtime(true);
    let (rect, a, ta, ia) = pop(&rt);
    assert_eq!(rect, Rect::new(20.0, 40.0, 100.0, 60.0));
    assert_eq!((a, ta, ia), (200, 255, 100));
    assert!(!rt.animating());
}

#[test]
fn opening_fades_scales_and_slides_in_over_the_transition() {
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    rt.frame(0.0001);
    // t = 0: transparent, half size about the top-left corner, ten px down.
    let (rect, a, ta, ia) = pop(&rt);
    assert!(a <= 1 && ta <= 1 && ia <= 1, "{a} {ta} {ia}");
    assert!(near(rect.x, 20.0 + 0.0 * 0.5) && near(rect.w, 50.0) && near(rect.h, 30.0));
    assert!(near(rect.y, 40.0 + 10.0 - 0.0), "{rect:?}");
    assert!(rt.animating());
    // t = 50%.
    rt.frame(0.1);
    let (rect, a, ta, ia) = pop(&rt);
    assert!((99..=101).contains(&a), "{a}");
    assert!((126..=129).contains(&ta), "{ta}");
    assert!((49..=51).contains(&ia), "{ia}");
    assert!(near(rect.w, 75.0) && near(rect.h, 45.0), "{rect:?}");
    assert!(near(rect.y, 40.0 + 5.0 - 0.0), "{rect:?}");
    // t = 100%: exactly the element as built.
    rt.frame(0.1);
    let (rect, a, ta, ia) = pop(&rt);
    assert_eq!(rect, Rect::new(20.0, 40.0, 100.0, 60.0));
    assert_eq!((a, ta, ia), (200, 255, 100));
    assert!(!rt.animating(), "settled: no more frames");
}

#[test]
fn text_and_icons_move_with_the_element_but_keep_their_size() {
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    rt.frame(0.0001);
    let icon = rt.scene().icons.first().unwrap();
    assert!(
        near(icon.rect.w, 16.0) && near(icon.rect.h, 16.0),
        "{:?}",
        icon.rect
    );
    let text = rt.scene().texts.iter().find(|t| t.content == "hi").unwrap();
    assert_eq!(text.size, 14.0);
}

#[test]
fn closing_fades_a_ghost_out_and_then_leaves_nothing() {
    let mut rt = runtime(true);
    let rects_before = rt.scene().rects.len();
    rt.state_mut().open = false;
    rt.frame(0.0001);
    assert!(rt.scene().rects.iter().any(|r| r.fill.r == 200), "ghost");
    let (_, a, ta, _) = pop(&rt);
    assert!(a >= 199 && ta >= 254, "starts fully visible: {a} {ta}");
    assert!(rt.animating());
    rt.frame(0.05);
    let (rect, a, ..) = pop(&rt);
    assert!((99..=101).contains(&a), "t=50%: {a}");
    assert!(near(rect.w, 75.0), "{rect:?}");
    rt.frame(0.06);
    assert!(
        !rt.scene().rects.iter().any(|r| r.fill.r == 200),
        "gone at 100%"
    );
    assert!(rt.scene().rects.len() < rects_before);
    assert!(!rt.animating());
    assert!(rt.scene().texts.iter().all(|t| t.content != "hi"));
}

#[test]
fn reopening_while_a_ghost_fades_restarts_the_enter() {
    let mut rt = runtime(true);
    rt.state_mut().open = false;
    rt.frame(0.05);
    rt.state_mut().open = true;
    rt.frame(0.0001);
    let rects = rt.scene().rects.iter().filter(|r| r.fill.r == 200).count();
    assert_eq!(rects, 1, "one popover, not the ghost too");
    let (_, a, ..) = pop(&rt);
    assert!(a <= 1, "{a}");
}

#[test]
fn reduced_motion_shows_and_removes_at_once() {
    let mut rt = Runtime::new(State::default(), view, (300.0, 200.0), Env::default());
    rt.set_reduce_motion(true);
    rt.frame(0.0);
    rt.state_mut().open = true;
    rt.frame(0.016);
    let (rect, a, ta, ia) = pop(&rt);
    assert_eq!(rect, Rect::new(20.0, 40.0, 100.0, 60.0));
    assert_eq!((a, ta, ia), (200, 255, 100));
    assert!(!rt.animating());
    rt.state_mut().open = false;
    rt.frame(0.016);
    assert!(!rt.scene().rects.iter().any(|r| r.fill.r == 200));
    assert!(!rt.animating());
}

#[test]
fn a_settled_runtime_does_not_repaint() {
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    for _ in 0..20 {
        rt.frame(0.016);
    }
    assert!(!rt.animating());
    let revision = rt.scene_revision();
    for _ in 0..120 {
        assert!(!rt.frame(1.0 / 60.0));
    }
    assert_eq!(rt.scene_revision(), revision);
}

#[test]
fn a_zero_length_settle_frame_lands_the_enter() {
    let mut rt = runtime(false);
    rt.state_mut().open = true;
    rt.frame(0.0);
    let (rect, a, ..) = pop(&rt);
    assert_eq!(rect, Rect::new(20.0, 40.0, 100.0, 60.0));
    assert_eq!(a, 200);
    assert!(!rt.animating());
}

#[test]
fn the_id_of_a_key_is_stable_and_distinct() {
    assert_eq!(Enter::id_of("pop"), Enter::id_of("pop"));
    assert_ne!(Enter::id_of("pop"), Enter::id_of("pup"));
    assert_eq!(Enter::id_of("pop"), spec().id);
}
