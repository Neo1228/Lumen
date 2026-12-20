//! BMP (DIB, 1-32 bits per pixel, bitfields, RLE4/RLE8) and ICO/CUR (PNG or DIB entries with an
//! AND mask) decoding to straight-alpha RGBA8.

use super::{DecodeError, DecodedImage, checked_dimensions, decode_png};

const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
const BI_RLE4: u32 = 2;
const BI_BITFIELDS: u32 = 3;
/// Core header (`BITMAPCOREHEADER`) size; its palette entries are 3 bytes.
const CORE_HEADER: usize = 12;
/// Smallest header that carries compression and palette fields.
const INFO_HEADER: usize = 40;
/// Smallest header whose fields include the alpha mask (`BITMAPV4HEADER`).
const V4_HEADER: usize = 108;
/// Largest palette a bit depth can index.
const MAX_PALETTE: usize = 256;
/// Directory entry size of an ICO file.
const ICO_ENTRY: usize = 16;

fn le16(bytes: &[u8], at: usize) -> Result<u16, DecodeError> {
    let part = bytes.get(at..at + 2).ok_or(DecodeError::Truncated)?;
    Ok(u16::from_le_bytes([part[0], part[1]]))
}

fn le32(bytes: &[u8], at: usize) -> Result<u32, DecodeError> {
    let part = bytes.get(at..at + 4).ok_or(DecodeError::Truncated)?;
    Ok(u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
}

/// One colour channel picked out of a pixel by a bit mask.
#[derive(Clone, Copy)]
struct Channel {
    mask: u32,
    shift: u32,
    max: u32,
}

impl Channel {
    fn new(mask: u32) -> Self {
        if mask == 0 {
            return Self {
                mask: 0,
                shift: 0,
                max: 0,
            };
        }
        let shift = mask.trailing_zeros();
        Self {
            mask,
            shift,
            max: mask >> shift,
        }
    }

    /// The channel scaled to 0..=255; an absent channel reads as `absent`.
    fn get(self, pixel: u32, absent: u8) -> u8 {
        if self.mask == 0 {
            return absent;
        }
        let value = (pixel & self.mask) >> self.shift;
        ((value * 255 + self.max / 2) / self.max.max(1)).min(255) as u8
    }
}

struct Dib {
    width: usize,
    height: usize,
    top_down: bool,
    bpp: u32,
    compression: u32,
    palette: Vec<[u8; 3]>,
    masks: [Channel; 4],
    /// Header family allows a real alpha channel in 32-bit pixels.
    alpha_header: bool,
    data_start: usize,
}

/// Decode a `.bmp` file.
pub(super) fn decode_bmp(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    if !bytes.starts_with(b"BM") {
        return Err(DecodeError::Malformed("BMP signature"));
    }
    let offset = le32(bytes, 10)? as usize;
    let dib = parse_dib(bytes, 14, Some(offset), false)?;
    let mut image = paint(bytes, &dib)?;
    if !dib.alpha_header || dib.bpp != 32 || dib.masks[3].mask == 0 {
        opaque(&mut image);
    }
    Ok(image)
}

/// Decode an `.ico` or `.cur` file: the largest entry, PNG or DIB.
pub(super) fn decode_ico(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    if le16(bytes, 0)? != 0 || !matches!(le16(bytes, 2)?, 1 | 2) {
        return Err(DecodeError::Malformed("ICO header"));
    }
    let count = usize::from(le16(bytes, 4)?);
    let mut best: Option<(u64, usize, usize)> = None;
    for index in 0..count {
        let at = 6 + index * ICO_ENTRY;
        let entry = bytes
            .get(at..at + ICO_ENTRY)
            .ok_or(DecodeError::Truncated)?;
        let side = |byte: u8| if byte == 0 { 256_u64 } else { u64::from(byte) };
        let score = side(entry[0]) * side(entry[1]) * 1000 + u64::from(le16(bytes, at + 6)?);
        let size = le32(bytes, at + 8)? as usize;
        let offset = le32(bytes, at + 12)? as usize;
        if best.is_none_or(|(top, _, _)| score > top) {
            best = Some((score, offset, size));
        }
    }
    let (_, offset, size) = best.ok_or(DecodeError::Malformed("empty ICO"))?;
    let end = offset
        .checked_add(size)
        .filter(|end| *end <= bytes.len())
        .ok_or(DecodeError::Truncated)?;
    let data = &bytes[offset..end];
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return decode_png(data);
    }
    let dib = parse_dib(data, 0, None, true)?;
    let mut image = paint(data, &dib)?;
    apply_and_mask(data, &dib, &mut image);
    Ok(image)
}

fn parse_dib(
    bytes: &[u8],
    at: usize,
    pixel_offset: Option<usize>,
    ico: bool,
) -> Result<Dib, DecodeError> {
    let header = le32(bytes, at)? as usize;
    let (width, raw_height, bpp, compression, clr_used) = if header == CORE_HEADER {
        (
            i64::from(le16(bytes, at + 4)?),
            i64::from(le16(bytes, at + 6)?),
            u32::from(le16(bytes, at + 10)?),
            BI_RGB,
            0usize,
        )
    } else if header >= INFO_HEADER {
        (
            i64::from(le32(bytes, at + 4)? as i32),
            i64::from(le32(bytes, at + 8)? as i32),
            u32::from(le16(bytes, at + 14)?),
            le32(bytes, at + 16)?,
            le32(bytes, at + 32)? as usize,
        )
    } else {
        return Err(DecodeError::Unsupported("BMP header"));
    };
    if !matches!(bpp, 1 | 2 | 4 | 8 | 16 | 24 | 32) {
        return Err(DecodeError::Unsupported("BMP bit depth"));
    }
    if !matches!(compression, BI_RGB | BI_RLE8 | BI_RLE4 | BI_BITFIELDS) {
        return Err(DecodeError::Unsupported("BMP compression"));
    }
    let top_down = raw_height < 0;
    let mut height = raw_height.unsigned_abs();
    if ico {
        height /= 2;
    }
    let (w, h) = checked_dimensions(
        u32::try_from(width).map_err(|_overflow| DecodeError::Dimensions)?,
        u32::try_from(height).map_err(|_overflow| DecodeError::Dimensions)?,
    )?;
    // Masks: inside a V3+ header, or right after a 40-byte one with BI_BITFIELDS.
    let mut mask_values = [0u32; 4];
    let mut after = at + header;
    if compression == BI_BITFIELDS {
        let (base, count) = if header >= 52 {
            (at + 40, if header >= 56 { 4 } else { 3 })
        } else {
            after += 12;
            (at + header, 3)
        };
        for (slot, value) in mask_values.iter_mut().enumerate().take(count) {
            *value = le32(bytes, base + slot * 4)?;
        }
    } else if bpp == 16 {
        mask_values = [0x7C00, 0x03E0, 0x001F, 0];
    } else if bpp == 32 {
        mask_values = [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0];
        if header >= V4_HEADER {
            mask_values[3] = le32(bytes, at + 52).unwrap_or(0xFF00_0000);
        } else if ico {
            // Icons keep their alpha in the fourth byte of 32-bit pixels.
            mask_values[3] = 0xFF00_0000;
        }
    }
    let mut palette = Vec::new();
    if bpp <= 8 {
        let entry = if header == CORE_HEADER { 3 } else { 4 };
        let count = if clr_used == 0 || clr_used > MAX_PALETTE {
            1usize << bpp
        } else {
            clr_used
        };
        for index in 0..count {
            let slot = bytes
                .get(after + index * entry..after + index * entry + 3)
                .ok_or(DecodeError::Truncated)?;
            palette.push([slot[2], slot[1], slot[0]]);
        }
        after += count * entry;
    }
    Ok(Dib {
        width: w,
        height: h,
        top_down,
        bpp,
        compression,
        palette,
        masks: mask_values.map(Channel::new),
        alpha_header: header >= V4_HEADER || compression == BI_BITFIELDS || ico,
        data_start: pixel_offset.unwrap_or(after),
    })
}

fn paint(bytes: &[u8], dib: &Dib) -> Result<DecodedImage, DecodeError> {
    let (w, h) = (dib.width, dib.height);
    let mut rgba = vec![0u8; w * h * 4];
    let data = bytes.get(dib.data_start..).ok_or(DecodeError::Truncated)?;
    let row_of = |y: usize| if dib.top_down { y } else { h - 1 - y };
    match dib.compression {
        BI_RLE8 | BI_RLE4 => {
            let indices = rle_indices(data, w, h, dib.compression == BI_RLE4)?;
            for y in 0..h {
                for x in 0..w {
                    let colour = dib
                        .palette
                        .get(usize::from(indices[y * w + x]))
                        .copied()
                        .unwrap_or([0, 0, 0]);
                    let at = (row_of(y) * w + x) * 4;
                    rgba[at..at + 4].copy_from_slice(&[colour[0], colour[1], colour[2], 255]);
                }
            }
        }
        _ => {
            let stride = (w * dib.bpp as usize).div_ceil(32) * 4;
            for y in 0..h {
                let row = data
                    .get(y * stride..y * stride + stride)
                    .ok_or(DecodeError::Truncated)?;
                let out = row_of(y) * w * 4;
                for x in 0..w {
                    let pixel = read_pixel(row, x, dib);
                    rgba[out + x * 4..out + x * 4 + 4].copy_from_slice(&pixel);
                }
            }
        }
    }
    Ok(DecodedImage {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

/// One pixel of a stored row as RGBA.
fn read_pixel(row: &[u8], x: usize, dib: &Dib) -> [u8; 4] {
    match dib.bpp {
        1 | 2 | 4 | 8 => {
            let bits = dib.bpp as usize;
            let bit_at = x * bits;
            let byte = row.get(bit_at / 8).copied().unwrap_or(0);
            let shift = 8 - bits - (bit_at % 8);
            let index = (usize::from(byte) >> shift) & ((1 << bits) - 1);
            let [r, g, b] = dib.palette.get(index).copied().unwrap_or([0, 0, 0]);
            [r, g, b, 255]
        }
        16 => {
            let at = x * 2;
            let value = u32::from(u16::from_le_bytes([row[at], row[at + 1]]));
            masked(value, dib)
        }
        24 => {
            let at = x * 3;
            [row[at + 2], row[at + 1], row[at], 255]
        }
        _ => {
            let at = x * 4;
            let value = u32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
            masked(value, dib)
        }
    }
}

fn masked(value: u32, dib: &Dib) -> [u8; 4] {
    let [r, g, b, a] = dib.masks;
    [
        r.get(value, 0),
        g.get(value, 0),
        b.get(value, 0),
        a.get(value, 255),
    ]
}

/// Decode RLE8 / RLE4 data to palette indices, row 0 being the first stored (bottom) row.
fn rle_indices(data: &[u8], w: usize, h: usize, four_bit: bool) -> Result<Vec<u8>, DecodeError> {
    let mut out = vec![0u8; w * h];
    let (mut x, mut y, mut at) = (0usize, 0usize, 0usize);
    let put = |out: &mut Vec<u8>, x: usize, y: usize, index: u8| {
        if x < w && y < h {
            out[y * w + x] = index;
        }
    };
    while at + 1 < data.len() && y < h {
        let (count, value) = (usize::from(data[at]), data[at + 1]);
        at += 2;
        if count > 0 {
            for step in 0..count {
                let index = if four_bit {
                    if step % 2 == 0 {
                        value >> 4
                    } else {
                        value & 15
                    }
                } else {
                    value
                };
                put(&mut out, x, y, index);
                x += 1;
            }
            continue;
        }
        match value {
            0 => {
                x = 0;
                y += 1;
            }
            1 => break,
            2 => {
                let dx = usize::from(*data.get(at).ok_or(DecodeError::Truncated)?);
                let dy = usize::from(*data.get(at + 1).ok_or(DecodeError::Truncated)?);
                x += dx;
                y += dy;
                at += 2;
            }
            run => {
                let run = usize::from(run);
                let bytes = if four_bit { run.div_ceil(2) } else { run };
                let literal = data.get(at..at + bytes).ok_or(DecodeError::Truncated)?;
                for step in 0..run {
                    let index = if four_bit {
                        let byte = literal[step / 2];
                        if step % 2 == 0 { byte >> 4 } else { byte & 15 }
                    } else {
                        literal[step]
                    };
                    put(&mut out, x, y, index);
                    x += 1;
                }
                at += bytes + (bytes % 2);
            }
        }
    }
    Ok(out)
}

fn opaque(image: &mut DecodedImage) {
    for pixel in image.rgba.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
}

/// Apply an ICO entry's 1-bit AND mask when the pixels carry no alpha of their own.
fn apply_and_mask(data: &[u8], dib: &Dib, image: &mut DecodedImage) {
    let has_alpha = dib.bpp == 32
        && image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0);
    if has_alpha {
        return;
    }
    let (w, h) = (dib.width, dib.height);
    let colour_bytes = (w * dib.bpp as usize).div_ceil(32) * 4 * h;
    let mask_start = dib.data_start + colour_bytes;
    let stride = w.div_ceil(32) * 4;
    for y in 0..h {
        let Some(row) = data.get(mask_start + y * stride..mask_start + y * stride + stride) else {
            opaque(image);
            return;
        };
        let out_row = h - 1 - y;
        for x in 0..w {
            let hidden = row[x / 8] & (0x80 >> (x % 8)) != 0;
            image.rgba[(out_row * w + x) * 4 + 3] = if hidden { 0 } else { 255 };
        }
    }
    if dib.bpp == 32
        && !image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0)
    {
        opaque(image);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bmp(header: &[u8], palette: &[u8], pixels: &[u8]) -> Vec<u8> {
        let offset = 14 + header.len() + palette.len();
        let mut out = b"BM".to_vec();
        out.extend(((offset + pixels.len()) as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend((offset as u32).to_le_bytes());
        out.extend(header);
        out.extend(palette);
        out.extend(pixels);
        out
    }

    fn info_header(w: i32, h: i32, bpp: u16, compression: u32) -> Vec<u8> {
        let mut out = 40u32.to_le_bytes().to_vec();
        out.extend(w.to_le_bytes());
        out.extend(h.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(bpp.to_le_bytes());
        out.extend(compression.to_le_bytes());
        out.extend([0; 20]);
        out
    }

    #[test]
    fn bottom_up_24_bit_rows_flip_and_swap_channels() {
        // Rows are 6 bytes padded to 8: bottom row (blue, green) first.
        let pixels = [255, 0, 0, 0, 255, 0, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0];
        let image = decode_bmp(&bmp(&info_header(2, 2, 24, BI_RGB), &[], &pixels)).expect("bmp");
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(&image.rgba[..4], &[255, 0, 0, 255], "top-left is red");
        assert_eq!(&image.rgba[4..8], &[255, 255, 255, 255]);
        assert_eq!(&image.rgba[8..12], &[0, 0, 255, 255]);
    }

    #[test]
    fn one_bit_palette_top_down_and_bitfield_alpha() {
        let palette = [0, 0, 0, 0, 0, 255, 0, 0];
        let one_bit = bmp(
            &info_header(2, -1, 1, BI_RGB),
            &palette,
            &[0b0100_0000, 0, 0, 0],
        );
        let image = decode_bmp(&one_bit).expect("1bpp");
        assert_eq!(&image.rgba[..4], &[0, 0, 0, 255]);
        assert_eq!(
            &image.rgba[4..8],
            &[0, 255, 0, 255],
            "palette entry 1 is stored BGR"
        );
        let mut header = info_header(1, 1, 32, BI_BITFIELDS);
        header.extend(0x00FF_0000u32.to_le_bytes());
        header.extend(0x0000_FF00u32.to_le_bytes());
        header.extend(0x0000_00FFu32.to_le_bytes());
        let image = decode_bmp(&bmp(&header, &[], &[1, 2, 3, 128])).expect("bitfields");
        assert_eq!(&image.rgba[..4], &[3, 2, 1, 255], "no alpha mask: opaque");
    }

    #[test]
    fn rle8_runs_and_hostile_input() {
        let palette = [0, 0, 0, 0, 255, 255, 255, 0];
        let rle = [2, 1, 0, 0, 2, 0, 0, 1];
        let mut header = info_header(2, 2, 8, BI_RLE8);
        header[32] = 2;
        let image = decode_bmp(&bmp(&header, &palette, &rle)).expect("rle");
        assert_eq!(
            &image.rgba[8..12],
            &[255, 255, 255, 255],
            "first run is the bottom row"
        );
        assert_eq!(&image.rgba[..4], &[0, 0, 0, 255]);
        assert!(decode_bmp(b"BM").is_err());
        assert!(decode_bmp(&bmp(&info_header(i32::MAX, 1, 24, BI_RGB), &[], &[])).is_err());
        assert!(decode_bmp(&bmp(&info_header(4, 4, 24, BI_RGB), &[], &[0; 4])).is_err());
    }

    #[test]
    fn ico_with_a_dib_entry_uses_the_and_mask_and_largest_entry() {
        let mut header = info_header(2, 4, 24, BI_RGB);
        header[0..4].copy_from_slice(&40u32.to_le_bytes());
        // 2x2 colour rows (6 bytes padded to 8) then AND mask rows (4 bytes each): hide top-left.
        let colour = [9u8; 16];
        let mask = [0b1000_0000, 0, 0, 0, 0, 0, 0, 0];
        let mut entry = header;
        entry.extend(colour);
        entry.extend(mask);
        let mut ico = vec![0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 24, 0];
        ico.extend((entry.len() as u32).to_le_bytes());
        ico.extend(22u32.to_le_bytes());
        ico.extend(&entry);
        let image = decode_ico(&ico).expect("ico");
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(
            image.rgba[11], 0,
            "masked pixel (bottom-left) is transparent"
        );
        assert_eq!(image.rgba[3], 255);
        assert!(decode_ico(&ico[..10]).is_err());
    }

    #[test]
    fn the_bundled_fixtures_decode() {
        let bmp = decode_bmp(include_bytes!("../../tests/fixtures/gradient.bmp")).expect("bmp");
        assert_eq!((bmp.width, bmp.height), (96, 64));
        let corner = |x: usize, y: usize| &bmp.rgba[(y * 96 + x) * 4..(y * 96 + x) * 4 + 3];
        assert_eq!(corner(0, 0)[0], 0, "red grows to the right");
        assert_eq!(corner(95, 0)[0], 255);
        assert_eq!(corner(0, 0)[1], 255, "green fades toward the bottom");
        assert_eq!(corner(0, 63)[1], 0);
        let ico = decode_ico(include_bytes!("../../tests/fixtures/mark.ico")).expect("ico");
        assert_eq!((ico.width, ico.height), (48, 48), "the largest entry wins");
        assert_eq!(ico.rgba[3], 0, "outside the disc is transparent");
        assert_eq!(ico.rgba[(24 * 48 + 24) * 4 + 3], 255);
    }
}
