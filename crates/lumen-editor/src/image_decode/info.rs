//! What an image file says about itself, for the viewer when it does not paint the pixels. The
//! `image` crate names the format and reads the size; the encoding detail it does not report
//! (progressive, WebP variant, animation) is read here.

use std::io::Cursor;

use image::{AnimationDecoder as _, ImageFormat, ImageReader};

/// What a supported image file says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: &'static str,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Encoding detail (progressive JPEG, animated GIF, WebP variant), when the file tells.
    pub detail: Option<&'static str>,
}

impl ImageInfo {
    /// `W×H` when both dimensions are known.
    pub fn dimensions(&self) -> Option<String> {
        Some(format!("{}×{}", self.width?, self.height?))
    }
}

const fn name(format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Jpeg => Some("JPEG"),
        ImageFormat::Gif => Some("GIF"),
        ImageFormat::WebP => Some("WebP"),
        ImageFormat::Bmp => Some("BMP"),
        ImageFormat::Ico => Some("ICO"),
        _ => None,
    }
}

/// Identify a JPEG, GIF, WebP, BMP or ICO file by its bytes. PNG is not described: it is
/// always decoded.
pub fn image_metadata(bytes: &[u8]) -> Option<ImageInfo> {
    let format = image::guess_format(bytes).ok()?;
    let mut info = ImageInfo {
        format: name(format)?,
        width: None,
        height: None,
        detail: detail(bytes, format),
    };
    // A JPEG frame header or a WebP canvas is read on its own, so that a file cut off later
    // still has a size.
    let size = match format {
        ImageFormat::Jpeg => super::jpeg_frame(bytes).map(|(_, width, height)| (width, height)),
        ImageFormat::WebP => super::webp_canvas(bytes),
        _ => None,
    }
    .or_else(|| {
        ImageReader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .ok()
    });
    if let Some((width, height)) = size {
        info.width = Some(width);
        info.height = Some(height);
    }
    Some(info)
}

fn detail(bytes: &[u8], format: ImageFormat) -> Option<&'static str> {
    match format {
        ImageFormat::Jpeg => super::jpeg_frame(bytes).map(|(marker, ..)| match marker {
            0xC0 => "baseline",
            0xC2 => "progressive",
            _ => "lossless",
        }),
        ImageFormat::Gif => {
            let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok()?;
            image::ImageDecoder::set_limits(&mut decoder, super::limits()).ok()?;
            // Two frames are enough to tell.
            let frames = decoder.into_frames().take(2).filter(Result::is_ok).count();
            Some(if frames > 1 {
                "animated"
            } else {
                "single frame"
            })
        }
        ImageFormat::WebP => match bytes.get(12..16)? {
            b"VP8 " => Some("lossy"),
            b"VP8L" => Some("lossless"),
            b"VP8X" => Some("extended"),
            _ => None,
        },
        ImageFormat::Ico => {
            let count = u16::from_le_bytes([*bytes.get(4)?, *bytes.get(5)?]);
            (count > 1).then_some("multiple sizes")
        }
        _ => None,
    }
}

/// Format name for an image path when the bytes were not readable as a header.
pub fn format_for_path(path: &str) -> Option<ImageInfo> {
    let (_, extension) = path.rsplit_once('.')?;
    // `.jpe` is a JPEG name the crate does not list.
    let format = if extension.eq_ignore_ascii_case("jpe") {
        ImageFormat::Jpeg
    } else {
        ImageFormat::from_extension(extension)?
    };
    Some(ImageInfo {
        format: name(format)?,
        width: None,
        height: None,
        detail: None,
    })
}
