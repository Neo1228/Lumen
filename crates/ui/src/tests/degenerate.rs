//! Non-finite and empty inputs, scale changes, and hit tests that combine a
//! rounded clip with a scrolled container.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, col, row};
use crate::geometry::{Color, Edges, Size};
use crate::runtime::{Cx, Env, Runtime};
use crate::scene::build_scene;

#[derive(Default)]
struct St {
    presses: Vec<&'static str>,
}

fn no_view(_: &St, _: &mut Cx<St>) -> El {
    col()
}

fn nan_view(_: &St, _: &mut Cx<St>) -> El {
    let (nan, inf) = (f32::NAN, f32::INFINITY);
    col()
        .size(Size::Fixed(nan), Size::Fixed(inf))
        .gap(nan)
        .padding(Edges::all(nan))
        .child(
            row()
                .key("a")
                .on_press(|_: &mut St| {})
                .size(Size::Grow(nan), Size::Fixed(-5.0))
                .child(
                    El::spacer()
                        .key("b")
                        .size(Size::Grow(inf), Size::Fixed(nan)),
                ),
        )
        .child(
            row()
                .key("c")
                .on_press(|_: &mut St| {})
                .size(Size::Fixed(40.0), Size::Fixed(20.0))
                .fill(Color::rgb(1, 2, 3))
                .radius(nan),
        )
}

#[test]
fn non_finite_styles_never_leave_nan_hit_targets() {
    let scene = build_scene(
        &nan_view(&St::default(), &mut Cx::new(crate::Theme::dark())),
        200.0,
        100.0,
    );
    for hit in &scene.hits {
        for v in [hit.rect.x, hit.rect.y, hit.rect.w, hit.rect.h] {
            assert!(v.is_finite(), "{:?}: {:?}", hit.key, hit.rect);
        }
        assert!(hit.rect.w > 0.0 && hit.rect.h > 0.0, "{:?}", hit.key);
    }
    // Hit testing and hover over the damaged tree must not panic either.
    let mut rt = Runtime::new(St::default(), nan_view, (200.0, 100.0), Env::default());
    rt.frame(0.016);
    for y in [0.0, 10.0, 50.0, 99.0] {
        let _ = rt.hit_at(20.0, y);
        rt.pointer_move(20.0, y);
    }
}

#[test]
fn empty_view_has_an_empty_scene_and_no_hits() {
    let mut rt = Runtime::new(St::default(), no_view, (120.0, 80.0), Env::default());
    assert!(rt.frame(0.0) || !rt.is_dirty());
    assert!(rt.scene().is_empty());
    assert!(rt.scene().hits.is_empty());
    assert_eq!(rt.hit_at(5.0, 5.0), None);
    assert_eq!(rt.find("nope"), None);
    assert!(!rt.pointer_move(5.0, 5.0));
    assert!(!rt.animating());
    assert!(rt.accessibility_tree().starts_with("a11y"));
}

#[test]
fn degenerate_sizes_and_scales_are_sanitised() {
    let mut rt = Runtime::new(St::default(), no_view, (f32::NAN, -4.0), Env::default());
    assert_eq!(rt.size(), (1.0, 1.0));
    rt.resize(0.0, f32::INFINITY);
    assert_eq!(rt.size(), (1.0, 1.0));
    rt.resize(320.0, 200.0);
    assert_eq!(rt.size(), (320.0, 200.0));

    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        rt.set_scale(bad);
        assert_eq!(rt.env().scale, 1.0, "scale {bad}");
    }
    rt.set_scale(2.0);
    assert_eq!(rt.env().scale, 2.0);
    // The logical size does not change with the scale.
    assert_eq!(rt.size(), (320.0, 200.0));
    // A non-finite frame step is treated as zero.
    let t = rt.time();
    rt.frame(f32::NAN);
    rt.frame(-3.0);
    assert_eq!(rt.time(), t);
}

#[test]
fn scale_change_keeps_logical_hit_targets() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        col().child(
            row()
                .key("btn")
                .on_press(|s: &mut St| s.presses.push("btn"))
                .size_px(80.0, 30.0),
        )
    }
    let mut rt = Runtime::new(St::default(), view, (200.0, 100.0), Env::default());
    rt.frame(0.0);
    let before = rt.presented("btn").unwrap();
    rt.set_scale(3.0);
    rt.frame(0.0);
    assert_eq!(rt.presented("btn").unwrap(), before);
    rt.pointer_down(10.0, 10.0);
    rt.pointer_up(10.0, 10.0);
    assert_eq!(rt.state().presses, ["btn"]);
}

/// A rounded clip (radius 30) around a 100x40 scroller whose three 60 px wide
/// buttons overflow it; the first one reaches into the top-left corner.
fn clipped_scroller(_: &St, _: &mut Cx<St>) -> El {
    let button = |key: &'static str| {
        row()
            .key(key)
            .on_press(move |s: &mut St| s.presses.push(key))
            .size_px(60.0, 40.0)
            .fill(Color::rgb(9, 9, 9))
    };
    col()
        .size_px(100.0, 40.0)
        .radius(30.0)
        .clip_rounded()
        .child(
            row()
                .key("scroller")
                .scroll_x()
                .size_px(100.0, 40.0)
                .scroll_content_width(180.0)
                .child(button("one"))
                .child(button("two"))
                .child(button("three")),
        )
}

#[test]
fn hit_test_honours_both_the_scroll_offset_and_the_rounded_outline() {
    let mut rt = Runtime::new(
        St::default(),
        clipped_scroller,
        (100.0, 40.0),
        Env::default(),
    );
    rt.frame(0.0);
    let key = |rt: &Runtime<St>, x: f32, y: f32| rt.hit_at(x, y).and_then(|h| h.key);

    // Unscrolled: x 0..60 is "one", 60..100 shows the start of "two".
    assert_eq!(key(&rt, 50.0, 20.0).as_deref(), Some("one"));
    assert_eq!(key(&rt, 80.0, 20.0).as_deref(), Some("two"));
    // The very corner lies outside the radius-30 outline: the scroller's own
    // hit (the outer clip) and the button below it both miss.
    assert_eq!(key(&rt, 1.0, 1.0), None);
    assert_eq!(key(&rt, 99.0, 39.0), None);

    // Scroll to the end (max offset 80): "three" fills x 40..100, "one" is gone.
    assert!(rt.set_scroll_x("scroller", 1000.0));
    rt.frame(0.0);
    assert_eq!(rt.scroll_offset_x("scroller"), 80.0);
    assert_eq!(key(&rt, 70.0, 20.0).as_deref(), Some("three"));
    assert_eq!(key(&rt, 45.0, 20.0).as_deref(), Some("three"));
    assert_eq!(key(&rt, 20.0, 20.0).as_deref(), Some("two"));
    assert_eq!(key(&rt, 1.0, 1.0), None);
    // A press lands on the button that is under the pointer after scrolling.
    rt.pointer_down(70.0, 20.0);
    rt.pointer_up(70.0, 20.0);
    assert_eq!(rt.state().presses, ["three"]);
    // A press in the clipped corner activates nothing.
    rt.pointer_down(99.0, 1.0);
    rt.pointer_up(99.0, 1.0);
    assert_eq!(rt.state().presses, ["three"]);
    // "one" is scrolled fully out of the port: it has no reachable hit target.
    assert!(rt.presented("one").is_none());
}

#[test]
fn rect_is_finite_rejects_any_non_finite_component() {
    use crate::geometry::Rect;
    assert!(Rect::new(0.0, -1.0, 10.0, 0.0).is_finite());
    assert!(!Rect::new(f32::NAN, 0.0, 1.0, 1.0).is_finite());
    assert!(!Rect::new(0.0, f32::INFINITY, 1.0, 1.0).is_finite());
    assert!(!Rect::new(0.0, 0.0, f32::NEG_INFINITY, 1.0).is_finite());
    assert!(!Rect::new(0.0, 0.0, 1.0, f32::NAN).is_finite());
}
