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

fn extended(header: &[u8], rest: &[u8]) -> Result<DecodedImage, Error> {
    let header = header.get(..10).ok_or(Error::Truncated)?;
    let canvas_w = le24(header, 4)? as u32 + 1;
    let canvas_h = le24(header, 7)? as u32 + 1;
    let (cw, ch) = checked_dimensions(canvas_w, canvas_h)?;
    let animated = header[0] & 0x02 != 0;
    let found = collect(rest);
    let use_animation = found.animation_frame.is_some() && (animated || found.bitstream.is_none());
    if !use_animation {
        let (tag, data) = found.bitstream.ok_or(Error::Malformed("WebP image data"))?;
        let frame = decode_frame(tag, data, found.alpha)?;
        if frame.width != cw || frame.height != ch {
            return Err(Error::Malformed("WebP canvas size"));
        }
        return Ok(DecodedImage {
            width: canvas_w,
            height: canvas_h,
            rgba: frame.rgba,
        });
    }
    let anmf = found.animation_frame.unwrap_or_default();
    let (x, y) = (le24(anmf, 0)? * 2, le24(anmf, 3)? * 2);
    let (fw, fh) = (le24(anmf, 6)? + 1, le24(anmf, 9)? + 1);
    if anmf.len() < 16 || x + fw > cw || y + fh > ch {
        return Err(Error::Malformed("WebP animation frame"));
    }
    let inner = collect(&anmf[16..]);
    let (tag, data) = inner.bitstream.ok_or(Error::Malformed("WebP frame data"))?;
    let frame = decode_frame(tag, data, inner.alpha)?;
    if frame.width != fw || frame.height != fh {
        return Err(Error::Malformed("WebP frame size"));
    }
    // The preview shows the first frame on a transparent canvas.
    let mut canvas = vec![0u8; cw * ch * 4];
    for row in 0..fh {
        let from = row * fw * 4;
        let to = ((y + row) * cw + x) * 4;
        canvas[to..to + fw * 4].copy_from_slice(&frame.rgba[from..from + fw * 4]);
    }
    Ok(DecodedImage {
        width: canvas_w,
        height: canvas_h,
        rgba: canvas,
    })
}

/// Decode a WebP file (lossy, lossless, alpha, or the first frame of an animation) to RGBA8.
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
        b"VP8X" => extended(first.data, body.get(first.next..).unwrap_or_default()),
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
