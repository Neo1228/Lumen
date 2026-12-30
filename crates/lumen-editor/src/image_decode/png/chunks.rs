//! PNG chunk framing and header parsing.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct Header {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) depth: u8,
    pub(super) color: u8,
    pub(super) interlace: u8,
}

impl Header {
    pub(super) fn channels(self) -> Option<usize> {
        match self.color {
            0 | 3 => Some(1),
            2 => Some(3),
            4 => Some(2),
            6 => Some(4),
            _ => None,
        }
    }

    pub(super) fn valid(self) -> bool {
        let depth_ok = match self.color {
            0 => matches!(self.depth, 1 | 2 | 4 | 8 | 16),
            3 => matches!(self.depth, 1 | 2 | 4 | 8),
            2 | 4 | 6 => matches!(self.depth, 8 | 16),
            _ => false,
        };
        depth_ok && self.interlace <= 1 && self.channels().is_some()
    }

    pub(super) fn bits_per_pixel(self) -> usize {
        self.channels().unwrap_or(1) * usize::from(self.depth)
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Fctl {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) delay_num: u16,
    pub(super) delay_den: u16,
    pub(super) dispose: u8,
    pub(super) blend: u8,
}

impl Fctl {
    pub(super) fn delay_ms(self) -> u32 {
        let den = if self.delay_den == 0 {
            100
        } else {
            u32::from(self.delay_den)
        };
        (u32::from(self.delay_num) * 1000 / den).min(60_000)
    }
}

pub(super) fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at + 4)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub(super) fn be16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at + 2)?;
    Some(u16::from_be_bytes([slice[0], slice[1]]))
}

pub(super) fn crc32(parts: &[&[u8]]) -> u32 {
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

pub(super) fn parse_header(data: &[u8]) -> Result<Header, DecodeError> {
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

pub(super) fn parse_fctl(data: &[u8]) -> Result<(u32, Fctl), DecodeError> {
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

pub(super) type Chunk<'a> = ([u8; 4], &'a [u8]);

pub(super) struct Chunks<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
}
