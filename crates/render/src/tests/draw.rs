#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{El, Rect, Size, build_scene};

use crate::headless::{Snapshot, render_headless};
use crate::instances::{INSTANCE_FLOATS, push_rect, resolve_corner_radii};
use lumen_ui::{Color, RectPrimitive};

#[test]
fn invalid_or_clipped_rects_are_skipped_before_upload() {
    let base = RectPrimitive::new(Rect::new(0.0, 0.0, 10.0, 10.0), Color::rgb(1, 2, 3))
        .with_clip(Rect::new(20.0, 20.0, 5.0, 5.0));
    let mut out = Vec::new();
    push_rect(&mut out, &base, false);
    assert!(out.is_empty());
    let mut nan = base.clone();
    nan.rect.x = f32::NAN;
    push_rect(&mut out, &nan, false);
    assert!(out.is_empty());
    let mut zero = base.clone();
    zero.clip = None;
    zero.rect.w = 0.0;
    push_rect(&mut out, &zero, false);
    assert!(out.is_empty());
    let mut visible = base.clone();
    visible.clip = Some(Rect::new(5.0, 5.0, 10.0, 10.0));
    push_rect(&mut out, &visible, false);
    assert_eq!(out.len(), INSTANCE_FLOATS);
}

#[test]
fn corner_radii_clamp_and_sanitize() {
    // Uniform radii keep the historic min(r, half the short side) clamp.
    assert_eq!(resolve_corner_radii([8.0; 4], 100.0, 40.0), [8.0; 4]);
    assert_eq!(resolve_corner_radii([999.0; 4], 100.0, 40.0), [20.0; 4]);
    assert_eq!(resolve_corner_radii([0.0; 4], 100.0, 40.0), [0.0; 4]);
    // Invalid entries become zero.
    assert_eq!(
        resolve_corner_radii([f32::NAN, -4.0, f32::INFINITY, 6.0], 100.0, 100.0),
        [0.0, 0.0, 0.0, 6.0]
    );
    assert_eq!(resolve_corner_radii([-1.0; 4], 10.0, 10.0), [0.0; 4]);
    // Mixed radii that fit are untouched.
    assert_eq!(
        resolve_corner_radii([10.0, 0.0, 5.0, 0.0], 100.0, 40.0),
        [10.0, 0.0, 5.0, 0.0]
    );
    // CSS rule: top edge needs 60 + 60 > 80, so everything scales by 80/120.
    let scaled = resolve_corner_radii([60.0, 60.0, 30.0, 0.0], 80.0, 200.0);
    let factor = 80.0 / 120.0;
    assert_eq!(scaled, [60.0 * factor, 60.0 * factor, 30.0 * factor, 0.0]);
    // A single large corner may use a whole side (CSS), not just half.
    assert_eq!(
        resolve_corner_radii([100.0, 0.0, 0.0, 0.0], 40.0, 60.0),
        [40.0, 0.0, 0.0, 0.0]
    );
}

fn headless_pixels(root: &El, width: u32, height: u32) -> Option<Snapshot> {
    let scene = build_scene(root, width as f32, height as f32);
    render_headless(&scene, width, height).ok()
}

fn pixel(snapshot: &Snapshot, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * snapshot.width + x) * 4) as usize;
    [
        snapshot.pixels[i],
        snapshot.pixels[i + 1],
        snapshot.pixels[i + 2],
        snapshot.pixels[i + 3],
    ]
}

#[test]
fn per_corner_radii_shape_the_rect() {
    let root = El::row()
        .size(Size::Fixed(100.0), Size::Fixed(80.0))
        .fill(Color::rgb(255, 255, 255))
        .radius_corners([30.0, 0.0, 12.0, 0.0]);
    let Some(snap) = headless_pixels(&root, 100, 80) else {
        return; // no GPU adapter available
    };
    let white = |p: [u8; 4]| p[0] > 240 && p[1] > 240 && p[2] > 240;
    let black = |p: [u8; 4]| p[0] < 16 && p[1] < 16 && p[2] < 16;
    // Top-left r=30: corner pixel cut away, point inside the arc kept.
    assert!(black(pixel(&snap, 0, 0)), "{:?}", pixel(&snap, 0, 0));
    assert!(black(pixel(&snap, 3, 3)));
    assert!(white(pixel(&snap, 9, 9)));
    // Top-right and bottom-left have zero radius: corner pixels filled.
    assert!(white(pixel(&snap, 99, 0)));
    assert!(white(pixel(&snap, 0, 79)));
    // Bottom-right r=12: corner cut, interior kept.
    assert!(black(pixel(&snap, 99, 79)));
    assert!(white(pixel(&snap, 93, 73)));
    // Edge midpoints are untouched.
    assert!(white(pixel(&snap, 50, 0)));
    assert!(white(pixel(&snap, 0, 40)));
}

#[test]
fn a_rounded_border_is_never_darker_in_its_corners_than_on_its_edges() {
    let border = Color::rgb(229, 229, 229);
    let root = El::row()
        .size(Size::Fixed(60.0), Size::Fixed(40.0))
        .fill(Color::rgb(255, 255, 255))
        .child(
            El::row()
                .size(Size::Fixed(60.0), Size::Fixed(40.0))
                .border(border, 2.0)
                .radius(12.0),
        );
    let Some(snap) = headless_pixels(&root, 60, 40) else {
        return; // no GPU adapter available
    };
    let darkest = (0..40)
        .flat_map(|y| (0..60).map(move |x| (x, y)))
        .map(|(x, y)| pixel(&snap, x, y)[0])
        .min()
        .unwrap();
    assert!(darkest >= border.r - 1, "darkest pixel {darkest}");
}
