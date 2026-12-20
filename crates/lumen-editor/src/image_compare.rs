//! Image diff compositing for changed binary images in Source Control: side-by-side, onion
//! skin at a chosen opacity, and a vertical swipe split.

use crate::image_decode::{DecodeError, DecodedImage, decode_image};

/// How two versions of an image are composed in the diff viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareMode {
    /// Before on the left, after on the right with a gap.
    SideBySide,
    /// After over before at `alpha / 255` opacity.
    Onion(u8),
    /// Before left of `position / 255` of the width, after right.
    Swipe(u8),
}

impl CompareMode {
    /// Cycle through the three modes for the toolbar button.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::SideBySide => Self::Onion(128),
            Self::Onion(_) => Self::Swipe(128),
            Self::Swipe(_) => Self::SideBySide,
        }
    }
}

/// Decode the before/after bytes of an image diff; bytes that are empty or not an image
/// become `None`, other decode failures return the error.
pub fn decode_pair(
    before: Option<&[u8]>,
    after: Option<&[u8]>,
) -> Result<(Option<DecodedImage>, Option<DecodedImage>), DecodeError> {
    let decode = |bytes: Option<&[u8]>| -> Result<Option<DecodedImage>, DecodeError> {
        let Some(bytes) = bytes.filter(|bytes| !bytes.is_empty()) else {
            return Ok(None);
        };
        decode_image(bytes)
    };
    Ok((decode(before)?, decode(after)?))
}

fn checker_rgb(x: u32, y: u32) -> [u8; 3] {
    if ((x / 8) + (y / 8)).is_multiple_of(2) {
        [232, 232, 232]
    } else {
        [204, 204, 204]
    }
}

fn blend_straight(bottom: [u8; 4], top: [u8; 4]) -> [u8; 4] {
    let ta = f32::from(top[3]) / 255.0;
    let ba = f32::from(bottom[3]) / 255.0;
    let out_a = ta + ba * (1.0 - ta);
    if out_a <= 0.0 {
        return [0, 0, 0, 0];
    }
    let channel = |index: usize| -> u8 {
        let t = f32::from(top[index]) * ta;
        let b = f32::from(bottom[index]) * ba * (1.0 - ta);
        ((t + b) / out_a).round().clamp(0.0, 255.0) as u8
    };
    [
        channel(0),
        channel(1),
        channel(2),
        (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn pixel(img: &DecodedImage, x: i64, y: i64) -> [u8; 4] {
    if x < 0 || y < 0 || x >= i64::from(img.width) || y >= i64::from(img.height) {
        return [0, 0, 0, 0];
    }
    let index = ((y as u32 * img.width + x as u32) * 4) as usize;
    [
        img.rgba[index],
        img.rgba[index + 1],
        img.rgba[index + 2],
        img.rgba[index + 3],
    ]
}

/// Composite `before` and `after` in `mode`, with a checkerboard behind transparent pixels.
///
/// `None` when both sides are missing or the result would exceed the decoder's size caps.
#[must_use]
pub fn compose(
    before: Option<&DecodedImage>,
    after: Option<&DecodedImage>,
    mode: CompareMode,
) -> Option<DecodedImage> {
    let (lw, lh) = before.map_or((0, 0), |img| (img.width, img.height));
    let (rw, rh) = after.map_or((0, 0), |img| (img.width, img.height));
    if lw == 0 && rw == 0 {
        return None;
    }
    const GAP: u32 = 12;
    let (width, height) = match mode {
        CompareMode::SideBySide => (lw + if lw > 0 && rw > 0 { GAP } else { 0 } + rw, lh.max(rh)),
        CompareMode::Onion(_) | CompareMode::Swipe(_) => (lw.max(rw), lh.max(rh)),
    };
    if width == 0
        || height == 0
        || width > crate::image_decode::MAX_IMAGE_SIDE
        || height > crate::image_decode::MAX_IMAGE_SIDE
    {
        return None;
    }
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        for x in 0..width {
            let bg = checker_rgb(x, y);
            let mut out = [bg[0], bg[1], bg[2], 255];
            match mode {
                CompareMode::SideBySide => {
                    let left_off = 0i64;
                    let right_off = i64::from(lw + if lw > 0 { GAP } else { 0 });
                    let left_y = i64::from((height - lh) / 2);
                    let right_y = i64::from((height - rh) / 2);
                    if let Some(before) = before {
                        let p = pixel(before, i64::from(x) - left_off, i64::from(y) - left_y);
                        if p[3] > 0 {
                            out = blend_straight(out, p);
                        }
                    }
                    if let Some(after) = after {
                        let p = pixel(after, i64::from(x) - right_off, i64::from(y) - right_y);
                        if p[3] > 0 {
                            out = blend_straight(out, p);
                        }
                    }
                }
                CompareMode::Onion(alpha) => {
                    if let Some(before) = before {
                        let p = pixel(before, i64::from(x), i64::from(y));
                        if p[3] > 0 {
                            out = blend_straight(out, p);
                        }
                    }
                    if let Some(after) = after {
                        let mut p = pixel(after, i64::from(x), i64::from(y));
                        p[3] = ((u16::from(p[3]) * u16::from(alpha) + 127) / 255) as u8;
                        if p[3] > 0 {
                            out = blend_straight(out, p);
                        }
                    }
                }
                CompareMode::Swipe(position) => {
                    let split = (u64::from(position) * u64::from(width) / 255) as u32;
                    // Right of the split shows the after image; left shows before.
                    let source = if x < split { before } else { after };
                    if let Some(img) = source {
                        let p = pixel(img, i64::from(x), i64::from(y));
                        if p[3] > 0 {
                            out = blend_straight(out, p);
                        }
                    }
                }
            }
            let index = ((y * width + x) * 4) as usize;
            rgba[index..index + 4].copy_from_slice(&out);
        }
    }
    Some(DecodedImage {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_decode::{decode_png, encode_png};

    fn solid(width: u32, height: u32, rgba: [u8; 4]) -> DecodedImage {
        let mut data = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            data.extend_from_slice(&rgba);
        }
        let png = encode_png(width, height, &data).expect("png");
        decode_png(&png).expect("decode")
    }

    fn at(img: &DecodedImage, x: u32, y: u32) -> [u8; 4] {
        let index = ((y * img.width + x) * 4) as usize;
        [
            img.rgba[index],
            img.rgba[index + 1],
            img.rgba[index + 2],
            img.rgba[index + 3],
        ]
    }

    #[test]
    fn side_by_side_places_before_left_and_after_right() {
        let left = solid(2, 2, [255, 0, 0, 255]);
        let right = solid(3, 2, [0, 0, 255, 255]);
        let out = compose(Some(&left), Some(&right), CompareMode::SideBySide).expect("compose");
        assert_eq!(out.width, 2 + 12 + 3);
        assert_eq!(at(&out, 0, 0), [255, 0, 0, 255]);
        assert_eq!(at(&out, 16, 0), [0, 0, 255, 255]);
        let gap = at(&out, 5, 0);
        assert_eq!(gap[3], 255, "checkerboard fills the gap");
    }

    #[test]
    fn onion_blends_after_over_before_at_alpha() {
        let left = solid(1, 1, [0, 0, 0, 255]);
        let right = solid(1, 1, [255, 255, 255, 255]);
        let out = compose(Some(&left), Some(&right), CompareMode::Onion(128)).expect("compose");
        let p = at(&out, 0, 0);
        assert!((126..=129).contains(&p[0]), "{p:?}");
        assert_eq!(p[3], 255);
        let full = compose(Some(&left), Some(&right), CompareMode::Onion(255)).expect("compose");
        assert_eq!(at(&full, 0, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn swipe_shows_before_on_the_left_and_after_on_the_right() {
        let left = solid(4, 1, [255, 0, 0, 255]);
        let right = solid(4, 1, [0, 255, 0, 255]);
        let out = compose(Some(&left), Some(&right), CompareMode::Swipe(128)).expect("compose");
        let split = (128 * 4) / 255;
        assert_eq!(at(&out, 0, 0), [255, 0, 0, 255]);
        assert_eq!(at(&out, split, 0), [0, 255, 0, 255]);
    }

    #[test]
    fn decode_pair_handles_missing_and_invalid_bytes() {
        let (before, after) = decode_pair(None, Some(b"not an image")).expect("not an image");
        assert!(before.is_none());
        assert!(after.is_none());
        let image = solid(1, 1, [1, 2, 3, 255]);
        let png = encode_png(1, 1, &image.rgba).expect("png");
        let (_, after) = decode_pair(None, Some(&png)).expect("decode");
        assert_eq!(after.expect("after").width, 1);
        assert_eq!(CompareMode::SideBySide.next(), CompareMode::Onion(128));
        assert_eq!(CompareMode::Onion(10).next(), CompareMode::Swipe(128));
        assert_eq!(CompareMode::Swipe(10).next(), CompareMode::SideBySide);
        assert!(compose(None, None, CompareMode::SideBySide).is_none());
    }
}
