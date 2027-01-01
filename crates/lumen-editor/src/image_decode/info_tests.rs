//! What the viewer says about image files whose pixels it does not show, on real files.

use super::fixtures::{QUAD_BASE_JPEG, QUAD_PROG_JPEG, TINY_GIF};
use super::info::{format_for_path, image_metadata};

const PHOTO_JPG: &[u8] = include_bytes!("../../tests/fixtures/photo.jpg");
const PHOTO_WEBP: &[u8] = include_bytes!("../../tests/fixtures/photo.webp");
const TILES_GIF: &[u8] = include_bytes!("../../tests/fixtures/tiles.gif");
const MARK_ICO: &[u8] = include_bytes!("../../tests/fixtures/mark.ico");
const GRADIENT_BMP: &[u8] = include_bytes!("../../tests/fixtures/gradient.bmp");

fn facts(bytes: &[u8]) -> (&'static str, Option<String>, Option<&'static str>) {
    let info = image_metadata(bytes).expect("an image");
    (info.format, info.dimensions(), info.detail)
}

fn of(
    format: &'static str,
    size: &str,
    detail: Option<&'static str>,
) -> (&'static str, Option<String>, Option<&'static str>) {
    (format, Some(size.to_owned()), detail)
}

#[test]
fn jpeg_says_baseline_or_progressive() {
    assert_eq!(facts(QUAD_BASE_JPEG), of("JPEG", "16×16", Some("baseline")));
    assert_eq!(
        facts(QUAD_PROG_JPEG),
        of("JPEG", "16×16", Some("progressive"))
    );
    assert_eq!(facts(PHOTO_JPG), of("JPEG", "160×120", Some("progressive")));
    // Cut off after the frame header: the pixels are gone, the label is not.
    let sof = PHOTO_JPG
        .windows(2)
        .position(|at| at == [0xff, 0xc2])
        .expect("SOF2");
    assert_eq!(
        facts(&PHOTO_JPG[..sof + 12]),
        of("JPEG", "160×120", Some("progressive"))
    );
}

#[test]
fn gif_says_animated_or_single_frame() {
    assert_eq!(facts(TILES_GIF), of("GIF", "16×16", Some("animated")));
    assert_eq!(facts(TINY_GIF), of("GIF", "4×4", Some("single frame")));
}

#[test]
fn webp_says_its_variant() {
    assert_eq!(facts(PHOTO_WEBP), of("WebP", "320×200", Some("extended")));
    let mut lossless = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut lossless)
        .encode(&[7; 5 * 3 * 4], 5, 3, image::ExtendedColorType::Rgba8)
        .expect("encode");
    assert_eq!(facts(&lossless), of("WebP", "5×3", Some("lossless")));
    let mut extended = b"RIFF\x16\x00\x00\x00WEBPVP8X\x0A\x00\x00\x00\x00\x00\x00\x00".to_vec();
    extended.extend([0x3F, 0, 0, 0x1F, 0, 0]);
    assert_eq!(facts(&extended), of("WebP", "64×32", Some("extended")));
}

#[test]
fn icons_and_bitmaps_give_their_size() {
    assert_eq!(facts(MARK_ICO), of("ICO", "48×48", Some("multiple sizes")));
    assert_eq!(facts(GRADIENT_BMP), of("BMP", "96×64", None));
}

#[test]
fn other_bytes_are_not_images_and_a_name_still_gives_a_format() {
    assert!(image_metadata(b"not an image").is_none());
    assert!(
        image_metadata(b"\x89PNG\r\n\x1a\n").is_none(),
        "PNG is decoded, not described"
    );
    assert_eq!(format_for_path("photo.JPG").map(|i| i.format), Some("JPEG"));
    assert_eq!(format_for_path("a/b.webp").map(|i| i.format), Some("WebP"));
    assert!(format_for_path("a/b.png").is_none());
}
