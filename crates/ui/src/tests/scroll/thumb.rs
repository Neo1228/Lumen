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
