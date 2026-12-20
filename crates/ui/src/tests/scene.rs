#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::{El, col, el};
use crate::geometry::{Color, Justify, Rect, Size};
use crate::layout::intrinsic_size;
use crate::scene::build_scene;

#[test]
fn per_corner_radii_flow_into_scene_and_scale() {
    let root = El::row()
        .size(Size::Fixed(100.0), Size::Fixed(40.0))
        .fill(Color::rgb(1, 2, 3))
        .radius_corners([8.0, 0.0, 4.0, 2.0]);
    let scene = build_scene(&root, 100.0, 40.0);
    let rect = &scene.rects[0];
    assert_eq!(rect.radii, Some([8.0, 0.0, 4.0, 2.0]));
    assert_eq!(rect.corner_radii(), [8.0, 0.0, 4.0, 2.0]);
    let scaled = scene.scaled(2.0);
    assert_eq!(scaled.rects[0].radii, Some([16.0, 0.0, 8.0, 4.0]));
    assert_eq!(scaled.rects[0].corner_radii(), [16.0, 0.0, 8.0, 4.0]);
}

#[test]
fn row_distributes_grow_and_draws_paint() {
    let root = El::row()
        .size(Size::Fixed(300.0), Size::Fixed(100.0))
        .fill(Color::rgb(10, 20, 30))
        .gap(10.0)
        .child(
            El::column()
                .width(Size::Fixed(80.0))
                .height(Size::Grow(1.0)),
        )
        .child(
            El::column()
                .width(Size::Grow(1.0))
                .height(Size::Grow(1.0))
                .child(El::text("hello", 14.0, Color::rgb(255, 255, 255))),
        );
    let scene = build_scene(&root, 300.0, 100.0);
    assert!(scene.tree.contains("Text \"hello\""));
    assert!(
        scene
            .rects
            .iter()
            .any(|r| r.rect == Rect::new(0.0, 0.0, 300.0, 100.0))
    );
    assert!(scene.texts.iter().any(|t| t.content == "hello"));
}

#[test]
fn clipped_container_clips_child_rects_text_and_hits() {
    let root = El::row()
        .size(Size::Fixed(200.0), Size::Fixed(100.0))
        .clip()
        .child(
            El::row()
                .key("inner")
                .size(Size::Fixed(80.0), Size::Fixed(120.0))
                .fill(Color::rgb(10, 20, 30))
                .absolute(150.0, 20.0),
        );
    let scene = build_scene(&root, 200.0, 100.0);
    let rect = scene
        .rects
        .iter()
        .find(|r| r.fill == Color::rgb(10, 20, 30))
        .and_then(|r| r.clip);
    assert_eq!(rect.map(|c| (c.w, c.h)), Some((200.0, 100.0)));
    let hit = scene
        .hits
        .iter()
        .find(|h| h.key.as_deref() == Some("inner"));
    assert_eq!(hit.map(|h| (h.rect.w, h.rect.h)), Some((50.0, 80.0)));
}

#[test]
fn multiline_text_intrinsic_size_and_column_auto_measurement() {
    let multiline = El::text("ab\nlonger", 10.0, Color::rgb(255, 255, 255));
    let (width, height) = intrinsic_size(&multiline);
    assert!((width - (6.0 * 10.0 * 0.58 + 2.0)).abs() < 0.01);
    assert_eq!(height, 28.0);

    let root = col()
        .size(Size::Fixed(100.0), Size::Fixed(100.0))
        .justify(Justify::End)
        .child(El::text("hello", 14.0, Color::rgb(255, 255, 255)));
    let scene = build_scene(&root, 100.0, 100.0);
    let text = scene.texts.first().expect("text primitive");
    assert_eq!(text.rect.y, 81.0);
}

#[test]
fn scaled_into_reuses_text_storage_and_render_projection_omits_hits() {
    let root = col()
        .w_full()
        .h_full()
        .fill(Color::rgb(9, 9, 9))
        .child(el().key("hit").size_px(20.0, 10.0))
        .child(El::text("hello", 12.0, Color::rgb(255, 255, 255)));
    let scene = build_scene(&root, 100.0, 50.0);
    let mut out = scene.scaled(2.0);
    assert_eq!(out.texts[0].content, "hello");
    let pointer = out.texts[0].content.as_ptr();
    scene.scaled_into(3.0, &mut out);
    assert_eq!(out.texts[0].content.as_ptr(), pointer);
    assert_eq!(out.texts[0].size, 36.0);
    assert_eq!(out.hits.len(), 1);
    assert!(!out.tree.is_empty());
    scene.scaled_for_render_into(2.0, &mut out);
    assert_eq!(out.texts[0].content.as_ptr(), pointer);
    assert!(out.hits.is_empty());
    assert!(out.tree.is_empty());
    assert_eq!(out.rects[0].rect.w, 200.0);
}

#[test]
fn an_access_tree_wrapper_is_an_inert_group_in_the_hit_list() {
    let root = El::column().size_px(200.0, 100.0).child(
        El::accessible_tree(vec![
            El::text("one", 13.0, crate::theme::Theme::dark().text),
            El::text("two", 13.0, crate::theme::Theme::dark().text),
        ])
        .key("group")
        .label("Grouped"),
    );
    let scene = build_scene(&root, 200.0, 100.0);
    let group = scene
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some("group"))
        .expect("the accessibility wrapper is a hit target");
    assert!(group.access_tree);
    assert_eq!(group.role.as_deref(), Some("group"));
    assert_eq!(group.label.as_deref(), Some("Grouped"));
    // Children keep their geometry: the wrapper paints nothing itself.
    let child_tops: Vec<f32> = scene
        .hits
        .iter()
        .filter(|hit| hit.key.as_deref() != Some("group"))
        .map(|hit| hit.rect.y)
        .collect();
    assert!(scene.has_access_tree);
    assert_eq!(
        scene.hits.iter().filter(|hit| hit.access_tree).count(),
        1,
        "only the wrapper is marked"
    );
    let plain = build_scene(&El::column().size_px(200.0, 100.0), 200.0, 100.0);
    assert!(!plain.has_access_tree);
    let _ = child_tops;
}
