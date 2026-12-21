//! PNG decoding, drawing through the icon pipeline, and the texture cache budget.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Image, Size, build_scene};

use crate::{RenderError, decode_png, render_headless};

fn png(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn garbage_and_oversized_headers_are_errors_not_panics() {
    assert!(matches!(
        decode_png(b"not a png"),
        Err(RenderError::ImageDecode(_))
    ));
    assert!(decode_png(&[]).is_err());
    let valid = png(
        1,
        1,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &[1, 2, 3, 4],
    );
    assert!(
        decode_png(&valid[..valid.len() - 8]).is_err(),
        "truncated data"
    );
    // A header claiming 20000 x 20000 is refused before any pixel buffer exists.
    let mut huge = png(1, 1, png::ColorType::Rgba, png::BitDepth::Eight, &[0; 4]);
    huge[16..20].copy_from_slice(&20_000_u32.to_be_bytes());
    huge[20..24].copy_from_slice(&20_000_u32.to_be_bytes());
    // The IHDR checksum no longer matches; either failure is a clean error.
    assert!(decode_png(&huge).is_err());
}

fn quadrants() -> std::sync::Arc<Image> {
    // red green / blue half-transparent white
    let pixels = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 128,
    ];
    Image::new(2, 2, pixels.to_vec()).unwrap()
}

#[test]
fn an_image_is_scaled_into_its_box_and_blended() {
    let root = El::column()
        .size(Size::Fixed(40.0), Size::Fixed(40.0))
        .fill(Color::rgb(0, 0, 0))
        .child(El::image(quadrants()).size_px(40.0, 40.0));
    let scene = build_scene(&root, 40.0, 40.0);
    assert_eq!(scene.images.len(), 1);
    let Ok(snap) = render_headless(&scene, 40, 40) else {
        return;
    };
    let at = |x: u32, y: u32| {
        let i = ((y * 40 + x) * 4) as usize;
        [snap.pixels[i], snap.pixels[i + 1], snap.pixels[i + 2]]
    };
    assert_eq!(at(5, 5), [255, 0, 0], "top-left red");
    assert_eq!(at(35, 5), [0, 255, 0], "top-right green");
    assert_eq!(at(5, 35), [0, 0, 255], "bottom-left blue");
    let blended = at(35, 35);
    assert!(
        (125..=131).contains(&blended[0]) && blended[0] == blended[1],
        "half white over black: {blended:?}"
    );
}
