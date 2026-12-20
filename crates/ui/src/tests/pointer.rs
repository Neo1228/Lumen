#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::bool_assert_comparison,
    clippy::default_constructed_unit_structs,
    reason = "tests unwrap and compare booleans literally"
)]

use crate::el::El;
use crate::geometry::Size;
use crate::runtime::{Cx, Env, Runtime};

#[test]
fn nested_clip_hit_test_and_layers_respect_ancestors() {
    #[derive(Default)]
    struct St;
    fn view(_: &St, _: &mut Cx<St>) -> El {
        // 100x100 clipped box holding a 400-tall row; the row only hits inside the box.
        El::column()
            .size(Size::Fixed(200.0), Size::Fixed(200.0))
            .child(
                El::column()
                    .size(Size::Fixed(100.0), Size::Fixed(100.0))
                    .clip()
                    .child(
                        El::column()
                            .size(Size::Fixed(50.0), Size::Fixed(50.0))
                            .clip()
                            .child(
                                El::row()
                                    .size(Size::Fixed(300.0), Size::Fixed(300.0))
                                    .key("inner")
                                    .focusable(true),
                            ),
                    ),
            )
    }
    let mut rt = Runtime::new(St, view, (200.0, 200.0), Env::default());
    rt.frame(0.0);
    assert_eq!(
        rt.hit_at(10.0, 10.0).and_then(|h| h.key),
        Some("inner".into())
    );
    // Inside the 100x100 grandparent but outside the 50x50 parent: no hit.
    assert_eq!(rt.hit_at(75.0, 75.0).and_then(|h| h.key), None);
    assert_eq!(rt.hit_at(150.0, 10.0).and_then(|h| h.key), None);
}
