use super::*;

fn last_overlay_radii(rt: &Runtime<St>) -> Option<[f32; 4]> {
    rt.scene().rects.last().map(|r| r.corner_radii())
}

#[test]
fn hover_overlay_follows_the_element_radii() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        col()
            .child(
                El::spacer()
                    .key("round")
                    .size_px(80.0, 30.0)
                    .radius_corners([4.0, 9.0, 0.0, 12.0])
                    .on_press(|_: &mut St| {}),
            )
            .child(
                El::spacer()
                    .key("square")
                    .size_px(80.0, 30.0)
                    .on_press(|_: &mut St| {}),
            )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    rt.pointer_move(10.0, 10.0);
    rt.frame(0.0);
    assert_eq!(last_overlay_radii(&rt), Some([4.0, 9.0, 0.0, 12.0]));
    assert_eq!(
        rt.scene().rects.last().unwrap().rect,
        Rect::new(0.0, 0.0, 80.0, 30.0)
    );
    rt.pointer_move(10.0, 40.0);
    rt.frame(0.0);
    assert_eq!(last_overlay_radii(&rt), Some([0.0; 4]));
}

#[test]
fn hover_overlay_uses_the_unclipped_shape_inside_a_clip() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        outer(
            col().size_px(100.0, 20.0).clip().child(
                El::spacer()
                    .key("tall")
                    .size_px(100.0, 60.0)
                    .radius(10.0)
                    .on_press(|_: &mut St| {}),
            ),
        )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    rt.pointer_move(10.0, 10.0);
    rt.frame(0.0);
    let overlay = rt.scene().rects.last().unwrap();
    // Painted at the element's full rect so the clipped bottom is square-cut
    // by the clip, not rounded at the clip line.
    assert_eq!(overlay.rect, Rect::new(0.0, 0.0, 100.0, 60.0));
    assert_eq!(overlay.clip, Some(Rect::new(0.0, 0.0, 100.0, 20.0)));
    assert_eq!(overlay.corner_radii(), [10.0; 4]);
}

#[test]
fn focus_ring_follows_the_element_radii() {
    fn view(_: &St, _: &mut Cx<St>) -> El {
        col().child(
            El::spacer()
                .key("field")
                .size_px(80.0, 30.0)
                .radius(7.0)
                .focusable(true),
        )
    }
    let mut rt = runtime(view, 200.0, 100.0);
    assert!(rt.focus_next());
    rt.frame(0.0);
    let ring = rt.scene().rects.last().unwrap();
    assert!(ring.border_width > 0.0);
    assert_eq!(ring.corner_radii(), [7.0; 4]);
}

#[test]
fn hit_targets_carry_their_own_radii_and_shape() {
    let root = col().child(
        El::spacer()
            .key("a")
            .size_px(40.0, 20.0)
            .radius_top(5.0)
            .on_press(|_: &mut St| {}),
    );
    let scene = build_scene(&root, 100.0, 100.0);
    let hit = &scene.hits[0];
    assert_eq!(hit.radii, [5.0, 5.0, 0.0, 0.0]);
    assert_eq!(hit.shape, Rect::new(0.0, 0.0, 40.0, 20.0));
    let scaled = scene.scaled(2.0);
    assert_eq!(scaled.hits[0].radii, [10.0, 10.0, 0.0, 0.0]);
    assert_eq!(scaled.hits[0].shape, Rect::new(0.0, 0.0, 80.0, 40.0));
}
