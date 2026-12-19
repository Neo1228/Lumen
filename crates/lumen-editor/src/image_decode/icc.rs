//! Embedded ICC profile parsing and matrix/TRC colour conversion to sRGB, plus profile extraction
//! from PNG (`iCCP`), JPEG (`APP2`) and WebP (`ICCP`) containers. LUT-based profiles, non-RGB
//! profiles and malformed data are ignored gracefully: the pixels are shown unchanged.

/// Largest ICC profile accepted from any container.
const MAX_PROFILE_BYTES: usize = 4 * 1024 * 1024;

/// One channel's tone reproduction curve from a matrix/TRC profile.
#[derive(Clone, Debug)]
enum Trc {
    Identity,
    Gamma(f32),
    Table(Vec<f32>),
    Param { kind: u8, params: [f32; 7] },
}

impl Trc {
    fn eval(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Self::Identity => x,
            Self::Gamma(g) => x.powf(*g),
            Self::Table(table) => {
                if table.is_empty() {
                    return x;
                }
                let pos = x * (table.len() - 1) as f32;
                let low = (pos.floor() as usize).min(table.len() - 1);
                let high = (low + 1).min(table.len() - 1);
                let t = pos - low as f32;
                table[low] * (1.0 - t) + table[high] * t
            }
            Self::Param { kind, params } => {
                let [g, a, b, c, d, e, f] = *params;
                let threshold = if a.abs() > 1e-9 {
                    -b / a
                } else {
                    f32::INFINITY
                };
                match kind {
                    0 => x.powf(g),
                    1 => {
                        if x >= threshold {
                            (a * x + b).max(0.0).powf(g)
                        } else {
                            0.0
                        }
                    }
                    2 => {
                        if x >= threshold {
                            (a * x + b).max(0.0).powf(g) + c
                        } else {
                            c
                        }
                    }
                    3 => {
                        if x >= d {
                            (a * x + b).max(0.0).powf(g)
                        } else {
                            c * x
                        }
                    }
                    _ => {
                        if x >= d {
                            (a * x + b).max(0.0).powf(g) + e
                        } else {
                            c * x + f
                        }
                    }
                }
            }
        }
    }
}

/// A parsed matrix/TRC RGB profile reduced to the transform that maps its device RGB to sRGB.
#[derive(Clone, Debug)]
pub struct IccTransform {
    trc: [Trc; 3],
    /// Device-linear RGB to sRGB-linear RGB (PCS D50 adapted to D65 and converted).
    matrix: [[f32; 3]; 3],
}

/// Bradford adaptation matrix from ICC PCS D50 white to sRGB D65 white, row-major.
const D50_TO_D65: [[f32; 3]; 3] = [
    [0.955_473_6, -0.023_098_8, 0.063_259_1],
    [-0.028_369_6, 1.009_945_4, 0.021_041_8],
    [0.012_257_6, -0.020_507_5, 1.330_365_6],
];

/// sRGB linear RGB from CIE XYZ (D65), row-major.
const XYZ_TO_SRGB: [[f32; 3]; 3] = [
    [3.240_454_2, -1.537_138_5, -0.498_535_7],
    [-0.969_266, 1.876_010_8, 0.041_556],
    [0.055_643_4, -0.204_025_9, 1.057_225_2],
];

fn mul(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0f32; 3]; 3];
    for (row, slot) in out.iter_mut().enumerate() {
        for (col, cell) in slot.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[row][k] * b[k][col]).sum();
        }
    }
    out
}

fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn s15f16(bytes: &[u8], at: usize) -> Option<f32> {
    Some(be_u32(bytes, at)? as i32 as f32 / 65_536.0)
}

fn tag<'a>(bytes: &'a [u8], sig: &[u8; 4]) -> Option<&'a [u8]> {
    if bytes.len() < 132 || bytes.get(36..40)? != b"acsp" {
        return None;
    }
    // Header colour space must be RGB and PCS must be XYZ for a matrix/TRC profile.
    if bytes.get(16..20)? != b"RGB " || bytes.get(20..24)? != b"XYZ " {
        return None;
    }
    let count = be_u32(bytes, 128)? as usize;
    if count > 256 {
        return None;
    }
    for index in 0..count {
        let entry = 132 + index * 12;
        let entry_sig = bytes.get(entry..entry + 4)?;
        if entry_sig == sig {
            let offset = be_u32(bytes, entry + 4)? as usize;
            let size = be_u32(bytes, entry + 8)? as usize;
            let end = offset.checked_add(size)?;
            return bytes.get(offset..end);
        }
    }
    None
}

fn xyz_tag(data: &[u8]) -> Option<[f32; 3]> {
    if data.get(0..4)? != b"XYZ " {
        return None;
    }
    Some([s15f16(data, 8)?, s15f16(data, 12)?, s15f16(data, 16)?])
}

fn trc_tag(data: &[u8]) -> Option<Trc> {
    match data.get(0..4)? {
        b"curv" => {
            let count = be_u32(data, 8)? as usize;
            if count == 0 {
                return Some(Trc::Identity);
            }
            if count == 1 {
                return Some(Trc::Gamma(f32::from(be_u16(data, 12)?) / 256.0));
            }
            if count > 65_536 || data.len() < 12 + count * 2 {
                return None;
            }
            let mut table = Vec::with_capacity(count);
            for index in 0..count {
                let value = f32::from(be_u16(data, 12 + index * 2)?) / 65_535.0;
                table.push(value);
            }
            Some(Trc::Table(table))
        }
        b"para" => {
            let kind = be_u16(data, 8)? as u8;
            if kind > 4 {
                return None;
            }
            let needed = match kind {
                0 => 1,
                1 => 3,
                2 => 4,
                3 => 5,
                _ => 7,
            };
            let mut params = [0.0f32; 7];
            params[0] = 1.0;
            for (index, slot) in params.iter_mut().take(needed).enumerate() {
                *slot = s15f16(data, 12 + index * 4)?;
            }
            Some(Trc::Param { kind, params })
        }
        _ => None,
    }
}

impl IccTransform {
    /// Parse an embedded profile. Returns `None` for LUT-based, non-RGB or malformed profiles.
    pub fn from_profile(bytes: &[u8]) -> Option<Self> {
        if bytes.len() < 132 || bytes.len() > MAX_PROFILE_BYTES {
            return None;
        }
        if bytes.get(36..40)? != b"acsp" {
            return None;
        }
        if bytes.get(16..20)? != b"RGB " || bytes.get(20..24)? != b"XYZ " {
            return None;
        }
        // LUT-based profiles are recognised and skipped: only matrix/TRC profiles are converted.
        if tag(bytes, b"A2B0").is_some() || tag(bytes, b"B2A0").is_some() {
            return None;
        }
        let r = xyz_tag(tag(bytes, b"rXYZ")?)?;
        let g = xyz_tag(tag(bytes, b"gXYZ")?)?;
        let b = xyz_tag(tag(bytes, b"bXYZ")?)?;
        let trc = [
            trc_tag(tag(bytes, b"rTRC")?)?,
            trc_tag(tag(bytes, b"gTRC")?)?,
            trc_tag(tag(bytes, b"bTRC")?)?,
        ];
        // Matrix maps linear RGB to PCS XYZ: columns are the primaries.
        let to_pcs = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
        if to_pcs
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 8.0)
        {
            return None;
        }
        let matrix = mul(XYZ_TO_SRGB, mul(D50_TO_D65, to_pcs));
        Some(Self { trc, matrix })
    }

    fn encode_srgb(linear: f32) -> u8 {
        let v = if linear <= 0.003_130_8 {
            12.92 * linear
        } else {
            1.055 * linear.max(0.0).powf(1.0 / 2.4) - 0.055
        };
        (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
    }

    /// Convert one straight-alpha RGBA pixel in place.
    pub fn map_pixel(&self, pixel: &mut [u8]) {
        let [r, g, b, _] = [pixel[0], pixel[1], pixel[2], pixel[3]];
        let lin = [
            self.trc[0].eval(f32::from(r) / 255.0),
            self.trc[1].eval(f32::from(g) / 255.0),
            self.trc[2].eval(f32::from(b) / 255.0),
        ];
        for (row, channel) in self.matrix.iter().zip(0..3) {
            let value = row[0] * lin[0] + row[1] * lin[1] + row[2] * lin[2];
            pixel[channel] = Self::encode_srgb(value);
        }
    }

    /// Convert a straight-alpha RGBA8 buffer in place.
    pub fn map_rgba(&self, rgba: &mut [u8]) {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            self.map_pixel(pixel);
        }
    }
}

fn u16_be(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(be_u16(bytes, at)?))
}

/// ICC profile bytes from a JPEG's `APP2` `ICC_PROFILE` segments, in sequence order.
pub fn icc_profile_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2usize;
    let mut chunks: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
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
        let length = u16_be(bytes, at + 2)?;
        if length < 2 {
            break;
        }
        let end = at + 2 + length;
        if marker == 0xE2
            && let Some(segment) = bytes.get(at + 4..end)
            && let Some(rest) = segment.strip_prefix(b"ICC_PROFILE\0")
            && rest.len() >= 2
        {
            let sequence = rest[0];
            let count = rest[1];
            if count > 0 && sequence >= 1 && sequence <= count && chunks.len() < 256 {
                // Keep the first copy of each sequence number.
                if !chunks.iter().any(|(seq, _)| *seq == sequence) {
                    let data = &rest[2..];
                    total = total.saturating_add(data.len());
                    if total > MAX_PROFILE_BYTES {
                        return None;
                    }
                    chunks.push((sequence, data.to_vec()));
                }
            }
        }
        at = end;
    }
    if chunks.is_empty() {
        return None;
    }
    chunks.sort_by_key(|(seq, _)| *seq);
    let mut profile = Vec::with_capacity(total);
    for (_, data) in chunks {
        profile.extend_from_slice(&data);
    }
    Some(profile)
}

fn riff_chunks(bytes: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        let header = bytes.get(pos..pos.checked_add(8)?)?;
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let start = pos + 8;
        let end = start.saturating_add(size).min(bytes.len());
        pos = start.saturating_add(size).saturating_add(size & 1);
        Some((
            [header[0], header[1], header[2], header[3]],
            &bytes[start..end],
        ))
    })
}

/// ICC profile bytes from a WebP RIFF `ICCP` chunk.
pub fn icc_profile_webp(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let declared = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let end = declared.saturating_add(8).clamp(12, bytes.len());
    for (tag, data) in riff_chunks(&bytes[12..end]) {
        if &tag == b"ICCP" && !data.is_empty() && data.len() <= MAX_PROFILE_BYTES {
            return Some(data.to_vec());
        }
    }
    None
}

/// ICC profile bytes from a PNG `iCCP` chunk (zlib-compressed profile).
pub fn icc_profile_png(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut at = 8usize;
    while at + 8 <= bytes.len() {
        let length = be_u32(bytes, at)? as usize;
        let kind = bytes.get(at + 4..at + 8)?;
        let start = at + 8;
        let end = start.checked_add(length)?;
        let data = bytes.get(start..end)?;
        if kind == b"iCCP" {
            let name_end = data.iter().position(|&b| b == 0)?;
            if name_end == 0 || name_end > 79 || data.get(name_end + 1) != Some(&0) {
                return None;
            }
            let profile =
                super::png::inflate_zlib(data.get(name_end + 2..)?, MAX_PROFILE_BYTES).ok()?;
            return (!profile.is_empty()).then_some(profile);
        }
        if kind == b"IDAT" || kind == b"IEND" {
            break;
        }
        at = end.checked_add(4)?;
    }
    None
}

/// ICC profile bytes embedded in a JPEG, PNG or WebP file.
pub fn icc_profile(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.starts_with(&[0xFF, 0xD8]) {
        icc_profile_jpeg(bytes)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        icc_profile_png(bytes)
    } else {
        icc_profile_webp(bytes)
    }
}

/// Apply the embedded profile of a JPEG, PNG or WebP to RGBA pixels; absent, LUT-based or
/// malformed profiles leave the pixels untouched.
pub fn apply_embedded_icc(bytes: &[u8], rgba: &mut [u8]) {
    let Some(profile) = icc_profile(bytes) else {
        return;
    };
    let Some(transform) = IccTransform::from_profile(&profile) else {
        return;
    };
    transform.map_rgba(rgba);
}

#[cfg(test)]
/// Build a minimal matrix/TRC sRGB-like profile for tests.
pub(crate) fn synthetic_srgb_profile() -> Vec<u8> {
    // Tags: rXYZ, gXYZ, bXYZ (D50-adapted sRGB primaries), rTRC/gTRC/bTRC gamma 2.2 curves.
    let mut bytes = vec![0u8; 132];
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
        let mut pixels = vec![10, 20, 30, 255];
        apply_embedded_icc(&pixels.clone(), &mut pixels);
        assert_eq!(pixels, [10, 20, 30, 255]);
    }
}
