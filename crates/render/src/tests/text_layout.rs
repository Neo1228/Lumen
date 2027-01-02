//! Ellipsis, wrapping, bidi shaping and fractional-scale crispness, rendered
//! for real. Skipped (like the other GPU tests) when no adapter is present.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Scene, Size, build_scene};

use crate::headless::{Snapshot, render_headless};

const WHITE: Color = Color::rgb(255, 255, 255);

fn render(scene: &Scene, w: u32, h: u32) -> Option<Snapshot> {
    render_headless(scene, w, h).ok()
}

fn lit(snap: &Snapshot, x: u32, y: u32) -> bool {
    snap.pixels[((y * snap.width + x) * 4) as usize] > 100
}

/// Bounding box `(x0, y0, x1, y1)` (exclusive end) of the lit pixels.
fn ink(snap: &Snapshot) -> Option<(u32, u32, u32, u32)> {
    let mut bounds: Option<(u32, u32, u32, u32)> = None;
    for y in 0..snap.height {
        for x in 0..snap.width {
            if lit(snap, x, y) {
                let b = bounds.get_or_insert((x, y, x + 1, y + 1));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
            }
        }
    }
    bounds
}

fn boxed(text: El, width: f32, height: f32) -> Scene {
    let root = El::column()
        .size(Size::Fixed(300.0), Size::Fixed(height))
        .fill(Color::rgb(0, 0, 0))
        .child(text.width(Size::Fixed(width)));
    build_scene(&root, 300.0, height)
}

const LONG: &str = "The quick brown fox jumps over the lazy dog and keeps running";

#[test]
fn a_single_line_ellipsis_stays_inside_its_box() {
    let plain = boxed(El::text(LONG, 14.0, WHITE), 100.0, 40.0);
    let cut = boxed(El::text(LONG, 14.0, WHITE).ellipsis(), 100.0, 40.0);
    let (Some(plain), Some(cut)) = (render(&plain, 300, 40), render(&cut, 300, 40)) else {
        return;
    };
    let plain_right = ink(&plain).unwrap().2;
    let cut_right = ink(&cut).unwrap().2;
    // Plain text runs past its box (the renderer only clips 24 px beyond it).
    assert!(
        plain_right > 110,
        "the unbounded line runs on ({plain_right})"
    );
    assert!(
        cut_right <= 101,
        "the ellipsised line ends at the box edge ({cut_right})"
    );
    assert!(cut_right > 80, "and still fills most of it ({cut_right})");
}

#[test]
fn wrapped_text_uses_lines_and_max_lines_cuts_with_an_ellipsis() {
    let scene_for = |text: El, lines: f32| {
        boxed(
            text,
            110.0,
            lumen_ui::scale::line_height(14.0) * lines + 8.0,
        )
    };
    let free = scene_for(El::text(LONG, 14.0, WHITE).wrap(), 6.0);
    let capped = scene_for(El::text(LONG, 14.0, WHITE).max_lines(2), 6.0);
    // The layout decides the height: a wrapped text takes as many lines as it needs.
    let free_height = free.texts[0].rect.h;
    let capped_height = capped.texts[0].rect.h;
    let line = lumen_ui::scale::line_height(14.0);
    assert!(free_height >= 3.0 * line, "{free_height}");
    assert_eq!(capped_height, 2.0 * line);
    let (Some(free_img), Some(capped_img)) = (render(&free, 300, 120), render(&capped, 300, 120))
    else {
        return;
    };
    let (_, _, free_right, free_bottom) = ink(&free_img).unwrap();
    let (_, _, capped_right, capped_bottom) = ink(&capped_img).unwrap();
    assert!(free_right <= 112, "wrapped inside the box ({free_right})");
    assert!(capped_right <= 112, "{capped_right}");
    assert!(
        free_bottom as f32 > capped_bottom as f32 + line * 0.5,
        "free {free_bottom} capped {capped_bottom}"
    );
    assert!(
        capped_bottom as f32 <= 2.0 * line + 2.0,
        "two lines only ({capped_bottom})"
    );
}
