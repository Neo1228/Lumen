//! zlib and DEFLATE.

use super::*;

/* ---------- zlib / DEFLATE ---------- */

pub(super) struct Bits<'a> {
    pub(super) data: &'a [u8],
    pub(super) byte: usize,
    pub(super) bit: u8,
}

pub(super) struct Huffman {
    pub(super) counts: [u16; 16],
    pub(super) first_code: [u32; 16],
    pub(super) first_index: [u32; 16],
    pub(super) symbols: Vec<u16>,
}

impl Huffman {
    pub(super) fn build(lengths: &[u8]) -> Option<Self> {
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

    pub(super) fn decode(&self, bits: &mut Bits<'_>) -> Option<u16> {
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

pub(super) const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];

pub(super) const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];

pub(super) const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];

pub(super) const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

pub(super) const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

pub(super) fn fixed_trees() -> (Huffman, Huffman) {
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

pub(super) fn dynamic_trees(bits: &mut Bits<'_>) -> Option<(Huffman, Huffman)> {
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

pub(super) fn inflate_block(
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

pub(super) fn inflate_raw(data: &[u8], limit: usize) -> Option<Vec<u8>> {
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

pub(super) fn adler32(data: &[u8]) -> u32 {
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
pub(crate) fn inflate_zlib(data: &[u8], limit: usize) -> Result<Vec<u8>, DecodeError> {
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

pub(super) fn stored_zlib(raw: &[u8]) -> Vec<u8> {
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

pub(super) fn write_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(&[&kind, data]).to_be_bytes());
}
