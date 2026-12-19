//! A translucent window clears to transparent so translucent fills keep their alpha.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Size, build_scene};

use crate::headless::{Snapshot, render_headless, render_headless_translucent};

fn scene_root(alpha: u8) -> El {
    El::column()
        .size(Size::Fixed(40.0), Size::Fixed(30.0))
        .fill(Color::rgba(200, 100, 50, alpha))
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
fn a_translucent_fill_keeps_its_alpha_and_its_straight_colour() {
    let scene = build_scene(&scene_root(128), 40.0, 30.0);
    let Ok(snap) = render_headless_translucent(&scene, 40, 30, None) else {
        return; // no GPU adapter available
    };
    let [r, g, b, a] = px(&snap, 20, 15);
    assert!((126..=130).contains(&a), "alpha {a}");
    // Straight (not premultiplied) colour after the readback conversion.
    assert!((r as i32 - 200).abs() <= 3, "r {r}");
    assert!((g as i32 - 100).abs() <= 3, "g {g}");
    assert!((b as i32 - 50).abs() <= 3, "b {b}");
}

#[test]
fn the_default_snapshot_still_clears_to_opaque_black() {
    let scene = build_scene(&scene_root(128), 40.0, 30.0);
    let Ok(snap) = render_headless(&scene, 40, 30) else {
        return;
    };
    assert_eq!(px(&snap, 20, 15)[3], 255, "opaque window: no alpha");
}

#[test]
fn opaque_fills_are_identical_with_either_clear() {
    let scene = build_scene(&scene_root(255), 40.0, 30.0);
    let (Ok(plain), Ok(glass)) = (
        render_headless(&scene, 40, 30),
        render_headless_translucent(&scene, 40, 30, None),
    ) else {
        return;
    };
    assert_eq!(plain.pixels, glass.pixels);
}
