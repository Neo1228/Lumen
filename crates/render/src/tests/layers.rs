#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Size, build_scene};

use crate::headless::render_headless;

/// A higher layer's opaque fill covers the text, icons and fills of every lower layer,
/// not only those of the base layer.
#[test]
fn opaque_fill_on_a_higher_layer_occludes_lower_layer_text_and_icons() {
    const WHITE: Color = Color::rgb(255, 255, 255);
    const ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M0 0h16v16H0z"/></svg>"#;
    let under = El::row()
        .size(Size::Fixed(120.0), Size::Fixed(40.0))
        .absolute(0.0, 0.0)
        .layer(1)
        .child(El::icon(ICON, 16.0, WHITE))
        .child(El::text("Background", 20.0, WHITE));
    let over = El::column()
        .size(Size::Fixed(120.0), Size::Fixed(40.0))
        .absolute(0.0, 0.0)
        .layer(2)
        .fill(Color::rgb(255, 0, 0));
    let root = El::column()
        .size(Size::Fixed(120.0), Size::Fixed(40.0))
        .child(under)
        .child(over);
    let scene = build_scene(&root, 120.0, 40.0);
    let Ok(snap) = render_headless(&scene, 120, 40) else {
        return; // no GPU adapter available
    };
    let bled = snap
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| !(p[0] > 250 && p[1] < 5 && p[2] < 5))
        .count();
    assert_eq!(bled, 0, "pixels of the lower layer painted over the fill");
}
