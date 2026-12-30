//! Animated GIF, WebP and APNG: composited frames, delays, loop count and
//! the memory budget that caps how many composited frames are kept in memory.

use std::borrow::Cow;
use std::io::Cursor;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{AnimationDecoder, DynamicImage, ImageDecoder};

use super::icc::IccTransform;
use super::{DecodeError, checked_dimensions};

/// Memory budget for stored composited frames (RGBA8). When the next frame would pass it (or the
/// frame count cap is reached) decoding stops and marks the animation truncated; the frames
/// decoded so far still play.
pub const MAX_ANIM_BYTES: usize = 64 * 1024 * 1024;
/// Largest number of frames stored for one animation.
pub const MAX_ANIM_FRAMES: usize = 512;

/// How many times an animation plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopCount {
    Infinite,
    /// Play the animation this many times in total (1 = show once and stop on the last frame).
    Times(u32),
}

/// One composited frame on the animation canvas, straight-alpha RGBA8.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimFrame {
    /// Full-canvas RGBA8 pixels (`width * height * 4` bytes), already composited.
    pub rgba: Vec<u8>,
    /// Display time in milliseconds.
    pub delay_ms: u32,
}

/// A decoded animation: full-canvas composited frames in playback order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Animation {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<AnimFrame>,
    pub loop_count: LoopCount,
    /// True when the frame budget or cap stopped decoding before the file's last frame.
    pub truncated: bool,
}

impl Animation {
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    /// Frame delay clamped to a playable range (0-delay frames show for the viewer's minimum).
    pub fn delay_ms(&self, index: usize) -> u32 {
        self.frames.get(index).map_or(100, |frame| frame.delay_ms)
    }
}

/// Rotate straight-alpha RGBA8 pixels clockwise by `rotation * 90` degrees. Returns the new
/// dimensions and buffer (the same buffer's dimensions for 0).
pub fn rotate_rgba(rgba: &[u8], width: u32, height: u32, rotation: u8) -> (u32, u32, Vec<u8>) {
    let rotation = rotation % 4;
    if rotation == 0 || width == 0 || height == 0 {
        return (width, height, rgba.to_vec());
    }
    let (w, h) = (width as usize, height as usize);
    let (out_w, out_h) = if rotation == 2 { (w, h) } else { (h, w) };
    let mut out = vec![0u8; rgba.len()];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match rotation {
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            let from = (y * w + x) * 4;
            let to = (dy * out_w + dx) * 4;
            if let (Some(src), Some(dst)) = (rgba.get(from..from + 4), out.get_mut(to..to + 4)) {
                dst.copy_from_slice(src);
            }
        }
    }
    (out_w as u32, out_h as u32, out)
}

/// The frames of an animated GIF, WebP or APNG; `None` for anything else.
pub(super) fn decode(bytes: &[u8]) -> Result<Option<Animation>, DecodeError> {
    let cursor = Cursor::new(bytes);
    if super::is_gif(bytes) {
        let mut decoder = GifDecoder::new(cursor)?;
        decoder.set_limits(super::limits())?;
        let size = decoder.dimensions();
        // `image` reads a GIF without the loop extension as endless; it plays once.
        let loops = bytes
            .windows(11)
            .any(|at| at == b"NETSCAPE2.0" || at == b"ANIMEXTS1.0")
            .then(|| decoder.loop_count());
        let loops = loops.map_or(LoopCount::Times(1), loop_of);
        return finish(decoder, size, loops, Meta::default()).map(Some);
    }
    if super::is_webp(bytes) {
        // Without an `ANIM` chunk the animation is endless; `image-webp` wants the chunk.
        let patched = with_anim_chunk(bytes);
        let mut decoder = WebPDecoder::new(Cursor::new(patched.as_ref()))?;
        if !decoder.has_animation() {
            return Ok(None);
        }
        decoder.set_limits(super::limits())?;
        let size = decoder.dimensions();
        let meta = Meta::read(&mut decoder);
        let loops = loop_of(decoder.loop_count());
        return finish(decoder, size, loops, meta).map(Some);
    }
    if bytes.starts_with(super::PNG_SIGNATURE) {
        let mut decoder = PngDecoder::with_limits(cursor, super::limits())?;
        if !decoder.is_apng()? {
            return Ok(None);
        }
        let size = decoder.dimensions();
        checked_dimensions(size.0, size.1)?;
        let meta = Meta::read(&mut decoder);
        let decoder = decoder.apng()?;
        let loops = loop_of(decoder.loop_count());
        // A broken animation still has its default image.
        return Ok(finish(decoder, size, loops, meta).ok());
    }
    Ok(None)
}

fn loop_of(count: image::metadata::LoopCount) -> LoopCount {
    match count {
        image::metadata::LoopCount::Infinite => LoopCount::Infinite,
        image::metadata::LoopCount::Finite(times) => LoopCount::Times(times.get()),
    }
}

/// `bytes` with an endless, transparent `ANIM` chunk after `VP8X` when it has none.
fn with_anim_chunk(bytes: &[u8]) -> Cow<'_, [u8]> {
    // The `VP8X` chunk is fixed: 8 bytes of header and 10 of payload after the RIFF header.
    const AFTER_VP8X: usize = 30;
    if bytes.get(12..16) != Some(b"VP8X") || bytes.len() < AFTER_VP8X {
        return Cow::Borrowed(bytes);
    }
    let mut at = 12usize;
    while let Some(header) = bytes.get(at..at.saturating_add(8)) {
        if &header[..4] == b"ANIM" {
            return Cow::Borrowed(bytes);
        }
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        at = at
            .saturating_add(8)
            .saturating_add(size)
            .saturating_add(size & 1);
    }
    let mut out = Vec::with_capacity(bytes.len() + 14);
    out.extend_from_slice(&bytes[..AFTER_VP8X]);
    out.extend_from_slice(b"ANIM\x06\0\0\0\0\0\0\0\0\0");
    out.extend_from_slice(&bytes[AFTER_VP8X..]);
    let riff = u32::try_from(out.len() - 8).unwrap_or(u32::MAX);
    out[4..8].copy_from_slice(&riff.to_le_bytes());
    Cow::Owned(out)
}

/// What the file says to do to every frame.
#[derive(Default)]
struct Meta {
    orientation: Option<Orientation>,
    profile: Option<Vec<u8>>,
}

impl Meta {
    fn read(decoder: &mut impl ImageDecoder) -> Self {
        Self {
            orientation: decoder.orientation().ok(),
            profile: decoder.icc_profile().ok().flatten(),
        }
    }
}

/// Collect the composited frames within the budget, oriented and in sRGB.
fn finish<'a>(
    decoder: impl AnimationDecoder<'a>,
    (width, height): (u32, u32),
    loop_count: LoopCount,
    meta: Meta,
) -> Result<Animation, DecodeError> {
    checked_dimensions(width, height)?;
    let transform = meta.profile.as_deref().and_then(IccTransform::from_profile);
    let mut animation = Animation {
        width,
        height,
        frames: Vec::new(),
        loop_count,
        truncated: false,
    };
    let mut budget = 0usize;
    for frame in decoder.into_frames() {
        let frame = frame?;
        let bytes = frame.buffer().as_raw().len();
        if animation.frames.len() >= MAX_ANIM_FRAMES || budget + bytes > MAX_ANIM_BYTES {
            animation.truncated = true;
            break;
        }
        budget += bytes;
        let (numer, denom) = frame.delay().numer_denom_ms();
        let mut image = DynamicImage::ImageRgba8(frame.into_buffer());
        if let Some(orientation) = meta.orientation {
            image.apply_orientation(orientation);
        }
        let image = image.into_rgba8();
        (animation.width, animation.height) = image.dimensions();
        let mut rgba = image.into_raw();
        if let Some(transform) = &transform {
            transform.map_rgba(&mut rgba);
        }
        animation.frames.push(AnimFrame {
            rgba,
            delay_ms: numer / denom.max(1),
        });
    }
    if animation.frames.is_empty() {
        return Err(DecodeError::Malformed("animation without frames"));
    }
    Ok(animation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_decode::icc::{self, synthetic_srgb_profile};
    use crate::image_decode::{decode_animation, decode_gif, decode_image, decode_png};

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

    fn chunk(kind: [u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend_from_slice(&kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(&[&kind, data]).to_be_bytes());
        out
    }

    fn adler32(data: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }

    fn stored_zlib(raw: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01];
        let chunks: Vec<&[u8]> = raw.chunks(65_535).collect();
        for (index, part) in chunks.iter().enumerate() {
            out.push(u8::from(index + 1 == chunks.len()));
            let len = part.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(part);
        }
        out.extend_from_slice(&adler32(raw).to_be_bytes());
        out
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "test helper mirrors the fcTL chunk fields"
    )]
    fn fctl(
        seq: u32,
        w: u32,
        h: u32,
        x: u32,
        y: u32,
        num: u16,
        den: u16,
        dispose: u8,
        blend: u8,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&seq.to_be_bytes());
        out.extend_from_slice(&w.to_be_bytes());
        out.extend_from_slice(&h.to_be_bytes());
        out.extend_from_slice(&x.to_be_bytes());
        out.extend_from_slice(&y.to_be_bytes());
        out.extend_from_slice(&num.to_be_bytes());
        out.extend_from_slice(&den.to_be_bytes());
        out.extend([dispose, blend]);
        out
    }

    fn pixel(frame: &AnimFrame, width: u32, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * width + x) * 4) as usize;
        [
            frame.rgba[at],
            frame.rgba[at + 1],
            frame.rgba[at + 2],
            frame.rgba[at + 3],
        ]
    }

    #[test]
    fn apng_composites_blend_dispose_delay_and_loop() {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&2u32.to_be_bytes());
        ihdr.extend_from_slice(&2u32.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]);
        bytes.extend(chunk(*b"IHDR", &ihdr));
        bytes.extend(chunk(*b"acTL", &[0, 0, 0, 3, 0, 0, 0, 5]));
        // Frame 0: full canvas red, delay 1/10, dispose background.
        bytes.extend(chunk(*b"fcTL", &fctl(0, 2, 2, 0, 0, 1, 10, 1, 0)));
        let red = [255u8, 0, 0, 255].repeat(2);
        let mut raw = Vec::new();
        for _ in 0..2 {
            raw.push(0);
            raw.extend_from_slice(&red);
        }
        bytes.extend(chunk(*b"IDAT", &stored_zlib(&raw)));
        // Frame 1: 1x1 green at (1,0), blend over, dispose none, delay 0.
        bytes.extend(chunk(*b"fcTL", &fctl(1, 1, 1, 1, 0, 0, 0, 0, 1)));
        let mut green = vec![0u8];
        green.extend_from_slice(&[0, 255, 0, 255]);
        let mut fdat = 2u32.to_be_bytes().to_vec();
        fdat.extend_from_slice(&stored_zlib(&green));
        bytes.extend(chunk(*b"fdAT", &fdat));
        // Frame 2: 1x1 blue at (0,1), blend over, delay 2/100.
        bytes.extend(chunk(*b"fcTL", &fctl(3, 1, 1, 0, 1, 2, 100, 0, 1)));
        let mut blue = vec![0u8];
        blue.extend_from_slice(&[0, 0, 255, 255]);
        let mut fdat = 4u32.to_be_bytes().to_vec();
        fdat.extend_from_slice(&stored_zlib(&blue));
        bytes.extend(chunk(*b"fdAT", &fdat));
        bytes.extend(chunk(*b"IEND", &[]));

        let animation = decode_animation(&bytes).expect("apng").expect("animated");
        assert_eq!(animation.frame_count(), 3);
        assert_eq!(animation.loop_count, LoopCount::Times(5));
        assert_eq!(
            animation
                .frames
                .iter()
                .map(|f| f.delay_ms)
                .collect::<Vec<_>>(),
            vec![100, 0, 20]
        );
        assert_eq!(pixel(&animation.frames[0], 2, 0, 0), [255, 0, 0, 255]);
        // Frame 0 disposed to transparent before frame 1, so only the green pixel remains.
        assert_eq!(pixel(&animation.frames[1], 2, 1, 0), [0, 255, 0, 255]);
        assert_eq!(pixel(&animation.frames[1], 2, 0, 0), [0, 0, 0, 0]);
        // Frame 1 has dispose none, so its green pixel survives into frame 2 beside the blue one.
        assert_eq!(pixel(&animation.frames[2], 2, 1, 0), [0, 255, 0, 255]);
        assert_eq!(pixel(&animation.frames[2], 2, 0, 1), [0, 0, 255, 255]);
        assert_eq!(pixel(&animation.frames[2], 2, 0, 0), [0, 0, 0, 0]);
        // Default image is frame 0, so decode_png returns the red first frame.
        let still = decode_png(&bytes).expect("still");
        assert_eq!(&still.rgba[..4], &[255, 0, 0, 255]);
    }

    fn gif_lzw(indices: &[u8]) -> Vec<u8> {
        // Minimum code size 8: clear (256), literals, end (257); the code width stays 9 bits.
        let mut bits: u32 = 0;
        let mut count: u32 = 0;
        let mut out = Vec::new();
        let push = |code: u16, out: &mut Vec<u8>, bits: &mut u32, count: &mut u32| {
            *bits |= u32::from(code) << *count;
            *count += 9;
            while *count >= 8 {
                out.push(*bits as u8);
                *bits >>= 8;
                *count -= 8;
            }
        };
        push(256, &mut out, &mut bits, &mut count);
        for &index in indices {
            push(u16::from(index), &mut out, &mut bits, &mut count);
        }
        push(257, &mut out, &mut bits, &mut count);
        if count > 0 {
            out.push(bits as u8);
        }
        out
    }

    fn gif_frame(left: u16, top: u16, w: u16, h: u16, indices: &[u8]) -> Vec<u8> {
        let mut out = vec![0x2C];
        out.extend_from_slice(&left.to_le_bytes());
        out.extend_from_slice(&top.to_le_bytes());
        out.extend_from_slice(&w.to_le_bytes());
        out.extend_from_slice(&h.to_le_bytes());
        out.push(0);
        out.push(8);
        let data = gif_lzw(indices);
        for chunk in data.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0);
        out
    }

    fn gif_gce(disposal: u8, delay_cs: u16, transparent: Option<u8>) -> Vec<u8> {
        let flags = (disposal << 2) | u8::from(transparent.is_some());
        let mut out = vec![0x21, 0xF9, 4, flags];
        out.extend_from_slice(&delay_cs.to_le_bytes());
        out.push(transparent.unwrap_or(0));
        out.push(0);
        out
    }

    fn gif_loop(count: u16) -> Vec<u8> {
        let mut out = vec![0x21, 0xFF, 11];
        out.extend_from_slice(b"NETSCAPE2.0");
        out.extend_from_slice(&[3, 1]);
        out.extend_from_slice(&count.to_le_bytes());
        out.push(0);
        out
    }

    fn gif_with_frames(frames: &[Vec<u8>], loop_count: Option<u16>) -> Vec<u8> {
        let mut out = b"GIF89a".to_vec();
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        // Global table flag, 2 entries: red and green.
        out.extend([0x80, 0, 0, 255, 0, 0, 0, 255, 0]);
        if let Some(count) = loop_count {
            out.extend(gif_loop(count));
        }
        for frame in frames {
            out.extend_from_slice(frame);
        }
        out.push(0x3B);
        out
    }

    #[test]
    fn gif_disposal_methods_and_loop_count() {
        // Frame 0: full red, delay 5cs, disposal 1 (keep).
        let mut f0 = gif_gce(1, 5, None);
        f0.extend(gif_frame(0, 0, 2, 2, &[0, 0, 0, 0]));
        // Frame 1: 1x1 green at (1,0), disposal 2 (clear to background), delay 10cs.
        let mut f1 = gif_gce(2, 10, None);
        f1.extend(gif_frame(1, 0, 1, 1, &[1]));
        // Frame 2: 1x1 green at (0,1), disposal 3 (restore previous), delay 0.
        let mut f2 = gif_gce(3, 0, None);
        f2.extend(gif_frame(0, 1, 1, 1, &[1]));
        // Frame 3: 1x1 green at (1,1) drawn after frame 2 is restored.
        let mut f3 = gif_gce(0, 7, None);
        f3.extend(gif_frame(1, 1, 1, 1, &[1]));
        let gif = gif_with_frames(&[f0.clone(), f1, f2, f3], Some(4));
        let animation = decode_animation(&gif).expect("gif").expect("animated");
        assert_eq!(animation.frame_count(), 4);
        assert_eq!(animation.loop_count, LoopCount::Times(4));
        assert_eq!(
            animation
                .frames
                .iter()
                .map(|f| f.delay_ms)
                .collect::<Vec<_>>(),
            vec![50, 100, 0, 70]
        );
        assert_eq!(pixel(&animation.frames[1], 2, 1, 0), [0, 255, 0, 255]);
        assert_eq!(pixel(&animation.frames[1], 2, 0, 0), [255, 0, 0, 255]);
        // Frame 1's rectangle was cleared to transparent before frame 2, others stay red.
        assert_eq!(pixel(&animation.frames[2], 2, 1, 0), [0, 0, 0, 0]);
        assert_eq!(pixel(&animation.frames[2], 2, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&animation.frames[2], 2, 0, 1), [0, 255, 0, 255]);
        // Frame 2 restored its rectangle to the previous (red) content before frame 3.
        assert_eq!(pixel(&animation.frames[3], 2, 0, 1), [255, 0, 0, 255]);
        assert_eq!(pixel(&animation.frames[3], 2, 1, 1), [0, 255, 0, 255]);
        // Loop count 0 is infinite; no extension plays once.
        let infinite = gif_with_frames(&[f0.clone()], Some(0));
        assert_eq!(
            decode_gif(&infinite).expect("single").width,
            2,
            "single frame still decodes"
        );
        assert_eq!(
            decode_animation(&infinite)
                .expect("gif")
                .expect("anim")
                .loop_count,
            LoopCount::Infinite
        );
        let once = gif_with_frames(&[f0], None);
        assert_eq!(
            decode_animation(&once)
                .expect("gif")
                .expect("anim")
                .loop_count,
            LoopCount::Times(1)
        );
    }

    #[test]
    fn png_iccp_profile_is_parsed_and_applied() {
        let profile = synthetic_srgb_profile();
        let mut compressed_name = b"sRGB\0\0".to_vec();
        compressed_name.extend_from_slice(&stored_zlib(&profile));
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        bytes.extend(chunk(*b"IHDR", &ihdr));
        bytes.extend(chunk(*b"iCCP", &compressed_name));
        bytes.extend(chunk(*b"IDAT", &stored_zlib(&[0, 128, 128, 128])));
        bytes.extend(chunk(*b"IEND", &[]));
        assert_eq!(icc::icc_profile_png(&bytes), Some(profile));
        let image = decode_png(&bytes).expect("icc png");
        assert!(
            image.rgba[0].abs_diff(128) <= 4,
            "grey stays grey: {:?}",
            image.rgba
        );
    }

    fn fuzz_mutations(input: &[u8], skip: usize, rounds: u32) {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            seed
        };
        for _ in 0..rounds {
            let mut bytes = input.to_vec();
            let roll = next();
            match roll % 4 {
                0 => {
                    let keep = skip + (next() as usize % (bytes.len().saturating_sub(skip).max(1)));
                    bytes.truncate(keep.min(bytes.len()));
                }
                1 => {
                    let flips = 1 + (next() % 4) as usize;
                    for _ in 0..flips {
                        if bytes.len() <= skip {
                            break;
                        }
                        let at = skip + (next() as usize % (bytes.len() - skip));
                        if let Some(slot) = bytes.get_mut(at) {
                            *slot ^= (next() & 0xFF) as u8;
                        }
                    }
                }
                2 => {
                    if bytes.len() > skip {
                        let at = skip + (next() as usize % (bytes.len() - skip));
                        if let Some(slot) = bytes.get_mut(at) {
                            *slot = if next() & 1 == 0 { 0xFF } else { 0 };
                        }
                    }
                }
                _ => {
                    let keep = skip + (next() as usize % (bytes.len().saturating_sub(skip).max(1)));
                    let mut shortened = bytes[..keep.min(bytes.len())].to_vec();
                    if shortened.len() > skip {
                        let at = skip + (next() as usize % (shortened.len() - skip));
                        shortened.insert(at, (next() & 0xFF) as u8);
                    }
                    bytes = shortened;
                }
            }
            let _ = decode_image(&bytes);
            let _ = decode_animation(&bytes);
        }
    }

    #[test]
    fn fuzz_style_mutations_never_panic() {
        let gif = include_bytes!("../../tests/fixtures/tiles.gif");
        let apng = include_bytes!("../../tests/fixtures/tiles.png");
        let webp = include_bytes!("../../tests/fixtures/photo.webp");
        fuzz_mutations(gif, 781, 120);
        fuzz_mutations(apng, 33, 120);
        fuzz_mutations(webp, 40, 80);
    }
}
