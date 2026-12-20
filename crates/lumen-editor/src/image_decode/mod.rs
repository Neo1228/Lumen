//! In-tree decoders for JPEG (baseline and progressive), GIF (all frames, LZW), WebP (lossy,
//! lossless, alpha and animation), PNG/APNG, BMP and ICO, producing straight-alpha RGBA8 pixels for the
//! viewer preview. Standard library only.

pub mod anim;
mod bmp;
mod exif;
#[cfg(test)]
mod fixtures;
mod gif;
pub mod icc;
mod jpeg;
mod png;

pub use anim::{AnimFrame, Animation, LoopCount};

use std::fmt;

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

/// Decode a JPEG (baseline, extended sequential or progressive) to straight-alpha RGBA8, applying
/// its embedded ICC profile and EXIF orientation.
pub fn decode_jpeg(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let mut image = jpeg::decode(bytes)?;
    anim::finish_still(bytes, &mut image)?;
    Ok(image)
}

/// Decode the first frame of a GIF87a / GIF89a image (LZW, palette, transparency) to RGBA8.
pub fn decode_gif(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    gif::decode(bytes)
}

/// Decode a WebP file (lossy, lossless, alpha, first frame of an animation) to RGBA8, applying
/// its embedded ICC profile and EXIF orientation.
pub fn decode_webp(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let mut image = crate::webp::decode(bytes)?;
    anim::finish_still(bytes, &mut image)?;
    Ok(image)
}

/// Decode a PNG (all colour types and bit depths including 16-bit, interlacing, `tRNS`, `iCCP`
/// colour conversion and `eXIf` orientation) to straight-alpha RGBA8.
pub fn decode_png(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let parsed = png::decode(bytes)?;
    let mut image = parsed.image;
    let orientation = parsed
        .exif
        .as_deref()
        .map_or_else(|| exif::orientation(bytes), exif::orientation_from_tiff);
    exif::apply_orientation(&mut image, orientation)?;
    if let Some(transform) = parsed
        .icc
        .as_deref()
        .and_then(icc::IccTransform::from_profile)
    {
        transform.map_rgba(&mut image.rgba);
    }
    Ok(image)
}

/// Decode a Windows bitmap (1-32 bit, bitfields, RLE) to RGBA8.
pub fn decode_bmp(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    bmp::decode_bmp(bytes)
}

/// Decode the largest entry of an ICO / CUR file (PNG or DIB with an AND mask) to RGBA8.
pub fn decode_ico(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    bmp::decode_ico(bytes)
}

/// Encode straight-alpha RGBA8 pixels as a lossless PNG (for copying the viewed image).
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    png::encode_rgba(width, height, rgba)
}

/// Decode an animated GIF, WebP or APNG into composited frames with delays and loop count.
/// Returns `Ok(None)` for still images and JPEG.
pub fn decode_animation(bytes: &[u8]) -> Result<Option<Animation>, DecodeError> {
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return gif::decode_animation(bytes).map(Some);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return crate::webp::decode_animation(bytes);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        let parsed = png::decode(bytes)?;
        if let Some(animation) = parsed.animation {
            let finished = anim::finish(
                bytes,
                animation.width,
                animation.height,
                animation.frames,
                animation.loop_count,
                animation.truncated,
            )?;
            return Ok(Some(finished));
        }
    }
    Ok(None)
}

/// Decode JPEG, GIF, WebP or PNG bytes by their magic; `Ok(None)` for other formats.
pub fn decode_image(bytes: &[u8]) -> Result<Option<DecodedImage>, DecodeError> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return decode_jpeg(bytes).map(Some);
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return decode_gif(bytes).map(Some);
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return decode_webp(bytes).map(Some);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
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
}
