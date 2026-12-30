//! In-tree PNG and APNG decoder: zlib/DEFLATE inflate, all colour types and bit depths (1/2/4/8/16,
//! 16-bit values rounded down to 8), Adam7 interlacing, `tRNS`/`PLTE`, `iCCP` profiles, `eXIf`
//! metadata and APNG `acTL`/`fcTL`/`fdAT` frames with disposal, blending, delays and loop count.
//! Standard library only, no `unsafe`.

mod apng;
mod chunks;
mod filters;
mod inflate;
use self::apng::{compose_animation, valid_fctl};
use self::chunks::{Chunk, Chunks, Fctl, Header, be16, be32, crc32, parse_fctl, parse_header};
use self::filters::{RawPixels, decode_raw};
pub(super) use self::inflate::inflate_zlib;
use self::inflate::{Bits, stored_zlib, write_chunk};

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
    write_chunk(&mut out, *b"IHDR", &ihdr);
    write_chunk(&mut out, *b"IDAT", &stored_zlib(&raw));
    write_chunk(&mut out, *b"IEND", &[]);
    Some(out)
}

#[cfg(test)]
use self::inflate::adler32;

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
