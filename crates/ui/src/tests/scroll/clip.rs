use super::*;

#[test]
fn padding_scrolls_with_the_content() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            row()
                .key("pre")
                .scroll_x()
                .padding(Edges::xy(12.0, 8.0))
                .size_px(100.0, 60.0)
                .scroll_content_width(200.0)
                .child(El::spacer().key("line").size_px(200.0, 20.0)),
        )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    let region = rt.scroll_region("pre").unwrap();
    // 12 + 200 + 12 = 224 total, 124 of range.
    assert_eq!(region.content_width, 224.0);
    assert_eq!(region.max_offset_x, 124.0);
    rt.set_scroll_x("pre", 124.0);
    // Fully scrolled: the right padding is visible, the content's right edge
    // sits 12 px inside the box.
    build_scene_with_offset(124.0);
}

fn build_scene_with_offset(offset: f32) {
    use crate::scene::build_scene_with_scroll;
    use std::collections::HashMap;
    let root = outer(
        row()
            .key("pre")
            .scroll_x()
            .padding(Edges::xy(12.0, 8.0))
            .size_px(100.0, 60.0)
            .scroll_content_width(200.0)
            .child(
                El::text("x", 12.0, Color::rgb(1, 2, 3))
                    .key("line")
                    .size_px(200.0, 20.0),
            ),
    );
    let scroll = HashMap::from([("pre".to_owned(), offset)]);
    let scene = build_scene_with_scroll(&root, 200.0, 100.0, &HashMap::new(), &scroll);
    let text = &scene.texts[0];
    // content box starts at 12 - offset, so its right edge is 12 + 200 - 124.
    assert_eq!(text.rect.x, 12.0 - offset);
    assert_eq!(text.rect.right(), 88.0);
    // Text is clipped to the scroll port (box minus the 12 px track strip).
    assert_eq!(text.clip, Some(Rect::new(0.0, 8.0, 88.0, 20.0)));
}

#[test]
fn children_and_hits_are_clipped_to_the_port() {
    let rt = runtime(simple_view, 200.0, 100.0);
    let hit = rt
        .scene()
        .hits
        .iter()
        .find(|h| h.key.as_deref() == Some("wide"));
    // `wide` has no handler/focus but is keyed, so it has a hit target.
    let hit = hit.unwrap();
    assert_eq!(hit.rect, Rect::new(10.0, 10.0, 100.0, 20.0));
    assert_eq!(hit.shape, Rect::new(10.0, 10.0, 300.0, 20.0));
    assert!(
        rt.hit_at(200.0, 20.0).is_none()
            || rt.hit_at(200.0, 20.0).unwrap().key.as_deref() != Some("wide")
    );
}

#[test]
fn missing_key_clips_but_cannot_scroll() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            row()
                .scroll_x()
                .size_px(100.0, 40.0)
                .scroll_content_width(300.0),
        )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    assert_eq!(rt.scene().scrolls.len(), 1);
    assert!(rt.scene().scrolls[0].key.is_none());
    assert!(!rt.scroll_wheel(20.0, 20.0, -30.0));
    assert!(!rt.scrollbar_pointer_down(50.0, 44.0));
}

#[test]
fn content_width_is_estimated_from_children_without_an_explicit_width() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            row()
                .key("auto")
                .scroll_x()
                .gap(10.0)
                .size_px(100.0, 40.0)
                .child(El::spacer().size_px(80.0, 10.0))
                .child(El::spacer().size_px(70.0, 10.0)),
        )
    }
    let rt = runtime(view, 200.0, 100.0);
    assert_eq!(rt.scroll_region("auto").unwrap().content_width, 160.0);

    fn column_view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            col()
                .key("col")
                .scroll_x()
                .size_px(100.0, 80.0)
                .child(El::spacer().size_px(150.0, 10.0))
                .child(El::spacer().size_px(90.0, 10.0)),
        )
    }
    let rt = runtime(column_view, 200.0, 100.0);
    assert_eq!(rt.scroll_region("col").unwrap().max_offset_x, 50.0);
}

#[test]
fn non_scroll_scenes_gain_no_regions_and_keep_their_primitives() {
    let root = col()
        .size_px(100.0, 100.0)
        .fill(Color::rgb(1, 2, 3))
        .clip()
        .child(El::text("hi", 12.0, Color::rgb(255, 255, 255)));
    let scene = build_scene(&root, 100.0, 100.0);
    assert!(scene.scrolls.is_empty());
    assert!(scene.rects.iter().all(|r| r.clip_round.is_none()));
    assert!(scene.texts.iter().all(|t| t.clip_round.is_none()));
}

#[test]
fn scaled_scene_scales_regions_and_round_clips() {
    let root = col()
        .size_px(100.0, 80.0)
        .radius(10.0)
        .clip_rounded()
        .child(
            row()
                .key("code")
                .scroll_x()
                .size_px(100.0, 40.0)
                .scroll_content_width(300.0),
        );
    let scene = build_scene(&root, 100.0, 80.0);
    let scaled = scene.scaled(2.0);
    let region = &scaled.scrolls[0];
    assert_eq!(region.rect, Rect::new(0.0, 0.0, 200.0, 80.0));
    assert_eq!(region.max_offset_x, 400.0);
    let round = region.clip_round.unwrap();
    assert_eq!(round.rect, Rect::new(0.0, 0.0, 200.0, 160.0));
    assert_eq!(round.radii, [20.0; 4]);
    // Render-only projection drops hits/regions but keeps round clips.
    let render = scene.scaled_for_render(2.0);
    assert!(render.scrolls.is_empty() && render.hits.is_empty());
}

#[test]
fn rounded_clip_marks_children_and_leaves_plain_clip_alone() {
    let child = || El::text("t", 12.0, Color::rgb(1, 2, 3));
    let rounded = col()
        .size_px(100.0, 60.0)
        .radius_corners([12.0, 12.0, 0.0, 0.0])
        .fill(Color::rgb(9, 9, 9))
        .clip_rounded()
        .child(child().key("c").fill(Color::rgb(5, 5, 5)));
    let scene = build_scene(&rounded, 100.0, 60.0);
    let want = RoundedClip {
        rect: Rect::new(0.0, 0.0, 100.0, 60.0),
        radii: [12.0, 12.0, 0.0, 0.0],
    };
    // The clipping element's own paint is not clipped by itself.
    assert_eq!(scene.rects[0].clip_round, None);
    assert_eq!(scene.rects[1].clip_round, Some(want));
    assert_eq!(scene.texts[0].clip_round, Some(want));
    assert_eq!(scene.hits[0].clip_round, Some(want));

    let plain = col()
        .size_px(100.0, 60.0)
        .radius(12.0)
        .clip()
        .child(child().fill(Color::rgb(5, 5, 5)));
    let scene = build_scene(&plain, 100.0, 60.0);
    assert!(scene.rects.iter().all(|r| r.clip_round.is_none()));
    assert!(scene.texts.iter().all(|t| t.clip_round.is_none()));

    // No radius: nothing to round, the fast path stays.
    let square = col()
        .size_px(100.0, 60.0)
        .clip_rounded()
        .child(child().fill(Color::rgb(5, 5, 5)));
    let scene = build_scene(&square, 100.0, 60.0);
    assert!(scene.rects.iter().all(|r| r.clip_round.is_none()));
}

#[test]
fn nested_clips_keep_the_innermost_rounded_shape() {
    let leaf = El::text("t", 12.0, Color::rgb(1, 2, 3));
    let root = col()
        .size_px(100.0, 100.0)
        .radius(20.0)
        .clip_rounded()
        .child(
            col()
                .size_px(80.0, 80.0)
                .radius(8.0)
                .clip_rounded()
                .child(leaf),
        );
    let scene = build_scene(&root, 100.0, 100.0);
    assert_eq!(scene.texts[0].clip_round.unwrap().radii, [8.0; 4]);
    // A plain clip inside a rounded one keeps the rounded outline.
    let leaf = El::text("t", 12.0, Color::rgb(1, 2, 3));
    let root = col()
        .size_px(100.0, 100.0)
        .radius(20.0)
        .clip_rounded()
        .child(col().size_px(80.0, 80.0).clip().child(leaf));
    let scene = build_scene(&root, 100.0, 100.0);
    assert_eq!(scene.texts[0].clip_round.unwrap().radii, [20.0; 4]);
}

#[test]
fn rounded_clip_contains_and_row_extent() {
    let clip = RoundedClip {
        rect: Rect::new(0.0, 0.0, 100.0, 50.0),
        radii: [20.0, 0.0, 10.0, 0.0],
    };
    // Cut corner: top-left.
    assert!(!clip.contains(1.0, 1.0));
    assert!(clip.contains(20.0, 20.0));
    assert!(clip.contains(99.0, 1.0), "square top-right stays");
    assert!(!clip.contains(99.0, 49.0), "bottom-right r=10 cut");
    assert!(clip.contains(90.0, 40.0));
    assert!(!clip.contains(-1.0, 10.0));
    // Row extent: top row inset ~20 - sqrt(20² - 19.5²) on the left.
    let (l, r) = clip.row_extent(0.5).unwrap();
    assert!((l - (20.0 - (400.0_f32 - 19.5 * 19.5).sqrt())).abs() < 1e-3);
    assert_eq!(r, 100.0);
    let (l, r) = clip.row_extent(25.0).unwrap();
    assert_eq!((l, r), (0.0, 100.0));
    let (_, r) = clip.row_extent(49.5).unwrap();
    assert!(r < 100.0 - 6.0);
    assert!(clip.row_extent(-1.0).is_none());
    assert!(clip.row_extent(51.0).is_none());
}

#[test]
fn hits_in_a_clipped_corner_do_not_register() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            col()
                .size_px(100.0, 100.0)
                .radius(30.0)
                .clip_rounded()
                .child(
                    El::spacer()
                        .key("btn")
                        .size_px(100.0, 100.0)
                        .on_press(|s: &mut St| s.pressed += 1),
                ),
        )
    }
    let mut rt = runtime(view, 120.0, 120.0);
    assert_eq!(rt.hit_at(50.0, 50.0).unwrap().key.as_deref(), Some("btn"));
    assert!(rt.hit_at(2.0, 2.0).is_none(), "outside the rounded corner");
    rt.pointer_down(2.0, 2.0);
    rt.pointer_up(2.0, 2.0);
    assert_eq!(rt.state().pressed, 0);
    rt.pointer_down(50.0, 50.0);
    rt.pointer_up(50.0, 50.0);
    assert_eq!(rt.state().pressed, 1);
}
