//! EXIF orientation: read the Orientation tag (0x0112) from JPEG `APP1`, WebP `EXIF` and PNG
//! `eXIf` metadata, and rotate or mirror decoded pixels into their upright orientation.

use super::{DecodeError, DecodedImage};

const TAG_ORIENTATION: u16 = 0x0112;

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn le16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Read the Orientation tag from a TIFF header (with or without an `Exif\0\0` prefix).
/// Returns 1..=8; anything missing or out of range means 1 (upright).
pub(super) fn orientation_from_tiff(data: &[u8]) -> u8 {
    let tiff = data
        .strip_prefix(b"Exif\0\0")
        .or_else(|| data.strip_prefix(b"Exif\0\xff"))
        .unwrap_or(data);
    parse_tiff(tiff).unwrap_or(1)
}

fn parse_tiff(tiff: &[u8]) -> Option<u8> {
    let big = match tiff.get(0..2)? {
        b"II" => false,
        b"MM" => true,
        _ => return None,
    };
    let u16_at = |at: usize| if big { be16(tiff, at) } else { le16(tiff, at) };
    let u32_at = |at: usize| if big { be32(tiff, at) } else { le32(tiff, at) };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd = u32_at(4)? as usize;
    let entries = usize::from(u16_at(ifd)?);
    if entries > 512 {
        return None;
    }
    for index in 0..entries {
        let at = ifd + 2 + index * 12;
        let tag = u16_at(at)?;
        if tag == TAG_ORIENTATION {
            let kind = u16_at(at + 2)?;
            let count = u32_at(at + 4)?;
            if count != 1 || kind != 3 {
                return None;
            }
            let value = u16_at(at + 8)?;
            return (1..=8).contains(&value).then_some(value as u8);
        }
    }
    None
}

/// EXIF orientation of a JPEG (`APP1`), WebP (`EXIF`) or PNG (`eXIf`) file.
pub(super) fn orientation(bytes: &[u8]) -> u8 {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        return jpeg_orientation(bytes);
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png_orientation(bytes);
    }
    webp_orientation(bytes)
}

fn jpeg_orientation(bytes: &[u8]) -> u8 {
    let mut at = 2usize;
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
        let end = (at + 2 + length).min(bytes.len());
        if marker == 0xE1
            && let Some(segment) = bytes.get(at + 4..end)
            && let Some(tiff) = segment.strip_prefix(b"Exif\0\0")
        {
            return orientation_from_tiff(tiff);
        }
        at += 2 + length;
    }
    1
}

fn png_orientation(bytes: &[u8]) -> u8 {
    let mut at = 8usize;
    while at + 12 <= bytes.len() {
        let Some(length) = be32(bytes, at).map(|v| v as usize) else {
            break;
        };
        let Some(kind) = bytes.get(at + 4..at + 8) else {
            break;
        };
        let start = at + 8;
        let Some(end) = start.checked_add(length) else {
            break;
        };
        let Some(data) = bytes.get(start..end) else {
            break;
        };
        if kind == b"eXIf" {
            return orientation_from_tiff(data);
        }
        if kind == b"IEND" {
            break;
        }
        at = end.saturating_add(4);
    }
    1
}

fn webp_orientation(bytes: &[u8]) -> u8 {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return 1;
    }
    let declared = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let end = declared.saturating_add(8).clamp(12, bytes.len());
    let mut pos = 12usize;
    while pos + 8 <= end {
        let Some(header) = bytes.get(pos..pos + 8) else {
            break;
        };
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let start = pos + 8;
        let chunk_end = start.saturating_add(size).min(end);
        if &header[..4] == b"EXIF"
            && let Some(data) = bytes.get(start..chunk_end)
        {
            return orientation_from_tiff(data);
        }
        pos = start.saturating_add(size).saturating_add(size & 1);
    }
    1
}

/// Apply an EXIF orientation (1..=8) to decoded pixels, swapping dimensions where needed.
pub(super) fn apply_orientation(
    image: &mut DecodedImage,
    orientation: u8,
) -> Result<(), DecodeError> {
    if !(2..=8).contains(&orientation) {
        return Ok(());
    }
    let w = image.width as usize;
    let h = image.height as usize;
    let src = &image.rgba;
    let (out_w, out_h) = if orientation >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; src.len()];
    for sy in 0..h {
        for sx in 0..w {
            let (dx, dy) = match orientation {
                2 => (w - 1 - sx, sy),
                3 => (w - 1 - sx, h - 1 - sy),
                4 => (sx, h - 1 - sy),
                5 => (sy, sx),
                6 => (h - 1 - sy, sx),
                7 => (h - 1 - sy, w - 1 - sx),
                _ => (sy, w - 1 - sx),
            };
            let from = (sy * w + sx) * 4;
            let to = (dy * out_w + dx) * 4;
            if let (Some(source), Some(target)) = (src.get(from..from + 4), out.get_mut(to..to + 4))
            {
                target.copy_from_slice(source);
            }
        }
    }
    image.width = out_w as u32;
    image.height = out_h as u32;
    image.rgba = out;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn exif_app1(orientation: u16) -> Vec<u8> {
        let mut tiff = b"II\x2A\x00\x08\x00\x00\x00".to_vec();
        tiff.extend(1u16.to_le_bytes());
        tiff.extend(TAG_ORIENTATION.to_le_bytes());
        tiff.extend(3u16.to_le_bytes());
        tiff.extend(1u32.to_le_bytes());
        tiff.extend(orientation.to_le_bytes());
        tiff.extend([0, 0]);
        let mut segment = b"Exif\0\0".to_vec();
        segment.extend(tiff);
        let mut bytes = vec![0xFF, 0xD8, 0xFF, 0xE1];
        bytes.extend((segment.len() as u16 + 2).to_be_bytes());
        bytes.extend(segment);
        bytes.extend([0xFF, 0xD9]);
        bytes
    }

    #[test]
    fn parses_little_and_big_endian_and_applies_transforms() {
        assert_eq!(orientation(&exif_app1(6)), 6);
        let mut big = b"MM\x00\x2A\x00\x00\x00\x08".to_vec();
        big.extend(1u16.to_be_bytes());
        big.extend(TAG_ORIENTATION.to_be_bytes());
        big.extend(3u16.to_be_bytes());
        big.extend(1u32.to_be_bytes());
        big.extend(3u16.to_be_bytes());
        big.extend([0, 0]);
        assert_eq!(orientation_from_tiff(&big), 3);
        assert_eq!(orientation_from_tiff(b"junk"), 1);
        let image = DecodedImage {
            width: 2,
            height: 3,
            rgba: vec![
                1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255, 5, 5, 5, 255, 6, 6, 6, 255,
            ],
        };
        // 2x3 with rows [1,2],[3,4],[5,6]; rotate 90 CW becomes 3x2 rows [5,3,1],[6,4,2].
        let mut rotated = image.clone();
        apply_orientation(&mut rotated, 6).expect("rotates");
        assert_eq!((rotated.width, rotated.height), (3, 2));
        let first = rotated.rgba.as_chunks::<4>().0;
        assert_eq!(first[0][0], 5);
        assert_eq!(first[1][0], 3);
        assert_eq!(first[2][0], 1);
        assert_eq!(first[3][0], 6);
        let mut flipped = image;
        apply_orientation(&mut flipped, 2).expect("flips");
        assert_eq!(flipped.rgba.as_chunks::<4>().0[0][0], 2);
        assert_eq!(flipped.rgba.as_chunks::<4>().0[1][0], 1);
    }
}
