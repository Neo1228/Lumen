//! VP8 intra prediction (RFC 6386 section 12). Predictions are written straight into the frame
//! plane; pixels outside the frame read as 127 above and 129 to the left, as the format defines.

/// One 8-bit plane padded to whole macroblocks.
pub(super) struct Plane {
    pub data: Vec<u8>,
    pub stride: usize,
}

impl Plane {
    pub(super) fn new(width: usize, height: usize) -> Self {
        Self {
            data: vec![0; width * height],
            stride: width,
        }
    }

    /// Pixel at `(x, y)` with the out-of-frame rules: above the frame 127, left of it 129.
    pub(super) fn edge(&self, x: isize, y: isize) -> u8 {
        if y < 0 {
            127
        } else if x < 0 {
            129
        } else {
            self.data
                .get(y as usize * self.stride + x as usize)
                .copied()
                .unwrap_or(127)
        }
    }

    pub(super) fn put(&mut self, x: usize, y: usize, value: u8) {
        let at = y * self.stride + x;
        if let Some(slot) = self.data.get_mut(at) {
            *slot = value;
        }
    }
}

pub(super) const DC_PRED: u8 = 0;
pub(super) const V_PRED: u8 = 1;
pub(super) const H_PRED: u8 = 2;
pub(super) const TM_PRED: u8 = 3;

/// Predict a whole `size` x `size` block (16 for luma, 8 for chroma) at `(ox, oy)`.
pub(super) fn predict_block(plane: &mut Plane, ox: usize, oy: usize, size: usize, mode: u8) {
    let (x, y) = (ox as isize, oy as isize);
    let top: Vec<u8> = (0..size as isize)
        .map(|i| plane.edge(x + i, y - 1))
        .collect();
    let left: Vec<u8> = (0..size as isize)
        .map(|i| plane.edge(x - 1, y + i))
        .collect();
    let corner = i32::from(plane.edge(x - 1, y - 1));
    let dc = match (oy > 0, ox > 0) {
        (true, true) => {
            let sum: u32 = top.iter().chain(&left).map(|&p| u32::from(p)).sum();
            (sum + size as u32) / (2 * size as u32)
        }
        (true, false) => {
            let sum: u32 = top.iter().map(|&p| u32::from(p)).sum();
            (sum + size as u32 / 2) / size as u32
        }
        (false, true) => {
            let sum: u32 = left.iter().map(|&p| u32::from(p)).sum();
            (sum + size as u32 / 2) / size as u32
        }
        (false, false) => 128,
    } as u8;
    for (r, &l) in left.iter().enumerate() {
        for (c, &t) in top.iter().enumerate() {
            let value = match mode {
                V_PRED => t,
                H_PRED => l,
                TM_PRED => (i32::from(l) + i32::from(t) - corner).clamp(0, 255) as u8,
                _ => dc,
            };
            plane.put(ox + c, oy + r, value);
        }
    }
}

pub(super) const B_DC: u8 = 0;
pub(super) const B_TM: u8 = 1;
pub(super) const B_VE: u8 = 2;
pub(super) const B_HE: u8 = 3;
const B_LD: u8 = 4;
const B_RD: u8 = 5;
const B_VR: u8 = 6;
const B_VL: u8 = 7;
const B_HD: u8 = 8;

fn avg3(x: u8, y: u8, z: u8) -> u8 {
    ((u16::from(x) + 2 * u16::from(y) + u16::from(z) + 2) >> 2) as u8
}

fn avg2(x: u8, y: u8) -> u8 {
    ((u16::from(x) + u16::from(y) + 1) >> 1) as u8
}

/// Predict the 4x4 sub-block at `(ox, oy)`; `top_right` holds the four pixels above and to the
/// right of the macroblock, used by the right-hand column of sub-blocks.
pub(super) fn predict_subblock(
    plane: &mut Plane,
    ox: usize,
    oy: usize,
    mode: u8,
    right_edge: bool,
    top_right: [u8; 4],
) {
    let (x, y) = (ox as isize, oy as isize);
    let mut a = [0u8; 8];
    for (i, slot) in a.iter_mut().enumerate().take(4) {
        *slot = plane.edge(x + i as isize, y - 1);
    }
    for i in 0..4 {
        a[4 + i] = if right_edge {
            top_right[i]
        } else {
            plane.edge(x + 4 + i as isize, y - 1)
        };
    }
    let l: [u8; 4] = std::array::from_fn(|i| plane.edge(x - 1, y + i as isize));
    let p = plane.edge(x - 1, y - 1);
    // E: left column bottom to top, the corner, then the row above.
    let e = [l[3], l[2], l[1], l[0], p, a[0], a[1], a[2], a[3]];
    let e3 = |i: usize| avg3(e[i - 1], e[i], e[i + 1]);
    let e2 = |i: usize| avg2(e[i], e[i + 1]);
    let a3 = |i: usize| {
        let before = if i == 0 { p } else { a[i - 1] };
        avg3(before, a[i], a[i + 1])
    };
    let a2 = |i: usize| avg2(a[i], a[i + 1]);
    let mut b = [[0u8; 4]; 4];
    match mode {
        B_DC => {
            let sum: u32 = a[..4].iter().chain(&l).map(|&v| u32::from(v)).sum();
            b = [[((sum + 4) >> 3) as u8; 4]; 4];
        }
        B_TM => {
            for (r, row) in b.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell = (i32::from(l[r]) + i32::from(a[c]) - i32::from(p)).clamp(0, 255) as u8;
                }
            }
        }
        B_VE => {
            for c in 0..4 {
                let v = a3(c);
                for row in &mut b {
                    row[c] = v;
                }
            }
        }
        B_HE => {
            let rows = [
                avg3(p, l[0], l[1]),
                avg3(l[0], l[1], l[2]),
                avg3(l[1], l[2], l[3]),
                avg3(l[2], l[3], l[3]),
            ];
            for (row, v) in b.iter_mut().zip(rows) {
                *row = [v; 4];
            }
        }
        B_LD => {
            b[0][0] = a3(1);
            let v = a3(2);
            (b[0][1], b[1][0]) = (v, v);
            let v = a3(3);
            (b[0][2], b[1][1], b[2][0]) = (v, v, v);
            let v = a3(4);
            (b[0][3], b[1][2], b[2][1], b[3][0]) = (v, v, v, v);
            let v = a3(5);
            (b[1][3], b[2][2], b[3][1]) = (v, v, v);
            let v = a3(6);
            (b[2][3], b[3][2]) = (v, v);
            b[3][3] = avg3(a[6], a[7], a[7]);
        }
        B_RD => {
            b[3][0] = e3(1);
            let v = e3(2);
            (b[3][1], b[2][0]) = (v, v);
            let v = e3(3);
            (b[3][2], b[2][1], b[1][0]) = (v, v, v);
            let v = e3(4);
            (b[3][3], b[2][2], b[1][1], b[0][0]) = (v, v, v, v);
            let v = e3(5);
            (b[2][3], b[1][2], b[0][1]) = (v, v, v);
            let v = e3(6);
            (b[1][3], b[0][2]) = (v, v);
            b[0][3] = e3(7);
        }
        B_VR => {
            b[3][0] = e3(2);
            b[2][0] = e3(3);
            let v = e3(4);
            (b[3][1], b[1][0]) = (v, v);
            let v = e2(4);
            (b[2][1], b[0][0]) = (v, v);
            let v = e3(5);
            (b[3][2], b[1][1]) = (v, v);
            let v = e2(5);
            (b[2][2], b[0][1]) = (v, v);
            let v = e3(6);
            (b[3][3], b[1][2]) = (v, v);
            let v = e2(6);
            (b[2][3], b[0][2]) = (v, v);
            b[1][3] = e3(7);
            b[0][3] = e2(7);
        }
        B_VL => {
            b[0][0] = a2(0);
            b[1][0] = a3(1);
            let v = a2(1);
            (b[2][0], b[0][1]) = (v, v);
            let v = a3(2);
            (b[1][1], b[3][0]) = (v, v);
            let v = a2(2);
            (b[2][1], b[0][2]) = (v, v);
            let v = a3(3);
            (b[3][1], b[1][2]) = (v, v);
            let v = a2(3);
            (b[2][2], b[0][3]) = (v, v);
            let v = a3(4);
            (b[3][2], b[1][3]) = (v, v);
            b[2][3] = a3(5);
            b[3][3] = a3(6);
        }
        B_HD => {
            b[3][0] = e2(0);
            b[3][1] = e3(1);
            let v = e2(1);
            (b[2][0], b[3][2]) = (v, v);
            let v = e3(2);
            (b[2][1], b[3][3]) = (v, v);
            let v = e2(2);
            (b[2][2], b[1][0]) = (v, v);
            let v = e3(3);
            (b[2][3], b[1][1]) = (v, v);
            let v = e2(3);
            (b[1][2], b[0][0]) = (v, v);
            let v = e3(4);
            (b[1][3], b[0][1]) = (v, v);
            b[0][2] = e3(5);
            b[0][3] = e3(6);
        }
        _ => {
            // B_HU
            b[0][0] = avg2(l[0], l[1]);
            b[0][1] = avg3(l[0], l[1], l[2]);
            let v = avg2(l[1], l[2]);
            (b[0][2], b[1][0]) = (v, v);
            let v = avg3(l[1], l[2], l[3]);
            (b[0][3], b[1][1]) = (v, v);
            let v = avg2(l[2], l[3]);
            (b[1][2], b[2][0]) = (v, v);
            let v = avg3(l[2], l[3], l[3]);
            (b[1][3], b[2][1]) = (v, v);
            let v = l[3];
            (b[2][2], b[2][3], b[3][0], b[3][1], b[3][2], b[3][3]) = (v, v, v, v, v, v);
        }
    }
    for (r, row) in b.iter().enumerate() {
        for (c, &v) in row.iter().enumerate() {
            plane.put(ox + c, oy + r, v);
        }
    }
}
