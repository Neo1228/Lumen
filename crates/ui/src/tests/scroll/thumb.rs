use super::*;

#[test]
fn thumb_geometry_matches_chromium_sleek_scrollbar() {
    let mut rt = runtime(simple_view, 200.0, 100.0);
    let region = rt.scroll_region("code").unwrap().clone();
    // Track: the bottom 12 px strip of the 100x40 box.
    assert_eq!(region.track, Some(Rect::new(10.0, 38.0, 100.0, 12.0)));
    // Visible port loses the strip.
    assert_eq!(region.port, Rect::new(10.0, 10.0, 100.0, 28.0));
    // Thumb: 100/300 of the track = 33.3 long, inset 3 on every side.
    let (len, start) = thumb_span(100.0, 100.0, 300.0, 0.0, 28.0);
    assert!((len - 100.0 / 3.0).abs() < 1e-3 && start == 0.0);
    let thumb = region.thumb.unwrap();
    assert!((thumb.x - 13.0).abs() < 1e-3);
    assert!((thumb.w - (len - 6.0)).abs() < 1e-3);
    assert_eq!((thumb.y, thumb.h), (41.0, 6.0));
    // Scrolled to the end the thumb touches the far inset.
    rt.set_scroll_x("code", 200.0);
    let thumb = rt.scroll_region("code").unwrap().thumb.unwrap();
    assert!((thumb.x + thumb.w - (10.0 + 100.0 - 3.0)).abs() < 1e-3);
    // Min length: a huge document keeps a 28 px grabbable thumb.
    assert_eq!(thumb_span(100.0, 100.0, 100_000.0, 0.0, 28.0).0, 28.0);
    // Degenerate input never panics.
    assert_eq!(thumb_span(0.0, 100.0, 300.0, 0.0, 28.0), (0.0, 0.0));
    assert_eq!(thumb_span(100.0, 100.0, 0.0, 0.0, 28.0), (0.0, 0.0));
}

#[test]
fn overlay_scrollbar_keeps_the_full_height_for_content() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            row()
                .key("code")
                .scroll_x()
                .scrollbar(ScrollbarStyle {
                    overlay: true,
                    ..ScrollbarStyle::default()
                })
                .size_px(100.0, 40.0)
                .scroll_content_width(300.0),
        )
    }
    let rt = runtime(view, 200.0, 100.0);
    let region = rt.scroll_region("code").unwrap();
    assert_eq!(region.port.h, 40.0);
    assert!(region.thumb.is_some());
}

#[test]
fn thumb_is_painted_with_rest_hover_and_active_colours() {
    let mut rt = runtime(simple_view, 200.0, 100.0);
    let theme = rt.theme();
    let thumb_fill = |rt: &Runtime<St>| {
        let thumb = rt.scroll_region("code").unwrap().thumb.unwrap();
        rt.scene()
            .rects
            .iter()
            .rev()
            .find(|r| r.rect == thumb)
            .map(|r| r.fill)
    };
    assert_eq!(thumb_fill(&rt), Some(theme.muted.alpha(71)));
    let thumb = rt.scroll_region("code").unwrap().thumb.unwrap();
    let (cx, cy) = thumb_center(thumb);
    assert!(rt.pointer_move(cx, cy));
    rt.frame(0.0);
    assert_eq!(thumb_fill(&rt), Some(theme.muted.alpha(122)));
    // Dragging shows the active colour even after the pointer leaves.
    assert!(rt.scrollbar_pointer_down(cx, cy));
    rt.frame(0.0);
    assert_eq!(thumb_fill(&rt), Some(theme.text.alpha(92)));
    assert!(rt.scrollbar_pointer_up());
    rt.frame(0.0);
    assert_eq!(thumb_fill(&rt), Some(theme.muted.alpha(122)));
    rt.clear_hover();
    rt.frame(0.0);
    assert_eq!(thumb_fill(&rt), Some(theme.muted.alpha(71)));
}

fn thumb_center(thumb: Rect) -> (f32, f32) {
    thumb.center()
}

#[test]
fn thumb_drag_maps_pointer_travel_to_content_offset() {
    let mut rt = runtime(simple_view, 200.0, 100.0);
    let thumb = rt.scroll_region("code").unwrap().thumb.unwrap();
    let (cx, cy) = thumb_center(thumb);
    assert!(rt.scrollbar_pointer_down(cx, cy));
    assert!(rt.scrollbar_dragging());
    // Track 100, outer thumb 33.33: 66.67 px of travel = 200 px of offset.
    assert!(rt.scrollbar_pointer_move(cx + 33.333_332));
    assert!((rt.scroll_offset_x("code") - 100.0).abs() < 0.01);
    // Beyond the end clamps; far left clamps to 0.
    assert!(rt.scrollbar_pointer_move(cx + 500.0));
    assert_eq!(rt.scroll_offset_x("code"), 200.0);
    assert!(rt.scrollbar_pointer_move(cx - 500.0));
    assert_eq!(rt.scroll_offset_x("code"), 0.0);
    assert!(rt.scrollbar_pointer_up());
    assert!(!rt.scrollbar_dragging());
    assert!(!rt.scrollbar_pointer_move(cx));
    assert!(!rt.scrollbar_pointer_up());
}

#[test]
fn track_click_pages_toward_the_pointer_without_dragging() {
    let mut rt = runtime(simple_view, 200.0, 100.0);
    // Track right of the thumb.
    assert!(rt.scrollbar_pointer_down(100.0, 44.0));
    assert!(!rt.scrollbar_dragging());
    assert_eq!(rt.scroll_offset_x("code"), 87.5);
    // Track left of the (now moved) thumb pages back.
    assert!(rt.scrollbar_pointer_down(11.0, 44.0));
    assert_eq!(rt.scroll_offset_x("code"), 0.0);
    // Clicks on the content are not scrollbar clicks.
    assert!(!rt.scrollbar_pointer_down(50.0, 20.0));
}

#[test]
fn scrollbar_press_is_blocked_by_a_higher_layer() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        col()
            .w_full()
            .h_full()
            .child(
                row()
                    .key("code")
                    .scroll_x()
                    .size_px(100.0, 40.0)
                    .scroll_content_width(300.0),
            )
            .child(
                El::spacer()
                    .key("modal")
                    .size_px(200.0, 100.0)
                    .absolute(0.0, 0.0)
                    .layer(1)
                    .on_press(|_: &mut St| {}),
            )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    assert!(!rt.scrollbar_pointer_down(50.0, 34.0));
}
