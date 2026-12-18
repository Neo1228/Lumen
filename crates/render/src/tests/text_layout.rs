//! Ellipsis, wrapping, bidi shaping and fractional-scale crispness, rendered
//! for real. Skipped (like the other GPU tests) when no adapter is present.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Rect, Scene, Size, TextPrimitive, build_scene};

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
    let scene_for =
        |text: El, lines: f32| boxed(text, 110.0, (14.0_f32 * 1.35).ceil() * lines + 8.0);
    let free = scene_for(El::text(LONG, 14.0, WHITE).wrap(), 6.0);
    let capped = scene_for(El::text(LONG, 14.0, WHITE).max_lines(2), 6.0);
    // The layout decides the height: a wrapped text takes as many lines as it needs.
    let free_height = free.texts[0].rect.h;
    let capped_height = capped.texts[0].rect.h;
    let line = (14.0_f32 * 1.35).ceil();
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

#[test]
fn hebrew_is_shaped_right_to_left() {
    // "אבג" is shown with alef on the right. Forcing left-to-right (LRO) puts
    // alef on the left; that image equals the natural rendering of "גבא".
    let draw = |text: &str| {
        let mut scene = Scene::default();
        scene.rects.push(lumen_ui::RectPrimitive::new(
            Rect::new(0.0, 0.0, 200.0, 40.0),
            Color::rgb(0, 0, 0),
        ));
        scene.texts.push(TextPrimitive::new(
            Rect::new(4.0, 4.0, 190.0, 24.0),
            text,
            20.0,
            WHITE,
        ));
        render(&scene, 200, 40)
    };
    let (Some(natural), Some(forced), Some(mirrored)) =
        (draw("אבג"), draw("\u{202D}אבג"), draw("גבא"))
    else {
        return;
    };
    if ink(&natural).is_none() {
        return; // no Hebrew face on this machine
    }
    assert_ne!(
        natural.pixels, forced.pixels,
        "bidi reordering changed the picture"
    );
    let diff: u64 = forced
        .pixels
        .iter()
        .zip(&mirrored.pixels)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let ink_total: u64 = forced.pixels.iter().map(|v| u64::from(*v)).sum();
    assert!(
        diff * 20 < ink_total,
        "LRO alef-bet-gimel looks like natural gimel-bet-alef ({diff} vs {ink_total})"
    );
}

#[test]
fn arabic_shapes_into_joined_forms() {
    // Joined shaping makes "بيت" narrower than the three isolated letters.
    let joined = crate::measure_text("بيت", 20.0, false, false);
    let isolated = ["ب", "ي", "ت"]
        .iter()
        .map(|c| crate::measure_text(c, 20.0, false, false))
        .sum::<f32>();
    assert!(joined > 0.0 && joined < isolated, "{joined} vs {isolated}");
}

#[test]
fn one_pixel_borders_are_crisp_at_fractional_scales() {
    let mut scene = Scene::default();
    scene.rects.push(lumen_ui::RectPrimitive::new(
        Rect::new(0.0, 0.0, 80.0, 60.0),
        Color::rgb(0, 0, 0),
    ));
    scene.rects.push(
        lumen_ui::RectPrimitive::new(Rect::new(10.3, 10.6, 40.0, 30.0), Color::rgb(0, 0, 0))
            .with_border(1.0, WHITE),
    );
    for (factor, border_px) in [(1.25_f32, 1_u32), (1.5, 2), (1.75, 2)] {
        let scaled = scene.scaled_for_render(factor);
        let (w, h) = (
            (80.0 * factor).round() as u32,
            (60.0 * factor).round() as u32,
        );
        let Some(snap) = render(&scaled, w, h) else {
            return;
        };
        let row = (10.6 * factor + 15.0 * factor).round() as u32;
        // Along one row through the middle: only fully white or fully black pixels.
        let values: Vec<u8> = (0..w)
            .map(|x| snap.pixels[((row * w + x) * 4) as usize])
            .collect();
        assert!(
            values.iter().all(|v| *v == 0 || *v == 255),
            "{factor}x has blended edge pixels: {values:?}"
        );
        // The left border is exactly `border_px` wide.
        let first = values.iter().position(|v| *v == 255).unwrap();
        let run = values[first..].iter().take_while(|v| **v == 255).count() as u32;
        assert_eq!(run, border_px, "{factor}x border width");
    }
}
