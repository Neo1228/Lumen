//! PNG decoding for [`lumen_ui::El::image`].

use std::sync::Arc;

use lumen_ui::{Image, MAX_IMAGE_SIDE};
use png::{ColorType, Transformations};

use crate::error::{RenderError, Result};

/// Decode a PNG (any colour type and bit depth, palettes, `tRNS`, interlacing)
/// into straight-alpha RGBA8. The size is checked from the header before any
/// pixel memory is allocated.
pub fn decode_png(bytes: &[u8]) -> Result<Arc<Image>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if width == 0 || height == 0 || width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
        return Err(RenderError::ImageSize {
            width,
            height,
            max: MAX_IMAGE_SIDE,
        });
    }
    let mut buffer = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let frame = reader.next_frame(&mut buffer)?;
    let pixels = &buffer[..frame.buffer_size()];
    let rgba: Vec<u8> = match frame.color_type {
        ColorType::Rgba => pixels.to_vec(),
        ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        ColorType::Grayscale => pixels.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        // EXPAND turns palettes into RGB(A); anything left is not decodable here.
        ColorType::Indexed => {
            return Err(RenderError::ImageUnsupported("palette was not expanded"));
        }
    };
    Image::new(width, height, rgba).ok_or(RenderError::ImageSize {
        width,
        height,
        max: MAX_IMAGE_SIDE,
    })
}
