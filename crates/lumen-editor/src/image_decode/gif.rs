//! First-frame GIF decoding: logical screen, global or local colour table, transparency from the
//! graphic control extension, interlace reordering and LZW decompression into RGBA8.

use super::{DecodeError, DecodedImage, checked_dimensions};

fn le16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes([
        *bytes.get(at)?,
        *bytes.get(at + 1)?,
    ])))
}

const MAX_CODES: usize = 4096;

struct LzwBits<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    bits: u8,
}

impl LzwBits<'_> {
    fn read(&mut self, width: u8) -> Option<u16> {
        while self.bits < width {
            let byte = *self.data.get(self.pos)?;
            self.pos += 1;
            self.acc |= u32::from(byte) << self.bits;
            self.bits += 8;
        }
        let mask = (1u32 << width) - 1;
        let code = (self.acc & mask) as u16;
        self.acc >>= width;
        self.bits -= width;
        Some(code)
    }
}

/// Expand a dictionary code into `stack` (reversed), returning the count and first byte.
fn expand(
    mut code: u16,
    clear: u16,
    end: u16,
    next: u16,
    prefix: &[u16; MAX_CODES],
    suffix: &[u8; MAX_CODES],
    stack: &mut [u8; MAX_CODES],
) -> Result<(usize, u8), DecodeError> {
    let mut top = 0usize;
    loop {
        if code < clear {
            if top >= MAX_CODES {
                return Err(DecodeError::Malformed("GIF LZW chain"));
            }
            stack[top] = code as u8;
            top += 1;
            return Ok((top, code as u8));
        }
        if code <= end || code >= next || top >= MAX_CODES {
            return Err(DecodeError::Malformed("GIF LZW code"));
        }
        stack[top] = suffix[usize::from(code)];
        top += 1;
        code = prefix[usize::from(code)];
    }
}

fn lzw_decode(min: u8, data: &[u8], expected: usize) -> Result<Vec<u8>, DecodeError> {
    if !(2..=8).contains(&min) {
        return Err(DecodeError::Malformed("GIF LZW code size"));
    }
    let clear = 1u16 << min;
    let end = clear + 1;
    let mut next = end + 1;
    let mut width = min + 1;
    let mut prefix = [0u16; MAX_CODES];
    let mut suffix = [0u8; MAX_CODES];
    let mut stack = [0u8; MAX_CODES];
    let mut bits = LzwBits {
        data,
        pos: 0,
        acc: 0,
        bits: 0,
    };
    let mut out = Vec::with_capacity(expected.min(1 << 20));
    let mut prev: Option<u16> = None;
    while out.len() < expected {
        let Some(code) = bits.read(width) else {
            break;
        };
        if code == clear {
            width = min + 1;
            next = end + 1;
            prev = None;
            continue;
        }
        if code == end {
            break;
        }
        if code >= next {
            if code != next {
                return Err(DecodeError::Malformed("GIF LZW code"));
            }
            let Some(previous) = prev else {
                return Err(DecodeError::Malformed("GIF LZW start"));
            };
            let (top, first) = expand(previous, clear, end, next, &prefix, &suffix, &mut stack)?;
            for index in (0..top).rev() {
                if out.len() < expected {
                    out.push(stack[index]);
                }
            }
            if out.len() < expected {
                out.push(first);
            }
            if usize::from(next) < MAX_CODES {
                prefix[usize::from(next)] = previous;
                suffix[usize::from(next)] = first;
                next += 1;
                if next == (1u16 << width) && width < 12 {
                    width += 1;
                }
            }
            prev = Some(code);
            continue;
        }
        let (top, first) = expand(code, clear, end, next, &prefix, &suffix, &mut stack)?;
        for index in (0..top).rev() {
            if out.len() < expected {
                out.push(stack[index]);
            }
        }
        if let Some(previous) = prev
            && usize::from(next) < MAX_CODES
        {
            prefix[usize::from(next)] = previous;
            suffix[usize::from(next)] = first;
            next += 1;
            if next == (1u16 << width) && width < 12 {
                width += 1;
            }
        }
        prev = Some(code);
    }
    if out.len() < expected {
        return Err(DecodeError::Truncated);
    }
    Ok(out)
}

fn read_color_table(bytes: &[u8], at: &mut usize, packed: u8) -> Result<Vec<[u8; 3]>, DecodeError> {
    let entries = 1usize << ((packed & 0x07) + 1);
    let size = entries * 3;
    let slice = bytes.get(*at..*at + size).ok_or(DecodeError::Truncated)?;
    *at += size;
    Ok(slice
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect())
}

fn skip_sub_blocks(bytes: &[u8], at: &mut usize) -> Result<(), DecodeError> {
    loop {
        let size = usize::from(*bytes.get(*at).ok_or(DecodeError::Truncated)?);
        *at += 1;
        if size == 0 {
            return Ok(());
        }
        *at = (*at).checked_add(size).ok_or(DecodeError::Truncated)?;
        if *at > bytes.len() {
            return Err(DecodeError::Truncated);
        }
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    if bytes.len() < 13 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Err(DecodeError::Malformed("GIF header"));
    }
    let screen_w = le16(bytes, 6).ok_or(DecodeError::Truncated)? as u32;
    let screen_h = le16(bytes, 8).ok_or(DecodeError::Truncated)? as u32;
    let (width, height) = checked_dimensions(screen_w, screen_h)?;
    let packed = bytes[10];
    let background = bytes[11];
    let mut pos = 13usize;
    let global = if packed & 0x80 != 0 {
        Some(read_color_table(bytes, &mut pos, packed)?)
    } else {
        None
    };
    let mut transparent: Option<u8> = None;
    let mut canvas = vec![0u8; width * height * 4];
    if let Some(table) = &global
        && let Some(entry) = table.get(usize::from(background))
    {
        for pixel in canvas.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(entry);
            pixel[3] = 255;
        }
    }
    loop {
        let introducer = *bytes.get(pos).ok_or(DecodeError::Truncated)?;
        pos += 1;
        match introducer {
            0x21 => {
                let label = *bytes.get(pos).ok_or(DecodeError::Truncated)?;
                pos += 1;
                if label == 0xF9 {
                    let size = usize::from(*bytes.get(pos).ok_or(DecodeError::Truncated)?);
                    if size < 4 || pos + 1 + size > bytes.len() {
                        return Err(DecodeError::Truncated);
                    }
                    let flags = bytes[pos + 1];
                    let index = bytes[pos + 4];
                    transparent = (flags & 0x01 != 0).then_some(index);
                }
                skip_sub_blocks(bytes, &mut pos)?;
            }
            0x2C => {
                if pos + 9 > bytes.len() {
                    return Err(DecodeError::Truncated);
                }
                let left = le16(bytes, pos).ok_or(DecodeError::Truncated)?;
                let top = le16(bytes, pos + 2).ok_or(DecodeError::Truncated)?;
                let frame_w = le16(bytes, pos + 4).ok_or(DecodeError::Truncated)? as u32;
                let frame_h = le16(bytes, pos + 6).ok_or(DecodeError::Truncated)? as u32;
                let image_packed = bytes[pos + 8];
                pos += 9;
                let local = if image_packed & 0x80 != 0 {
                    Some(read_color_table(bytes, &mut pos, image_packed)?)
                } else {
                    None
                };
                let palette = local.as_ref().or(global.as_ref());
                let Some(palette) = palette else {
                    return Err(DecodeError::Malformed("GIF colour table"));
                };
                let interlaced = image_packed & 0x40 != 0;
                let min = *bytes.get(pos).ok_or(DecodeError::Truncated)?;
                pos += 1;
                let mut data = Vec::new();
                loop {
                    let size = usize::from(*bytes.get(pos).ok_or(DecodeError::Truncated)?);
                    pos += 1;
                    if size == 0 {
                        break;
                    }
                    let chunk = bytes.get(pos..pos + size).ok_or(DecodeError::Truncated)?;
                    data.extend_from_slice(chunk);
                    pos += size;
                }
                let (frame_w_usize, frame_h_usize) = checked_dimensions(frame_w, frame_h)?;
                let indices = lzw_decode(min, &data, frame_w_usize * frame_h_usize)?;
                let mut rows: Vec<usize> = Vec::with_capacity(frame_h_usize);
                if interlaced {
                    for (start, step) in [(0usize, 8usize), (4, 8), (2, 4), (1, 2)] {
                        rows.extend((start..frame_h_usize).step_by(step));
                    }
                } else {
                    rows.extend(0..frame_h_usize);
                }
                for (source_row, &target_row) in rows.iter().enumerate() {
                    let y = top + target_row;
                    if y >= height {
                        continue;
                    }
                    for source_x in 0..frame_w_usize {
                        let x = left + source_x;
                        if x >= width {
                            continue;
                        }
                        let index = indices[source_row * frame_w_usize + source_x];
                        let out = (y * width + x) * 4;
                        if transparent == Some(index) {
                            canvas[out..out + 4].fill(0);
                            continue;
                        }
                        let entry = palette
                            .get(usize::from(index))
                            .copied()
                            .unwrap_or([0, 0, 0]);
                        canvas[out] = entry[0];
                        canvas[out + 1] = entry[1];
                        canvas[out + 2] = entry[2];
                        canvas[out + 3] = 255;
                    }
                }
                return Ok(DecodedImage {
                    width: screen_w,
                    height: screen_h,
                    rgba: canvas,
                });
            }
            0x3B => return Err(DecodeError::Malformed("GIF without an image")),
            _ => return Err(DecodeError::Malformed("GIF block")),
        }
    }
}
