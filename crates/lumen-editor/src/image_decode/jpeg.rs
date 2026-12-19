//! Baseline and progressive JPEG decoding (Huffman entropy decoding, spectral selection and
//! successive approximation, integer-to-float separable IDCT, nearest-neighbour chroma
//! upsampling) into straight-alpha RGBA8. Standard library only; every allocation is bounded by
//! the dimension checks in [`super::checked_dimensions`].

use std::sync::OnceLock;

use super::{DecodeError, DecodedImage, checked_dimensions};

/// Natural-order coefficient index for each zigzag position.
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes([
        *bytes.get(at)?,
        *bytes.get(at + 1)?,
    ])))
}

/// Canonical Huffman table from code lengths.
#[derive(Debug)]
struct Huffman {
    counts: [u16; 17],
    symbols: Vec<u8>,
}

impl Huffman {
    fn parse(counts: [u8; 16], symbols: &[u8]) -> Result<Self, DecodeError> {
        let mut table = Self {
            counts: [0; 17],
            symbols: symbols.to_vec(),
        };
        for (index, count) in counts.iter().enumerate() {
            table.counts[index + 1] = u16::from(*count);
        }
        Ok(table)
    }

    /// Decode one symbol from the MSB-first entropy bitstream.
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u8, DecodeError> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=16 {
            code = (code << 1) | i32::from(br.read_bit()?);
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let at = index + (code - first);
                if at < 0 {
                    return Err(DecodeError::Malformed("huffman code"));
                }
                return self
                    .symbols
                    .get(at as usize)
                    .copied()
                    .ok_or(DecodeError::Malformed("huffman symbol"));
            }
            index += count;
            first = (first + count) << 1;
            if first > (1 << 16) {
                break;
            }
        }
        Err(DecodeError::Malformed("huffman code"))
    }
}

/// MSB-first reader over byte-stuffed JPEG entropy data. Stops cleanly at the next marker.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bits: u32,
    count: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bits: 0,
            count: 0,
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        let byte = *self.data.get(self.pos)?;
        if byte != 0xFF {
            self.pos += 1;
            return Some(byte);
        }
        let ff = self.pos;
        let mut at = ff + 1;
        while self.data.get(at) == Some(&0xFF) {
            at += 1;
        }
        let next = *self.data.get(at)?;
        if next == 0x00 {
            self.pos = at + 1;
            return Some(0xFF);
        }
        // A real marker ends the entropy-coded segment; leave `pos` on its 0xFF.
        self.pos = ff;
        None
    }

    fn read_bit(&mut self) -> Result<u8, DecodeError> {
        if self.count == 0 {
            let byte = self.next_byte().ok_or(DecodeError::Truncated)?;
            self.bits = u32::from(byte);
            self.count = 8;
        }
        self.count -= 1;
        Ok(((self.bits >> self.count) & 1) as u8)
    }

    fn read_bits(&mut self, n: u8) -> Result<u32, DecodeError> {
        let mut value = 0u32;
        for _ in 0..n {
            value = (value << 1) | u32::from(self.read_bit()?);
        }
        Ok(value)
    }

    /// Byte-align and consume an expected RSTn marker.
    fn restart(&mut self) -> Result<(), DecodeError> {
        self.count = 0;
        self.bits = 0;
        if self.data.get(self.pos) != Some(&0xFF) {
            return Err(DecodeError::Malformed("restart marker"));
        }
        let marker = *self.data.get(self.pos + 1).ok_or(DecodeError::Truncated)?;
        if !(0xD0..=0xD7).contains(&marker) {
            return Err(DecodeError::Malformed("restart marker"));
        }
        self.pos += 2;
        Ok(())
    }
}

fn receive_extend(br: &mut BitReader<'_>, n: u8) -> Result<i32, DecodeError> {
    if n == 0 {
        return Ok(0);
    }
    if n > 15 {
        return Err(DecodeError::Malformed("coefficient size"));
    }
    let value = br.read_bits(n)? as i32;
    let threshold = 1 << (n - 1);
    if value < threshold {
        Ok(value - ((1 << n) - 1))
    } else {
        Ok(value)
    }
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    tq: usize,
    /// Actual block columns and rows of the component's pixel grid.
    bw: usize,
    bh: usize,
    /// Padded block grid stride and rows (whole MCUs).
    stride: usize,
    blocks: Vec<[i16; 64]>,
}

struct Frame {
    width: usize,
    height: usize,
    max_h: usize,
    max_v: usize,
    progressive: bool,
    comps: Vec<Component>,
}

#[derive(Clone, Copy)]
struct ScanComp {
    ci: usize,
    dc: usize,
    ac: usize,
}

struct Tables {
    quant: [[u16; 64]; 4],
    quant_set: [bool; 4],
    dc: [Option<Huffman>; 4],
    ac: [Option<Huffman>; 4],
    restart_interval: usize,
}

pub(super) fn decode(bytes: &[u8]) -> Result<DecodedImage, DecodeError> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(DecodeError::Malformed("SOI"));
    }
    let mut pos = 2usize;
    let mut tables = Tables {
        quant: [[0; 64]; 4],
        quant_set: [false; 4],
        dc: [None, None, None, None],
        ac: [None, None, None, None],
        restart_interval: 0,
    };
    let mut frame: Option<Frame> = None;
    let mut scans = 0usize;
    while pos + 1 < bytes.len() {
        if bytes[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        let marker = *bytes.get(pos).ok_or(DecodeError::Truncated)?;
        pos += 1;
        match marker {
            0xD8 | 0x01 | 0xD0..=0xD7 => {}
            0xD9 => break,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                if marker != 0xC0 && marker != 0xC1 && marker != 0xC2 {
                    return Err(DecodeError::Unsupported("JPEG frame type"));
                }
                if frame.is_some() {
                    return Err(DecodeError::Malformed("multiple frames"));
                }
                frame = Some(parse_frame(bytes, &mut pos, marker == 0xC2)?);
            }
            0xC4 => parse_dht(bytes, &mut pos, &mut tables)?,
            0xDB => parse_dqt(bytes, &mut pos, &mut tables)?,
            0xDD => {
                let len = be16(bytes, pos).ok_or(DecodeError::Truncated)?;
                if len != 4 {
                    return Err(DecodeError::Malformed("DRI length"));
                }
                tables.restart_interval = be16(bytes, pos + 2).ok_or(DecodeError::Truncated)?;
                pos += len;
            }
            0xDA => {
                let frame = frame
                    .as_mut()
                    .ok_or(DecodeError::Malformed("scan before frame"))?;
                decode_scan(bytes, &mut pos, frame, &tables)?;
                scans += 1;
            }
            0xDC | 0xFE | 0xE0..=0xEF => {
                let len = be16(bytes, pos).ok_or(DecodeError::Truncated)?;
                if len < 2 {
                    return Err(DecodeError::Malformed("segment length"));
                }
                pos = pos.checked_add(len).ok_or(DecodeError::Truncated)?;
                if pos > bytes.len() {
                    return Err(DecodeError::Truncated);
                }
            }
            _ => return Err(DecodeError::Malformed("marker")),
        }
    }
    let frame = frame.ok_or(DecodeError::Malformed("missing frame"))?;
    if scans == 0 {
        return Err(DecodeError::Malformed("missing scan"));
    }
    finish(frame, &tables)
}

fn parse_frame(bytes: &[u8], pos: &mut usize, progressive: bool) -> Result<Frame, DecodeError> {
    let len = be16(bytes, *pos).ok_or(DecodeError::Truncated)?;
    if len < 8 || *pos + len > bytes.len() {
        return Err(DecodeError::Truncated);
    }
    let seg = &bytes[*pos + 2..*pos + len];
    let precision = seg[0];
    if precision != 8 {
        return Err(DecodeError::Unsupported("bit depth"));
    }
    let height = u32::from(u16::from_be_bytes([seg[1], seg[2]]));
    let width = u32::from(u16::from_be_bytes([seg[3], seg[4]]));
    let (width, height) = checked_dimensions(width, height)?;
    let count = seg[5] as usize;
    if count == 0 || count > 4 || seg.len() < 6 + count * 3 {
        return Err(DecodeError::Malformed("frame components"));
    }
    if count != 1 && count != 3 {
        return Err(DecodeError::Unsupported("colour model"));
    }
    let mut comps = Vec::with_capacity(count);
    let mut max_h = 1usize;
    let mut max_v = 1usize;
    for index in 0..count {
        let base = 6 + index * 3;
        let id = seg[base];
        let h = usize::from(seg[base + 1] >> 4);
        let v = usize::from(seg[base + 1] & 0x0F);
        let tq = usize::from(seg[base + 2]);
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) || tq >= 4 {
            return Err(DecodeError::Malformed("sampling factor"));
        }
        if comps.iter().any(|c: &Component| c.id == id) {
            return Err(DecodeError::Malformed("duplicate component"));
        }
        max_h = max_h.max(h);
        max_v = max_v.max(v);
        comps.push(Component {
            id,
            h,
            v,
            tq,
            bw: 0,
            bh: 0,
            stride: 0,
            blocks: Vec::new(),
        });
    }
    let mcu_w = max_h * 8;
    let mcu_h = max_v * 8;
    let mcus_x = width.div_ceil(mcu_w);
    let mcus_y = height.div_ceil(mcu_h);
    let mut total_blocks = 0usize;
    for comp in &mut comps {
        comp.bw = (width * comp.h).div_ceil(max_h * 8);
        comp.bh = (height * comp.v).div_ceil(max_v * 8);
        comp.stride = mcus_x * comp.h;
        let rows = mcus_y * comp.v;
        let count_blocks = comp
            .stride
            .checked_mul(rows)
            .ok_or(DecodeError::Dimensions)?;
        total_blocks = total_blocks
            .checked_add(count_blocks)
            .ok_or(DecodeError::Dimensions)?;
        comp.blocks = vec![[0i16; 64]; count_blocks];
    }
    if total_blocks == 0 || total_blocks > 2_000_000 {
        return Err(DecodeError::Dimensions);
    }
    *pos += len;
    Ok(Frame {
        width,
        height,
        max_h,
        max_v,
        progressive,
        comps,
    })
}

fn parse_dqt(bytes: &[u8], pos: &mut usize, tables: &mut Tables) -> Result<(), DecodeError> {
    let len = be16(bytes, *pos).ok_or(DecodeError::Truncated)?;
    if len < 2 || *pos + len > bytes.len() {
        return Err(DecodeError::Truncated);
    }
    let mut at = *pos + 2;
    let end = *pos + len;
    while at < end {
        let spec = bytes[at];
        at += 1;
        let precision = spec >> 4;
        let id = usize::from(spec & 0x0F);
        if id >= 4 || precision > 1 {
            return Err(DecodeError::Malformed("quantization table"));
        }
        let step = 1 + usize::from(precision);
        if at + 64 * step > end {
            return Err(DecodeError::Truncated);
        }
        let mut table = [0u16; 64];
        for k in 0..64 {
            let value = if precision == 0 {
                u16::from(bytes[at + k])
            } else {
                u16::from_be_bytes([bytes[at + k * 2], bytes[at + k * 2 + 1]])
            };
            if value == 0 {
                return Err(DecodeError::Malformed("zero quantizer"));
            }
            table[ZIGZAG[k]] = value;
        }
        tables.quant[id] = table;
        tables.quant_set[id] = true;
        at += 64 * step;
    }
    *pos += len;
    Ok(())
}

fn parse_dht(bytes: &[u8], pos: &mut usize, tables: &mut Tables) -> Result<(), DecodeError> {
    let len = be16(bytes, *pos).ok_or(DecodeError::Truncated)?;
    if len < 2 || *pos + len > bytes.len() {
        return Err(DecodeError::Truncated);
    }
    let mut at = *pos + 2;
    let end = *pos + len;
    while at < end {
        if at + 17 > end {
            return Err(DecodeError::Truncated);
        }
        let spec = bytes[at];
        let class = spec >> 4;
        let id = usize::from(spec & 0x0F);
        if class > 1 || id >= 4 {
            return Err(DecodeError::Malformed("huffman table"));
        }
        let mut counts = [0u8; 16];
        let mut total = 0usize;
        for (index, count) in counts.iter_mut().enumerate() {
            *count = bytes[at + 1 + index];
            total += usize::from(*count);
        }
        at += 17;
        if total == 0 || total > 256 || at + total > end {
            return Err(DecodeError::Malformed("huffman table"));
        }
        let table = Huffman::parse(counts, &bytes[at..at + total])?;
        at += total;
        if class == 0 {
            tables.dc[id] = Some(table);
        } else {
            tables.ac[id] = Some(table);
        }
    }
    *pos += len;
    Ok(())
}

fn decode_scan(
    bytes: &[u8],
    pos: &mut usize,
    frame: &mut Frame,
    tables: &Tables,
) -> Result<(), DecodeError> {
    let len = be16(bytes, *pos).ok_or(DecodeError::Truncated)?;
    if len < 6 || *pos + len > bytes.len() {
        return Err(DecodeError::Truncated);
    }
    let seg = &bytes[*pos + 2..*pos + len];
    let ns = seg[0] as usize;
    if ns == 0 || ns > 4 || seg.len() < 1 + ns * 2 + 3 {
        return Err(DecodeError::Malformed("scan header"));
    }
    let mut scan = Vec::with_capacity(ns);
    for index in 0..ns {
        let id = seg[1 + index * 2];
        let selectors = seg[2 + index * 2];
        let ci = frame
            .comps
            .iter()
            .position(|comp| comp.id == id)
            .ok_or(DecodeError::Malformed("scan component"))?;
        if scan.iter().any(|s: &ScanComp| s.ci == ci) {
            return Err(DecodeError::Malformed("duplicate scan component"));
        }
        scan.push(ScanComp {
            ci,
            dc: usize::from(selectors >> 4),
            ac: usize::from(selectors & 0x0F),
        });
    }
    let tail = 1 + ns * 2;
    let ss = usize::from(seg[tail]);
    let se = usize::from(seg[tail + 1]);
    let ah = seg[tail + 2] >> 4;
    let al = seg[tail + 2] & 0x0F;
    if ss > 63 || se > 63 || ss > se || ah > 13 || al > 13 {
        return Err(DecodeError::Malformed("scan parameters"));
    }
    if frame.progressive && ss == 0 && se != 0 {
        return Err(DecodeError::Malformed("DC scan range"));
    }
    if !frame.progressive && (ss != 0 || se != 63 || ah != 0 || al != 0) {
        return Err(DecodeError::Malformed("sequential scan parameters"));
    }
    if frame.progressive && ss > 0 && ns != 1 {
        return Err(DecodeError::Malformed("interleaved AC scan"));
    }
    for sc in &scan {
        let comp = &frame.comps[sc.ci];
        if !tables.quant_set[comp.tq] {
            return Err(DecodeError::Malformed("missing quantizer"));
        }
        if sc.dc >= 4 || sc.ac >= 4 {
            return Err(DecodeError::Malformed("table selector"));
        }
        if (ss == 0 && ah == 0 && tables.dc[sc.dc].is_none())
            || (!frame.progressive && tables.ac[sc.ac].is_none())
            || (frame.progressive && ss > 0 && tables.ac[sc.ac].is_none())
        {
            return Err(DecodeError::Malformed("missing huffman table"));
        }
    }
    *pos += len;
    let mut br = BitReader::new(&bytes[*pos..]);
    let mut preds = vec![0i32; frame.comps.len()];
    let mut eobrun = 0u32;
    if ns > 1 {
        let mcus_x = frame.width.div_ceil(frame.max_h * 8);
        let mcus_y = frame.height.div_ceil(frame.max_v * 8);
        let total = mcus_x * mcus_y;
        for mcu in 0..total {
            if tables.restart_interval > 0 && mcu > 0 && mcu % tables.restart_interval == 0 {
                br.restart()?;
                preds.fill(0);
                eobrun = 0;
            }
            let mx = mcu % mcus_x;
            let my = mcu / mcus_x;
            for sc in &scan {
                let comp = &frame.comps[sc.ci];
                let (h, v, stride) = (comp.h, comp.v, comp.stride);
                let dc = tables.dc[sc.dc].as_ref();
                let ac = tables.ac[sc.ac].as_ref();
                let pred = &mut preds[sc.ci];
                for vv in 0..v {
                    for hh in 0..h {
                        let bx = mx * h + hh;
                        let by = my * v + vv;
                        let block = &mut frame.comps[sc.ci].blocks[by * stride + bx];
                        decode_block(
                            &mut br,
                            block,
                            pred,
                            dc,
                            ac,
                            frame.progressive,
                            ss,
                            se,
                            ah,
                            al,
                            &mut eobrun,
                        )?;
                    }
                }
            }
        }
    } else {
        let sc = scan[0];
        let (bw, bh, stride) = {
            let comp = &frame.comps[sc.ci];
            (comp.bw, comp.bh, comp.stride)
        };
        let total = bw * bh;
        let dc = tables.dc[sc.dc].as_ref();
        let ac = tables.ac[sc.ac].as_ref();
        let mut pred = 0i32;
        for index in 0..total {
            if tables.restart_interval > 0 && index > 0 && index % tables.restart_interval == 0 {
                br.restart()?;
                pred = 0;
                eobrun = 0;
            }
            let by = index / bw;
            let bx = index % bw;
            let block = &mut frame.comps[sc.ci].blocks[by * stride + bx];
            decode_block(
                &mut br,
                block,
                &mut pred,
                dc,
                ac,
                frame.progressive,
                ss,
                se,
                ah,
                al,
                &mut eobrun,
            )?;
        }
    }
    *pos += br.pos;
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "JPEG block decoding threads frame, scan and entropy state"
)]
fn decode_block(
    br: &mut BitReader<'_>,
    block: &mut [i16; 64],
    pred: &mut i32,
    dc: Option<&Huffman>,
    ac: Option<&Huffman>,
    progressive: bool,
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
    eobrun: &mut u32,
) -> Result<(), DecodeError> {
    if !progressive {
        let dc = dc.ok_or(DecodeError::Malformed("missing DC table"))?;
        let ac = ac.ok_or(DecodeError::Malformed("missing AC table"))?;
        let category = dc.decode(br)?;
        if category > 11 {
            return Err(DecodeError::Malformed("DC category"));
        }
        *pred = pred
            .checked_add(receive_extend(br, category)?)
            .ok_or(DecodeError::Malformed("DC overflow"))?;
        block[0] = i16::try_from(*pred).map_err(|_err| DecodeError::Malformed("DC overflow"))?;
        let mut k = 1usize;
        while k <= 63 {
            let rs = ac.decode(br)?;
            let run = usize::from(rs >> 4);
            let size = rs & 0x0F;
            if size == 0 {
                if run == 15 {
                    k += 16;
                    continue;
                }
                break;
            }
            k += run;
            if k > 63 {
                return Err(DecodeError::Malformed("AC run"));
            }
            let value = receive_extend(br, size)?;
            block[ZIGZAG[k]] =
                i16::try_from(value).map_err(|_err| DecodeError::Malformed("AC overflow"))?;
            k += 1;
        }
        return Ok(());
    }
    if ss == 0 {
        if ah == 0 {
            let dc = dc.ok_or(DecodeError::Malformed("missing DC table"))?;
            let category = dc.decode(br)?;
            if category > 11 {
                return Err(DecodeError::Malformed("DC category"));
            }
            *pred = pred
                .checked_add(receive_extend(br, category)?)
                .ok_or(DecodeError::Malformed("DC overflow"))?;
            let value = pred
                .checked_shl(u32::from(al))
                .ok_or(DecodeError::Malformed("DC overflow"))?;
            block[0] =
                i16::try_from(value).map_err(|_err| DecodeError::Malformed("DC overflow"))?;
        } else if br.read_bit()? != 0 {
            let step = 1i16 << al;
            block[0] = if block[0] >= 0 {
                block[0]
                    .checked_add(step)
                    .ok_or(DecodeError::Malformed("DC overflow"))?
            } else {
                block[0]
                    .checked_sub(step)
                    .ok_or(DecodeError::Malformed("DC overflow"))?
            };
        }
        return Ok(());
    }
    let ac = ac.ok_or(DecodeError::Malformed("missing AC table"))?;
    if ah == 0 {
        if *eobrun > 0 {
            *eobrun -= 1;
            return Ok(());
        }
        let mut k = ss;
        while k <= se {
            let rs = ac.decode(br)?;
            let run = usize::from(rs >> 4);
            let size = rs & 0x0F;
            if size == 0 {
                if run == 15 {
                    k += 16;
                    continue;
                }
                *eobrun = ((1u32 << run) + br.read_bits(run as u8)?)
                    .checked_sub(1)
                    .ok_or(DecodeError::Malformed("EOB run"))?;
                return Ok(());
            }
            k += run;
            if k > se {
                return Err(DecodeError::Malformed("AC run"));
            }
            let value = receive_extend(br, size)?;
            let shifted = value
                .checked_shl(u32::from(al))
                .ok_or(DecodeError::Malformed("AC overflow"))?;
            block[ZIGZAG[k]] =
                i16::try_from(shifted).map_err(|_err| DecodeError::Malformed("AC overflow"))?;
            k += 1;
        }
        return Ok(());
    }
    // AC successive approximation refinement (Ah > 0).
    let p1 = 1i16 << al;
    if *eobrun > 0 {
        *eobrun -= 1;
        refine_range(br, block, ss, se, p1)?;
        return Ok(());
    }
    let mut k = ss;
    while k <= se {
        let rs = ac.decode(br)?;
        let run = usize::from(rs >> 4);
        let size = rs & 0x0F;
        let (new_value, has_new, mut skip) = if size != 0 {
            if size != 1 {
                return Err(DecodeError::Malformed("AC refinement symbol"));
            }
            let value = if br.read_bit()? != 0 { p1 } else { -p1 };
            (value, true, run)
        } else if run != 15 {
            *eobrun = ((1u32 << run) + br.read_bits(run as u8)?)
                .checked_sub(1)
                .ok_or(DecodeError::Malformed("EOB run"))?;
            refine_range(br, block, k, se, p1)?;
            return Ok(());
        } else {
            (0i16, false, 16usize)
        };
        while k <= se {
            let slot = &mut block[ZIGZAG[k]];
            if *slot != 0 {
                refine_one(br, slot, p1)?;
                k += 1;
            } else if skip > 0 {
                skip -= 1;
                k += 1;
            } else {
                break;
            }
        }
        if has_new {
            if k > se {
                return Err(DecodeError::Malformed("AC refinement run"));
            }
            block[ZIGZAG[k]] = new_value;
            k += 1;
        }
    }
    Ok(())
}

fn refine_one(br: &mut BitReader<'_>, slot: &mut i16, p1: i16) -> Result<(), DecodeError> {
    if br.read_bit()? != 0 && (*slot & p1) == 0 {
        *slot = if *slot > 0 {
            slot.checked_add(p1)
                .ok_or(DecodeError::Malformed("refinement"))?
        } else {
            slot.checked_sub(p1)
                .ok_or(DecodeError::Malformed("refinement"))?
        };
    }
    Ok(())
}

fn refine_range(
    br: &mut BitReader<'_>,
    block: &mut [i16; 64],
    from: usize,
    to: usize,
    p1: i16,
) -> Result<(), DecodeError> {
    for k in from..=to.min(63) {
        let slot = &mut block[ZIGZAG[k]];
        if *slot != 0 {
            refine_one(br, slot, p1)?;
        }
    }
    Ok(())
}

fn idct_basis() -> &'static [[f32; 8]; 8] {
    static BASIS: OnceLock<[[f32; 8]; 8]> = OnceLock::new();
    BASIS.get_or_init(|| {
        let mut basis = [[0.0f32; 8]; 8];
        let half = 0.5f32;
        let scale = 1.0 / 2.0f32.sqrt();
        for (u, row) in basis.iter_mut().enumerate() {
            let c = if u == 0 { scale } else { 1.0 };
            for (x, value) in row.iter_mut().enumerate() {
                let angle = ((2 * x + 1) as f32 * u as f32) * std::f32::consts::PI / 16.0;
                *value = c * angle.cos() * half;
            }
        }
        basis
    })
}

/// Dequantize and inverse-DCT one block into `plane` at block position (`bx`, `by`).
#[allow(
    clippy::needless_range_loop,
    reason = "fixed 8x8 IDCT keeps row and column indices explicit"
)]
fn transform_block(
    block: &[i16; 64],
    quant: &[u16; 64],
    plane: &mut [u8],
    plane_w: usize,
    bx: usize,
    by: usize,
) {
    let basis = idct_basis();
    let mut tmp = [[0.0f32; 8]; 8];
    for v in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0f32;
            for u in 0..8 {
                let index = v * 8 + u;
                let coefficient = f32::from(block[index]) * f32::from(quant[index]);
                sum += coefficient * basis[u][x];
            }
            tmp[v][x] = sum;
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0f32;
            for v in 0..8 {
                sum += tmp[v][x] * basis[v][y];
            }
            let value = (sum + 128.0).round().clamp(0.0, 255.0) as u8;
            plane[(by * 8 + y) * plane_w + bx * 8 + x] = value;
        }
    }
}

fn finish(frame: Frame, tables: &Tables) -> Result<DecodedImage, DecodeError> {
    let mut planes: Vec<(Vec<u8>, usize, usize)> = Vec::with_capacity(frame.comps.len());
    for comp in &frame.comps {
        let quant = &tables.quant[comp.tq];
        let plane_w = comp.bw * 8;
        let plane_h = comp.bh * 8;
        let mut plane = vec![0u8; plane_w * plane_h];
        for by in 0..comp.bh {
            for bx in 0..comp.bw {
                let block = &comp.blocks[by * comp.stride + bx];
                transform_block(block, quant, &mut plane, plane_w, bx, by);
            }
        }
        let comp_w = (frame.width * comp.h).div_ceil(frame.max_h);
        let comp_h = (frame.height * comp.v).div_ceil(frame.max_v);
        planes.push((plane, plane_w.min(comp_w), comp_h));
    }
    let mut rgba = vec![0u8; frame.width * frame.height * 4];
    if frame.comps.len() == 1 {
        let (plane, comp_w, comp_h) = &planes[0];
        let plane_w = frame.comps[0].bw * 8;
        for y in 0..frame.height {
            let sy = y.min(comp_h.saturating_sub(1));
            for x in 0..frame.width {
                let sx = x.min(comp_w.saturating_sub(1));
                let value = plane[sy * plane_w + sx];
                let out = (y * frame.width + x) * 4;
                rgba[out] = value;
                rgba[out + 1] = value;
                rgba[out + 2] = value;
                rgba[out + 3] = 255;
            }
        }
    } else {
        let plane_ws: Vec<usize> = frame.comps.iter().map(|c| c.bw * 8).collect();
        for y in 0..frame.height {
            for x in 0..frame.width {
                let mut channels = [0u8; 3];
                for (ci, comp) in frame.comps.iter().enumerate() {
                    let (plane, comp_w, comp_h) = &planes[ci];
                    let sx = ((x * comp.h) / frame.max_h).min(comp_w.saturating_sub(1));
                    let sy = ((y * comp.v) / frame.max_v).min(comp_h.saturating_sub(1));
                    channels[ci] = plane[sy * plane_ws[ci] + sx];
                }
                let (yv, cb, cr) = (
                    f32::from(channels[0]),
                    f32::from(channels[1]) - 128.0,
                    f32::from(channels[2]) - 128.0,
                );
                let r = (yv + 1.402 * cr).round().clamp(0.0, 255.0) as u8;
                let g = (yv - 0.344_136 * cb - 0.714_136 * cr)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let b = (yv + 1.772 * cb).round().clamp(0.0, 255.0) as u8;
                let out = (y * frame.width + x) * 4;
                rgba[out] = r;
                rgba[out + 1] = g;
                rgba[out + 2] = b;
                rgba[out + 3] = 255;
            }
        }
    }
    Ok(DecodedImage {
        width: frame.width as u32,
        height: frame.height as u32,
        rgba,
    })
}
