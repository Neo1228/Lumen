//! VP8 key-frame decoding (RFC 6386) for WebP lossy images: boolean entropy decoder, frame
//! header, per-macroblock modes, coefficient tokens, inverse WHT/DCT, intra reconstruction and
//! the loop filter. Inter frames never occur in a still image and are rejected.

use super::Error;
use super::filter::{self, MbFilter};
use super::predict::{self, B_DC, B_HE, B_TM, B_VE, Plane};
use super::tables::{
    AC_QLOOKUP, COEFF_UPDATE_PROBS, DC_QLOOKUP, DEFAULT_COEFF_PROBS, KF_BMODE_PROBS,
};
use super::yuv::Yuv;
use crate::image_decode::checked_dimensions;

const BANDS: [usize; 17] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7, 0];
const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];
const CAT3: &[u8] = &[173, 148, 140];
const CAT4: &[u8] = &[176, 155, 140, 135];
const CAT5: &[u8] = &[180, 157, 141, 134, 130];
const CAT6: &[u8] = &[254, 254, 243, 230, 196, 177, 153, 140, 133, 130, 129];
/// Sub-block mode tree: positive entries index the next node pair, others are `-mode`.
const BMODE_TREE: [i8; 18] = [
    -(B_DC as i8),
    2,
    -(B_TM as i8),
    4,
    -(B_VE as i8),
    6,
    8,
    12,
    -(B_HE as i8),
    10,
    -5,
    -6,
    -4,
    14,
    -7,
    16,
    -8,
    -9,
];

/// Boolean entropy decoder over one partition. Reads past the end yield zeros and set `eof`.
struct BoolReader<'a> {
    data: &'a [u8],
    pos: usize,
    value: u64,
    range: u32,
    bits: i32,
    eof: bool,
}

impl<'a> BoolReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        let mut reader = Self {
            data,
            pos: 0,
            value: 0,
            range: 254,
            bits: -8,
            eof: false,
        };
        reader.load();
        reader
    }

    fn load(&mut self) {
        if let Some(&byte) = self.data.get(self.pos) {
            self.pos += 1;
            self.value = (self.value << 8) | u64::from(byte);
            self.bits += 8;
        } else if !self.eof {
            self.value <<= 8;
            self.bits += 8;
            self.eof = true;
        } else {
            self.bits = 0;
        }
    }

    fn get(&mut self, prob: u8) -> bool {
        let mut range = self.range;
        if self.bits < 0 {
            self.load();
        }
        let shift_pos = self.bits as u32;
        let split = (range * u32::from(prob)) >> 8;
        let value = (self.value >> shift_pos) as u32;
        let bit = value > split;
        if bit {
            range -= split;
            self.value -= u64::from(split + 1) << shift_pos;
        } else {
            range = split + 1;
        }
        let shift = 7 ^ (31 - range.leading_zeros());
        range <<= shift;
        self.bits -= shift as i32;
        self.range = range - 1;
        bit
    }

    fn literal(&mut self, bits: u32) -> u32 {
        (0..bits).fold(0, |acc, _| (acc << 1) | u32::from(self.get(128)))
    }

    fn signed(&mut self, bits: u32) -> i32 {
        let value = self.literal(bits) as i32;
        if self.get(128) { -value } else { value }
    }

    fn flag(&mut self) -> bool {
        self.get(128)
    }
}

#[derive(Default)]
struct Header {
    simple_filter: bool,
    filter_level: i32,
    sharpness: i32,
    use_lf_delta: bool,
    ref_delta: i32,
    mode_delta: i32,
    use_segments: bool,
    update_map: bool,
    absolute: bool,
    segment_quant: [i32; 4],
    segment_filter: [i32; 4],
    segment_probs: [u8; 3],
    skip_prob: Option<u8>,
}

#[derive(Clone, Copy, Default)]
struct Quant {
    y1: [i32; 2],
    y2: [i32; 2],
    uv: [i32; 2],
}

fn parse_header(br: &mut BoolReader<'_>) -> Header {
    let mut h = Header {
        absolute: true,
        segment_probs: [255; 3],
        ..Header::default()
    };
    br.flag(); // colour space
    br.flag(); // clamping type
    h.use_segments = br.flag();
    if h.use_segments {
        h.update_map = br.flag();
        if br.flag() {
            h.absolute = br.flag();
            for slot in &mut h.segment_quant {
                *slot = if br.flag() { br.signed(7) } else { 0 };
            }
            for slot in &mut h.segment_filter {
                *slot = if br.flag() { br.signed(6) } else { 0 };
            }
        }
        if h.update_map {
            for slot in &mut h.segment_probs {
                *slot = if br.flag() { br.literal(8) as u8 } else { 255 };
            }
        }
    }
    h.simple_filter = br.flag();
    h.filter_level = br.literal(6) as i32;
    h.sharpness = br.literal(3) as i32;
    h.use_lf_delta = br.flag();
    if h.use_lf_delta && br.flag() {
        for index in 0..4 {
            if br.flag() {
                let delta = br.signed(6);
                if index == 0 {
                    h.ref_delta = delta;
                }
            }
        }
        for index in 0..4 {
            if br.flag() {
                let delta = br.signed(6);
                if index == 0 {
                    h.mode_delta = delta;
                }
            }
        }
    }
    h
}

/// Per-segment dequantisation factors.
fn segment_quant(h: &Header, base: i32, deltas: [i32; 5]) -> [Quant; 4] {
    let mut out = [Quant::default(); 4];
    for (index, slot) in out.iter_mut().enumerate() {
        let mut q = base;
        if h.use_segments {
            q = h.segment_quant[index];
            if !h.absolute {
                q += base;
            }
        }
        let pick = |table: &[u16; 128], delta: i32, max: i32| {
            i32::from(table[(q + delta).clamp(0, max) as usize])
        };
        slot.y1 = [pick(&DC_QLOOKUP, deltas[0], 127), pick(&AC_QLOOKUP, 0, 127)];
        slot.y2 = [
            pick(&DC_QLOOKUP, deltas[1], 127) * 2,
            (pick(&AC_QLOOKUP, deltas[2], 127) * 155 / 100).max(8),
        ];
        slot.uv = [
            pick(&DC_QLOOKUP, deltas[3], 117),
            pick(&AC_QLOOKUP, deltas[4], 127),
        ];
    }
    out
}

/// Filter strengths per segment and per macroblock kind (16x16 or sub-block predicted).
fn filter_strengths(h: &Header) -> [[MbFilter; 2]; 4] {
    let mut out = [[MbFilter::default(); 2]; 4];
    for (segment, row) in out.iter_mut().enumerate() {
        let mut base = h.filter_level;
        if h.use_segments {
            base = h.segment_filter[segment];
            if !h.absolute {
                base += h.filter_level;
            }
        }
        for (kind, slot) in row.iter_mut().enumerate() {
            let mut level = base;
            if h.use_lf_delta {
                level += h.ref_delta;
                if kind == 1 {
                    level += h.mode_delta;
                }
            }
            let level = level.clamp(0, 63);
            if level > 0 {
                let mut interior = level;
                if h.sharpness > 0 {
                    interior >>= if h.sharpness > 4 { 2 } else { 1 };
                    interior = interior.min(9 - h.sharpness);
                }
                let interior = interior.max(1);
                *slot = MbFilter {
                    limit: (2 * level + interior) as u8,
                    interior: interior as u8,
                    hev: u8::from(level >= 15) + u8::from(level >= 40),
                    inner: kind == 1,
                };
            }
        }
    }
    out
}

#[derive(Clone, Copy, Default)]
struct MbInfo {
    segment: u8,
    skip: bool,
    is_i4: bool,
    ymode: u8,
    uvmode: u8,
    bmodes: [u8; 16],
}

fn read_tree(br: &mut BoolReader<'_>, tree: &[i8], probs: &[u8]) -> u8 {
    let mut node = 0usize;
    loop {
        let next = tree[node + usize::from(br.get(probs[node >> 1]))];
        if next <= 0 {
            return (-next) as u8;
        }
        node = next as usize;
    }
}

fn parse_modes(
    br: &mut BoolReader<'_>,
    h: &Header,
    top: &mut [[u8; 4]],
    left: &mut [u8; 4],
    mb_x: usize,
) -> MbInfo {
    let mut info = MbInfo::default();
    if h.update_map {
        let [p0, p1, p2] = h.segment_probs;
        info.segment = if br.get(p0) {
            2 + u8::from(br.get(p2))
        } else {
            u8::from(br.get(p1))
        };
    }
    if let Some(prob) = h.skip_prob {
        info.skip = br.get(prob);
    }
    info.is_i4 = !br.get(145);
    if info.is_i4 {
        for y in 0..4 {
            let mut mode = left[y];
            for x in 0..4 {
                let start = (usize::from(top[mb_x][x]) * 10 + usize::from(mode)) * 9;
                mode = read_tree(br, &BMODE_TREE, &KF_BMODE_PROBS[start..start + 9]);
                top[mb_x][x] = mode;
                info.bmodes[y * 4 + x] = mode;
            }
            left[y] = mode;
        }
    } else {
        info.ymode = if br.get(156) {
            if br.get(128) {
                predict::TM_PRED
            } else {
                predict::H_PRED
            }
        } else if br.get(163) {
            predict::V_PRED
        } else {
            predict::DC_PRED
        };
        let implied = match info.ymode {
            predict::V_PRED => B_VE,
            predict::H_PRED => B_HE,
            predict::TM_PRED => B_TM,
            _ => B_DC,
        };
        top[mb_x] = [implied; 4];
        *left = [implied; 4];
    }
    info.uvmode = if !br.get(142) {
        predict::DC_PRED
    } else if !br.get(114) {
        predict::V_PRED
    } else if br.get(183) {
        predict::TM_PRED
    } else {
        predict::H_PRED
    };
    info
}

fn large_value(br: &mut BoolReader<'_>, p: &[u8]) -> i32 {
    if !br.get(p[3]) {
        return if !br.get(p[4]) {
            2
        } else {
            3 + i32::from(br.get(p[5]))
        };
    }
    if !br.get(p[6]) {
        return if !br.get(p[7]) {
            5 + i32::from(br.get(159))
        } else {
            let high = 2 * i32::from(br.get(165));
            7 + high + i32::from(br.get(145))
        };
    }
    let high = usize::from(br.get(p[8]));
    let low = usize::from(br.get(p[9 + high]));
    let category = 2 * high + low;
    let table = [CAT3, CAT4, CAT5, CAT6][category];
    let mut value = 0i32;
    for &prob in table {
        value = value * 2 + i32::from(br.get(prob));
    }
    value + 3 + (8 << category)
}

/// Decode the tokens of one block; returns the index after the last decoded token.
fn read_coefficients(
    br: &mut BoolReader<'_>,
    probs: &[u8],
    plane: usize,
    ctx: usize,
    dq: [i32; 2],
    first: usize,
    out: &mut [i16; 16],
) -> usize {
    let base = |n: usize, ctx: usize| ((plane * 8 + BANDS[n]) * 3 + ctx) * 11;
    let mut n = first;
    let mut p = base(n, ctx);
    while n < 16 {
        if !br.get(probs[p]) {
            return n;
        }
        while !br.get(probs[p + 1]) {
            n += 1;
            p = base(n, 0);
            if n == 16 {
                return 16;
            }
        }
        let (value, ctx_next) = if !br.get(probs[p + 2]) {
            (1, 1)
        } else {
            (large_value(br, &probs[p..p + 11]), 2)
        };
        let signed = if br.get(128) { -value } else { value };
        out[ZIGZAG[n]] = (signed * dq[usize::from(n > 0)]) as i16;
        n += 1;
        p = base(n, ctx_next);
    }
    16
}

fn inverse_wht(input: &[i16; 16]) -> [i16; 16] {
    let mut tmp = [0i32; 16];
    for i in 0..4 {
        let a = i32::from(input[i]) + i32::from(input[12 + i]);
        let b = i32::from(input[4 + i]) + i32::from(input[8 + i]);
        let c = i32::from(input[4 + i]) - i32::from(input[8 + i]);
        let d = i32::from(input[i]) - i32::from(input[12 + i]);
        tmp[i] = a + b;
        tmp[4 + i] = c + d;
        tmp[8 + i] = a - b;
        tmp[12 + i] = d - c;
    }
    let mut out = [0i16; 16];
    for i in 0..4 {
        let row = &tmp[4 * i..4 * i + 4];
        let a = row[0] + row[3];
        let b = row[1] + row[2];
        let c = row[1] - row[2];
        let d = row[0] - row[3];
        out[4 * i] = ((a + b + 3) >> 3) as i16;
        out[4 * i + 1] = ((c + d + 3) >> 3) as i16;
        out[4 * i + 2] = ((a - b + 3) >> 3) as i16;
        out[4 * i + 3] = ((d - c + 3) >> 3) as i16;
    }
    out
}

fn mul_cos(value: i32) -> i32 {
    value + ((value * 20091) >> 16)
}

fn mul_sin(value: i32) -> i32 {
    (value * 35468) >> 16
}

/// Inverse DCT of one block added onto the prediction already in the plane.
fn idct_add(coeffs: &[i16; 16], plane: &mut Plane, ox: usize, oy: usize) {
    let mut tmp = [0i32; 16];
    for i in 0..4 {
        let c = |row: usize| i32::from(coeffs[row * 4 + i]);
        let a = c(0) + c(2);
        let b = c(0) - c(2);
        let t = mul_sin(c(1)) - mul_cos(c(3));
        let d = mul_cos(c(1)) + mul_sin(c(3));
        tmp[i] = i32::from((a + d) as i16);
        tmp[12 + i] = i32::from((a - d) as i16);
        tmp[4 + i] = i32::from((b + t) as i16);
        tmp[8 + i] = i32::from((b - t) as i16);
    }
    for row in 0..4 {
        let r = &tmp[row * 4..row * 4 + 4];
        let a = r[0] + r[2];
        let b = r[0] - r[2];
        let t = mul_sin(r[1]) - mul_cos(r[3]);
        let d = mul_cos(r[1]) + mul_sin(r[3]);
        let out = [
            (a + d + 4) >> 3,
            (b + t + 4) >> 3,
            (b - t + 4) >> 3,
            (a - d + 4) >> 3,
        ];
        for (col, delta) in out.into_iter().enumerate() {
            let at = (oy + row) * plane.stride + ox + col;
            if let Some(slot) = plane.data.get_mut(at) {
                *slot = (i32::from(*slot) + delta).clamp(0, 255) as u8;
            }
        }
    }
}

/// Non-zero flags of already decoded blocks: four luma, two U, two V and the Y2 block.
type NzFlags = [bool; 9];

struct Decoder<'a> {
    probs: Vec<u8>,
    quant: [Quant; 4],
    top_nz: Vec<NzFlags>,
    left_nz: NzFlags,
    tokens: Vec<BoolReader<'a>>,
}

impl Decoder<'_> {
    /// Parse the residual of one macroblock into 25 coefficient blocks (16 Y, 4 U, 4 V, Y2 folded
    /// into the Y blocks); returns whether any block carries coefficients.
    fn residuals(
        &mut self,
        part: usize,
        mb_x: usize,
        info: &MbInfo,
        coeffs: &mut [[i16; 16]; 24],
    ) -> bool {
        let quant = self.quant[usize::from(info.segment)];
        let br = &mut self.tokens[part];
        let (top, left) = (&mut self.top_nz[mb_x], &mut self.left_nz);
        let mut any = false;
        let (first, plane) = if info.is_i4 { (0, 3) } else { (1, 0) };
        if !info.is_i4 {
            let mut dc = [0i16; 16];
            let ctx = usize::from(top[8]) + usize::from(left[8]);
            let nz = read_coefficients(br, &self.probs, 1, ctx, quant.y2, 0, &mut dc);
            top[8] = nz > 0;
            left[8] = nz > 0;
            let spread = if nz > 1 {
                inverse_wht(&dc)
            } else {
                [((i32::from(dc[0]) + 3) >> 3) as i16; 16]
            };
            for (block, value) in coeffs.iter_mut().zip(spread) {
                block[0] = value;
            }
        }
        for y in 0..4 {
            let mut l = left[y];
            for x in 0..4 {
                let ctx = usize::from(l) + usize::from(top[x]);
                let block = &mut coeffs[y * 4 + x];
                let nz = read_coefficients(br, &self.probs, plane, ctx, quant.y1, first, block);
                l = nz > first;
                top[x] = l;
                any |= l || block[0] != 0;
            }
            left[y] = l;
        }
        for channel in 0..2 {
            for y in 0..2 {
                let mut l = left[4 + channel * 2 + y];
                for x in 0..2 {
                    let ctx = usize::from(l) + usize::from(top[4 + channel * 2 + x]);
                    let block = &mut coeffs[16 + channel * 4 + y * 2 + x];
                    let nz = read_coefficients(br, &self.probs, 2, ctx, quant.uv, 0, block);
                    l = nz > 0;
                    top[4 + channel * 2 + x] = l;
                    any |= l;
                }
                left[4 + channel * 2 + y] = l;
            }
        }
        any
    }
}

/// Decode a `VP8 ` chunk payload to a cropped YUV frame.
pub(super) fn decode(data: &[u8]) -> Result<Yuv, Error> {
    if data.len() < 10 {
        return Err(Error::Truncated);
    }
    let tag = u32::from(data[0]) | (u32::from(data[1]) << 8) | (u32::from(data[2]) << 16);
    if tag & 1 != 0 {
        return Err(Error::Unsupported("VP8 inter frame"));
    }
    if (tag >> 1) & 7 > 3 || (tag >> 4) & 1 == 0 {
        return Err(Error::Malformed("VP8 frame tag"));
    }
    let first_size = (tag >> 5) as usize;
    if data[3..6] != [0x9D, 0x01, 0x2A] {
        return Err(Error::Malformed("VP8 start code"));
    }
    let width = u32::from(u16::from_le_bytes([data[6], data[7]]) & 0x3FFF);
    let height = u32::from(u16::from_le_bytes([data[8], data[9]]) & 0x3FFF);
    let (w, h) = checked_dimensions(width, height)?;
    let body = &data[10..];
    if first_size > body.len() {
        return Err(Error::Truncated);
    }
    let (first, rest) = body.split_at(first_size);
    let mut br = BoolReader::new(first);
    let mut header = parse_header(&mut br);

    let parts = 1usize << br.literal(2);
    let table_len = 3 * (parts - 1);
    if rest.len() < table_len {
        return Err(Error::Truncated);
    }
    let (sizes, mut payload) = rest.split_at(table_len);
    let mut tokens = Vec::with_capacity(parts);
    for index in 0..parts - 1 {
        let size = usize::from(sizes[3 * index])
            | (usize::from(sizes[3 * index + 1]) << 8)
            | (usize::from(sizes[3 * index + 2]) << 16);
        let (chunk, tail) = payload.split_at(size.min(payload.len()));
        tokens.push(BoolReader::new(chunk));
        payload = tail;
    }
    if payload.is_empty() {
        return Err(Error::Truncated);
    }
    tokens.push(BoolReader::new(payload));

    let base_q = br.literal(7) as i32;
    let mut deltas = [0i32; 5];
    for slot in &mut deltas {
        if br.flag() {
            *slot = br.signed(4);
        }
    }
    br.flag(); // refresh entropy probabilities
    let mut probs = DEFAULT_COEFF_PROBS.to_vec();
    for (prob, &update) in probs.iter_mut().zip(COEFF_UPDATE_PROBS.iter()) {
        if br.get(update) {
            *prob = br.literal(8) as u8;
        }
    }
    if br.flag() {
        header.skip_prob = Some(br.literal(8) as u8);
    }

    let (mb_w, mb_h) = (w.div_ceil(16), h.div_ceil(16));
    let strengths = if header.filter_level > 0 {
        Some(filter_strengths(&header))
    } else {
        None
    };
    let mut decoder = Decoder {
        probs,
        quant: segment_quant(&header, base_q, deltas),
        top_nz: vec![[false; 9]; mb_w],
        left_nz: [false; 9],
        tokens,
    };
    let mut planes = [
        Plane::new(mb_w * 16, mb_h * 16),
        Plane::new(mb_w * 8, mb_h * 8),
        Plane::new(mb_w * 8, mb_h * 8),
    ];
    let mut filters = vec![MbFilter::default(); mb_w * mb_h];
    let mut top_modes = vec![[B_DC; 4]; mb_w];
    for mb_y in 0..mb_h {
        let mut left_modes = [B_DC; 4];
        decoder.left_nz = [false; 9];
        let row: Vec<MbInfo> = (0..mb_w)
            .map(|mb_x| parse_modes(&mut br, &header, &mut top_modes, &mut left_modes, mb_x))
            .collect();
        if br.eof {
            return Err(Error::Truncated);
        }
        let part = mb_y & (parts - 1);
        for (mb_x, info) in row.iter().enumerate() {
            let mut coeffs = [[0i16; 16]; 24];
            let any = if info.skip {
                let top = &mut decoder.top_nz[mb_x];
                top[..8].fill(false);
                decoder.left_nz[..8].fill(false);
                if !info.is_i4 {
                    top[8] = false;
                    decoder.left_nz[8] = false;
                }
                false
            } else {
                decoder.residuals(part, mb_x, info, &mut coeffs)
            };
            if decoder.tokens[part].eof {
                return Err(Error::Truncated);
            }
            reconstruct(&mut planes, mb_x, mb_y, mb_w, info, &coeffs);
            if let Some(table) = &strengths {
                let mut f = table[usize::from(info.segment)][usize::from(info.is_i4)];
                f.inner |= any;
                filters[mb_y * mb_w + mb_x] = f;
            }
        }
    }
    if strengths.is_some() {
        filter::apply(&mut planes, mb_w, mb_h, &filters, header.simple_filter);
    }
    let [y, u, v] = planes;
    Ok(Yuv {
        width: w,
        height: h,
        y_stride: y.stride,
        uv_stride: u.stride,
        y: y.data,
        u: u.data,
        v: v.data,
    })
}

fn reconstruct(
    planes: &mut [Plane; 3],
    mb_x: usize,
    mb_y: usize,
    mb_w: usize,
    info: &MbInfo,
    coeffs: &[[i16; 16]; 24],
) {
    let (ox, oy) = (mb_x * 16, mb_y * 16);
    let [luma, u, v] = planes;
    if info.is_i4 {
        let top_right = if mb_y == 0 {
            [127; 4]
        } else if mb_x + 1 < mb_w {
            std::array::from_fn(|i| luma.edge((ox + 16 + i) as isize, oy as isize - 1))
        } else {
            [luma.edge(ox as isize + 15, oy as isize - 1); 4]
        };
        for index in 0..16 {
            let (bx, by) = (index % 4, index / 4);
            let (x, y) = (ox + bx * 4, oy + by * 4);
            predict::predict_subblock(luma, x, y, info.bmodes[index], bx == 3, top_right);
            idct_add(&coeffs[index], luma, x, y);
        }
    } else {
        predict::predict_block(luma, ox, oy, 16, info.ymode);
        for (index, block) in coeffs.iter().enumerate().take(16) {
            idct_add(block, luma, ox + (index % 4) * 4, oy + (index / 4) * 4);
        }
    }
    for (channel, plane) in [u, v].into_iter().enumerate() {
        let (cx, cy) = (mb_x * 8, mb_y * 8);
        predict::predict_block(plane, cx, cy, 8, info.uvmode);
        for index in 0..4 {
            idct_add(
                &coeffs[16 + channel * 4 + index],
                plane,
                cx + (index % 2) * 4,
                cy + (index / 2) * 4,
            );
        }
    }
}
