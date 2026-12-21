//! Image headers: format, pixel dimensions and frame facts read from JPEG, GIF, WebP, BMP and ICO bytes.
//! JPEG and GIF pixels are decoded by [`crate::image_decode`]; this metadata is the viewer's
//! fallback for formats or files whose pixels cannot be decoded.

/// What a supported image file says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: &'static str,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Encoding detail (progressive JPEG, animated GIF, WebP variant), when the header tells.
    pub detail: Option<&'static str>,
}

impl ImageInfo {
    /// `W×H` when both dimensions are known.
    pub fn dimensions(&self) -> Option<String> {
        Some(format!("{}×{}", self.width?, self.height?))
    }
}

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

/// Identify JPEG, GIF or WebP by its magic bytes and read its dimensions.
pub fn image_metadata(bytes: &[u8]) -> Option<ImageInfo> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return Some(jpeg_info(bytes));
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some(gif_info(bytes));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some(webp_info(bytes));
    }
    if bytes.starts_with(b"BM") {
        return bmp_info(bytes);
    }
    if bytes.starts_with(&[0, 0, 1, 0]) {
        return ico_info(bytes);
    }
    None
}

/// Dimensions from the DIB header of a BMP.
fn bmp_info(bytes: &[u8]) -> Option<ImageInfo> {
    let header = u32::from_le_bytes(bytes.get(14..18)?.try_into().ok()?);
    let (width, height) = if header == 12 {
        (u32::from(le16(bytes, 18)?), u32::from(le16(bytes, 20)?))
    } else if header >= 40 {
        let read = |at: usize| -> Option<i32> {
            Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
        };
        (read(18)?.unsigned_abs(), read(22)?.unsigned_abs())
    } else {
        return None;
    };
    Some(ImageInfo {
        format: "BMP",
        width: Some(width),
        height: Some(height),
        detail: None,
    })
}

/// Largest directory entry of an ICO.
fn ico_info(bytes: &[u8]) -> Option<ImageInfo> {
    let count = usize::from(le16(bytes, 4)?);
    let side = |byte: u8| if byte == 0 { 256 } else { u32::from(byte) };
    let (width, height) = (0..count)
        .filter_map(|index| {
            let at = 6 + index * 16;
            Some((side(*bytes.get(at)?), side(*bytes.get(at + 1)?)))
        })
        .max_by_key(|(w, h)| w * h)?;
    Some(ImageInfo {
        format: "ICO",
        width: Some(width),
        height: Some(height),
        detail: (count > 1).then_some("multiple sizes"),
    })
}

fn jpeg_info(bytes: &[u8]) -> ImageInfo {
    let mut at = 2usize;
    let mut width = None;
    let mut height = None;
    let mut progressive = false;
    let mut detail = None;
    while at + 3 < bytes.len() {
        if bytes[at] != 0xFF {
            at += 1;
            continue;
        }
        let marker = bytes[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            at += 2;
            continue;
        }
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        let Some(length) = be16(bytes, at + 2).map(usize::from) else {
            break;
        };
        if length < 2 {
            break;
        }
        let is_sof =
            (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC;
        if is_sof {
            let end = (at + 2 + length).min(bytes.len());
            let segment = bytes.get(at + 4..end).unwrap_or(&[]);
            if segment.len() >= 5 {
                height = be16(segment, 1).map(u32::from);
                width = be16(segment, 3).map(u32::from);
                progressive = marker == 0xC2;
                detail = Some(if marker == 0xC0 {
                    "baseline"
                } else if progressive {
                    "progressive"
                } else {
                    "lossless"
                });
            }
            break;
        }
        // An APP1 Exif segment marks the frame source; keep it as a detail when useful.
        if marker == 0xE1 && !progressive {
            detail = Some("baseline");
        }
        at += 2 + length;
    }
    ImageInfo {
        format: "JPEG",
        width,
        height,
        detail,
    }
}

fn gif_info(bytes: &[u8]) -> ImageInfo {
    let width = le16(bytes, 6).map(u32::from);
    let height = le16(bytes, 8).map(u32::from);
    let mut frames = 0usize;
    let mut at = 13usize;
    if let Some(packed) = bytes.get(10)
        && packed & 0x80 != 0
    {
        let table = 3usize << ((packed & 0x07) + 1);
        at += table;
    }
    while at < bytes.len() && frames < 256 {
        match bytes[at] {
            0x21 => {
                // Extension: label, then sub-blocks.
                at += 2;
                while at < bytes.len() {
                    let size = bytes[at] as usize;
                    at += 1;
                    if size == 0 {
                        break;
                    }
                    at += size;
                }
            }
            0x2C => {
                frames += 1;
                let Some(packed) = bytes.get(at + 9) else {
                    break;
                };
                at += 10;
                if packed & 0x80 != 0 {
                    at += 3usize << ((packed & 0x07) + 1);
                }
                at += 1; // LZW minimum code size
                while at < bytes.len() {
                    let size = bytes[at] as usize;
                    at += 1;
                    if size == 0 {
                        break;
                    }
                    at += size;
                }
            }
            0x3B => break,
            _ => break,
        }
    }
    ImageInfo {
        format: "GIF",
        width,
        height,
        detail: Some(if frames > 1 {
            "animated"
        } else {
            "single frame"
        }),
    }
}

fn webp_info(bytes: &[u8]) -> ImageInfo {
    let chunk = &bytes[12..16];
    match chunk {
        b"VP8 " => {
            // Lossy bitstream: 3-byte frame tag, 3-byte start code, then 16-bit dimensions.
            let start = if bytes.get(23..26) == Some(&[0x9D, 0x01, 0x2A][..]) {
                26
            } else {
                23
            };
            let width = le16(bytes, start).map(|value| u32::from(value & 0x3FFF));
            let height = le16(bytes, start + 2).map(|value| u32::from(value & 0x3FFF));
            ImageInfo {
                format: "WebP",
                width,
                height,
                detail: Some("lossy"),
            }
        }
        b"VP8L" => {
            let packed = bytes
                .get(21..25)
                .map(|slice| u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]));
            let (width, height) = match packed {
                Some(bits) if bytes.get(20) == Some(&0x2F) => {
                    (Some((bits & 0x3FFF) + 1), Some(((bits >> 14) & 0x3FFF) + 1))
                }
                _ => (None, None),
            };
            ImageInfo {
                format: "WebP",
                width,
                height,
                detail: Some("lossless"),
            }
        }
        b"VP8X" => {
            let read24 = |at: usize| -> Option<u32> {
                Some(
                    u32::from(*bytes.get(at)?)
                        | (u32::from(*bytes.get(at + 1)?) << 8)
                        | (u32::from(*bytes.get(at + 2)?) << 16),
                )
            };
            let width = read24(24).map(|value| value + 1);
            let height = read24(27).map(|value| value + 1);
            ImageInfo {
                format: "WebP",
                width,
                height,
                detail: Some("extended"),
            }
        }
        _ => ImageInfo {
            format: "WebP",
            width: None,
            height: None,
            detail: None,
        },
    }
}

/// Format name for an image path when the bytes were not readable as a header.
pub fn format_for_path(path: &str) -> Option<ImageInfo> {
    let ext = path
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())?;
    let format = match ext.as_str() {
        "jpg" | "jpeg" | "jpe" => "JPEG",
        "gif" => "GIF",
        "webp" => "WebP",
        "bmp" => "BMP",
        "ico" => "ICO",
        _ => return None,
    };
    Some(ImageInfo {
        format,
        width: None,
        height: None,
        detail: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jpeg_sof_dimensions_and_progressive_flag() {
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        // SOF0: length 17, precision 8, height 480, width 640, 3 components.
        bytes.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xE0, 0x02, 0x80, 0x03]);
        let info = image_metadata(&bytes).expect("jpeg");
        assert_eq!(info.format, "JPEG");
        assert_eq!((info.width, info.height), (Some(640), Some(480)));
        assert_eq!(info.dimensions().as_deref(), Some("640×480"));
        assert_eq!(info.detail, Some("baseline"));
        let mut progressive = bytes.clone();
        progressive[9] = 0xC2;
        assert_eq!(
            image_metadata(&progressive).and_then(|info| info.detail),
            Some("progressive")
        );
    }

    #[test]
    fn gif_screen_descriptor_and_frame_count() {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend([0x40, 0x01, 0xF0, 0x00, 0x00, 0x00, 0x00]);
        // One image descriptor with no local color table, minimal LZW data.
        bytes.extend([
            0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3B,
        ]);
        let info = image_metadata(&bytes).expect("gif");
        assert_eq!(info.format, "GIF");
        assert_eq!((info.width, info.height), (Some(320), Some(240)));
        assert_eq!(info.detail, Some("single frame"));
    }

    #[test]
    fn webp_vp8_vp8l_and_vp8x_headers() {
        let mut lossy = b"RIFF\x24\x00\x00\x00WEBPVP8 \x10\x00\x00\x00".to_vec();
        lossy.extend([0x00, 0x00, 0x00, 0x9D, 0x01, 0x2A, 0x80, 0x02, 0xE0, 0x01]);
        let info = image_metadata(&lossy).expect("webp");
        assert_eq!(info.format, "WebP");
        assert_eq!((info.width, info.height), (Some(640), Some(480)));
        assert_eq!(info.detail, Some("lossy"));

        let mut lossless = b"RIFF\x00\x00\x00\x00WEBPVP8L\x00\x00\x00\x00\x2F".to_vec();
        // width-1 in bits 0..14, height-1 in bits 14..28 after the 0x2F signature byte.
        let bits: u32 = 99 | (49 << 14);
        lossless.extend(bits.to_le_bytes());
        let info = image_metadata(&lossless).expect("vp8l");
        assert_eq!((info.width, info.height), (Some(100), Some(50)));
        assert_eq!(info.detail, Some("lossless"));

        let mut extended = b"RIFF\x00\x00\x00\x00WEBPVP8X\x0A\x00\x00\x00\x00\x00\x00\x00".to_vec();
        extended.extend([0x3F, 0x00, 0x00, 0x1F, 0x00, 0x00]);
        let info = image_metadata(&extended).expect("vp8x");
        assert_eq!((info.width, info.height), (Some(64), Some(32)));
    }

    #[test]
    fn unknown_bytes_are_not_images() {
        assert!(image_metadata(b"not an image").is_none());
        assert_eq!(format_for_path("photo.JPG").map(|i| i.format), Some("JPEG"));
        assert_eq!(format_for_path("a/b.webp").map(|i| i.format), Some("WebP"));
        assert!(format_for_path("a/b.png").is_none());
    }
}
