//! Scanline filters, interlacing and pixel expansion.

use super::*;

pub(super) fn allocate_raw_size(header: Header) -> Result<usize, DecodeError> {
    let bits = header.bits_per_pixel();
    let row = |w: usize| (w * bits).div_ceil(8);
    if header.interlace == 0 {
        let stride = row(header.width as usize)
            .checked_add(1)
            .ok_or(DecodeError::Dimensions)?;
        return stride
            .checked_mul(header.height as usize)
            .ok_or(DecodeError::Dimensions);
    }
    let mut total = 0usize;
    for (x0, y0, dx, dy) in PASSES {
        let pw = (0..header.width as usize).skip(x0).step_by(dx).count();
        let ph = (0..header.height as usize).skip(y0).step_by(dy).count();
        if pw == 0 || ph == 0 {
            continue;
        }
        let stride = row(pw).checked_add(1).ok_or(DecodeError::Dimensions)?;
        total = total
            .checked_add(stride.checked_mul(ph).ok_or(DecodeError::Dimensions)?)
            .ok_or(DecodeError::Dimensions)?;
    }
    Ok(total)
}

pub(super) const PASSES: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

pub(super) struct RawPixels<'a> {
    pub(super) row: &'a [u8],
    pub(super) depth: u8,
    pub(super) channels: usize,
    pub(super) palette: &'a [u8],
    pub(super) trns: &'a [u8],
}

pub(super) fn decode_raw(
    header: &Header,
    width: u32,
    height: u32,
    compressed: &[u8],
    palette: &[u8],
    trns: &[u8],
) -> Result<DecodedImage, DecodeError> {
    let (w, h) = checked_dimensions(width, height)?;
    if header.color == 3 && palette.is_empty() {
        return Err(DecodeError::Malformed("PNG palette missing"));
    }
    let mut frame = Header {
        width,
        height,
        ..*header
    };
    let expected = allocate_raw_size(frame)?;
    let raw = inflate_zlib(compressed, expected)?;
    if raw.len() != expected {
        return Err(DecodeError::Truncated);
    }
    let mut rgba = vec![0u8; w * h * 4];
    let channels = frame
        .channels()
        .ok_or(DecodeError::Malformed("PNG colour type"))?;
    let bpp = frame.bits_per_pixel().div_ceil(8).max(1);
    let mut pos = 0usize;
    let passes: Vec<(usize, usize, usize, usize)> = if frame.interlace == 0 {
        vec![(0, 0, 1, 1)]
    } else {
        PASSES.to_vec()
    };
    for (x0, y0, dx, dy) in passes {
        let pw = (0..w).skip(x0).step_by(dx).count();
        let ph = (0..h).skip(y0).step_by(dy).count();
        if pw == 0 || ph == 0 {
            continue;
        }
        let row_len = (pw * frame.bits_per_pixel()).div_ceil(8);
        let mut previous = vec![0u8; row_len];
        let mut current = vec![0u8; row_len];
        for py in 0..ph {
            let Some(filter) = raw.get(pos).copied() else {
                return Err(DecodeError::Truncated);
            };
            pos += 1;
            let Some(bytes) = raw.get(pos..pos + row_len) else {
                return Err(DecodeError::Truncated);
            };
            pos += row_len;
            unfilter(filter, bytes, &previous, &mut current, bpp)?;
            let pixels = RawPixels {
                row: &current,
                depth: frame.depth,
                channels,
                palette,
                trns,
            };
            let dst_y = y0 + py * dy;
            for px in 0..pw {
                let dst_x = x0 + px * dx;
                let mut pixel = [0u8; 4];
                pixels.pixel(px, &mut pixel)?;
                let at = (dst_y * w + dst_x) * 4;
                if let Some(slot) = rgba.get_mut(at..at + 4) {
                    slot.copy_from_slice(&pixel);
                }
            }
            std::mem::swap(&mut previous, &mut current);
        }
    }
    frame.width = w as u32;
    frame.height = h as u32;
    let _ = frame;
    Ok(DecodedImage {
        width: w as u32,
        height: h as u32,
        rgba,
    })
}

pub(super) fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i32::from(a) + i32::from(b) - i32::from(c);
    let pa = (p - i32::from(a)).abs();
    let pb = (p - i32::from(b)).abs();
    let pc = (p - i32::from(c)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

pub(super) fn unfilter(
    filter: u8,
    bytes: &[u8],
    previous: &[u8],
    out: &mut [u8],
    bpp: usize,
) -> Result<(), DecodeError> {
    for (index, &raw) in bytes.iter().enumerate() {
        let left = if index >= bpp {
            out.get(index - bpp).copied().unwrap_or(0)
        } else {
            0
        };
        let up = previous.get(index).copied().unwrap_or(0);
        let up_left = if index >= bpp {
            previous.get(index - bpp).copied().unwrap_or(0)
        } else {
            0
        };
        let value = match filter {
            0 => raw,
            1 => raw.wrapping_add(left),
            2 => raw.wrapping_add(up),
            3 => raw.wrapping_add(((u16::from(left) + u16::from(up)) / 2) as u8),
            4 => raw.wrapping_add(paeth(left, up, up_left)),
            _ => return Err(DecodeError::Malformed("PNG filter type")),
        };
        if let Some(slot) = out.get_mut(index) {
            *slot = value;
        }
    }
    Ok(())
}
