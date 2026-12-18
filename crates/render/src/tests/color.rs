#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Size, build_scene};

use crate::headless::{Snapshot, render_headless};

fn render(root: &El, width: u32, height: u32) -> Option<Snapshot> {
    let scene = build_scene(root, width as f32, height as f32);
    render_headless(&scene, width, height).ok()
}

/// Largest value per channel over the image: a fully covered glyph pixel.
fn peak(snap: &Snapshot) -> [u8; 3] {
    let mut out = [0u8; 3];
    for px in snap.pixels.as_chunks::<4>().0.iter() {
        for c in 0..3 {
            out[c] = out[c].max(px[c]);
        }
    }
    out
}

fn glyph_peak(fg: Color, bg: Color) -> Option<[u8; 3]> {
    let root = El::column()
        .size(Size::Fixed(120.0), Size::Fixed(120.0))
        .fill(bg)
        .child(El::text("W", 96.0, fg).bold());
    render(&root, 120, 120).map(|snap| peak(&snap))
}

/// Text colours are sRGB bytes written to a non-sRGB (byte-faithful) target:
/// fully covered glyph pixels must come out as the requested bytes, not
/// gamma-darkened ones.
#[test]
fn fully_covered_glyph_pixels_keep_the_requested_colour() {
    let black = Color::rgb(0, 0, 0);
    let mut wrong = Vec::new();
    for fg in [
        Color::rgb(146, 146, 146),
        Color::rgb(240, 240, 240),
        Color::rgb(172, 172, 172),
        Color::rgb(255, 255, 255),
        Color::rgb(220, 90, 40),
    ] {
        let Some(got) = glyph_peak(fg, black) else {
            return; // no GPU adapter available
        };
        if got
            .into_iter()
            .zip([fg.r, fg.g, fg.b])
            .any(|(g, want)| g.abs_diff(want) > 2)
        {
            wrong.push(((fg.r, fg.g, fg.b), got));
        }
    }
    assert!(wrong.is_empty(), "requested vs rendered: {wrong:?}");
}

/// Anti-aliased edges blend coverage over the background in the same space as
/// the fill: mid coverage over black lands between 0 and the colour, never
/// brighter than the colour, and white-on-black edges are not skewed toward
/// either extreme.
#[test]
fn glyph_edges_blend_between_background_and_colour() {
    let fg = Color::rgb(200, 200, 200);
    let root = El::column()
        .size(Size::Fixed(120.0), Size::Fixed(120.0))
        .fill(Color::rgb(0, 0, 0))
        .child(El::text("W", 96.0, fg).bold());
    let Some(snap) = render(&root, 120, 120) else {
        return;
    };
    let mut partial = 0;
    for px in snap.pixels.as_chunks::<4>().0.iter() {
        assert!(px[0] <= 202, "never brighter than the colour: {px:?}");
        if px[0] > 20 && px[0] < 180 {
            partial += 1;
            assert_eq!((px[0], px[0]), (px[1], px[2]), "grey stays grey");
        }
    }
    assert!(partial > 40, "expected anti-aliased edge pixels: {partial}");
}

#[test]
fn text_colour_mode_follows_the_target_format() {
    use crate::renderer::text_color_mode;
    use glyphon::ColorMode;
    use wgpu::TextureFormat;
    assert_eq!(text_color_mode(TextureFormat::Rgba8Unorm), ColorMode::Web);
    assert_eq!(text_color_mode(TextureFormat::Bgra8Unorm), ColorMode::Web);
    assert_eq!(
        text_color_mode(TextureFormat::Bgra8UnormSrgb),
        ColorMode::Accurate
    );
    assert_eq!(
        text_color_mode(TextureFormat::Rgba8UnormSrgb),
        ColorMode::Accurate
    );
}
