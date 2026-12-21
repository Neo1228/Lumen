//! Percent / aspect sizing, min/max constraints, wrapped text, anchored
//! popovers and the hit-target hierarchy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, col, row};
use crate::geometry::{Anchor, Color, Rect, Size};
use crate::scene::build_scene;

fn rect_of(scene: &crate::scene::Scene, key: &str) -> Rect {
    scene
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no hit {key}"))
        .shape
}

fn block(key: &str) -> El {
    El::row().key(key).fill(Color::rgb(9, 9, 9))
}

#[test]
fn max_width_returns_space_to_the_other_grow_children() {
    let tree = row()
        .size_px(300.0, 20.0)
        .child(
            block("capped")
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .max_width(60.0),
        )
        .child(block("free").size(Size::Grow(1.0), Size::Fixed(20.0)));
    let scene = build_scene(&tree, 300.0, 20.0);
    assert_eq!(rect_of(&scene, "capped").w, 60.0);
    assert_eq!(rect_of(&scene, "free").w, 240.0);
    assert_eq!(rect_of(&scene, "free").x, 60.0);
}

#[test]
fn min_wins_over_max_and_limits_apply_to_fixed_sizes() {
    let conflicting = block("both")
        .size(Size::Fixed(10.0), Size::Fixed(10.0))
        .min_width(40.0)
        .max_width(20.0);
    let tall = block("tall")
        .size(Size::Fixed(10.0), Size::Fixed(500.0))
        .max_height(80.0);
    let tree = row().size_px(300.0, 200.0).child(conflicting).child(tall);
    let scene = build_scene(&tree, 300.0, 200.0);
    assert_eq!(rect_of(&scene, "both").w, 40.0);
    assert_eq!(rect_of(&scene, "tall").h, 80.0);
}

#[test]
fn aspect_ratio_derives_the_auto_axis() {
    let video = block("video")
        .size(Size::Fixed(160.0), Size::Auto)
        .aspect_ratio(16.0 / 9.0);
    let square = block("square")
        .size(Size::Auto, Size::Fixed(40.0))
        .aspect_ratio(1.0);
    let tree = col().size_px(400.0, 400.0).child(video).child(square);
    let scene = build_scene(&tree, 400.0, 400.0);
    let video = rect_of(&scene, "video");
    assert_eq!((video.w, video.h), (160.0, 90.0));
    let square = rect_of(&scene, "square");
    assert_eq!((square.w, square.h), (40.0, 40.0));
    // The next sibling starts below the derived height.
    assert_eq!(square.y, 90.0);
}

fn paragraph(key: &str, content: &str) -> El {
    El::text(content, 10.0, Color::rgb(1, 1, 1)).key(key).wrap()
}

#[test]
fn wrapped_text_grows_by_lines_and_pushes_its_sibling_down() {
    // Without an installed measure every char is 5 px at size 10: 8 chars per 40 px line.
    let text = paragraph("p", "aaaa bbbb cccc dddd eeee");
    let tree = col()
        .size_px(40.0, 300.0)
        .child(text)
        .child(block("after").size(Size::Fixed(10.0), Size::Fixed(10.0)));
    let scene = build_scene(&tree, 40.0, 300.0);
    let paragraph = rect_of(&scene, "p");
    let line_height = (10.0_f32 * 1.35).ceil();
    // "aaaa bbbb" is 9 chars = 45 px > 40: five words give five lines at this width? two words never fit.
    assert_eq!(paragraph.h, 5.0 * line_height);
    assert_eq!(rect_of(&scene, "after").y, 5.0 * line_height);
    assert!(scene.texts[0].wrap);
}

fn popover(anchor: Anchor) -> El {
    block("pop")
        .size(Size::Fixed(100.0), Size::Fixed(60.0))
        .layer(1)
        .anchored(anchor)
}

fn trigger_at(x: f32, y: f32, anchor: Anchor) -> crate::scene::Scene {
    let tree = El::column().size_px(400.0, 300.0).child(
        El::row()
            .key("trigger")
            .size(Size::Fixed(80.0), Size::Fixed(20.0))
            .absolute(x, y)
            .child(popover(anchor)),
    );
    build_scene(&tree, 400.0, 300.0)
}

#[test]
fn anchored_popover_opens_below_when_there_is_room() {
    let scene = trigger_at(50.0, 40.0, Anchor::below().gap(4.0));
    let pop = rect_of(&scene, "pop");
    assert_eq!((pop.x, pop.y), (50.0, 64.0));
}

#[test]
fn anchored_popover_flips_above_near_the_bottom_edge() {
    let scene = trigger_at(50.0, 260.0, Anchor::below().gap(4.0));
    let pop = rect_of(&scene, "pop");
    assert_eq!(pop.y, 260.0 - 4.0 - 60.0);
    // Flipping off keeps the overflowing placement.
    let scene = trigger_at(50.0, 260.0, Anchor::below().gap(4.0).flip(false));
    assert_eq!(rect_of(&scene, "pop").y, 284.0);
}
