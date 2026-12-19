//! YUV 4:2:0 to RGBA conversion with the smooth (bilinear) chroma upsampling that keeps
//! photographs from showing 2x2 blocks, in fixed-point arithmetic.

/// Cropped planar frame: luma at full size, chroma at half size rounded up.
pub(super) struct Yuv {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u8>,
    pub y_stride: usize,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub uv_stride: usize,
}

fn mult_hi(value: i32, coeff: i32) -> i32 {
    (value * coeff) >> 8
}

fn clip8(value: i32) -> u8 {
    if value & !0x3FFF == 0 {
        (value >> 6) as u8
    } else if value < 0 {
        0
    } else {
        255
    }
}

fn to_rgb(y: u8, u: i32, v: i32) -> [u8; 3] {
    let luma = mult_hi(i32::from(y), 19077);
    [
        clip8(luma + mult_hi(v, 26149) - 14234),
        clip8(luma - mult_hi(u, 6419) - mult_hi(v, 13320) + 8708),
        clip8(luma + mult_hi(u, 33050) - 17685),
    ]
}

impl Yuv {
    fn chroma_row<'a>(&self, plane: &'a [u8], index: usize) -> &'a [u8] {
        let start = index * self.uv_stride;
        &plane[start..start + self.width.div_ceil(2)]
    }

    /// Convert to straight RGBA8 with opaque alpha.
    pub(super) fn to_rgba(&self) -> Vec<u8> {
        let (width, height) = (self.width, self.height);
        let chroma_rows = height.div_ceil(2);
        let mut out = vec![255u8; width * height * 4];
        for row in 0..height {
            let near = row / 2;
            let far = if row % 2 == 1 {
                (near + 1).min(chroma_rows - 1)
            } else {
                near.saturating_sub(1)
            };
            let (nu, nv) = (
                self.chroma_row(&self.u, near),
                self.chroma_row(&self.v, near),
            );
            let (fu, fv) = (self.chroma_row(&self.u, far), self.chroma_row(&self.v, far));
            let luma = &self.y[row * self.y_stride..row * self.y_stride + width];
            let dst = &mut out[row * width * 4..(row + 1) * width * 4];
            let mut write = |x: usize, u: i32, v: i32| {
                let rgb = to_rgb(luma[x], u, v);
                dst[x * 4..x * 4 + 3].copy_from_slice(&rgb);
            };
            let nearest = |n: u8, f: u8| (3 * i32::from(n) + i32::from(f) + 2) >> 2;
            write(0, nearest(nu[0], fu[0]), nearest(nv[0], fv[0]));
            let pairs = (width - 1) / 2;
            for x in 1..=pairs {
                let side = |n: &[u8], f: &[u8]| {
                    let (a, b) = (i32::from(n[x - 1]), i32::from(n[x]));
                    let (c, d) = (i32::from(f[x - 1]), i32::from(f[x]));
                    let sum = a + b + c + d + 8;
                    (
                        (((sum + 2 * (b + c)) >> 3) + a) >> 1,
                        (((sum + 2 * (a + d)) >> 3) + b) >> 1,
                    )
                };
                let (u_left, u_right) = side(nu, fu);
                let (v_left, v_right) = side(nv, fv);
                write(2 * x - 1, u_left, v_left);
                write(2 * x, u_right, v_right);
            }
            if width % 2 == 0 {
                let last = width / 2 - 1;
                write(
                    width - 1,
                    nearest(nu[last], fu[last]),
                    nearest(nv[last], fv[last]),
                );
            }
        }
        out
    }
}
