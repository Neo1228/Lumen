//! Small QR Code encoder (byte mode, EC level M, versions 1-10) for the mobile pairing address.
//! In-tree so the app needs no dependency; modules are drawn as rectangles by the Mobile pane.

/// Maximum payload bytes at EC level M across versions 1-10.
const MAX_BYTES: usize = 213;

/// Data codewords per version at EC level M (versions 1..=10).
const DATA_CODEWORDS: [usize; 10] = [16, 28, 44, 64, 86, 108, 124, 154, 182, 216];

/// Alignment pattern centers per version (empty for version 1).
const ALIGNMENT: [&[usize]; 10] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
    &[6, 28, 50],
];

/// A QR matrix: `size` modules per side, row-major, `true` = dark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::view) struct QrCode {
    pub(in crate::view) size: usize,
    pub(in crate::view) dark: Vec<bool>,
}

impl QrCode {
    pub(in crate::view) fn module(&self, row: usize, col: usize) -> bool {
        self.dark[row * self.size + col]
    }
}

/// Encode `text` as UTF-8 bytes in byte mode at EC level M, picking the smallest fitting
/// version 1-10. Returns `None` when the payload is longer than version 10 allows.
pub(in crate::view) fn encode(text: &str) -> Option<QrCode> {
    let data = text.as_bytes();
    if data.len() > MAX_BYTES {
        return None;
    }
    let version = (1..=10).find(|&v| {
        let count_bits = if v <= 9 { 8 } else { 16 };
        let needed = 4 + count_bits + data.len() * 8;
        needed <= DATA_CODEWORDS[v - 1] * 8
    })?;
    let codewords = codewords(version, data);
    Some(build_matrix(version, &codewords))
}

fn codewords(version: usize, data: &[u8]) -> Vec<u8> {
    let mut bits: Vec<bool> = Vec::new();
    let mut push_bits = |value: u32, width: usize| {
        for shift in (0..width).rev() {
            bits.push((value >> shift) & 1 == 1);
        }
    };
    push_bits(0b0100, 4);
    if version <= 9 {
        push_bits(data.len() as u32, 8);
    } else {
        push_bits(data.len() as u32, 16);
    }
    for &byte in data {
        push_bits(u32::from(byte), 8);
    }
    let capacity_bits = DATA_CODEWORDS[version - 1] * 8;
    let terminator = (capacity_bits - bits.len()).min(4);
    bits.extend(std::iter::repeat_n(false, terminator));
    let pad_bits = (8 - bits.len() % 8) % 8;
    bits.extend(std::iter::repeat_n(false, pad_bits));
    let mut out: Vec<u8> = bits
        .chunks(8)
        .map(|chunk| {
            chunk
                .iter()
                .fold(0u8, |acc, &bit| (acc << 1) | u8::from(bit))
        })
        .collect();
    let mut pad = 0xEC_u8;
    while out.len() < DATA_CODEWORDS[version - 1] {
        out.push(pad);
        pad = if pad == 0xEC { 0x11 } else { 0xEC };
    }
    let (lens, ec_len) = blocks(version);
    let mut blocks_data: Vec<Vec<u8>> = Vec::new();
    let mut at = 0;
    for len in lens {
        blocks_data.push(out[at..at + len].to_vec());
        at += len;
    }
    let ec: Vec<Vec<u8>> = blocks_data
        .iter()
        .map(|block| reed_solomon(block, ec_len))
        .collect();
    let max_data = blocks_data.iter().map(Vec::len).max().unwrap_or(0);
    let mut interleaved = Vec::with_capacity(out.len() + ec_len * blocks_data.len());
    for i in 0..max_data {
        for block in &blocks_data {
            if let Some(&byte) = block.get(i) {
                interleaved.push(byte);
            }
        }
    }
    for i in 0..ec_len {
        for block in &ec {
            interleaved.push(block[i]);
        }
    }
    interleaved
}

/// Data codeword lengths of the blocks and the EC codewords per block for version (1..=10).
fn blocks(version: usize) -> (Vec<usize>, usize) {
    match version {
        1 => (vec![16], 10),
        2 => (vec![28], 16),
        3 => (vec![44], 26),
        4 => (vec![32, 32], 18),
        5 => (vec![43, 43], 24),
        6 => (vec![27; 4], 16),
        7 => (vec![31; 4], 18),
        8 => (vec![38, 38, 39, 39], 22),
        9 => (vec![36, 36, 36, 37, 37], 22),
        10 => (vec![43, 43, 43, 43, 44], 26),
        _ => (vec![16], 10),
    }
}

fn gf_tables() -> ([u8; 512], [u8; 256]) {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x: u16 = 1;
    for (i, slot) in exp.iter_mut().take(255).enumerate() {
        *slot = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11D;
        }
    }
    for i in 255..512 {
        exp[i] = exp[i - 255];
    }
    (exp, log)
}

fn gf_mul(a: u8, b: u8, exp: &[u8; 512], log: &[u8; 256]) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        exp[usize::from(log[usize::from(a)]) + usize::from(log[usize::from(b)])]
    }
}

fn generator(degree: usize, exp: &[u8; 512], log: &[u8; 256]) -> Vec<u8> {
    let mut poly = vec![1u8];
    for i in 0..degree {
        let root = exp[i];
        let mut next = vec![0u8; poly.len() + 1];
        for (j, &coef) in poly.iter().enumerate() {
            next[j] ^= coef;
            next[j + 1] ^= gf_mul(coef, root, exp, log);
        }
        poly = next;
    }
    poly
}

fn reed_solomon(data: &[u8], ec_len: usize) -> Vec<u8> {
    let (exp, log) = gf_tables();
    let poly = generator(ec_len, &exp, &log);
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.copy_within(1..ec_len, 0);
        rem[ec_len - 1] = 0;
        if factor != 0 {
            for (j, slot) in rem.iter_mut().enumerate() {
                *slot ^= gf_mul(poly[j + 1], factor, &exp, &log);
            }
        }
    }
    rem
}

fn build_matrix(version: usize, codewords: &[u8]) -> QrCode {
    let size = 17 + 4 * version;
    let mut modules: Vec<Vec<Option<bool>>> = vec![vec![None; size]; size];
    let mut set = |row: usize, col: usize, value: bool| {
        modules[row][col] = Some(value);
    };
    // Finders with separators.
    for &(cr, cc) in &[(3usize, 3usize), (3, size - 4), (size - 4, 3)] {
        for dr in -4isize..=4 {
            for dc in -4isize..=4 {
                let r = cr as isize + dr;
                let c = cc as isize + dc;
                if r < 0 || c < 0 || r >= size as isize || c >= size as isize {
                    continue;
                }
                let dist = dr.abs().max(dc.abs());
                set(r as usize, c as usize, dist != 2 && dist != 4);
            }
        }
    }
    // Timing patterns.
    for i in 8..size - 8 {
        set(6, i, i.is_multiple_of(2));
        set(i, 6, i.is_multiple_of(2));
    }
    // Alignment patterns.
    let centers = ALIGNMENT[version - 1];
    for &cr in centers {
        for &cc in centers {
            if (cr == 6 && cc == 6) || (cr == 6 && cc == size - 7) || (cr == size - 7 && cc == 6) {
                continue;
            }
            for dr in -2isize..=2 {
                for dc in -2isize..=2 {
                    let r = cr as isize + dr;
                    let c = cc as isize + dc;
                    let dist = dr.abs().max(dc.abs());
                    set(r as usize, c as usize, dist == 0 || dist == 2);
                }
            }
        }
    }
    // Reserve format information and the fixed dark module.
    for i in 0..9 {
        if i != 6 {
            set(8, i, false);
            set(i, 8, false);
        }
    }
    for i in 0..8 {
        set(8, size - 1 - i, false);
        set(size - 1 - i, 8, false);
    }
    set(size - 8, 8, true);
    // Version information (versions 7+).
    if version >= 7 {
        let mut rem = version as u32;
        for _ in 0..12 {
            rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
        }
        let bits = ((version as u32) << 12) | rem;
        for i in 0..18 {
            let bit = (bits >> i) & 1 == 1;
            let a = size - 11 + i % 3;
            let b = i / 3;
            set(b, a, bit);
            set(a, b, bit);
        }
    }
    // Data bits in the two-column zigzag, skipping the vertical timing column.
    let mut bit_index = 0usize;
    let mut upward = true;
    let mut right = size as isize - 1;
    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let row = if upward { size - 1 - step } else { step };
            for offset in 0..2 {
                let col = (right - offset) as usize;
                if modules[row][col].is_none() {
                    let bit = codewords
                        .get(bit_index / 8)
                        .is_some_and(|byte| (byte >> (7 - bit_index % 8)) & 1 == 1);
                    modules[row][col] = Some(bit);
                    bit_index += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }
    let base: Vec<Vec<bool>> = modules
        .into_iter()
        .map(|row| row.into_iter().map(|cell| cell.unwrap_or(false)).collect())
        .collect();
    // Function modules are not masked; remember which positions hold data.
    let is_data: Vec<Vec<bool>> = (0..size)
        .map(|r| {
            (0..size)
                .map(|c| !is_function(version, size, r, c))
                .collect()
        })
        .collect();
    let mut best: Option<(u32, Vec<Vec<bool>>)> = None;
    for mask in 0..8u8 {
        let mut candidate = base.clone();
        for r in 0..size {
            for c in 0..size {
                if is_data[r][c] && mask_bit(mask, r, c) {
                    candidate[r][c] = !candidate[r][c];
                }
            }
        }
        draw_format_bits(&mut candidate, mask);
        let score = penalty(&candidate);
        if best.as_ref().is_none_or(|(known, _)| score < *known) {
            best = Some((score, candidate));
        }
    }
    let chosen = best.map_or(base, |(_, matrix)| matrix);
    let dark = chosen.into_iter().flatten().collect();
    QrCode { size, dark }
}

fn is_function(version: usize, size: usize, r: usize, c: usize) -> bool {
    // Finder + separator + format areas in three corners.
    if (r < 9 && c < 9) || (r < 9 && c >= size - 8) || (r >= size - 8 && c < 9) {
        return true;
    }
    // Timing row/column.
    if r == 6 || c == 6 {
        return true;
    }
    // Alignment patterns.
    let centers = ALIGNMENT[version - 1];
    for &cr in centers {
        for &cc in centers {
            if (cr == 6 && cc == 6) || (cr == 6 && cc == size - 7) || (cr == size - 7 && cc == 6) {
                continue;
            }
            if cr.abs_diff(r) <= 2 && cc.abs_diff(c) <= 2 {
                return true;
            }
        }
    }
    // Version information strips.
    if version >= 7 {
        if r < 6 && c >= size - 11 && c < size - 8 {
            return true;
        }
        if c < 6 && r >= size - 11 && r < size - 8 {
            return true;
        }
    }
    false
}

fn mask_bit(mask: u8, r: usize, c: usize) -> bool {
    match mask {
        0 => (r + c).is_multiple_of(2),
        1 => r.is_multiple_of(2),
        2 => c.is_multiple_of(3),
        3 => (r + c).is_multiple_of(3),
        4 => (r / 2 + c / 3).is_multiple_of(2),
        5 => (r * c) % 2 + (r * c) % 3 == 0,
        6 => ((r * c) % 2 + (r * c) % 3).is_multiple_of(2),
        7 => ((r + c) % 2 + (r * c) % 3).is_multiple_of(2),
        _ => false,
    }
}

fn draw_format_bits(modules: &mut [Vec<bool>], mask: u8) {
    let size = modules.len();
    // EC level M has format bits 00.
    let data = u32::from(mask);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let bits = ((data << 10) | rem) ^ 0x5412;
    let bit = |i: usize| (bits >> i) & 1 == 1;
    for (i, row) in modules.iter_mut().take(6).enumerate() {
        row[8] = bit(i);
    }
    modules[7][8] = bit(6);
    modules[8][8] = bit(7);
    modules[8][7] = bit(8);
    for i in 9..15 {
        modules[8][14 - i] = bit(i);
    }
    for i in 0..8 {
        modules[8][size - 1 - i] = bit(i);
    }
    for i in 8..15 {
        modules[size - 15 + i][8] = bit(i);
    }
    modules[size - 8][8] = true;
}

fn penalty(modules: &[Vec<bool>]) -> u32 {
    let size = modules.len();
    let mut score = 0u32;
    let run_score = |len: usize| -> u32 { if len >= 5 { 3 + (len as u32 - 5) } else { 0 } };
    for row in modules {
        let mut run = 1usize;
        for c in 1..size {
            if row[c] == row[c - 1] {
                run += 1;
            } else {
                score += run_score(run);
                run = 1;
            }
        }
        score += run_score(run);
    }
    for c in 0..size {
        let mut run = 1usize;
        for r in 1..size {
            if modules[r][c] == modules[r - 1][c] {
                run += 1;
            } else {
                score += run_score(run);
                run = 1;
            }
        }
        score += run_score(run);
    }
    for pair in modules.windows(2) {
        for c in 0..size - 1 {
            let v = pair[0][c];
            if v == pair[0][c + 1] && v == pair[1][c] && v == pair[1][c + 1] {
                score += 3;
            }
        }
    }
    let pattern = [true, false, true, true, true, false, true];
    let finder = |seq: &[bool]| -> bool {
        seq.len() == 11
            && ((seq[..7] == pattern && seq[7..].iter().all(|&b| !b))
                || (seq[..4].iter().all(|&b| !b) && seq[4..] == pattern))
    };
    for row in modules {
        for window in row.windows(11) {
            if finder(window) {
                score += 40;
            }
        }
    }
    let columns: Vec<Vec<bool>> = (0..size)
        .map(|c| modules.iter().map(|row| row[c]).collect())
        .collect();
    for column in &columns {
        for window in column.windows(11) {
            if finder(window) {
                score += 40;
            }
        }
    }
    let dark = modules.iter().flatten().filter(|&&b| b).count() as u32;
    let total = (size * size) as u32;
    let percent = dark as f64 * 100.0 / f64::from(total);
    score += ((percent - 50.0).abs() / 5.0).floor() as u32 * 10;
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Matrices generated by CoreImage `CIQRCodeGenerator` (EC level M, quiet zone stripped).
    const VECTORS: &[(&str, &[&str])] = &[
        (
            "hello",
            &[
                "#######..##...#######",
                "#.....#.##....#.....#",
                "#.###.#..#.##.#.###.#",
                "#.###.#...##..#.###.#",
                "#.###.#.##..#.#.###.#",
                "#.....#.....#.#.....#",
                "#######.#.#.#.#######",
                "..........###........",
                "#.#.#.#..#.#....#..#.",
                "..#.##....#...#....##",
                ".#.#..#.###.#...#####",
                "##..#.........#....#.",
                ".##.#.##..#.#.#.#....",
                "........####.#.#..###",
                "#######...##.###..###",
                "#.....#...####.##....",
                "#.###.#.#.##.###...##",
                "#.###.#..#....##..##.",
                "#.###.#.###.#...#.#.#",
                "#.....#..#....#.#..#.",
                "#######.###.#.##...##",
            ],
        ),
        (
            "abcdefghijklmnopqrst",
            &[
                "#######.......#.#.#######",
                "#.....#..#.#.#.##.#.....#",
                "#.###.#.#.###..#..#.###.#",
                "#.###.#.##.#.####.#.###.#",
                "#.###.#.#.###.#.#.#.###.#",
                "#.....#.######.#..#.....#",
                "#######.#.#.#.#.#.#######",
                "........#.#.#.##.........",
                "#.#####..###.####.#####..",
                "...#.#....###.#.#..#.#...",
                "##..#.#.....#.###..#..###",
                "...##.....#.#...#...#....",
                "#....#####.#.....##.###.#",
                "#...#..####.##..#..#.....",
                "#...#####....###.....#.##",
                "#....#.#....##..##..#..##",
                "#.#.#.#.#.#.#.#.#######.#",
                "........##.....##...#....",
                "#######....##...#.#.#..##",
                "#.....#.#.##..#.#...#...#",
                "#.###.#.####...##########",
                "#.###.#.#.#.###..##.#..##",
                "#.###.#.##...##.#..#.##.#",
                "#.....#.....##.###.##...#",
                "#######.#...#.#...##.####",
            ],
        ),
        (
            "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefgh",
            &[
                "#######...##.#..#..###.#..#######",
                "#.....#...#######.#.#.....#.....#",
                "#.###.#.#..#.#......###...#.###.#",
                "#.###.#.#.###.##.#....##..#.###.#",
                "#.###.#.##.#...#..###.##..#.###.#",
                "#.....#.#####.##.#....#.#.#.....#",
                "#######.#.#.#.#.#.#.#.#.#.#######",
                "........##.#...#..##.#.##........",
                "#.#####..#.####..#.##.#.#.#####..",
                "##.##...##.##...#..###.#..#...#.#",
                "##.#####.......#.##..##.###.#..#.",
                "###..#.#...#..#...#.##...#...####",
                "###.###.#..##..#.#..#.##.#.##..#.",
                "..##....###.###.#.###.##..#.....#",
                "#.#####.#......###..#.#...##..##.",
                "#..###.####...#.#....##.#...####.",
                "#..#.##..###.#.#.#.##.#.##.##....",
                "....##.##.#...#.#..#####..#...#.#",
                "#....###.#.#.#.####.###..#####.#.",
                ".##.##.#.#..#.##...#.####.#..##.#",
                "....#.#.##.#####.#..#.##.#.##..#.",
                "#.#....####.....########..#.....#",
                "#.#.#.##...#...#..#..#..#.#.####.",
                "#.#.##.#...##...#.#..#..##.####..",
                "#.#.#.##.##.#..#.#.##.#.#####..##",
                "........#.#####.#..####.#...###.#",
                "#######......#.#......###.#.#.##.",
                "#.....#.##.##.#...##.#.##...####.",
                "#.###.#.##.##.#..#..#.#.#####..#.",
                "#.###.#.##.###..#######..#.##..##",
                "#.###.#.###.#..##.#.##....#......",
                "#.....#....##.###..#####.##..##..",
                "#######.#.#..#.###..#.#####....#.",
            ],
        ),
        (
            "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghij",
            &[
                "#######..#.#....#.##.........##.#....#..#.#######",
                "#.....#..###...####..#####.#...#.##...###.#.....#",
                "#.###.#.###.#.##.....#.##...######.....##.#.###.#",
                "#.###.#.#.##.##...##.##.#.#....#.#.###.#..#.###.#",
                "#.###.#.#.#####..##..######..####..###....#.###.#",
                "#.....#.#..#.#..#..#..#...####....##..#...#.....#",
                "#######.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#######",
                "........##..#..#......#...###...##...#.##........",
                "#.#####..##.#.##..#.#.#####...##.####.#.#.#####..",
                "#.#..#..#...#.##..##...###...####..###...##..##..",
                ".###..#.....#.#..###.#..#.#.#..#.##.####.#.....##",
                "#..#.#...#.##.....#.#....########.##..#..##.#..##",
                "...#####.#.....#.....####.#...##.####..##..#..##.",
                "..####..#.######.####.##.#...###...#.#...####.#..",
                "..#.###...##..####..###.#.##.#.#.###..#.#....#.##",
                "#.#.#..###..#..###.##.##..##.##.##.#.#....###..##",
                "###..##..#...#.#.#..##.##.#.##.#...###..#..#.##.#",
                "..###...###..#######...###.#####...###...###.#...",
                "..#..##..#..#.###.....#.#.#.#..#.##..##..#...####",
                "#.#.##..#.##..###.#.#....##.######....#..##.#..#.",
                "####..#..#...##...#######.#..#.#...######.##.##..",
                "###....##..#..#...##.#.#####.##.#...##...###..##.",
                "...######.##.#.##...#.########....##..#.#########",
                "##.##...#.###.#..###..#...###...##...#.##...#...#",
                "#.#.#.#.#.#.##.###..###.#.#..###..#######.#.###..",
                "..#.#...#..####....#..#...##.##.#....#..#...###..",
                "#########.#####..##.#.#####.#..#.##..##.#########",
                "#.#....#.##.#..#..#.#####..######.#...#.#..#....#",
                "#.##.##....##.###.##.##.#....###..####.##.######.",
                "##.###.....###..#....###.######......#...###..#..",
                "#.###.#.##.####.##.#..#..#.###.#..##..##.####..##",
                "#.###....##..###.....#.#..##....##.#.#..##.##...#",
                "..#...#..#########..##...###..##.####.##.##.####.",
                "##.###..#####...#.##.##########.....##..##.#.#...",
                ".##.#.#..#.##......###...#.##..#.##..######.#.###",
                "..#..#.#.####...#.##..#.###.#..###...##.#........",
                "..#...#..##......#.###.#......##.####..#..#####..",
                "#.##....##...##..#.#.#.###..####...#.#.###.#..##.",
                ".#...###.#.##..#####..#.##...#....#...##.##...###",
                ".###...#.#..###..#.#.#..#.###...#..#..#.##.....#.",
                "###...#.....#..#.##.#.#####....#.#.##..######.###",
                "........#.#...#.####.##...#.####...###.##...##...",
                "#######..#.#...#..##.##.#.###..#.##..####.#.#..##",
                "#.....#.#..#...##.#.###...#.######....###...#..#.",
                "#.###.#.###.#..###....#####....#.#.##.#.#######..",
                "#.###.#.##.##..#...##.#......####..###..###.#.#.#",
                "#.###.#.#..###......#..###.###....##..#..###.##..",
                "#.....#.....##.....####.#..##...##.#.#.####.....#",
                "#######.#....#..#...#..###...###..######...#.####",
            ],
        ),
        (
            "abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrst",
            &[
                "#######....#.#.#.###..####.#####...#.#...###.###..#######",
                "#.....#..#.#.#...####.#...###..#.####.###..#.#.#..#.....#",
                "#.###.#.###......#.##..##..####..###.#..###.####..#.###.#",
                "#.###.#.###..#...........#.......#.##......#...#..#.###.#",
                "#.###.#.###...######.####.#####.....##.####.#..#..#.###.#",
                "#.....#.##...##.###.##.####...##..#.####.#.##.#...#.....#",
                "#######.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#.#######",
                "........#.#...#.####...####...#.#.##..####..###..........",
                "#.#####...##.#..#.####...#######..#####..###......#####..",
                "####...##.###.#.#####..##.#..####..###...####..###..#..##",
                "##..#.#.#.##...#..#...#....###....#...##.....###..##..##.",
                "#...#...#..#..###.##.###.#...#..###....####.######.#####.",
                "##...##......#.##...#.#.#.##.###.####.#...##.###.........",
                "..#..#...#.##..#...#.#.#.##..##......#.####....###.#....#",
                "...##.#.###....#####..#...##...#####..###..####.###.####.",
                "##.###.#..#.#..##..#.###.#########.#....##.###..##..###.#",
                "#...###.#.#...##.##.###.......##...####..#.#...#.#...#..#",
                ".#.##......##.#.##...#.##.#.####...#.#..####...###....###",
                "#..####..#..#.#..##.....#.#....#..######.#.#..###.#...##.",
                ".###...##...#..#.##..###.#..##..###...#####.###..#.######",
                ".#....##.#.##..#...###.#..#....#.#.##.#....#.#....#..#.##",
                "####....#.#.#.##.#..#####..#.#.......#.#.##....###.#..###",
                "#...#.#..#####..##..#.####.#..##.####.###..#.##.###..###.",
                "##.###.#....##.....#.#####..########.#..###.###..##.###..",
                "#..##.#.#..#.##..##.#.#...#....#...###...#.#...#.#......#",
                "#.#.##..#.#..#...#####.##....####..#.#...###...###..#.#.#",
                "...######...##.##.####..#######...##.###.#.##.#######..#.",
                "#.###...###.##...#..#.###.#...#.##.#.#####..#####...#####",
                "..###.#.#.#...##...###....#.#.##.#.##......#.####.#.##.#.",
                ".#..#...##.###..##.....####...#.#...##.####.#...#...#..##",
                ".########.#..#.#....##.########...#...###....##.########.",
                ".....#..#...##.###.##.##.####...##.....####.##.#..##.##..",
                ".#.#..#..##..######.#####..#####...####..###....##.##....",
                ".#..#..#..#.#.#..####...#.#..#.##..###...####..#.........",
                ".###.##.#.##....###.#..#####.##.####..###...###..#.##..##",
                "#.#.#..#.#####.###.#..#.#..###.###.#.#..#.####.#..##.##..",
                "#...######.#..#.....##.....#.#.#.####.....##.##..#.##....",
                "######...######.#.####.##.#.#........#.####....#.#....#.#",
                "#########....#.###..#.##...#####..######.#.#..##.#..####.",
                "##...#..###....#..#####..##.#...###...#####.####.######.#",
                ".####.##..#.#.##.##.####.#.#####...####..#.#....##..##.##",
                "..###..##.#...##.#..#####.#..####..###..#####...#.#...###",
                "....#.#.########.###..#.#######..####.#......#####.#...#.",
                "#..#...#.#.##.........###......####..#..#...####..#..####",
                ".#.####..##.###.#.#.##...#..#.##.####.#...##.##..#.##..#.",
                "#.####.#..##.#..#....####....##.#....#.#.##....#.##...#.#",
                "#.#..########..##..#.###.##.#.#..###.###.#.####..#..##.#.",
                "#####..###.#.#.#.#..##..#...###.##.#.##.##..####.###.##.#",
                "......#..##..#....##.##...######...###...#.#..#.######.#.",
                "........###.#####.###..####...##...#.#...###....#...#..##",
                "#######..##.#.#.#.##....###.#.#...###.####...####.#.#..#.",
                "#.....#.#.########.#.###..#...#.##...#.####.##.##...#####",
                "#.###.#.##.###...####.#.########.####......#.##.#####..##",
                "#.###.#.#....#.#.#....##.##.###.#...##.#.##.#....##.#.#..",
                "#.###.#.#..##.##.#.##.#...#..#..####..###...#####.#..##..",
                "#.....#..###....#.#.#..#..##.#####.#.#..#.####.###.####..",
                "#######.#..##..#.........#.##..#..####...###..###.##...#.",
            ],
        ),
    ];

    #[test]
    fn matches_reference_matrices() {
        for &(text, rows) in VECTORS {
            let code = encode(text).expect("encodes");
            assert_eq!(code.size, rows[0].len(), "{text}");
            for (r, row) in rows.iter().enumerate() {
                let got: String = (0..code.size)
                    .map(|c| if code.module(r, c) { '#' } else { '.' })
                    .collect();
                assert_eq!(&got, row, "{text} row {r}");
            }
        }
    }

    #[test]
    fn selects_the_smallest_fitting_version_one_to_ten() {
        let capacities = [14usize, 26, 42, 62, 84, 106, 122, 152, 180, 213];
        for (index, capacity) in capacities.into_iter().enumerate() {
            let version = index + 1;
            let code = encode(&"a".repeat(capacity)).expect("fits");
            assert_eq!(code.size, 17 + 4 * version, "capacity {capacity}");
            if version < 10 {
                let next = encode(&"a".repeat(capacity + 1)).expect("fits next");
                assert_eq!(next.size, 17 + 4 * (version + 1), "after {capacity}");
            }
        }
        assert!(encode(&"x".repeat(214)).is_none());
    }

    #[test]
    fn randomized_texts_encode_to_well_formed_matrices() {
        let mut state = 0x5a5a_1234_abcd_0001_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let started = std::time::Instant::now();
        for len in 0..=230usize {
            let text: String = (0..len)
                .map(|_| match next() % 4 {
                    0 => char::from(b'a' + (next() % 26) as u8),
                    1 => char::from(0x20 + (next() % 95) as u8),
                    2 => 'é',
                    _ => '한',
                })
                .collect();
            if text.len() > MAX_BYTES {
                assert!(encode(&text).is_none());
                continue;
            }
            let Some(code) = encode(&text) else {
                continue;
            };
            assert!((21..=57).contains(&code.size), "{}", code.size);
            assert_eq!(code.dark.len(), code.size * code.size);
            for row in 0..code.size {
                for col in 0..code.size {
                    let _ = code.module(row, col);
                }
            }
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "QR encoder took {:?}",
            started.elapsed()
        );
    }
}
