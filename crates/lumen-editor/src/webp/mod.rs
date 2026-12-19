//! In-tree WebP decoder for the viewer preview: the RIFF container, lossless (`VP8L`) and lossy
//! (`VP8 `, key frames) bitstreams, the `ALPH` alpha plane and the first frame of animations.
//! Output is straight-alpha RGBA8. Standard library only, no `unsafe`; the pixel caps of the
//! other in-tree decoders apply before any plane is allocated.

mod filter;
mod lossless;
mod lossy;
mod predict;
mod tables;
mod yuv;

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;

use crate::image_decode::anim::{AnimFrame, Animation, LoopCount, MAX_ANIM_BYTES, MAX_ANIM_FRAMES};
use crate::image_decode::{DecodedImage, checked_dimensions};

pub use crate::image_decode::DecodeError as Error;

struct Chunk<'a> {
    tag: [u8; 4],
    data: &'a [u8],
    /// Offset of the following chunk in the walked bytes.
    next: usize,
}

/// Walk the RIFF chunks in `bytes`; a chunk that claims more than is left is cut to the input.
fn chunks(bytes: &[u8]) -> impl Iterator<Item = Chunk<'_>> {
    let mut pos = 0usize;
    std::iter::from_fn(move || {
        let header = bytes.get(pos..pos.checked_add(8)?)?;
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let start = pos + 8;
        let end = start.saturating_add(size).min(bytes.len());
        pos = start.saturating_add(size).saturating_add(size & 1);
        Some(Chunk {
            tag: [header[0], header[1], header[2], header[3]],
            data: &bytes[start..end],
            next: pos,
        })
    })
}

fn le24(bytes: &[u8], at: usize) -> Result<usize, Error> {
    let slice = bytes.get(at..at + 3).ok_or(Error::Truncated)?;
    Ok(usize::from(slice[0]) | (usize::from(slice[1]) << 8) | (usize::from(slice[2]) << 16))
}

struct Frame {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

fn unfilter_alpha(method: u8, plane: &mut [u8], width: usize, height: usize) {
    if method == 0 {
        return;
    }
    for y in 0..height {
        for x in 0..width {
            let at = y * width + x;
            let predicted = match method {
                1 => match (x, y) {
                    (0, 0) => 0,
                    (0, _) => plane[at - width],
                    _ => plane[at - 1],
                },
                2 => match (x, y) {
                    (0, 0) => 0,
                    (_, 0) => plane[at - 1],
                    _ => plane[at - width],
                },
                _ => match (x, y) {
                    (0, 0) => 0,
                    (_, 0) => plane[at - 1],
                    (0, _) => plane[at - width],
                    _ => {
                        let gradient = i32::from(plane[at - 1]) + i32::from(plane[at - width])
                            - i32::from(plane[at - width - 1]);
                        gradient.clamp(0, 255) as u8
                    }
                },
            };
            plane[at] = plane[at].wrapping_add(predicted);
        }
    }
}

/// Decode the `ALPH` payload into a `width * height` alpha plane.
fn decode_alpha(data: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let (&header, body) = data.split_first().ok_or(Error::Truncated)?;
    let mut plane = match header & 3 {
        0 => body.get(..width * height).ok_or(Error::Truncated)?.to_vec(),
        1 => lossless::decode_alpha(body, width, height)?,
        _ => return Err(Error::Unsupported("WebP alpha compression")),
    };
    unfilter_alpha((header >> 2) & 3, &mut plane, width, height);
    Ok(plane)
}

/// Decode one bitstream chunk (and its optional alpha plane) to RGBA.
fn decode_frame(tag: [u8; 4], data: &[u8], alpha: Option<&[u8]>) -> Result<Frame, Error> {
    match &tag {
        b"VP8L" => {
            let (width, height, argb) = lossless::decode(data)?;
            let mut rgba = Vec::with_capacity(argb.len() * 4);
            for pixel in argb {
                rgba.extend_from_slice(&[
                    (pixel >> 16) as u8,
                    (pixel >> 8) as u8,
                    pixel as u8,
                    (pixel >> 24) as u8,
                ]);
            }
            Ok(Frame {
                width,
                height,
                rgba,
            })
        }
        b"VP8 " => {
            let frame = lossy::decode(data)?;
            let mut rgba = frame.to_rgba();
            if let Some(alpha) = alpha {
                let plane = decode_alpha(alpha, frame.width, frame.height)?;
                for (pixel, value) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(plane) {
                    pixel[3] = value;
                }
            }
            Ok(Frame {
                width: frame.width,
                height: frame.height,
                rgba,
            })
        }
        _ => Err(Error::Malformed("WebP bitstream chunk")),
    }
}

/// The bitstream and alpha chunks of one image or animation frame.
#[derive(Default)]
struct FrameChunks<'a> {
    alpha: Option<&'a [u8]>,
    bitstream: Option<([u8; 4], &'a [u8])>,
    animation_frame: Option<&'a [u8]>,
}

fn collect(bytes: &[u8]) -> FrameChunks<'_> {
    let mut found = FrameChunks::default();
    for chunk in chunks(bytes) {
        match &chunk.tag {
            b"ALPH" if found.alpha.is_none() => found.alpha = Some(chunk.data),
            b"VP8 " | b"VP8L" if found.bitstream.is_none() => {
                found.bitstream = Some((chunk.tag, chunk.data));
            }
            b"ANMF" if found.animation_frame.is_none() => found.animation_frame = Some(chunk.data),
            _ => {}
        }
    }
    found
}

struct Anmf {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    duration: u32,
    dispose: u8,
    overwrite: bool,
    rgba: Vec<u8>,
}

fn decode_anmf(data: &[u8], cw: usize, ch: usize) -> Result<Anmf, Error> {
    if data.len() < 16 {
        return Err(Error::Truncated);
    }
    // Frame X and Y are stored halved: the spec places the frame at twice the value.
    let x = le24(data, 0)? * 2;
    let y = le24(data, 3)? * 2;
    let w = le24(data, 6)? + 1;
    let h = le24(data, 9)? + 1;
    let duration = le24(data, 12)? as u32;
    let flags = data[15];
    // Bit 0: dispose to background; bit 1: do not blend (overwrite the canvas).
    let dispose = flags & 1;
    let overwrite = flags & 2 != 0;
    if x + w > cw || y + h > ch {
        return Err(Error::Malformed("WebP animation frame"));
    }
    let inner = collect(&data[16..]);
    let (tag, bits) = inner.bitstream.ok_or(Error::Malformed("WebP frame data"))?;
    let frame = decode_frame(tag, bits, inner.alpha)?;
    if frame.width != w || frame.height != h {
        return Err(Error::Malformed("WebP frame size"));
    }
    Ok(Anmf {
        x,
        y,
        w,
        h,
        duration,
        dispose,
        overwrite,
        rgba: frame.rgba,
    })
}

/// Raw animation frames without colour or orientation conversion.
fn raw_animation(bytes: &[u8]) -> Result<Option<Animation>, Error> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(Error::Malformed("WebP signature"));
    }
    let declared = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let end = declared.saturating_add(8).clamp(12, bytes.len());
    let body = &bytes[12..end];
    let Some(first) = chunks(body).next() else {
        return Err(Error::Truncated);
    };
    if &first.tag != b"VP8X" {
        return Ok(None);
    }
    let header = first.data.get(..10).ok_or(Error::Truncated)?;
    let canvas_w = le24(header, 4)? as u32 + 1;
    let canvas_h = le24(header, 7)? as u32 + 1;
    let (cw, ch) = checked_dimensions(canvas_w, canvas_h)?;
    let animated_flag = header[0] & 0x02 != 0;
    let mut background = [0u8, 0, 0, 0];
    let mut loop_count = LoopCount::Infinite;
    let mut anmf: Vec<&[u8]> = Vec::new();
    let mut still: Option<([u8; 4], &[u8])> = None;
    let mut alpha: Option<&[u8]> = None;
    for chunk in chunks(body.get(first.next..).unwrap_or_default()) {
        match &chunk.tag {
            b"ANIM" => {
                if chunk.data.len() >= 6 {
                    background = [chunk.data[2], chunk.data[1], chunk.data[0], chunk.data[3]];
                    let loops = u16::from_le_bytes([chunk.data[4], chunk.data[5]]);
                    loop_count = if loops == 0 {
                        LoopCount::Infinite
                    } else {
                        LoopCount::Times(u32::from(loops))
                    };
                }
            }
            b"ANMF" => anmf.push(chunk.data),
            b"ALPH" if alpha.is_none() => alpha = Some(chunk.data),
            b"VP8 " | b"VP8L" if still.is_none() => {
                still = Some((chunk.tag, chunk.data));
            }
            _ => {}
        }
    }
    if anmf.is_empty() {
        return Ok(None);
    }
    if !animated_flag && still.is_some() {
        return Ok(None);
    }
    let mut canvas = vec![0u8; cw * ch * 4];
    let mut frames: Vec<AnimFrame> = Vec::new();
    let mut budget = 0usize;
    let mut truncated = false;
    let mut previous: Option<(usize, usize, usize, usize, u8)> = None;
    for data in anmf {
        if let Some((px, py, pw, ph, dispose)) = previous
            && dispose == 1
        {
            fill_rect(&mut canvas, cw, px, py, pw, ph, background);
        }
        let frame = decode_anmf(data, cw, ch)?;
        draw_frame(&mut canvas, cw, &frame);
        if !truncated && frames.len() < MAX_ANIM_FRAMES && budget + canvas.len() <= MAX_ANIM_BYTES {
            budget += canvas.len();
            frames.push(AnimFrame {
                rgba: canvas.clone(),
                delay_ms: frame.duration,
            });
        } else {
            truncated = true;
        }
        previous = Some((frame.x, frame.y, frame.w, frame.h, frame.dispose));
    }
    if frames.is_empty() {
        return Err(Error::Malformed("WebP animation without frames"));
    }
    Ok(Some(Animation {
        width: canvas_w,
        height: canvas_h,
        frames,
        loop_count,
        truncated,
    }))
}

fn fill_rect(canvas: &mut [u8], cw: usize, x: usize, y: usize, w: usize, h: usize, rgba: [u8; 4]) {
    for row in 0..h {
        let start = ((y + row) * cw + x) * 4;
        if let Some(slice) = canvas.get_mut(start..start + w * 4) {
            for pixel in slice.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&rgba);
            }
        }
    }
}

fn draw_frame(canvas: &mut [u8], cw: usize, frame: &Anmf) {
    let row_bytes = frame.w * 4;
    for row in 0..frame.h {
        let from = row * row_bytes;
        let to = ((frame.y + row) * cw + frame.x) * 4;
        let Some(src) = frame.rgba.get(from..from + row_bytes) else {
            continue;
        };
        let Some(dst) = canvas.get_mut(to..to + row_bytes) else {
            continue;
        };
        if frame.overwrite {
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

fn extended(header: &[u8], rest: &[u8]) -> Result<DecodedImage, Error> {
    let header = header.get(..10).ok_or(Error::Truncated)?;
    let canvas_w = le24(header, 4)? as u32 + 1;
    let canvas_h = le24(header, 7)? as u32 + 1;
    let (cw, ch) = checked_dimensions(canvas_w, canvas_h)?;
    let found = collect(rest);
    let (tag, data) = found.bitstream.ok_or(Error::Malformed("WebP image data"))?;
    let frame = decode_frame(tag, data, found.alpha)?;
    if frame.width != cw || frame.height != ch {
        return Err(Error::Malformed("WebP canvas size"));
    }
    Ok(DecodedImage {
        width: canvas_w,
        height: canvas_h,
        rgba: frame.rgba,
    })
}

/// Decode a WebP file (lossy, lossless, alpha, or the first composited frame of an animation)
/// to straight-alpha RGBA8 without colour or orientation conversion.
pub fn decode(bytes: &[u8]) -> Result<DecodedImage, Error> {
    if bytes.len() < 12 {
        return Err(Error::Truncated);
    }
    if &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(Error::Malformed("WebP signature"));
    }
    let declared = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let end = declared.saturating_add(8).clamp(12, bytes.len());
    let body = &bytes[12..end];
    let first = chunks(body).next().ok_or(Error::Truncated)?;
    match &first.tag {
        b"VP8X" => {
            let animated = first.data.first().is_some_and(|flags| flags & 0x02 != 0);
            let has_anmf = chunks(body.get(first.next..).unwrap_or_default())
                .any(|chunk| &chunk.tag == b"ANMF");
            if animated || has_anmf {
                let animation = raw_animation(bytes)?;
                if let Some(animation) = animation {
                    let frame = animation
                        .frames
                        .into_iter()
                        .next()
                        .ok_or(Error::Malformed("WebP animation without frames"))?;
                    return Ok(DecodedImage {
                        width: animation.width,
                        height: animation.height,
                        rgba: frame.rgba,
                    });
                }
            }
            extended(first.data, body.get(first.next..).unwrap_or_default())
        }
        b"VP8 " | b"VP8L" => {
            let frame = decode_frame(first.tag, first.data, None)?;
            Ok(DecodedImage {
                width: frame.width as u32,
                height: frame.height as u32,
                rgba: frame.rgba,
            })
        }
        _ => Err(Error::Malformed("WebP first chunk")),
    }
}

/// Decode an animated WebP (VP8X + ANIM + ANMF frames) with blend and dispose semantics, loop
/// count and per-frame durations. Returns `None` for a still image.
pub fn decode_animation(bytes: &[u8]) -> Result<Option<Animation>, Error> {
    let Some(animation) = raw_animation(bytes)? else {
        return Ok(None);
    };
    let frames = animation.frames;
    let finished = crate::image_decode::anim::finish(
        bytes,
        animation.width,
        animation.height,
        frames,
        animation.loop_count,
        animation.truncated,
    )?;
    Ok(Some(finished))
}
