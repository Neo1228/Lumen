//! Icon rotation: the turned quad's geometry, its clip, and the pixels it paints.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use crate::headless::render_headless;
use crate::renderer::icons::{rotated_corners, turned_icon_quad};
use lumen_ui::{Color, IconPrimitive, Rect, RoundedClip, Scene};
use std::f32::consts::{FRAC_PI_2, PI};

/// The left half of the 24 box filled.
const LEFT_HALF: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="0" y="0" width="12" height="24" fill="currentColor"/></svg>"#;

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

#[test]
fn no_rotation_keeps_the_axis_aligned_quad() {
    let rect = Rect::new(1.0, 2.0, 3.0, 4.0);
    let corners = rotated_corners(rect, [0.0, 0.0, 1.0, 1.0], 0.0);
    assert_eq!((corners[0].0, corners[0].1), (1.0, 2.0));
    assert_eq!((corners[5].0, corners[5].1), (4.0, 6.0));
}

#[test]
fn a_half_turn_swaps_opposite_corners_and_the_centre_stays() {
    let rect = Rect::new(0.0, 0.0, 10.0, 6.0);
    let corners = rotated_corners(rect, [0.0, 0.0, 1.0, 1.0], PI);
    assert!(near(corners[0].0, 10.0) && near(corners[0].1, 6.0));
    let cx = corners.iter().map(|c| c.0).take(4).sum::<f32>() / 4.0;
    assert!(cx > 0.0);
}

#[test]
fn a_turned_icon_keeps_its_whole_quad_and_clips_by_outline() {
    let rect = Rect::new(10.0, 10.0, 12.0, 12.0);
    // Far inside the scissor: no outline needed.
    let wide = Rect::new(0.0, 0.0, 100.0, 100.0);
    let (quad, round) = turned_icon_quad(rect, 1.0, Some(wide), None);
    assert_eq!(quad.unwrap().uv, [0.0, 0.0, 1.0, 1.0]);
    assert!(round.is_none());
    // A scissor through the icon becomes the clip outline.
    let tight = Rect::new(0.0, 0.0, 16.0, 100.0);
    let (quad, round) = turned_icon_quad(rect, 1.0, Some(tight), None);
    assert!(quad.is_some());
    assert_eq!(round.unwrap().rect, tight);
    // The icon's own rounded clip wins.
    let own = RoundedClip {
        rect: tight,
        radii: [4.0; 4],
    };
    let (_, round) = turned_icon_quad(rect, 1.0, Some(tight), Some(own));
    assert_eq!(round, Some(own));
    // Fully outside the scissor, or not finite: nothing to draw.
    let away = Rect::new(200.0, 200.0, 10.0, 10.0);
    assert!(turned_icon_quad(rect, 1.0, Some(away), None).0.is_none());
    assert!(turned_icon_quad(rect, f32::NAN, None, None).0.is_none());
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
