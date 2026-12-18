#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Size, build_scene};

use crate::WindowShape;
use crate::headless::{Snapshot, render_headless, render_headless_shaped};

fn scene_root() -> El {
    El::column()
        .size(Size::Fixed(100.0), Size::Fixed(80.0))
        .fill(Color::rgb(200, 100, 50))
}

fn shaped(shape: Option<WindowShape>) -> Option<Snapshot> {
    let scene = build_scene(&scene_root(), 100.0, 80.0);
    render_headless_shaped(&scene, 100, 80, shape).ok()
}

fn px(s: &Snapshot, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * s.width + x) * 4) as usize;
    [
        s.pixels[i],
        s.pixels[i + 1],
        s.pixels[i + 2],
        s.pixels[i + 3],
    ]
}

#[test]
fn no_shape_is_byte_identical_to_plain_headless() {
    let scene = build_scene(&scene_root(), 100.0, 80.0);
    let (Ok(a), Some(b)) = (render_headless(&scene, 100, 80), shaped(None)) else {
        return; // no GPU adapter available
    };
    assert_eq!(a.pixels, b.pixels);
    assert_eq!(px(&a, 0, 0)[3], 255);
}

#[test]
fn rounded_shape_cuts_the_corners_to_transparent() {
    let shape = WindowShape {
        radius: 20.0,
        outline: None,
        outline_width: 0.0,
    };
    let Some(snap) = shaped(Some(shape)) else {
        return;
    };
    for (x, y) in [(0, 0), (99, 0), (0, 79), (99, 79), (2, 2)] {
        assert_eq!(
            px(&snap, x, y)[3],
            0,
            "corner ({x},{y}) {:?}",
            px(&snap, x, y)
        );
    }
    // Interior and straight edges stay opaque with the original colour.
    for (x, y) in [(50, 40), (50, 0), (0, 40), (99, 40), (50, 79), (20, 20)] {
        assert_eq!(px(&snap, x, y), [200, 100, 50, 255], "({x},{y})");
    }
    // The arc is anti-aliased and stored premultiplied: colour <= alpha-scaled.
    let partial = (0..20)
        .flat_map(|x| (0..20).map(move |y| (x, y)))
        .map(|(x, y)| px(&snap, x, y))
        .filter(|p| p[3] > 8 && p[3] < 247)
        .collect::<Vec<_>>();
    assert!(partial.len() >= 8, "{}", partial.len());
    for p in partial {
        let a = f32::from(p[3]) / 255.0;
        assert!((f32::from(p[0]) - 200.0 * a).abs() <= 3.0, "{p:?}");
    }
}

#[test]
fn outline_ring_is_drawn_inside_the_cut_edge() {
    let shape = WindowShape {
        radius: 20.0,
        outline: Some(Color::rgb(255, 255, 255)),
        outline_width: 1.0,
    };
    let Some(snap) = shaped(Some(shape)) else {
        return;
    };
    // 1 px ring on the straight edges, nothing outside the corner, fill inside.
    for (x, y) in [(50, 0), (0, 40), (99, 40), (50, 79)] {
        assert_eq!(px(&snap, x, y), [255, 255, 255, 255], "edge ({x},{y})");
    }
    assert_eq!(px(&snap, 50, 1), [200, 100, 50, 255]);
    assert_eq!(px(&snap, 1, 40), [200, 100, 50, 255]);
    assert_eq!(px(&snap, 0, 0)[3], 0);
    // On the arc the ring follows the curve: pixel (6,6) centre is 19.1 px
    // from the arc centre (20,20), inside the 19..20 ring.
    assert!(px(&snap, 6, 6)[0] > 225, "{:?}", px(&snap, 6, 6));
    assert_eq!(px(&snap, 9, 9), [200, 100, 50, 255]);
}

#[test]
fn degenerate_radius_means_no_shape() {
    let shape = WindowShape {
        radius: f32::NAN,
        outline: None,
        outline_width: 0.0,
    };
    let Some(snap) = shaped(Some(shape)) else {
        return;
    };
    assert_eq!(px(&snap, 0, 0), [200, 100, 50, 255]);
}
