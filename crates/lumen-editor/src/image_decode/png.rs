//! In-tree PNG and APNG decoder: zlib/DEFLATE inflate, all colour types and bit depths (1/2/4/8/16,
//! 16-bit values rounded down to 8), Adam7 interlacing, `tRNS`/`PLTE`, `iCCP` profiles, `eXIf`
//! metadata and APNG `acTL`/`fcTL`/`fdAT` frames with disposal, blending, delays and loop count.
//! Standard library only, no `unsafe`.

use super::anim::{AnimFrame, Animation, LoopCount, MAX_ANIM_BYTES, MAX_ANIM_FRAMES};
use super::{DecodeError, DecodedImage, checked_dimensions};

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Largest compressed or ancillary payload accepted (a decompression-bomb guard).
const MAX_COMPRESSED: usize = 128 * 1024 * 1024;
const MAX_PROFILE: usize = 4 * 1024 * 1024;

/// Decoded PNG: the first image, optional APNG animation, and embedded metadata.
pub(super) struct PngResult {
    pub image: DecodedImage,
    pub animation: Option<Animation>,
    pub icc: Option<Vec<u8>>,
    pub exif: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
struct Header {
    width: u32,
    height: u32,
    depth: u8,
    color: u8,
    interlace: u8,
}

impl Header {
    fn channels(self) -> Option<usize> {
        match self.color {
            0 | 3 => Some(1),
            2 => Some(3),
            4 => Some(2),
            6 => Some(4),
            _ => None,
        }
    }

    fn valid(self) -> bool {
        let depth_ok = match self.color {
            0 => matches!(self.depth, 1 | 2 | 4 | 8 | 16),
            3 => matches!(self.depth, 1 | 2 | 4 | 8),
            2 | 4 | 6 => matches!(self.depth, 8 | 16),
            _ => false,
        };
        depth_ok && self.interlace <= 1 && self.channels().is_some()
    }

    fn bits_per_pixel(self) -> usize {
        self.channels().unwrap_or(1) * usize::from(self.depth)
    }
}

#[derive(Clone, Copy, Debug)]
struct Fctl {
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    delay_num: u16,
    delay_den: u16,
    dispose: u8,
    blend: u8,
}

impl Fctl {
    fn delay_ms(self) -> u32 {
        let den = if self.delay_den == 0 {
            100
        } else {
            u32::from(self.delay_den)
        };
        (u32::from(self.delay_num) * 1000 / den).min(60_000)
    }
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

fn crc32(parts: &[&[u8]]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for part in parts {
        for &byte in *part {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
    }
    !crc
}

fn parse_header(data: &[u8]) -> Result<Header, DecodeError> {
    if data.len() != 13 {
        return Err(DecodeError::Malformed("PNG IHDR"));
    }
    let header = Header {
        width: be32(data, 0).ok_or(DecodeError::Truncated)?,
        height: be32(data, 4).ok_or(DecodeError::Truncated)?,
        depth: data[8],
        color: data[9],
        interlace: data[12],
    };
    if !header.valid() {
        return Err(DecodeError::Malformed("PNG colour type"));
    }
    if data[10] != 0 || data[11] != 0 {
        return Err(DecodeError::Unsupported("PNG compression or filter method"));
    }
    checked_dimensions(header.width, header.height)?;
    Ok(header)
}

fn parse_fctl(data: &[u8]) -> Result<(u32, Fctl), DecodeError> {
    if data.len() != 26 {
        return Err(DecodeError::Malformed("PNG fcTL"));
    }
    let ctl = Fctl {
        width: be32(data, 4).ok_or(DecodeError::Truncated)?,
        height: be32(data, 8).ok_or(DecodeError::Truncated)?,
        x: be32(data, 12).ok_or(DecodeError::Truncated)?,
        y: be32(data, 16).ok_or(DecodeError::Truncated)?,
        delay_num: be16(data, 20).ok_or(DecodeError::Truncated)?,
        delay_den: be16(data, 22).ok_or(DecodeError::Truncated)?,
        dispose: data[24],
        blend: data[25],
    };
    Ok((be32(data, 0).ok_or(DecodeError::Truncated)?, ctl))
}

type Chunk<'a> = ([u8; 4], &'a [u8]);

struct Chunks<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Chunks<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn next(&mut self) -> Result<Option<Chunk<'a>>, DecodeError> {
        if self.at >= self.bytes.len() {
            return Ok(None);
        }
        let header = self
            .bytes
            .get(self.at..self.at + 8)
            .ok_or(DecodeError::Truncated)?;
        let length = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
        let kind = [header[4], header[5], header[6], header[7]];
        let start = self.at + 8;
        let end = start.checked_add(length).ok_or(DecodeError::Truncated)?;
        let crc_end = end.checked_add(4).ok_or(DecodeError::Truncated)?;
        let data = self.bytes.get(start..end).ok_or(DecodeError::Truncated)?;
        let crc = self.bytes.get(end..crc_end).ok_or(DecodeError::Truncated)?;
        let stored = u32::from_be_bytes([crc[0], crc[1], crc[2], crc[3]]);
        if crc32(&[&kind, data]) != stored {
            return Err(DecodeError::Malformed("PNG chunk CRC"));
        }
        self.at = crc_end;
        Ok(Some((kind, data)))
    }
}

/// Decode a PNG or APNG file. `image` is the default image; `animation` is present when a valid
/// `acTL` describes at least one animation frame.
pub(super) fn decode(bytes: &[u8]) -> Result<PngResult, DecodeError> {
    if !bytes.starts_with(SIGNATURE) {
        return Err(DecodeError::Malformed("PNG signature"));
    }
    let mut chunks = Chunks::new(&bytes[8..]);
    let (kind, ihdr) = chunks.next()?.ok_or(DecodeError::Truncated)?;
    if &kind != b"IHDR" {
        return Err(DecodeError::Malformed("PNG IHDR"));
    }
    let header = parse_header(ihdr)?;
    let mut idat: Vec<u8> = Vec::new();
    let mut palette: Vec<u8> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut icc: Option<Vec<u8>> = None;
    let mut exif: Option<Vec<u8>> = None;
    let mut actl: Option<(u32, u32)> = None;
    let mut default_ctl: Option<Fctl> = None;
    let mut frames: Vec<(Fctl, Vec<u8>)> = Vec::new();
    let mut pending: Option<(Fctl, Vec<u8>)> = None;
    let mut seen_idat = false;
    let mut animation_ok = true;
    let mut next_seq = 0u32;
    while let Some((kind, data)) = chunks.next()? {
        match &kind {
            b"IHDR" => return Err(DecodeError::Malformed("PNG duplicate IHDR")),
            b"IDAT" => {
                seen_idat = true;
                if idat.len().saturating_add(data.len()) > MAX_COMPRESSED {
                    return Err(DecodeError::Dimensions);
                }
                idat.extend_from_slice(data);
            }
            b"PLTE" => {
                if palette.is_empty() && data.len() % 3 == 0 && data.len() <= 768 {
                    palette = data.to_vec();
                }
            }
            b"tRNS" => {
                if trns.is_empty() && data.len() <= 256 {
                    trns = data.to_vec();
                }
            }
            b"iCCP" if icc.is_none() => {
                if let Some(nul) = data.iter().position(|&b| b == 0)
                    && nul > 0
                    && nul <= 79
                    && data.get(nul + 1) == Some(&0)
                    && let Some(compressed) = data.get(nul + 2..)
                    && let Ok(profile) = inflate_zlib(compressed, MAX_PROFILE)
                    && !profile.is_empty()
                {
                    icc = Some(profile);
                }
            }
            b"eXIf" if exif.is_none() && data.len() <= 65_536 => {
                exif = Some(data.to_vec());
            }
            b"acTL" if !seen_idat && data.len() == 8 => {
                let num_frames = be32(data, 0).unwrap_or(0);
                let num_plays = be32(data, 4).unwrap_or(0);
                actl = (num_frames > 0).then_some((num_frames, num_plays));
            }
            b"fcTL" => match parse_fctl(data) {
                Ok((seq, ctl)) if seq == next_seq && valid_fctl(&header, ctl) => {
                    next_seq = next_seq.wrapping_add(1);
                    if !seen_idat && default_ctl.is_none() && pending.is_none() && frames.is_empty()
                    {
                        default_ctl = Some(ctl);
                    } else {
                        if let Some(done) = pending.take() {
                            frames.push(done);
                        }
                        pending = Some((ctl, Vec::new()));
                    }
                }
                _ => animation_ok = false,
            },
            b"fdAT" => {
                let seq = be32(data, 0).ok_or(DecodeError::Truncated)?;
                let Some((_, payload)) = pending.as_mut() else {
                    animation_ok = false;
                    continue;
                };
                if seq != next_seq {
                    animation_ok = false;
                    continue;
                }
                next_seq = next_seq.wrapping_add(1);
                if payload.len().saturating_add(data.len()) > MAX_COMPRESSED {
                    return Err(DecodeError::Dimensions);
                }
                payload.extend_from_slice(data.get(4..).unwrap_or(&[]));
            }
            b"IEND" => break,
            _ => {}
        }
    }
    if let Some(done) = pending.take() {
        frames.push(done);
    }
    if !seen_idat {
        return Err(DecodeError::Malformed("PNG without IDAT"));
    }
    let image = decode_raw(&header, header.width, header.height, &idat, &palette, &trns)?;
    let mut animation = None;
    if animation_ok && let Some((num_frames, num_plays)) = actl {
        let mut specs: Vec<(Fctl, &[u8])> = Vec::new();
        if let Some(ctl) = default_ctl {
            specs.push((ctl, &idat));
        }
        for (ctl, data) in &frames {
            specs.push((*ctl, data.as_slice()));
        }
        if specs.len() == num_frames as usize
            && let Ok(anim) = compose_animation(&header, &specs, num_plays, &palette, &trns)
        {
            animation = Some(anim);
        }
    }
    Ok(PngResult {
        image,
        animation,
        icc,
        exif,
    })
}

fn valid_fctl(header: &Header, ctl: Fctl) -> bool {
    ctl.width > 0
        && ctl.height > 0
        && ctl.dispose <= 2
        && ctl.blend <= 1
        && ctl
            .x
            .checked_add(ctl.width)
            .is_some_and(|v| v <= header.width)
        && ctl
            .y
            .checked_add(ctl.height)
            .is_some_and(|v| v <= header.height)
        && u64::from(ctl.width) * u64::from(ctl.height) <= super::MAX_IMAGE_PIXELS
}

fn compose_animation(
    header: &Header,
    specs: &[(Fctl, &[u8])],
    num_plays: u32,
    palette: &[u8],
    trns: &[u8],
) -> Result<Animation, DecodeError> {
    let width = header.width as usize;
    let height = header.height as usize;
    let mut canvas = vec![0u8; width * height * 4];
    let mut frames: Vec<AnimFrame> = Vec::new();
    let mut budget = 0usize;
    let mut truncated = false;
    let mut previous: Option<Fctl> = None;
    let mut saved: Option<(Fctl, Vec<u8>)> = None;
    for (ctl, data) in specs {
        if let Some(prev) = previous {
            match prev.dispose {
                1 => clear_rect(&mut canvas, width, prev),
                2 => {
                    if let Some((saved_ctl, pixels)) = saved.take() {
                        blit_rect(
                            &mut canvas,
                            width,
                            &pixels,
                            saved_ctl.x,
                            saved_ctl.y,
                            saved_ctl.width,
                            saved_ctl.height,
                        );
                    }
                }
                _ => {}
            }
        }
        saved = None;
        if ctl.dispose == 2 {
            let snapshot = rect_pixels(&canvas, width, *ctl);
            saved = Some((*ctl, snapshot));
        }
        let frame = decode_raw(header, ctl.width, ctl.height, data, palette, trns)?;
        composite(&mut canvas, width, ctl, &frame.rgba);
        if !truncated && frames.len() < MAX_ANIM_FRAMES && budget + canvas.len() <= MAX_ANIM_BYTES {
            budget += canvas.len();
            frames.push(AnimFrame {
                rgba: canvas.clone(),
                delay_ms: ctl.delay_ms(),
            });
        } else {
            truncated = true;
        }
        previous = Some(*ctl);
    }
    if frames.is_empty() {
        return Err(DecodeError::Dimensions);
    }
    Ok(Animation {
        width: header.width,
        height: header.height,
        frames,
        loop_count: if num_plays == 0 {
            LoopCount::Infinite
        } else {
            LoopCount::Times(num_plays)
        },
        truncated,
    })
}

fn rect_pixels(canvas: &[u8], canvas_w: usize, ctl: Fctl) -> Vec<u8> {
    let mut out = Vec::with_capacity(ctl.width as usize * ctl.height as usize * 4);
    for y in 0..ctl.height as usize {
        let start = ((ctl.y as usize + y) * canvas_w + ctl.x as usize) * 4;
        let end = start + ctl.width as usize * 4;
        if let Some(row) = canvas.get(start..end) {
            out.extend_from_slice(row);
        }
    }
    out
}

fn clear_rect(canvas: &mut [u8], canvas_w: usize, ctl: Fctl) {
    for y in 0..ctl.height as usize {
        let start = ((ctl.y as usize + y) * canvas_w + ctl.x as usize) * 4;
        let end = start + ctl.width as usize * 4;
        if let Some(row) = canvas.get_mut(start..end) {
            row.fill(0);
        }
    }
}

fn blit_rect(canvas: &mut [u8], canvas_w: usize, pixels: &[u8], x: u32, y: u32, w: u32, h: u32) {
    let row_bytes = w as usize * 4;
    for row in 0..h as usize {
        let from = row * row_bytes;
        let to = ((y as usize + row) * canvas_w + x as usize) * 4;
        if let (Some(src), Some(dst)) = (
            pixels.get(from..from + row_bytes),
            canvas.get_mut(to..to + row_bytes),
        ) {
            dst.copy_from_slice(src);
        }
    }
}

fn composite(canvas: &mut [u8], canvas_w: usize, ctl: &Fctl, frame: &[u8]) {
    let fw = ctl.width as usize;
    let x0 = ctl.x as usize;
    let y0 = ctl.y as usize;
    let row_bytes = fw * 4;
    for row in 0..ctl.height as usize {
        let from = row * row_bytes;
        let to = ((y0 + row) * canvas_w + x0) * 4;
        let Some(src) = frame.get(from..from + row_bytes) else {
            continue;
        };
        let Some(dst) = canvas.get_mut(to..to + row_bytes) else {
            continue;
        };
        if ctl.blend == 0 {
            dst.copy_from_slice(src);
            continue;
        }
        for (s, d) in src
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst.as_chunks_mut::<4>().0)
        {
            let sa = u32::from(s[3]);
            if sa == 0 {
                continue;
            }
            if sa == 255 {
                d.copy_from_slice(s);
                continue;
            }
            let da = u32::from(d[3]);
            let out_a = sa * 255 + da * (255 - sa);
            for c in 0..3 {
                let num = u32::from(s[c]) * sa * 255 + u32::from(d[c]) * da * (255 - sa);
                d[c] = ((num + out_a / 2) / out_a.max(1)) as u8;
            }
            d[3] = ((out_a + 127) / 255) as u8;
        }
    }
}

fn allocate_raw_size(header: Header) -> Result<usize, DecodeError> {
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

const PASSES: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

struct RawPixels<'a> {
    row: &'a [u8],
    depth: u8,
    channels: usize,
    palette: &'a [u8],
    trns: &'a [u8],
}

impl RawPixels<'_> {
    /// Raw value at channel `c` of pixel `x` (before 16-to-8 rounding).
    fn raw(&self, x: usize, c: usize) -> u32 {
        let index = x * self.channels + c;
        match self.depth {
            16 => {
                let at = index * 2;
                let hi = self.row.get(at).copied().unwrap_or(0);
                let lo = self.row.get(at + 1).copied().unwrap_or(0);
                u32::from(u16::from_be_bytes([hi, lo]))
            }
            8 => u32::from(self.row.get(index).copied().unwrap_or(0)),
            depth => {
                let bit = index * usize::from(depth);
                let byte = self.row.get(bit / 8).copied().unwrap_or(0);
                let shift = 8 - usize::from(depth) - bit % 8;
                let mask = (1u32 << depth) - 1;
                u32::from(byte >> shift) & mask
            }
        }
    }

    fn to8(&self, value: u32) -> u8 {
        if self.depth == 16 {
            ((value * 255 + 32_767) / 65_535) as u8
        } else if self.depth < 8 {
            // Scale sub-byte values across the full 0..=255 range.
            let max = (1u32 << self.depth) - 1;
            ((value * 255 + max / 2) / max) as u8
        } else {
            value as u8
        }
    }

    fn pixel(&self, x: usize, out: &mut [u8; 4]) -> Result<(), DecodeError> {
        let trns_u16 = |at: usize| -> Option<u32> { be16(self.trns, at).map(u32::from) };
        match self.channels {
            1 if self.palette.is_empty() => {
                let g = self.raw(x, 0);
                let key = trns_u16(0);
                let v = self.to8(g);
                *out = [v, v, v, if key == Some(g) { 0 } else { 255 }];
            }
            1 => {
                let index = self.raw(x, 0) as usize;
                let entry = self
                    .palette
                    .get(index * 3..index * 3 + 3)
                    .ok_or(DecodeError::Malformed("PNG palette index"))?;
                let alpha = self.trns.get(index).copied().unwrap_or(255);
                *out = [entry[0], entry[1], entry[2], alpha];
            }
            2 => {
                let g = self.raw(x, 0);
                let a = self.raw(x, 1);
                let v = self.to8(g);
                *out = [v, v, v, self.to8(a)];
            }
            3 => {
                let r = self.raw(x, 0);
                let g = self.raw(x, 1);
                let b = self.raw(x, 2);
                let transparent = self.trns.len() >= 6
                    && trns_u16(0) == Some(r)
                    && trns_u16(2) == Some(g)
                    && trns_u16(4) == Some(b);
                *out = [
                    self.to8(r),
                    self.to8(g),
                    self.to8(b),
                    if transparent { 0 } else { 255 },
                ];
            }
            _ => {
                *out = [
                    self.to8(self.raw(x, 0)),
                    self.to8(self.raw(x, 1)),
                    self.to8(self.raw(x, 2)),
                    self.to8(self.raw(x, 3)),
                ];
            }
        }
        Ok(())
    }
}

fn decode_raw(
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

fn paeth(a: u8, b: u8, c: u8) -> u8 {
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

fn unfilter(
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

/* ---------- zlib / DEFLATE ---------- */

struct Bits<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u8,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.data.get(self.byte)?;
        let value = u32::from((byte >> self.bit) & 1);
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.byte += 1;
        }
        Some(value)
    }

    fn bits(&mut self, count: u8) -> Option<u32> {
        let mut value = 0u32;
        for index in 0..count {
            value |= self.bit()? << index;
        }
        Some(value)
    }

    fn align(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.byte += 1;
        }
    }

    fn take_u16(&mut self) -> Option<u16> {
        self.align();
        let lo = *self.data.get(self.byte)?;
        let hi = *self.data.get(self.byte + 1)?;
        self.byte += 2;
        Some(u16::from_le_bytes([lo, hi]))
    }

    fn take_bytes(&mut self, count: usize, out: &mut Vec<u8>, limit: usize) -> Option<()> {
        self.align();
        let slice = self.data.get(self.byte..self.byte.checked_add(count)?)?;
        if out.len().checked_add(count)? > limit {
            return None;
        }
        out.extend_from_slice(slice);
        self.byte += count;
        Some(())
    }
}

struct Huffman {
    counts: [u16; 16],
    first_code: [u32; 16],
    first_index: [u32; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn build(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        let mut total = 0usize;
        for &len in lengths {
            if len > 15 {
                return None;
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
                total += 1;
            }
        }
        let mut first_code = [0u32; 16];
        let mut code = 0u32;
        for len in 1..=15usize {
            code = (code + u32::from(counts[len - 1])) << 1;
            first_code[len] = code;
        }
        let mut first_index = [0u32; 16];
        let mut index = 0u32;
        for len in 1..=15usize {
            first_index[len] = index;
            index += u32::from(counts[len]);
        }
        let mut symbols = vec![0u16; total];
        let mut next = first_index;
        for (symbol, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let slot = next[usize::from(len)] as usize;
                *symbols.get_mut(slot)? = symbol as u16;
                next[usize::from(len)] += 1;
            }
        }
        Some(Self {
            counts,
            first_code,
            first_index,
            symbols,
        })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Option<u16> {
        let mut code = 0u32;
        for len in 1..=15usize {
            code = (code << 1) | bits.bit()?;
            let first = self.first_code[len];
            let count = u32::from(self.counts[len]);
            if code >= first && code - first < count {
                let index = (self.first_index[len] + code - first) as usize;
                return self.symbols.get(index).copied();
            }
        }
        None
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed_trees() -> (Huffman, Huffman) {
    let mut lit = vec![0u8; 288];
    lit[..144].fill(8);
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    lit[280..].fill(8);
    let dist = vec![5u8; 32];
    // Lengths are fixed constants; empty trees can never fail to build.
    let lit_tree = Huffman::build(&lit).unwrap_or(Huffman {
        counts: [0; 16],
        first_code: [0; 16],
        first_index: [0; 16],
        symbols: Vec::new(),
    });
    let dist_tree = Huffman::build(&dist).unwrap_or(Huffman {
        counts: [0; 16],
        first_code: [0; 16],
        first_index: [0; 16],
        symbols: Vec::new(),
    });
    (lit_tree, dist_tree)
}

fn dynamic_trees(bits: &mut Bits<'_>) -> Option<(Huffman, Huffman)> {
    let hlit = bits.bits(5)? as usize + 257;
    let hdist = bits.bits(5)? as usize + 1;
    let hclen = bits.bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return None;
    }
    let mut cl_lengths = [0u8; 19];
    for &index in CODE_LENGTH_ORDER.iter().take(hclen) {
        cl_lengths[index] = bits.bits(3)? as u8;
    }
    let cl = Huffman::build(&cl_lengths)?;
    let mut lengths = Vec::with_capacity(hlit + hdist);
    while lengths.len() < hlit + hdist {
        let symbol = cl.decode(bits)?;
        match symbol {
            0..=15 => lengths.push(symbol as u8),
            16 => {
                let &previous = lengths.last()?;
                let repeat = bits.bits(2)? as usize + 3;
                for _ in 0..repeat {
                    lengths.push(previous);
                }
            }
            17 => {
                let repeat = bits.bits(3)? as usize + 3;
                lengths.extend(std::iter::repeat_n(0u8, repeat));
            }
            18 => {
                let repeat = bits.bits(7)? as usize + 11;
                lengths.extend(std::iter::repeat_n(0u8, repeat));
            }
            _ => return None,
        }
        if lengths.len() > hlit + hdist {
            return None;
        }
    }
    let lit = Huffman::build(&lengths[..hlit])?;
    let dist = Huffman::build(&lengths[hlit..])?;
    Some((lit, dist))
}

fn inflate_block(
    bits: &mut Bits<'_>,
    lit: &Huffman,
    dist: &Huffman,
    out: &mut Vec<u8>,
    limit: usize,
) -> Option<()> {
    loop {
        let symbol = lit.decode(bits)?;
        match symbol {
            0..=255 => {
                if out.len() >= limit {
                    return None;
                }
                out.push(symbol as u8);
            }
            256 => return Some(()),
            257..=285 => {
                let index = usize::from(symbol - 257);
                let length = usize::from(*LENGTH_BASE.get(index)?)
                    + bits.bits(*LENGTH_EXTRA.get(index)?)? as usize;
                let dsym = usize::from(dist.decode(bits)?);
                if dsym >= 30 {
                    return None;
                }
                let base = usize::from(*DIST_BASE.get(dsym)?);
                let distance = base + bits.bits(*DIST_EXTRA.get(dsym)?)? as usize;
                if distance == 0 || distance > out.len() {
                    return None;
                }
                if out.len().checked_add(length)? > limit {
                    return None;
                }
                for _ in 0..length {
                    let byte = *out.get(out.len() - distance)?;
                    out.push(byte);
                }
            }
            _ => return None,
        }
    }
}

fn inflate_raw(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut bits = Bits {
        data,
        byte: 0,
        bit: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = bits.bit()?;
        match bits.bits(2)? {
            0 => {
                let len = bits.take_u16()?;
                let nlen = bits.take_u16()?;
                if len != !nlen {
                    return None;
                }
                bits.take_bytes(usize::from(len), &mut out, limit)?;
            }
            1 => {
                let (lit, dist) = fixed_trees();
                inflate_block(&mut bits, &lit, &dist, &mut out, limit)?;
            }
            2 => {
                let (lit, dist) = dynamic_trees(&mut bits)?;
                inflate_block(&mut bits, &lit, &dist, &mut out, limit)?;
            }
            _ => return None,
        }
        if last == 1 {
            return Some(out);
        }
    }
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}

/// Inflate a zlib stream, refusing to produce more than `limit` bytes. Returns a decode error
/// for malformed data or truncation; callers surface it as the module error.
pub(super) fn inflate_zlib(data: &[u8], limit: usize) -> Result<Vec<u8>, DecodeError> {
    let header = data.get(0..2).ok_or(DecodeError::Truncated)?;
    let cmf = header[0];
    let flg = header[1];
    if cmf & 0x0F != 8 || ((u16::from(cmf) << 8) | u16::from(flg)) % 31 != 0 {
        return Err(DecodeError::Malformed("zlib header"));
    }
    if flg & 0x20 != 0 {
        return Err(DecodeError::Unsupported("zlib preset dictionary"));
    }
    let out = inflate_raw(data.get(2..).unwrap_or(&[]), limit)
        .ok_or(DecodeError::Malformed("PNG compressed data"))?;
    if let Some(tail) = data.len().checked_sub(4).and_then(|at| data.get(at..))
        && let Some(stored) = be32(tail, 0)
        && adler32(&out) != stored
    {
        return Err(DecodeError::Malformed("zlib checksum"));
    }
    Ok(out)
}

fn stored_zlib(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let parts: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (index, part) in parts.iter().enumerate() {
        out.push(u8::from(index + 1 == parts.len()));
        let len = part.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(part);
    }
    out.extend_from_slice(&adler32(raw).to_be_bytes());
    out
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[kind, data]).to_be_bytes());
}

/// Encode straight-alpha RGBA8 pixels as a lossless PNG (8-bit RGBA, filter 0 rows, stored
/// DEFLATE blocks). Used by the viewer's "Copy image" action; returns `None` for bad sizes.
pub(super) fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if width == 0 || height == 0 || width > super::MAX_IMAGE_SIDE || height > super::MAX_IMAGE_SIDE
    {
        return None;
    }
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }
    let row_bytes = width as usize * 4;
    let mut raw = Vec::with_capacity(expected + height as usize);
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut out = SIGNATURE.to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &stored_zlib(&raw));
    write_chunk(&mut out, b"IEND", &[]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adler_and_crc_known_vectors() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(crc32(&[b"IEND"]), 0xAE42_6082);
    }

    #[test]
    fn encoder_round_trips_through_the_decoder() {
        let rgba: Vec<u8> = (0..4u8)
            .flat_map(|i| [i * 60, 255 - i * 40, i * 20, if i == 3 { 128 } else { 255 }])
            .collect();
        let png = encode_rgba(2, 2, &rgba).expect("encodes");
        let decoded = decode(&png).expect("decodes");
        assert_eq!((decoded.image.width, decoded.image.height), (2, 2));
        assert_eq!(decoded.image.rgba, rgba);
        assert!(encode_rgba(0, 1, &[]).is_none());
        assert!(encode_rgba(1, 1, &[1, 2, 3]).is_none());
    }

    #[test]
    fn hostile_zlib_is_rejected() {
        assert!(inflate_zlib(&[], 100).is_err());
        assert!(inflate_zlib(&[0x78, 0x9C], 100).is_err());
        // Oversized stream is cut by the limit.
        assert!(
            inflate_zlib(
                &[
                    0x78, 0x9C, 0x01, 0x05, 0x00, 0xFA, 0xFF, 1, 2, 3, 4, 5, 0, 0, 0, 0
                ],
                2
            )
            .is_err()
        );
    }
}
