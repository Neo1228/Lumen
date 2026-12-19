//! VP8L (WebP lossless) decoding: bit reader, canonical prefix codes, LZ77 backward references,
//! colour cache, the four inverse transforms and the headerless variant used for alpha planes.
//! Every size read from the stream is checked before it allocates, and every loop is bounded by
//! the pixel count or by the input length.

use super::Error;
use crate::image_decode::checked_dimensions;

/// Most colour cache bits the format allows.
const MAX_CACHE_BITS: u32 = 11;
/// Most prefix code groups that are actually built; each group holds five tables.
const MAX_USED_GROUPS: usize = 4096;
/// Number of literal, length and cache symbols in the green alphabet before the cache.
const GREEN_BASE: usize = 256 + 24;
const DISTANCE_ALPHABET: usize = 40;
const CODE_LENGTH_ORDER: [usize; 19] = [
    17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

/// Neighbourhood offsets `(x, y)` of distance codes 1 to 120.
const DISTANCE_MAP: [(i8, i8); 120] = [
    (0, 1),
    (1, 0),
    (1, 1),
    (-1, 1),
    (0, 2),
    (2, 0),
    (1, 2),
    (-1, 2),
    (2, 1),
    (-2, 1),
    (2, 2),
    (-2, 2),
    (0, 3),
    (3, 0),
    (1, 3),
    (-1, 3),
    (3, 1),
    (-3, 1),
    (2, 3),
    (-2, 3),
    (3, 2),
    (-3, 2),
    (0, 4),
    (4, 0),
    (1, 4),
    (-1, 4),
    (4, 1),
    (-4, 1),
    (3, 3),
    (-3, 3),
    (2, 4),
    (-2, 4),
    (4, 2),
    (-4, 2),
    (0, 5),
    (3, 4),
    (-3, 4),
    (4, 3),
    (-4, 3),
    (5, 0),
    (1, 5),
    (-1, 5),
    (5, 1),
    (-5, 1),
    (2, 5),
    (-2, 5),
    (5, 2),
    (-5, 2),
    (4, 4),
    (-4, 4),
    (3, 5),
    (-3, 5),
    (5, 3),
    (-5, 3),
    (0, 6),
    (6, 0),
    (1, 6),
    (-1, 6),
    (6, 1),
    (-6, 1),
    (2, 6),
    (-2, 6),
    (6, 2),
    (-6, 2),
    (4, 5),
    (-4, 5),
    (5, 4),
    (-5, 4),
    (3, 6),
    (-3, 6),
    (6, 3),
    (-6, 3),
    (0, 7),
    (7, 0),
    (1, 7),
    (-1, 7),
    (5, 5),
    (-5, 5),
    (7, 1),
    (-7, 1),
    (4, 6),
    (-4, 6),
    (6, 4),
    (-6, 4),
    (2, 7),
    (-2, 7),
    (7, 2),
    (-7, 2),
    (3, 7),
    (-3, 7),
    (7, 3),
    (-7, 3),
    (5, 6),
    (-5, 6),
    (6, 5),
    (-6, 5),
    (8, 0),
    (4, 7),
    (-4, 7),
    (7, 4),
    (-7, 4),
    (8, 1),
    (8, 2),
    (6, 6),
    (-6, 6),
    (8, 3),
    (5, 7),
    (-5, 7),
    (7, 5),
    (-7, 5),
    (8, 4),
    (6, 7),
    (-6, 7),
    (7, 6),
    (-7, 6),
    (8, 5),
    (7, 7),
    (-7, 7),
    (8, 6),
    (8, 7),
];

/// LSB-first bit reader. Reading past the end yields zero bits and is reported by `overrun`.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u64,
    count: u32,
    padded: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            acc: 0,
            count: 0,
            padded: 0,
        }
    }

    fn fill(&mut self) {
        while self.count <= 56 {
            let byte = if let Some(byte) = self.data.get(self.pos) {
                self.pos += 1;
                *byte
            } else {
                self.padded += 1;
                0
            };
            self.acc |= u64::from(byte) << self.count;
            self.count += 8;
        }
    }

    fn peek(&mut self, bits: u32) -> u32 {
        if self.count < bits {
            self.fill();
        }
        (self.acc & ((1u64 << bits) - 1)) as u32
    }

    fn consume(&mut self, bits: u32) {
        self.acc >>= bits;
        self.count = self.count.saturating_sub(bits);
    }

    fn read(&mut self, bits: u32) -> u32 {
        if bits == 0 {
            return 0;
        }
        let value = self.peek(bits);
        self.consume(bits);
        value
    }

    /// True once bits that were never in the input have been consumed.
    fn overrun(&self) -> bool {
        self.count < self.padded * 8
    }
}

/// Canonical prefix code with an 8-bit lookup table and a bit-by-bit fallback for long codes.
struct Prefix {
    fast: [u16; 256],
    counts: [u16; 16],
    symbols: Vec<u16>,
    single: Option<u16>,
}

impl Prefix {
    /// Build a code from per-symbol lengths; the tree must be complete or a single leaf.
    fn build(lengths: &[u8]) -> Result<Self, Error> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            counts[usize::from(len)] += 1;
        }
        counts[0] = 0;
        let used: usize = counts.iter().map(|&c| usize::from(c)).sum();
        let mut prefix = Self {
            fast: [0; 256],
            counts,
            symbols: Vec::new(),
            single: None,
        };
        match used {
            0 => return Err(Error::Malformed("VP8L prefix code")),
            1 => {
                let only = lengths.iter().position(|&len| len != 0).unwrap_or(0);
                prefix.single = Some(only as u16);
                return Ok(prefix);
            }
            _ => {}
        }
        let mut space = 1u32 << 15;
        for (len, &count) in counts.iter().enumerate().skip(1) {
            let taken = u32::from(count) << (15 - len);
            space = space
                .checked_sub(taken)
                .ok_or(Error::Malformed("VP8L prefix code"))?;
        }
        if space != 0 {
            return Err(Error::Malformed("VP8L prefix code"));
        }
        let mut offsets = [0usize; 17];
        for len in 1..16 {
            offsets[len + 1] = offsets[len] + usize::from(counts[len]);
        }
        prefix.symbols = vec![0; used];
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + u32::from(counts[len - 1])) << 1;
            next_code[len] = code;
        }
        let mut fill = offsets;
        for (symbol, &len) in lengths.iter().enumerate() {
            let len = usize::from(len);
            if len == 0 {
                continue;
            }
            prefix.symbols[fill[len]] = symbol as u16;
            fill[len] += 1;
            let code = next_code[len];
            next_code[len] += 1;
            if len <= 8 {
                let reversed = (code.reverse_bits() >> (32 - len)) as usize;
                let entry = ((len as u16) << 12) | symbol as u16;
                let mut slot = reversed;
                while slot < 256 {
                    prefix.fast[slot] = entry;
                    slot += 1 << len;
                }
            }
        }
        Ok(prefix)
    }

    fn decode(&self, bits: &mut Bits<'_>) -> u16 {
        if let Some(symbol) = self.single {
            return symbol;
        }
        let entry = self.fast[bits.peek(8) as usize];
        if entry != 0 {
            bits.consume(u32::from(entry >> 12));
            return entry & 0x0FFF;
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.read(1) as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                let at = (index + (code - first)) as usize;
                return self.symbols.get(at).copied().unwrap_or(0);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        0
    }
}

/// Five prefix codes: green with lengths and cache, red, blue, alpha and distance.
struct Group {
    codes: [Prefix; 5],
}

fn read_code(bits: &mut Bits<'_>, alphabet: usize) -> Result<Prefix, Error> {
    let mut lengths = vec![0u8; alphabet];
    if bits.read(1) == 1 {
        let symbols = bits.read(1) + 1;
        let wide = bits.read(1) == 1;
        let first = bits.read(if wide { 8 } else { 1 }) as usize;
        *lengths
            .get_mut(first)
            .ok_or(Error::Malformed("VP8L prefix symbol"))? = 1;
        if symbols == 2 {
            let second = bits.read(8) as usize;
            *lengths
                .get_mut(second)
                .ok_or(Error::Malformed("VP8L prefix symbol"))? = 1;
        }
    } else {
        let count = 4 + bits.read(4) as usize;
        let mut meta = [0u8; 19];
        for &slot in CODE_LENGTH_ORDER.iter().take(count) {
            meta[slot] = bits.read(3) as u8;
        }
        let meta_code = Prefix::build(&meta)?;
        let mut budget = if bits.read(1) == 1 {
            let nbits = 2 + 2 * bits.read(3);
            let value = 2 + bits.read(nbits) as usize;
            if value > alphabet {
                return Err(Error::Malformed("VP8L code length count"));
            }
            value
        } else {
            alphabet
        };
        let (mut at, mut previous) = (0usize, 8u8);
        while at < alphabet && budget > 0 {
            budget -= 1;
            if bits.overrun() {
                return Err(Error::Truncated);
            }
            let symbol = meta_code.decode(bits) as u8;
            if symbol < 16 {
                lengths[at] = symbol;
                at += 1;
                if symbol != 0 {
                    previous = symbol;
                }
                continue;
            }
            let (value, repeat) = match symbol {
                16 => (previous, 3 + bits.read(2) as usize),
                17 => (0, 3 + bits.read(3) as usize),
                _ => (0, 11 + bits.read(7) as usize),
            };
            if at + repeat > alphabet {
                return Err(Error::Malformed("VP8L code length run"));
            }
            lengths[at..at + repeat].fill(value);
            at += repeat;
        }
    }
    if bits.overrun() {
        return Err(Error::Truncated);
    }
    Prefix::build(&lengths)
}

fn read_group(bits: &mut Bits<'_>, cache_bits: u32) -> Result<Group, Error> {
    let cache = if cache_bits > 0 {
        1usize << cache_bits
    } else {
        0
    };
    Ok(Group {
        codes: [
            read_code(bits, GREEN_BASE + cache)?,
            read_code(bits, 256)?,
            read_code(bits, 256)?,
            read_code(bits, 256)?,
            read_code(bits, DISTANCE_ALPHABET)?,
        ],
    })
}

fn prefix_value(symbol: u32, bits: &mut Bits<'_>) -> usize {
    if symbol < 4 {
        return symbol as usize + 1;
    }
    let extra = (symbol - 2) >> 1;
    let offset = (2 + (symbol & 1)) << extra;
    (offset + bits.read(extra)) as usize + 1
}

fn div_round_up(value: usize, bits: u32) -> usize {
    (value + (1usize << bits) - 1) >> bits
}

/// Decode one entropy-coded image of `width` x `height` ARGB pixels. `main` images may carry
/// meta prefix codes; sub-images (transform data, entropy image) never do.
fn decode_coded(
    bits: &mut Bits<'_>,
    width: usize,
    height: usize,
    main: bool,
) -> Result<Vec<u32>, Error> {
    let cache_bits = if bits.read(1) == 1 {
        let value = bits.read(4);
        if !(1..=MAX_CACHE_BITS).contains(&value) {
            return Err(Error::Malformed("VP8L colour cache"));
        }
        value
    } else {
        0
    };
    let mut block_bits = 0u32;
    let mut block_width = 0usize;
    let mut entropy: Vec<u32> = Vec::new();
    let mut group_count = 1usize;
    if main && bits.read(1) == 1 {
        block_bits = bits.read(3) + 2;
        block_width = div_round_up(width, block_bits);
        let block_height = div_round_up(height, block_bits);
        let image = decode_coded(bits, block_width, block_height, false)?;
        entropy = image.iter().map(|pixel| (pixel >> 8) & 0xFFFF).collect();
        group_count = entropy.iter().copied().max().unwrap_or(0) as usize + 1;
    }
    let mut used = vec![false; group_count];
    if entropy.is_empty() {
        used[0] = true;
    } else {
        for &index in &entropy {
            used[index as usize] = true;
        }
    }
    if used.iter().filter(|&&flag| flag).count() > MAX_USED_GROUPS {
        return Err(Error::Unsupported("VP8L prefix code group count"));
    }
    let mut slot = vec![usize::MAX; group_count];
    let mut groups: Vec<Group> = Vec::new();
    for (index, &needed) in used.iter().enumerate() {
        let group = read_group(bits, cache_bits)?;
        if needed {
            slot[index] = groups.len();
            groups.push(group);
        }
    }
    let total = width * height;
    let mut pixels: Vec<u32> = Vec::with_capacity(total);
    let mut cache = vec![0u32; if cache_bits > 0 { 1 << cache_bits } else { 0 }];
    let (mut x, mut y) = (0usize, 0usize);
    let mut group = &groups[0];
    let mut refresh = true;
    let block_mask = if block_bits > 0 {
        (1usize << block_bits) - 1
    } else {
        usize::MAX
    };
    while pixels.len() < total {
        if bits.overrun() {
            return Err(Error::Truncated);
        }
        if !entropy.is_empty() && (refresh || x & block_mask == 0) {
            let index = entropy[(y >> block_bits) * block_width + (x >> block_bits)] as usize;
            group = &groups[slot[index]];
            refresh = false;
        }
        let symbol = usize::from(group.codes[0].decode(bits));
        if symbol < 256 {
            let red = u32::from(group.codes[1].decode(bits));
            let blue = u32::from(group.codes[2].decode(bits));
            let alpha = u32::from(group.codes[3].decode(bits));
            let pixel = (alpha << 24) | (red << 16) | ((symbol as u32) << 8) | blue;
            pixels.push(pixel);
            if cache_bits > 0 {
                cache[(0x1E35_A7BDu32.wrapping_mul(pixel) >> (32 - cache_bits)) as usize] = pixel;
            }
            x += 1;
            if x == width {
                x = 0;
                y += 1;
            }
        } else if symbol < GREEN_BASE {
            let length = prefix_value(symbol as u32 - 256, bits);
            let distance_symbol = u32::from(group.codes[4].decode(bits));
            let code = prefix_value(distance_symbol, bits);
            let distance = if code > 120 {
                code - 120
            } else {
                let (dx, dy) = DISTANCE_MAP[code - 1];
                (i64::from(dx) + i64::from(dy) * width as i64).max(1) as usize
            };
            let start = pixels.len();
            if distance > start || length > total - start {
                return Err(Error::Malformed("VP8L backward reference"));
            }
            for offset in 0..length {
                let pixel = pixels[start + offset - distance];
                pixels.push(pixel);
                if cache_bits > 0 {
                    cache[(0x1E35_A7BDu32.wrapping_mul(pixel) >> (32 - cache_bits)) as usize] =
                        pixel;
                }
            }
            let end = start + length;
            x = end % width;
            y = end / width;
            refresh = true;
        } else {
            let pixel = *cache
                .get(symbol - GREEN_BASE)
                .ok_or(Error::Malformed("VP8L colour cache index"))?;
            pixels.push(pixel);
            cache[(0x1E35_A7BDu32.wrapping_mul(pixel) >> (32 - cache_bits)) as usize] = pixel;
            x += 1;
            if x == width {
                x = 0;
                y += 1;
            }
        }
    }
    if bits.overrun() {
        return Err(Error::Truncated);
    }
    Ok(pixels)
}

enum Transform {
    Predictor {
        bits: u32,
        width: usize,
        data: Vec<u32>,
    },
    Color {
        bits: u32,
        width: usize,
        data: Vec<u32>,
    },
    SubtractGreen,
    Indexing {
        table: Vec<u32>,
        width_bits: u32,
        width: usize,
    },
}

fn add_pixels(a: u32, b: u32) -> u32 {
    let low = (a & 0x00FF_00FF).wrapping_add(b & 0x00FF_00FF) & 0x00FF_00FF;
    let high = (a & 0xFF00_FF00).wrapping_add(b & 0xFF00_FF00) & 0xFF00_FF00;
    low | high
}

fn average2(a: u32, b: u32) -> u32 {
    (((a ^ b) & 0xFEFE_FEFE) >> 1).wrapping_add(a & b)
}

fn channel(pixel: u32, shift: u32) -> i32 {
    ((pixel >> shift) & 0xFF) as i32
}

fn clamp_channels(f: impl Fn(u32) -> i32) -> u32 {
    (0..4).fold(0, |acc, index| {
        acc | ((f(index * 8).clamp(0, 255) as u32) << (index * 8))
    })
}

fn select(left: u32, top: u32, top_left: u32) -> u32 {
    let (mut dist_left, mut dist_top) = (0i32, 0i32);
    for shift in [0, 8, 16, 24] {
        let estimate = channel(left, shift) + channel(top, shift) - channel(top_left, shift);
        dist_left += (estimate - channel(left, shift)).abs();
        dist_top += (estimate - channel(top, shift)).abs();
    }
    if dist_left < dist_top { left } else { top }
}

fn predict(mode: u32, left: u32, top: u32, top_left: u32, top_right: u32) -> u32 {
    match mode {
        1 => left,
        2 => top,
        3 => top_right,
        4 => top_left,
        5 => average2(average2(left, top_right), top),
        6 => average2(left, top_left),
        7 => average2(left, top),
        8 => average2(top_left, top),
        9 => average2(top, top_right),
        10 => average2(average2(left, top_left), average2(top, top_right)),
        11 => select(left, top, top_left),
        12 => clamp_channels(|s| channel(left, s) + channel(top, s) - channel(top_left, s)),
        13 => {
            let mixed = average2(left, top);
            clamp_channels(|s| {
                let a = channel(mixed, s);
                a + (a - channel(top_left, s)) / 2
            })
        }
        _ => 0xFF00_0000,
    }
}

fn inverse_predictor(pixels: &mut [u32], width: usize, height: usize, bits: u32, data: &[u32]) {
    let blocks = div_round_up(width, bits);
    pixels[0] = add_pixels(pixels[0], 0xFF00_0000);
    for x in 1..width {
        pixels[x] = add_pixels(pixels[x], pixels[x - 1]);
    }
    for y in 1..height {
        let row = y * width;
        pixels[row] = add_pixels(pixels[row], pixels[row - width]);
        for x in 1..width {
            let mode = (data[(y >> bits) * blocks + (x >> bits)] >> 8) & 0xF;
            let at = row + x;
            let predicted = predict(
                mode,
                pixels[at - 1],
                pixels[at - width],
                pixels[at - width - 1],
                pixels[at - width + 1],
            );
            pixels[at] = add_pixels(pixels[at], predicted);
        }
    }
}

fn color_delta(transform: u8, color: u8) -> i32 {
    (i32::from(transform as i8) * i32::from(color as i8)) >> 5
}

fn inverse_color(pixels: &mut [u32], width: usize, bits: u32, data: &[u32]) {
    let blocks = div_round_up(width, bits);
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (at % width, at / width);
        let element = data[(y >> bits) * blocks + (x >> bits)];
        let (green_to_red, green_to_blue, red_to_blue) =
            (element as u8, (element >> 8) as u8, (element >> 16) as u8);
        let green = (*pixel >> 8) as u8;
        let mut red = ((*pixel >> 16) & 0xFF) as i32;
        let mut blue = (*pixel & 0xFF) as i32;
        red += color_delta(green_to_red, green);
        blue += color_delta(green_to_blue, green);
        blue += color_delta(red_to_blue, red as u8);
        *pixel = (*pixel & 0xFF00_FF00) | (((red & 0xFF) as u32) << 16) | (blue & 0xFF) as u32;
    }
}

fn apply_indexing(
    packed: Vec<u32>,
    table: &[u32],
    width_bits: u32,
    width: usize,
    height: usize,
) -> Vec<u32> {
    let packed_width = div_round_up(width, width_bits);
    let bit_depth = 8 >> width_bits;
    let mask = (1u32 << bit_depth) - 1;
    let lookup = |index: u32| table.get(index as usize).copied().unwrap_or(0);
    if width_bits == 0 {
        return packed
            .iter()
            .map(|pixel| lookup((pixel >> 8) & 0xFF))
            .collect();
    }
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let green = (packed[y * packed_width + (x >> width_bits)] >> 8) & 0xFF;
            let shift = (x & ((1 << width_bits) - 1)) as u32 * bit_depth;
            out.push(lookup((green >> shift) & mask));
        }
    }
    out
}

fn decode_main(bits: &mut Bits<'_>, width: usize, height: usize) -> Result<Vec<u32>, Error> {
    let mut transforms: Vec<Transform> = Vec::new();
    let mut seen = [false; 4];
    let mut current = width;
    while bits.read(1) == 1 {
        let kind = bits.read(2) as usize;
        if std::mem::replace(&mut seen[kind], true) {
            return Err(Error::Malformed("VP8L repeated transform"));
        }
        match kind {
            0 | 1 => {
                let block_bits = bits.read(3) + 2;
                let data = decode_coded(
                    bits,
                    div_round_up(current, block_bits),
                    div_round_up(height, block_bits),
                    false,
                )?;
                transforms.push(if kind == 0 {
                    Transform::Predictor {
                        bits: block_bits,
                        width: current,
                        data,
                    }
                } else {
                    Transform::Color {
                        bits: block_bits,
                        width: current,
                        data,
                    }
                });
            }
            2 => transforms.push(Transform::SubtractGreen),
            _ => {
                let size = bits.read(8) as usize + 1;
                let mut table = decode_coded(bits, size, 1, false)?;
                for at in 1..table.len() {
                    table[at] = add_pixels(table[at], table[at - 1]);
                }
                let width_bits = match size {
                    0..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                transforms.push(Transform::Indexing {
                    table,
                    width_bits,
                    width: current,
                });
                current = div_round_up(current, width_bits);
            }
        }
    }
    let mut pixels = decode_coded(bits, current, height, true)?;
    for transform in transforms.into_iter().rev() {
        match transform {
            Transform::Predictor { bits, width, data } => {
                inverse_predictor(&mut pixels, width, height, bits, &data);
            }
            Transform::Color { bits, width, data } => {
                inverse_color(&mut pixels, width, bits, &data)
            }
            Transform::SubtractGreen => {
                for pixel in &mut pixels {
                    let green = (*pixel >> 8) & 0xFF;
                    let red = (((*pixel >> 16) & 0xFF) + green) & 0xFF;
                    let blue = ((*pixel & 0xFF) + green) & 0xFF;
                    *pixel = (*pixel & 0xFF00_FF00) | (red << 16) | blue;
                }
            }
            Transform::Indexing {
                table,
                width_bits,
                width,
            } => {
                pixels = apply_indexing(pixels, &table, width_bits, width, height);
            }
        }
    }
    Ok(pixels)
}

/// Decode a `VP8L` chunk payload (signature, size header, bitstream) to ARGB pixels.
pub(super) fn decode(data: &[u8]) -> Result<(usize, usize, Vec<u32>), Error> {
    if data.len() < 5 {
        return Err(Error::Truncated);
    }
    if data[0] != 0x2F {
        return Err(Error::Malformed("VP8L signature"));
    }
    let mut bits = Bits::new(&data[1..]);
    let width = bits.read(14) + 1;
    let height = bits.read(14) + 1;
    let _alpha_hint = bits.read(1);
    if bits.read(3) != 0 {
        return Err(Error::Unsupported("VP8L version"));
    }
    let (w, h) = checked_dimensions(width, height)?;
    Ok((w, h, decode_main(&mut bits, w, h)?))
}

/// Decode the headerless lossless stream of an `ALPH` chunk: the alpha plane is the green channel.
pub(super) fn decode_alpha(data: &[u8], width: usize, height: usize) -> Result<Vec<u8>, Error> {
    let mut bits = Bits::new(data);
    let pixels = decode_main(&mut bits, width, height)?;
    Ok(pixels.iter().map(|pixel| (pixel >> 8) as u8).collect())
}
