//! Embedded ICC profiles: decoded pixels are converted into sRGB with `moxcms`.

use std::sync::Arc;

use moxcms::{ColorProfile, DataColorSpace, Layout, Transform8BitExecutor, TransformOptions};

/// Larger profiles are ignored.
const MAX_PROFILE: usize = 4 * 1024 * 1024;
/// Pixels converted at a time, so the scratch buffer stays small.
const RUN: usize = 4096 * 4;

pub(super) struct IccTransform(Arc<Transform8BitExecutor>);

impl IccTransform {
    /// `None` for a profile that is broken, too large or not for RGB pixels.
    pub(super) fn from_profile(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_PROFILE {
            return None;
        }
        let profile = ColorProfile::new_from_slice(bytes).ok()?;
        if profile.color_space != DataColorSpace::Rgb {
            return None;
        }
        profile
            .create_transform_8bit(
                Layout::Rgba,
                &ColorProfile::new_srgb(),
                Layout::Rgba,
                TransformOptions::default(),
            )
            .ok()
            .map(Self)
    }

    /// Convert straight-alpha RGBA8 pixels in place.
    pub(super) fn map_rgba(&self, rgba: &mut [u8]) {
        let mut scratch = [0u8; RUN];
        for run in rgba.chunks_mut(RUN) {
            let Some(out) = scratch.get_mut(..run.len()) else {
                return;
            };
            if self.0.transform(run, out).is_ok() {
                run.copy_from_slice(out);
            }
        }
    }
}

/// The profile a PNG carries.
#[cfg(test)]
pub(crate) fn icc_profile_png(bytes: &[u8]) -> Option<Vec<u8>> {
    use image::ImageDecoder as _;
    let mut decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    decoder.icc_profile().ok().flatten()
}

#[cfg(test)]
/// Build a minimal matrix/TRC sRGB-like profile for tests.
pub(crate) fn synthetic_srgb_profile() -> Vec<u8> {
    // Tags: rXYZ, gXYZ, bXYZ (D50-adapted sRGB primaries), rTRC/gTRC/bTRC gamma 2.2 curves.
    let mut bytes = vec![0u8; 132];
    bytes[8..12].copy_from_slice(&0x0430_0000_u32.to_be_bytes());
    bytes[36..40].copy_from_slice(b"acsp");
    bytes[16..20].copy_from_slice(b"RGB ");
    bytes[20..24].copy_from_slice(b"XYZ ");
    bytes[12..16].copy_from_slice(b"mntr");
    let tags: [([u8; 4], [f32; 3]); 3] = [
        (*b"rXYZ", [0.436_074, 0.222_504, 0.013_932]),
        (*b"gXYZ", [0.385_065, 0.716_905, 0.097_077]),
        (*b"bXYZ", [0.143_066, 0.060_615, 0.714_096]),
    ];
    let mut body = Vec::new();
    let mut entries = Vec::new();
    let base = 132 + 6 * 12;
    for (sig, xyz) in tags {
        let offset = base + body.len();
        body.extend_from_slice(b"XYZ ");
        body.extend_from_slice(&[0; 4]);
        for value in xyz {
            body.extend_from_slice(&((value * 65_536.0).round() as i32).to_be_bytes());
        }
        entries.push((sig, offset as u32, 20u32));
    }
    for sig in [*b"rTRC", *b"gTRC", *b"bTRC"] {
        let offset = base + body.len();
        body.extend_from_slice(b"curv");
        body.extend_from_slice(&[0; 4]);
        body.extend_from_slice(&1u32.to_be_bytes());
        let gamma = (2.2f32 * 256.0).round() as u16;
        body.extend_from_slice(&gamma.to_be_bytes());
        entries.push((sig, offset as u32, 14u32));
    }
    bytes[128..132].copy_from_slice(&(entries.len() as u32).to_be_bytes());
    for (sig, offset, size) in &entries {
        bytes.extend_from_slice(sig);
        bytes.extend_from_slice(&offset.to_be_bytes());
        bytes.extend_from_slice(&size.to_be_bytes());
    }
    bytes.extend_from_slice(&body);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_trc_profile_converts_into_srgb_range() {
        let profile = synthetic_srgb_profile();
        let transform = IccTransform::from_profile(&profile).expect("matrix profile parses");
        let mut pixels = vec![0u8, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255];
        transform.map_rgba(&mut pixels);
        assert!(
            pixels[0] < 30 && pixels[2] < 40,
            "red stays red: {pixels:?}"
        );
        assert!(pixels[8] > 245 && pixels[9] > 245 && pixels[10] > 245);
        let gray = pixels[4];
        assert!(gray.abs_diff(128) <= 4, "mid grey stays near mid: {gray}");
    }

    #[test]
    fn lut_based_and_malformed_profiles_are_ignored() {
        let mut lut = synthetic_srgb_profile();
        // Rename the gXYZ entry to A2B0 so the profile also carries a LUT tag.
        let entry = &mut lut[144..148];
        assert_eq!(entry, b"gXYZ");
        entry.copy_from_slice(b"A2B0");
        assert!(IccTransform::from_profile(&lut).is_none());
        assert!(IccTransform::from_profile(b"junk").is_none());
    }
}
