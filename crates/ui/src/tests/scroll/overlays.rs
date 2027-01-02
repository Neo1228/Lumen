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
                    .control()
                    .on_press(|_: &mut St| {}),
            )
            .child(
                El::spacer()
                    .key("square")
                    .size_px(80.0, 30.0)
                    .control()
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
