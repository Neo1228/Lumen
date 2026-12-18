#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Size, build_scene};

use crate::headless::{Snapshot, render_headless};

fn render(italic: bool) -> Option<Snapshot> {
    let mut text = El::text("l", 80.0, Color::rgb(255, 255, 255)).width(Size::Fixed(60.0));
    if italic {
        text = text.italic();
    }
    let root = El::column()
        .size(Size::Fixed(80.0), Size::Fixed(120.0))
        .fill(Color::rgb(0, 0, 0))
        .child(text);
    render_headless(&build_scene(&root, 80.0, 120.0), 80, 120).ok()
}

/// Mean x of lit pixels in the top and bottom quarter of the glyph rows.
fn lean(snap: &Snapshot) -> Option<f32> {
    let mean = |rows: std::ops::Range<u32>| {
        let (mut sum, mut n) = (0.0_f32, 0.0_f32);
        for y in rows {
            for x in 0..snap.width {
                let v = snap.pixels[((y * snap.width + x) * 4) as usize];
                if v > 128 {
                    sum += x as f32;
                    n += 1.0;
                }
            }
        }
        (n > 0.0).then(|| sum / n)
    };
    let lit_rows: Vec<u32> = (0..snap.height)
        .filter(|&y| {
            (0..snap.width).any(|x| snap.pixels[((y * snap.width + x) * 4) as usize] > 128)
        })
        .collect();
    let (first, last) = (*lit_rows.first()?, *lit_rows.last()?);
    let q = (last - first) / 4;
    Some(mean(first..first + q)? - mean(last - q..last + 1)?)
}

/// The synthetic italic leans right by tan(14deg) per unit height (top
/// further right than bottom) relative to the upright glyph.
#[test]
fn italic_text_leans_and_upright_does_not() {
    let (Some(upright), Some(slanted)) = (render(false), render(true)) else {
        return; // no GPU adapter available
    };
    let up = lean(&upright).unwrap();
    let it = lean(&slanted).unwrap();
    // 80 px glyph, height ~57 px: tan(14deg) * ~43 px between quarter centres.
    assert!(it - up > 6.0, "upright lean {up}, italic lean {it}");
    assert!(it - up < 20.0, "slant is a skew, not a rotation: {up} {it}");
}

#[test]
fn italic_does_not_change_the_text_key_shape_collision() {
    use crate::text::text_key;
    let base = build_scene(
        &El::column().child(El::text("hi", 14.0, Color::rgb(1, 2, 3))),
        100.0,
        50.0,
    );
    let slanted = build_scene(
        &El::column().child(El::text("hi", 14.0, Color::rgb(1, 2, 3)).italic()),
        100.0,
        50.0,
    );
    assert!(!base.texts[0].italic && slanted.texts[0].italic);
    assert_ne!(text_key(&base.texts[0]), text_key(&slanted.texts[0]));
}
