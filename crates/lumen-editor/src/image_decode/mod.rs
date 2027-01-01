//! JPEG, GIF, WebP, PNG/APNG, BMP and ICO decoded by the `image` crate into straight-alpha RGBA8
//! pixels for the viewer preview, under the caps below, with EXIF orientation and ICC applied.

pub mod anim;
pub mod info;
#[cfg(test)]
mod bmp_tests;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod info_tests;
mod icc;

pub use anim::{AnimFrame, Animation, LoopCount};

use std::fmt;
use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};

/// What one decode may allocate: a 16-bit RGBA image at the pixel cap, twice.
const MAX_DECODE_ALLOC: u64 = MAX_IMAGE_PIXELS * 16;
/// Directory entry size of an ICO file.
const ICO_ENTRY: usize = 16;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Largest side of an image the viewer decodes; larger headers are rejected before allocation.
pub const MAX_IMAGE_SIDE: u32 = 8192;
/// Largest pixel count decoded at once (16 megapixels per channel plane, capped memory).
pub const MAX_IMAGE_PIXELS: u64 = 16_777_216;

/// Decoded straight-alpha RGBA8 pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Why a JPEG or GIF could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// The file ended before the header or scan finished.
    Truncated,
    /// The header describes dimensions that are zero, too large or too many pixels.
    Dimensions,
    /// A valid but unsupported feature of the format.
    Unsupported(&'static str),
    /// The bitstream or marker structure is invalid.
    Malformed(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated image data"),
            Self::Dimensions => write!(f, "image dimensions out of range"),
            Self::Unsupported(what) => write!(f, "unsupported {what}"),
            Self::Malformed(what) => write!(f, "malformed {what}"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Check image dimensions against the side and pixel caps before any pixel allocation.
pub(crate) fn checked_dimensions(width: u32, height: u32) -> Result<(usize, usize), DecodeError> {
    if width == 0
        || height == 0
        || width > MAX_IMAGE_SIDE
        || height > MAX_IMAGE_SIDE
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return Err(DecodeError::Dimensions);
    }
    Ok((width as usize, height as usize))
}

impl From<ImageError> for DecodeError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(_) => Self::Dimensions,
            ImageError::Unsupported(_) => Self::Unsupported("image feature"),
            ImageError::IoError(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                Self::Truncated
            }
            _ => Self::Malformed("image data"),
        }
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits
}

/// The first frame header of a JPEG as `(marker, width, height)`; `None` when the scan or the
/// file ends before one.
fn jpeg_frame(bytes: &[u8]) -> Option<(u8, u32, u32)> {
    let mut at = 2usize;
    while let Some(&[0xFF, marker]) = bytes.get(at..at + 2) {
        match marker {
            // Fill byte.
            0xFF => at += 1,
            // Markers without a length.
            0x01 | 0xD0..=0xD8 => at += 2,
            // Start of scan or end of image: no frame header came first.
            0xD9 | 0xDA => break,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                let &[h1, h0, w1, w0] = bytes.get(at + 5..at + 9)? else {
                    break;
                };
                let side = |high, low| u32::from(u16::from_be_bytes([high, low]));
                return Some((marker, side(w1, w0), side(h1, h0)));
            }
            _ => {
                let &[high, low] = bytes.get(at + 2..at + 4)? else {
                    break;
                };
                at += 2 + usize::from(u16::from_be_bytes([high, low]));
            }
        }
    }
    None
}

/// The frame size of a JPEG is read here, so that a hostile one is refused as out of range even
/// when the rest of its header is cut off.
fn check_jpeg_frame(bytes: &[u8]) -> Result<(), DecodeError> {
    if let Some((_, width, height)) = jpeg_frame(bytes) {
        checked_dimensions(width, height)?;
    }
    Ok(())
}

/// An oversized canvas is refused as out of range whatever follows it, and a lone lossy bitstream
/// that is not a key frame has no picture of its own.
fn check_webp_header(bytes: &[u8]) -> Result<(), DecodeError> {
    if !is_webp(bytes) {
        return Ok(());
    }
    if let Some((width, height)) = webp_canvas(bytes) {
        checked_dimensions(width, height)?;
    }
    if let (Some(b"VP8 "), Some(&[tag, ..])) = (bytes.get(12..16), bytes.get(20..30))
        && tag & 1 != 0
    {
        return Err(DecodeError::Unsupported("WebP inter frame"));
    }
    Ok(())
}

/// The canvas size an extended WebP states in its first chunk.
fn webp_canvas(bytes: &[u8]) -> Option<(u32, u32)> {
    let (b"VP8X", &[_, _, _, _, w0, w1, w2, h0, h1, h2]) =
        (bytes.get(12..16)?, bytes.get(20..30)?)
    else {
        return None;
    };
    let side = |a, b, c| u32::from_le_bytes([a, b, c, 0]) + 1;
    Some((side(w0, w1, w2), side(h0, h1, h2)))
}

/// Decode one still image; the header is checked against the caps before pixels are allocated.
fn still(bytes: &[u8], format: ImageFormat) -> Result<DecodedImage, DecodeError> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    checked_dimensions(width, height)?;
    // Broken metadata does not hide a readable picture.
    let orientation = decoder.orientation().ok();
    let profile = decoder.icc_profile().ok().flatten();
    let mut image = DynamicImage::from_decoder(decoder)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let mut rgba = image.into_raw();
    if let Some(transform) = profile.as_deref().and_then(icc::IccTransform::from_profile) {
        transform.map_rgba(&mut rgba);
    }
    Ok(DecodedImage {
        width,
        height,
        rgba,
    })
}

/// Decode a JPEG (baseline, extended sequential or progressive).
pub fn decode_jpeg(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    check_jpeg_frame(bytes)?;
    still(bytes, ImageFormat::Jpeg)
}

/// Decode the first frame of a GIF87a / GIF89a image.
pub fn decode_gif(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    still(bytes, ImageFormat::Gif)
}

/// Decode a WebP file (lossy, lossless, alpha, first frame of an animation).
pub fn decode_webp(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    check_webp_header(bytes)?;
    still(bytes, ImageFormat::WebP)
}

/// Decode a PNG (the default image of an APNG).
pub fn decode_png(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    still(bytes, ImageFormat::Png)
}

/// Decode a Windows bitmap.
pub fn decode_bmp(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    still(bytes, ImageFormat::Bmp)
}

/// Decode the largest entry of an ICO / CUR file (PNG or DIB with an AND mask).
pub fn decode_ico(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let word = |at: usize| {
        let part = bytes.get(at..at + 2).ok_or(DecodeError::Truncated)?;
        Ok::<_, DecodeError>(u16::from_le_bytes([part[0], part[1]]))
    };
    if word(0)? != 0 || !matches!(word(2)?, 1 | 2) {
        return Err(DecodeError::Malformed("ICO header"));
    }
    let mut best: Option<(u64, &[u8])> = None;
    for index in 0..usize::from(word(4)?) {
        let at = 6 + index * ICO_ENTRY;
        let entry = bytes
            .get(at..at + ICO_ENTRY)
            .ok_or(DecodeError::Truncated)?;
        let side = |byte: u8| if byte == 0 { 256_u64 } else { u64::from(byte) };
        let score = side(entry[0]) * side(entry[1]) * 1000 + u64::from(word(at + 6)?);
        if best.is_none_or(|(top, _)| score > top) {
            best = Some((score, entry));
        }
    }
    let (_, entry) = best.ok_or(DecodeError::Malformed("empty ICO"))?;
    let le32 = |at: usize| {
        u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize
    };
    let (size, offset) = (le32(8), le32(12));
    let data = offset
        .checked_add(size)
        .and_then(|end| bytes.get(offset..end))
        .ok_or(DecodeError::Truncated)?;
    // `image` takes only RGBA PNG entries and picks by bit depth first, so it gets our choice
    // alone, and a PNG entry goes to the PNG decoder.
    if data.starts_with(PNG_SIGNATURE) {
        return decode_png(data);
    }
    let mut single = vec![0, 0, 1, 0, 1, 0];
    single.extend_from_slice(&entry[..12]);
    single.extend_from_slice(&22_u32.to_le_bytes());
    single.extend_from_slice(data);
    still(&single, ImageFormat::Ico)
}

/// Encode straight-alpha RGBA8 pixels as a lossless PNG (for copying the viewed image).
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::ImageEncoder as _;
    let len = u64::from(width) * u64::from(height) * 4;
    if len == 0 || len != rgba.len() as u64 {
        return None;
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// Decode an animated GIF, WebP or APNG into composited frames with delays and loop count.
/// Returns `Ok(None)` for still images and JPEG.
pub fn decode_animation(bytes: &[u8]) -> Result<Option<Animation>, DecodeError> {
    anim::decode(bytes)
}

fn is_gif(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}

fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

/// Decode JPEG, GIF, WebP or PNG bytes by their magic; `Ok(None)` for other formats.
pub fn decode_image(bytes: &[u8]) -> Result<Option<DecodedImage>, DecodeError> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return decode_jpeg(bytes).map(Some);
    }
    if is_gif(bytes) {
        return decode_gif(bytes).map(Some);
    }
    if is_webp(bytes) {
        return decode_webp(bytes).map(Some);
    }
    if bytes.starts_with(PNG_SIGNATURE) {
        return decode_png(bytes).map(Some);
    }
    if bytes.starts_with(b"BM") && bytes.len() > 26 {
        return decode_bmp(bytes).map(Some);
    }
    if bytes.starts_with(&[0, 0, 1, 0]) || bytes.starts_with(&[0, 0, 2, 0]) {
        return decode_ico(bytes).map(Some);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_hostile_headers_before_decoding() {
        assert!(decode_jpeg(b"").is_err());
        assert!(decode_jpeg(&[0xFF, 0xD8]).is_err());
        assert!(decode_gif(b"GIF89a").is_err());
        assert!(decode_gif(b"GIF89a\xFF\xFF\xFF\xFF").is_err());
        assert_eq!(checked_dimensions(0, 10), Err(DecodeError::Dimensions));
        assert_eq!(checked_dimensions(10, 0), Err(DecodeError::Dimensions));
        assert_eq!(
            checked_dimensions(MAX_IMAGE_SIDE + 1, 1),
            Err(DecodeError::Dimensions)
        );
        assert_eq!(checked_dimensions(8192, 4096), Err(DecodeError::Dimensions));
        assert!(checked_dimensions(4096, 4096).is_ok());
        assert!(decode_image(b"RIFF....WEBP").is_err());
        assert_eq!(
            decode_image(b"PK\x03\x04 not an image").expect("none"),
            None
        );
    }

    #[test]
    fn hostile_jpeg_dimensions_are_rejected() {
        let mut bytes = vec![
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0xFF, 0xFF, 0xFF, 0xFF,
        ];
        bytes.extend([
            0x01, 0x01, 0x11, 0x00, 0xFF, 0xDA, 0x00, 0x08, 0x01, 0x01, 0x00, 0x00, 0x3F, 0x00,
        ]);
        assert!(matches!(decode_jpeg(&bytes), Err(DecodeError::Dimensions)));
        let mut wide = vec![
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x23, 0x28,
        ];
        wide.extend([0x01, 0x01, 0x11, 0x00]);
        assert!(matches!(decode_jpeg(&wide), Err(DecodeError::Dimensions)));
    }

    #[test]
    fn exif_orientation_turns_the_decoded_picture() {
        let rgba: Vec<u8> = (0..4u8)
            .flat_map(|i| [i * 60, 255 - i * 40, i * 20, if i == 3 { 128 } else { 255 }])
            .collect();
        let png = encode_png(4, 1, &rgba).expect("encodes");
        let plain = decode_png(&png).expect("decodes");
        assert_eq!((plain.width, plain.height, &plain.rgba), (4, 1, &rgba));
        assert!(encode_png(0, 1, &[]).is_none());
        assert!(encode_png(1, 1, &[1, 2, 3]).is_none());
        // Orientation 6 (turn right) in an `eXIf` chunk after `IHDR`.
        let tiff = b"II\x2A\x00\x08\x00\x00\x00\x01\x00\x12\x01\x03\x00\x01\x00\x00\x00\x06\x00\x00\x00\x00\x00\x00\x00";
        let mut crc = u32::MAX;
        for &byte in b"eXIf".iter().chain(tiff) {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xEDB8_8320 * (crc & 1));
            }
        }
        let mut turned = png[..33].to_vec();
        turned.extend((tiff.len() as u32).to_be_bytes());
        turned.extend(b"eXIf");
        turned.extend(tiff);
        turned.extend((!crc).to_be_bytes());
        turned.extend(&png[33..]);
        let image = decode_png(&turned).expect("decodes");
        assert_eq!((image.width, image.height), (1, 4));
        assert_eq!(image.rgba, rgba);
    }
}
