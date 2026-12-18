//! Percent / aspect sizing, min/max constraints, wrapped text, anchored
//! popovers and the hit-target hierarchy.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::el::{El, col, row};
use crate::geometry::{Anchor, AnchorAlign, Color, Rect, Side, Size};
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
fn percent_sizes_resolve_against_the_content_box() {
    let tree = row()
        .size_px(400.0, 200.0)
        .child(block("half").size(Size::Percent(0.5), Size::Percent(0.25)))
        .child(block("rest").size(Size::Grow(1.0), Size::Fixed(10.0)));
    let scene = build_scene(&tree, 400.0, 200.0);
    let half = rect_of(&scene, "half");
    assert_eq!((half.w, half.h), (200.0, 50.0));
    // The grow sibling gets what the percent child left.
    let rest = rect_of(&scene, "rest");
    assert_eq!((rest.x, rest.w), (200.0, 200.0));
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
fn min_width_takes_space_from_the_other_grow_children() {
    let tree = row()
        .size_px(300.0, 20.0)
        .child(
            block("wide")
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .min_width(200.0),
        )
        .child(block("a").size(Size::Grow(1.0), Size::Fixed(20.0)))
        .child(block("b").size(Size::Grow(1.0), Size::Fixed(20.0)));
    let scene = build_scene(&tree, 300.0, 20.0);
    assert_eq!(rect_of(&scene, "wide").w, 200.0);
    assert_eq!(rect_of(&scene, "a").w, 50.0);
    assert_eq!(rect_of(&scene, "b").w, 50.0);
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

#[test]
fn aspect_ratio_with_a_grow_main_axis_follows_the_granted_width() {
    let cover = block("cover")
        .size(Size::Grow(1.0), Size::Auto)
        .aspect_ratio(2.0);
    let tree = row().size_px(300.0, 200.0).child(cover);
    let scene = build_scene(&tree, 300.0, 200.0);
    let cover = rect_of(&scene, "cover");
    assert_eq!((cover.w, cover.h), (300.0, 150.0));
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

#[test]
fn max_lines_caps_the_wrapped_height_and_reaches_the_primitive() {
    let text = paragraph("p", "aaaa bbbb cccc dddd eeee").max_lines(2);
    let tree = col().size_px(40.0, 300.0).child(text);
    let scene = build_scene(&tree, 40.0, 300.0);
    assert_eq!(rect_of(&scene, "p").h, 2.0 * (10.0_f32 * 1.35).ceil());
    assert_eq!(scene.texts[0].max_lines, 2);
}

#[test]
fn a_word_wider_than_the_box_breaks_across_lines() {
    let text = paragraph("p", "abcdefghijklmnopqrst");
    let tree = col().size_px(50.0, 300.0).child(text);
    let scene = build_scene(&tree, 50.0, 300.0);
    // 20 chars x 5 px = 100 px in a 50 px box.
    assert_eq!(rect_of(&scene, "p").h, 2.0 * (10.0_f32 * 1.35).ceil());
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

#[test]
fn anchored_popover_shifts_inside_the_window_horizontally() {
    let scene = trigger_at(350.0, 40.0, Anchor::below());
    let pop = rect_of(&scene, "pop");
    assert_eq!(
        pop.x, 300.0,
        "pushed back so its right edge touches the window"
    );
    let scene = trigger_at(100.0, 40.0, Anchor::below().align(AnchorAlign::End));
    assert_eq!(
        rect_of(&scene, "pop").x,
        80.0,
        "end-aligned to the trigger's right edge"
    );
    let scene = trigger_at(100.0, 40.0, Anchor::below().align(AnchorAlign::Center));
    assert_eq!(rect_of(&scene, "pop").x, 90.0);
}

#[test]
fn anchored_popover_flips_sideways() {
    let scene = trigger_at(310.0, 100.0, Anchor::below().side(Side::Right).gap(2.0));
    let pop = rect_of(&scene, "pop");
    assert_eq!(pop.x, 310.0 - 2.0 - 100.0);
}

#[test]
fn hit_targets_know_their_nearest_ancestor_hit() {
    let tree = col().key("window").size_px(100.0, 100.0).child(
        row()
            .size_px(100.0, 50.0)
            .child(
                row()
                    .key("list")
                    .size_px(50.0, 20.0)
                    .child(El::text("a", 10.0, Color::rgb(1, 1, 1)).key("item")),
            )
            .child(row().key("sibling").size_px(5.0, 5.0)),
    );
    let scene = build_scene(&tree, 100.0, 100.0);
    let index = |key: &str| {
        scene
            .hits
            .iter()
            .position(|hit| hit.key.as_deref() == Some(key))
            .unwrap() as u32
    };
    assert_eq!(scene.hits[index("window") as usize].parent, None);
    assert_eq!(
        scene.hits[index("list") as usize].parent,
        Some(index("window"))
    );
    assert_eq!(
        scene.hits[index("item") as usize].parent,
        Some(index("list"))
    );
    assert_eq!(
        scene.hits[index("sibling") as usize].parent,
        Some(index("window"))
    );
}
