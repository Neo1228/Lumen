//! GIF87a / GIF89a decoding: logical screen, global and local colour tables, transparency and
//! disposal from the graphic control extension, the NETSCAPE/ANIMEXTS loop count, interlace
//! reordering and LZW decompression. Every frame is composited onto the logical screen and
//! returned as RGBA8 with its delay.

use super::anim::{AnimFrame, Animation, LoopCount, MAX_ANIM_BYTES, MAX_ANIM_FRAMES};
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

/// Read the NETSCAPE2.0 / ANIMEXTS1.0 application extension starting at the first sub-block.
fn parse_loop_extension(bytes: &[u8], at: &mut usize) -> Result<Option<u32>, DecodeError> {
    let size = usize::from(*bytes.get(*at).ok_or(DecodeError::Truncated)?);
    if size != 11 {
        skip_sub_blocks(bytes, at)?;
        return Ok(None);
    }
    let identifier = bytes.get(*at + 1..*at + 12).ok_or(DecodeError::Truncated)?;
    *at += 12;
    let is_loop_id = identifier == b"NETSCAPE2.0" || identifier == b"ANIMEXTS1.0";
    let mut loop_count = None;
    loop {
        let block = usize::from(*bytes.get(*at).ok_or(DecodeError::Truncated)?);
        *at += 1;
        if block == 0 {
            break;
        }
        let data = bytes.get(*at..*at + block).ok_or(DecodeError::Truncated)?;
        if is_loop_id && block >= 3 && data[0] == 1 {
            loop_count = Some(u32::from(u16::from_le_bytes([data[1], data[2]])));
        }
        *at += block;
    }
    Ok(loop_count)
}

fn rows_for(height: usize, interlaced: bool) -> Vec<usize> {
    if !interlaced {
        return (0..height).collect();
    }
    let mut rows = Vec::with_capacity(height);
    for (start, step) in [(0usize, 8usize), (4, 8), (2, 4), (1, 2)] {
        rows.extend((start..height).step_by(step));
    }
    rows
}

struct GifFrame {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
    palette: Vec<[u8; 3]>,
    indices: Vec<u8>,
    interlaced: bool,
}

/// Decode every frame of a GIF, compositing disposal methods 0/1 (leave), 2 (restore background,
/// transparent black) and 3 (restore previous) onto the logical screen.
pub(super) fn decode_animation(bytes: &[u8]) -> Result<Animation, DecodeError> {
    if bytes.len() < 13 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Err(DecodeError::Malformed("GIF header"));
    }
    let screen_w = le16(bytes, 6).ok_or(DecodeError::Truncated)? as u32;
    let screen_h = le16(bytes, 8).ok_or(DecodeError::Truncated)? as u32;
    let (width, height) = checked_dimensions(screen_w, screen_h)?;
    let packed = bytes[10];
    let mut pos = 13usize;
    let global = if packed & 0x80 != 0 {
        Some(read_color_table(bytes, &mut pos, packed)?)
    } else {
        None
    };
    let mut canvas = vec![0u8; width * height * 4];
    let mut transparent: Option<u8> = None;
    let mut disposal = 0u8;
    let mut delay_cs = 0u16;
    let mut loop_count: Option<u32> = None;
    let mut frames: Vec<AnimFrame> = Vec::new();
    let mut budget = 0usize;
    let mut truncated = false;
    // Previous frame rectangle and its disposal state, plus the snapshot kept for disposal 3.
    let mut previous_rect: Option<(usize, usize, usize, usize)> = None;
    let mut previous_disposal = 0u8;
    let mut previous_snapshot: Option<Vec<u8>> = None;
    while let Some(&introducer) = bytes.get(pos) {
        pos += 1;
        match introducer {
            0x21 => {
                let label = *bytes.get(pos).ok_or(DecodeError::Truncated)?;
                pos += 1;
                match label {
                    0xF9 => {
                        let size = usize::from(*bytes.get(pos).ok_or(DecodeError::Truncated)?);
                        if size < 4 || pos + 1 + size > bytes.len() {
                            return Err(DecodeError::Truncated);
                        }
                        let flags = bytes[pos + 1];
                        delay_cs = u16::from_le_bytes([bytes[pos + 2], bytes[pos + 3]]);
                        disposal = (flags >> 2) & 0x07;
                        transparent = (flags & 0x01 != 0).then_some(bytes[pos + 4]);
                        skip_sub_blocks(bytes, &mut pos)?;
                    }
                    0xFF => {
                        if let Some(count) = parse_loop_extension(bytes, &mut pos)? {
                            loop_count = Some(count);
                        }
                    }
                    _ => skip_sub_blocks(bytes, &mut pos)?,
                }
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
                let frame = GifFrame {
                    left,
                    top,
                    width: frame_w_usize,
                    height: frame_h_usize,
                    palette: palette.clone(),
                    indices,
                    interlaced,
                };
                let rect = (
                    frame.left.min(width),
                    frame.top.min(height),
                    frame.width.min(width.saturating_sub(frame.left)),
                    frame.height.min(height.saturating_sub(frame.top)),
                );
                // Dispose the previous frame before drawing this one.
                if let Some((rx, ry, rw, rh)) = previous_rect {
                    match previous_disposal {
                        2 => clear_rect(&mut canvas, width, (rx, ry, rw, rh)),
                        3 => {
                            if let Some(snapshot) = previous_snapshot.take() {
                                restore_rect(&mut canvas, width, snapshot, (rx, ry, rw, rh));
                            }
                        }
                        _ => {}
                    }
                }
                previous_snapshot = if disposal == 3 {
                    Some(snapshot_rect(&canvas, width, rect))
                } else {
                    None
                };
                draw_frame(&mut canvas, width, height, &frame, transparent);
                let delay_ms = u32::from(delay_cs) * 10;
                if !truncated
                    && frames.len() < MAX_ANIM_FRAMES
                    && budget + canvas.len() <= MAX_ANIM_BYTES
                {
                    budget += canvas.len();
                    frames.push(AnimFrame {
                        rgba: canvas.clone(),
                        delay_ms,
                    });
                } else {
                    truncated = true;
                }
                previous_rect = Some(rect);
                previous_disposal = disposal;
                transparent = None;
                disposal = 0;
                delay_cs = 0;
            }
            0x3B => break,
            _ => return Err(DecodeError::Malformed("GIF block")),
        }
    }
    if frames.is_empty() {
        return Err(DecodeError::Malformed("GIF without an image"));
    }
    super::anim::finish(
        bytes,
        screen_w,
        screen_h,
        frames,
        match loop_count {
            Some(0) => LoopCount::Infinite,
            Some(count) => LoopCount::Times(count),
            None => LoopCount::Times(1),
        },
        truncated,
    )
}

fn clear_rect(canvas: &mut [u8], canvas_w: usize, (x, y, w, h): (usize, usize, usize, usize)) {
    for row in 0..h {
        let start = ((y + row) * canvas_w + x) * 4;
        if let Some(slice) = canvas.get_mut(start..start + w * 4) {
            slice.fill(0);
        }
    }
}

fn snapshot_rect(
    canvas: &[u8],
    canvas_w: usize,
    (x, y, w, h): (usize, usize, usize, usize),
) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        let start = ((y + row) * canvas_w + x) * 4;
        if let Some(slice) = canvas.get(start..start + w * 4) {
            out.extend_from_slice(slice);
        }
    }
    out
}

fn restore_rect(
    canvas: &mut [u8],
    canvas_w: usize,
    snapshot: Vec<u8>,
    (x, y, w, h): (usize, usize, usize, usize),
) {
    for row in 0..h {
        let from = row * w * 4;
        let to = ((y + row) * canvas_w + x) * 4;
        if let (Some(src), Some(dst)) = (
            snapshot.get(from..from + w * 4),
            canvas.get_mut(to..to + w * 4),
        ) {
            dst.copy_from_slice(src);
        }
    }
}

fn draw_frame(
    canvas: &mut [u8],
    canvas_w: usize,
    canvas_h: usize,
    frame: &GifFrame,
    transparent: Option<u8>,
) {
    for (source_row, &target_row) in rows_for(frame.height, frame.interlaced).iter().enumerate() {
        let y = frame.top + target_row;
        if y >= canvas_h {
            continue;
        }
        for source_x in 0..frame.width {
            let x = frame.left + source_x;
            if x >= canvas_w {
                continue;
            }
            let Some(&index) = frame.indices.get(source_row * frame.width + source_x) else {
                continue;
            };
            if transparent == Some(index) {
                continue;
            }
            let entry = frame
                .palette
                .get(usize::from(index))
                .copied()
                .unwrap_or([0, 0, 0]);
            let out = (y * canvas_w + x) * 4;
            if let Some(pixel) = canvas.get_mut(out..out + 4) {
                pixel[0] = entry[0];
                pixel[1] = entry[1];
                pixel[2] = entry[2];
                pixel[3] = 255;
            }
        }
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    let animation = decode_animation(bytes)?;
    let first = animation
        .frames
        .into_iter()
        .next()
        .ok_or(DecodeError::Malformed("GIF without an image"))?;
    Ok(DecodedImage {
        width: animation.width,
        height: animation.height,
        rgba: first.rgba,
    })
}
