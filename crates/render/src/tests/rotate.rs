//! Icon rotation: the turned quad's geometry, its clip, and the pixels it paints.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::headless::render_headless;
use crate::renderer::icons::rotated_corners;
use lumen_ui::{Color, IconPrimitive, Rect, Scene};
use std::f32::consts::{FRAC_PI_2, PI};

/// The left half of the 24 box filled; marked so that the paint leaves it off centre.
const LEFT_HALF: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" data-optical=""><rect x="0" y="0" width="12" height="24" fill="currentColor"/></svg>"#;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn a_quarter_turn_moves_the_top_left_corner_to_the_top_right() {
    let rect = Rect::new(10.0, 20.0, 8.0, 8.0);
    let corners = rotated_corners(rect, [0.0, 0.0, 1.0, 1.0], FRAC_PI_2);
    // Corner order: tl, tr, bl, bl, tr, br. Clockwise on screen: tl -> tr position.
    let (x, y, u, v) = corners[0];
    assert!(near(x, 18.0) && near(y, 20.0), "{x} {y}");
    assert!(near(u, 0.0) && near(v, 0.0), "uv follows the corner");
    let (x, y, ..) = corners[1];
    assert!(near(x, 18.0) && near(y, 28.0), "{x} {y}");
}

fn render(rotation: f32) -> Option<crate::headless::Snapshot> {
    let icon = IconPrimitive::new(
        Rect::new(8.0, 8.0, 24.0, 24.0),
        LEFT_HALF,
        Color::rgb(255, 255, 255),
    )
    .with_rotation(rotation);
    let scene = Scene::default().with_icons(vec![icon]);
    render_headless(&scene, 40, 40).ok()
}

fn lit(snap: &crate::headless::Snapshot, x: u32, y: u32) -> bool {
    let i = ((y * snap.width + x) * 4) as usize;
    snap.pixels[i] > 200 && snap.pixels[i + 1] > 200 && snap.pixels[i + 2] > 200
}

#[test]
fn the_rotated_icon_paints_its_filled_half_where_the_angle_puts_it() {
    let Some(upright) = render(0.0) else {
        eprintln!("skipped: no GPU adapter");
        return;
    };
    assert!(lit(&upright, 12, 20) && !lit(&upright, 28, 20), "left half");
    // A quarter turn clockwise: the left half becomes the top half.
    let quarter = render(FRAC_PI_2).unwrap();
    assert!(lit(&quarter, 20, 12) && !lit(&quarter, 20, 28), "top half");
    // A half turn: the right half.
    let half = render(PI).unwrap();
    assert!(lit(&half, 28, 20) && !lit(&half, 12, 20), "right half");
    // Three quarters: the bottom half.
    let three = render(PI * 1.5).unwrap();
    assert!(lit(&three, 20, 28) && !lit(&three, 20, 12), "bottom half");
}
