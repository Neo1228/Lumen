use super::*;

#[test]
fn offset_shifts_content_and_clamps_to_overflow() {
    let mut rt = runtime(simple_view, 200.0, 100.0);
    let region = rt.scroll_region("code").unwrap().clone();
    assert_eq!(region.rect, Rect::new(10.0, 10.0, 100.0, 40.0));
    assert_eq!(region.content_width, 300.0);
    assert_eq!(region.max_offset_x, 200.0);
    assert_eq!(wide_x(&rt), 10.0);

    assert!(rt.set_scroll_x("code", 60.0));
    assert_eq!(rt.scroll_offset_x("code"), 60.0);
    // The wide child's hit rect is clipped to the viewport; its x is the
    // clip's left edge, but the text/rect origin moved by -60.
    assert_eq!(rt.scroll_region("code").unwrap().offset_x, 60.0);

    // Over-scroll and negative offsets clamp.
    assert!(rt.set_scroll_x("code", 9999.0));
    assert_eq!(rt.scroll_offset_x("code"), 200.0);
    assert!(rt.set_scroll_x("code", -50.0));
    assert_eq!(rt.scroll_offset_x("code"), 0.0);
    assert!(!rt.set_scroll_x("code", f32::NAN) || rt.scroll_offset_x("code") == 0.0);
}

#[test]
fn wheel_over_a_scroller_moves_it_and_follows_winit_sign() {
    let mut rt = runtime(simple_view, 200.0, 100.0);
    // Positive dx = content moves right = offset decreases (clamped at 0).
    assert!(
        !rt.scroll_wheel(30.0, 30.0, 25.0),
        "already at the left end"
    );
    // Negative dx = content moves left = offset increases.
    assert!(rt.scroll_wheel(30.0, 30.0, -25.0));
    assert_eq!(rt.scroll_offset_x("code"), 25.0);
    assert!(rt.scroll_wheel(30.0, 30.0, 10.0));
    assert_eq!(rt.scroll_offset_x("code"), 15.0);
    // Pointer outside the scroller: not consumed.
    assert!(!rt.scroll_wheel(150.0, 90.0, -25.0));
    assert_eq!(rt.scroll_offset_x("code"), 15.0);
    // Zero and NaN deltas are ignored.
    assert!(!rt.scroll_wheel(30.0, 30.0, 0.0));
    assert!(!rt.scroll_wheel(30.0, 30.0, f32::NAN));
    // Hits the right end exactly.
    assert!(rt.scroll_wheel(30.0, 30.0, -10_000.0));
    assert_eq!(rt.scroll_offset_x("code"), 200.0);
    assert!(!rt.scroll_wheel(30.0, 30.0, -10.0), "no more room");
}

#[test]
fn wheel_chains_from_inner_to_outer_scroller_at_the_limit() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            row()
                .key("outer")
                .scroll_x()
                .size_px(200.0, 80.0)
                .scroll_content_width(600.0)
                .child(
                    row()
                        .key("inner")
                        .scroll_x()
                        .size_px(150.0, 60.0)
                        .scroll_content_width(250.0)
                        .child(El::spacer().size_px(250.0, 20.0)),
                )
                .child(El::spacer().size_px(300.0, 20.0)),
        )
    }
    let mut rt = runtime(view, 300.0, 120.0);
    assert!(rt.scroll_wheel(20.0, 20.0, -60.0));
    assert_eq!(rt.scroll_offset_x("inner"), 60.0);
    assert_eq!(rt.scroll_offset_x("outer"), 0.0);
    // Inner has 100 px of range; push past it and the remainder goes outward
    // on the next gesture.
    assert!(rt.scroll_wheel(20.0, 20.0, -500.0));
    assert_eq!(rt.scroll_offset_x("inner"), 100.0);
    assert!(rt.scroll_wheel(20.0, 20.0, -50.0));
    assert_eq!(rt.scroll_offset_x("inner"), 100.0);
    assert_eq!(rt.scroll_offset_x("outer"), 50.0);
}

#[test]
fn overlay_layer_above_a_scroller_blocks_wheel() {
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
                    .size_px(100.0, 40.0)
                    .absolute(0.0, 0.0)
                    .layer(1)
                    .on_press(|_: &mut St| {}),
            )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    assert!(!rt.scroll_wheel(20.0, 20.0, -30.0));
    assert_eq!(rt.scroll_offset_x("code"), 0.0);
}

#[test]
fn keyboard_scrolls_the_focused_container() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            row()
                .key("code")
                .focusable(true)
                .scroll_x()
                .size_px(100.0, 40.0)
                .scroll_content_width(500.0),
        )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    assert!(!rt.scroll_focused(ScrollKey::Right), "nothing focused yet");
    assert!(rt.focus_next());
    rt.frame(0.0);
    assert!(rt.scroll_focused(ScrollKey::Right));
    assert_eq!(rt.scroll_offset_x("code"), 40.0);
    assert!(rt.scroll_focused(ScrollKey::PageRight));
    assert_eq!(rt.scroll_offset_x("code"), 40.0 + 87.5);
    assert!(rt.scroll_focused(ScrollKey::Left));
    assert_eq!(rt.scroll_offset_x("code"), 87.5);
    assert!(rt.scroll_focused(ScrollKey::End));
    assert_eq!(rt.scroll_offset_x("code"), 400.0);
    assert!(rt.scroll_focused(ScrollKey::Right), "consumed at the limit");
    assert_eq!(rt.scroll_offset_x("code"), 400.0);
    assert!(rt.scroll_focused(ScrollKey::Home));
    assert_eq!(rt.scroll_offset_x("code"), 0.0);
}
