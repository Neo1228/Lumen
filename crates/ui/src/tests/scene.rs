#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::{El, col, el};
use crate::geometry::{Color, Edges, Justify, Rect, Size};
use crate::layout::{LayoutCx, intrinsic_size};
use crate::runtime::{Cx, Env, Runtime};
use crate::scene::{Scene, build_scene, build_scene_into};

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
fn uniform_radius_stays_uniform_and_last_call_wins() {
    let uniform = El::row()
        .size(Size::Fixed(50.0), Size::Fixed(50.0))
        .fill(Color::rgb(1, 2, 3))
        .radius(9.0);
    let scene = build_scene(&uniform, 50.0, 50.0);
    assert_eq!(scene.rects[0].radius, 9.0);
    assert_eq!(scene.rects[0].radii, None);
    assert_eq!(scene.rects[0].corner_radii(), [9.0; 4]);

    let corners_then_uniform = El::row()
        .fill(Color::rgb(1, 2, 3))
        .radius_corners([1.0, 2.0, 3.0, 4.0])
        .radius(5.0);
    assert_eq!(corners_then_uniform.style.radii, None);
    assert_eq!(corners_then_uniform.style.corner_radii(), [5.0; 4]);

    let uniform_then_corners = El::row()
        .fill(Color::rgb(1, 2, 3))
        .radius(5.0)
        .radius_corners([1.0, 2.0, 3.0, 4.0]);
    assert_eq!(
        uniform_then_corners.style.corner_radii(),
        [1.0, 2.0, 3.0, 4.0]
    );
}

#[test]
fn side_radius_helpers_use_css_corner_order() {
    let radii = |el: El| el.style.corner_radii();
    assert_eq!(radii(El::row().radius_top(6.0)), [6.0, 6.0, 0.0, 0.0]);
    assert_eq!(radii(El::row().radius_bottom(6.0)), [0.0, 0.0, 6.0, 6.0]);
    assert_eq!(radii(El::row().radius_left(6.0)), [6.0, 0.0, 0.0, 6.0]);
    assert_eq!(radii(El::row().radius_right(6.0)), [0.0, 6.0, 6.0, 0.0]);
}

#[test]
fn per_corner_radii_do_not_change_hits() {
    let build = |el: El| {
        let root = el
            .key("card")
            .on_press(|_: &mut ()| {})
            .size(Size::Fixed(100.0), Size::Fixed(40.0))
            .fill(Color::rgb(1, 2, 3));
        build_scene(&root, 100.0, 40.0)
    };
    let round = build(El::row().radius(12.0));
    let corners = build(El::row().radius_corners([12.0, 0.0, 12.0, 0.0]));
    // Geometry and interaction are identical; only the recorded radii differ.
    let strip = |scene: &Scene| {
        scene
            .hits
            .iter()
            .cloned()
            .map(|mut hit| {
                hit.radii = [0.0; 4];
                hit
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(&round), strip(&corners));
    assert_eq!(round.hits[0].radii, [12.0; 4]);
    assert_eq!(corners.hits[0].radii, [12.0, 0.0, 12.0, 0.0]);
    assert_eq!(round.tree, corners.tree);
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
fn padding_and_gap_keep_children_inside_parent() {
    let root = El::column()
        .size(Size::Fixed(200.0), Size::Fixed(200.0))
        .padding(Edges::all(10.0))
        .gap(5.0)
        .child(El::text("one", 12.0, Color::rgb(1, 2, 3)))
        .child(El::text("two", 12.0, Color::rgb(1, 2, 3)));
    let scene = build_scene(&root, 200.0, 200.0);
    assert_eq!(scene.texts.len(), 2);
    let first = &scene.texts[0].rect;
    let second = &scene.texts[1].rect;
    assert_eq!(first.x, 10.0);
    assert_eq!(second.y, first.y + first.h + 5.0);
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
fn icon_tree_preview_handles_multibyte_sources() {
    const ICON: &str = "🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈🎈";
    let scene = build_scene(&El::icon(ICON, 16.0, Color::rgb(255, 255, 255)), 40.0, 40.0);
    assert!(scene.tree.contains("Icon \""));
}

#[test]
fn divider_fill_draws_a_single_hairline() {
    let red = Color::rgb(200, 10, 10);
    let root = col().size(Size::Fixed(100.0), Size::Fixed(50.0)).child(
        El::divider()
            .fill(red)
            .size(Size::Fixed(80.0), Size::Fixed(10.0)),
    );
    let scene = build_scene(&root, 100.0, 50.0);
    let reds: Vec<_> = scene.rects.iter().filter(|r| r.fill == red).collect();
    assert_eq!(reds.len(), 1);
    assert_eq!(reds[0].rect.h, 1.0);
    assert_eq!(reds[0].rect.w, 80.0);
}

#[test]
fn positioned_grow_and_auto_children_resolve_size_inside_parent() {
    let root = col()
        .size(Size::Fixed(200.0), Size::Fixed(120.0))
        .padding(Edges::all(10.0))
        .child(
            el().key("scrim")
                .w_full()
                .h_full()
                .absolute(0.0, 0.0)
                .fill(Color::rgb(1, 2, 3)),
        )
        .child(
            el().key("auto")
                .fit_content()
                .size(Size::Auto, Size::Fixed(20.0))
                .absolute(5.0, 5.0),
        );
    let scene = build_scene(&root, 200.0, 120.0);
    let scrim = scene
        .hits
        .iter()
        .find(|hit| hit.key.as_deref() == Some("scrim"))
        .expect("scrim hit");
    assert_eq!(scrim.rect, Rect::new(10.0, 10.0, 180.0, 100.0));

    let fixed = el()
        .size(Size::Fixed(30.0), Size::Fixed(15.0))
        .absolute(2.0, 3.0);
    let scene = build_scene(&root.child(fixed), 200.0, 120.0);
    assert_eq!(
        scene
            .hits
            .iter()
            .find(|hit| hit.key.as_deref() == Some("scrim"))
            .map(|hit| hit.rect),
        Some(Rect::new(10.0, 10.0, 180.0, 100.0))
    );
}

#[test]
fn scaled_rejects_invalid_scale_factors() {
    let root = col()
        .size(Size::Fixed(100.0), Size::Fixed(50.0))
        .fill(Color::rgb(1, 2, 3));
    let scene = build_scene(&root, 100.0, 50.0);
    for factor in [f32::NAN, f32::INFINITY, 0.0, -2.0] {
        let scaled = scene.scaled(factor);
        assert_eq!(scaled.rects[0].rect, Rect::new(0.0, 0.0, 100.0, 50.0));
    }
}

fn big_tree(rows: usize) -> El {
    let mut col = El::column().size(Size::Grow(1.0), Size::Grow(1.0)).clip();
    for i in 0..rows {
        col = col.child(
            El::row()
                .size(Size::Grow(1.0), Size::Fixed(20.0))
                .key(format!("row-{i}"))
                .child(El::text(
                    format!("line {i}"),
                    13.0,
                    Color::rgb(255, 255, 255),
                ))
                .child(El::text("tail", 13.0, Color::rgb(200, 200, 200))),
        );
    }
    col
}

#[test]
fn perf_large_scene_build_and_hit_budget() {
    let root = big_tree(2_000);
    let mut scene = Scene::default();
    let mut timed = |trace: bool| {
        let start = std::time::Instant::now();
        for _ in 0..5 {
            let cx = LayoutCx {
                lookup_motion: &|_| None,
                lookup_scroll: &|_| 0.0,
                lookup_collapse: &|_| None,
                trace,
                text_pool: &Default::default(),
                lookup_field: &|_| None,
                viewport: Rect::new(0.0, 0.0, 800.0, 600.0),
            };
            build_scene_into(&root, 800.0, 600.0, &cx, &mut scene);
        }
        start.elapsed().as_secs_f64() * 1000.0 / 5.0
    };
    let per_build = timed(false);
    let per_build_traced = timed(true);
    eprintln!(
        "perf: build_scene_into 2000 rows (6000 nodes): {per_build:.2} ms, with debug tree {per_build_traced:.2} ms"
    );
    assert_eq!(scene.texts.len(), 4_000);
    assert!(per_build < 400.0, "scene build too slow: {per_build} ms");
}

#[test]
fn degenerate_sizes_never_panic_or_produce_nan() {
    let root = big_tree(5);
    for (w, h) in [
        (0.0, 0.0),
        (-5.0, 10.0),
        (f32::NAN, f32::NAN),
        (f32::INFINITY, 100.0),
        (1.0e30, 1.0e30),
        (0.001, 0.001),
    ] {
        let scene = build_scene(&root, w, h);
        if w.is_finite() && h.is_finite() {
            assert!(
                scene
                    .rects
                    .iter()
                    .all(|r| r.rect.x.is_finite() && r.rect.w.is_finite())
            );
            assert!(
                scene
                    .hits
                    .iter()
                    .all(|t| t.rect.w.is_finite() && t.rect.h.is_finite())
            );
        }
        let _ = scene.tree.len();
    }
    #[derive(Default)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        big_tree(3)
    }
    let mut rt = Runtime::new(St, view, (f32::NAN, 0.0), Env::default());
    assert!(rt.size().0.is_finite() && rt.size().0 >= 1.0);
    rt.resize(f32::NAN, f32::INFINITY);
    rt.resize(0.0, 0.0);
    rt.resize(1.0e9, 1.0e9);
    rt.set_scale(f32::NAN);
    rt.set_scale(0.0);
    assert!(rt.env().scale > 0.0);
    rt.frame(0.0);
    let _ = rt.hit_at(f32::NAN, f32::NAN);
    let _ = rt.pointer_move(f32::INFINITY, -1.0);
}

#[test]
fn extremely_long_and_exotic_text_lays_out() {
    let long = "x".repeat(200_000);
    let root = El::column()
        .size(Size::Fixed(300.0), Size::Fixed(100.0))
        .child(El::text(long, 13.0, Color::rgb(1, 2, 3)))
        .child(El::text(
            "日本語のテキスト 😀 שלום עולם",
            13.0,
            Color::rgb(1, 2, 3),
        ));
    let scene = build_scene(&root, 300.0, 100.0);
    assert_eq!(scene.texts.len(), 2);
    assert!(
        scene
            .texts
            .iter()
            .all(|t| t.rect.w.is_finite() && t.rect.h.is_finite())
    );
    // Wide (CJK / emoji) glyphs measure two cells, so they are wider than ASCII.
    let (ascii, _) = intrinsic_size(&El::text("abcd", 10.0, Color::rgb(0, 0, 0)));
    let (cjk, _) = intrinsic_size(&El::text("日本", 10.0, Color::rgb(0, 0, 0)));
    let (emoji, _) = intrinsic_size(&El::text("😀😀", 10.0, Color::rgb(0, 0, 0)));
    assert_eq!(ascii, cjk);
    assert_eq!(ascii, emoji);
    // Combining sequences and ZWJ emoji never measure wider than their base.
    let (zwj, _) = intrinsic_size(&El::text(
        "👨\u{200d}👩\u{200d}👧",
        10.0,
        Color::rgb(0, 0, 0),
    ));
    let (flag, _) = intrinsic_size(&El::text("e\u{301}", 10.0, Color::rgb(0, 0, 0)));
    let (plain, _) = intrinsic_size(&El::text("e", 10.0, Color::rgb(0, 0, 0)));
    assert_eq!(flag, plain);
    assert!(zwj <= ascii * 1.5, "zwj {zwj} vs {ascii}");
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
