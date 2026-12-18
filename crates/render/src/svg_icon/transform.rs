//! Affine matrices and the SVG `transform` attribute.

use super::number::NumberScanner;
use tiny_skia::Transform;

#[derive(Clone, Copy, Debug)]
pub(super) struct Mat {
    pub(super) a: f32,
    pub(super) b: f32,
    pub(super) c: f32,
    pub(super) d: f32,
    pub(super) e: f32,
    pub(super) f: f32,
}

impl Mat {
    pub(super) const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub(super) fn translate(tx: f32, ty: f32) -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            e: tx,
            f: ty,
        }
    }

    pub(super) fn scale(sx: f32, sy: f32) -> Self {
        Self {
            a: sx,
            b: 0.0,
            c: 0.0,
            d: sy,
            e: 0.0,
            f: 0.0,
        }
    }

    /// Matrix product `self * other`: apply `other`, then `self`.
    pub(super) fn compose(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    pub(super) fn to_skia(self) -> Transform {
        Transform::from_row(self.a, self.b, self.c, self.d, self.e, self.f)
    }
}

pub(super) fn parse_transform(attr: Option<&str>) -> Mat {
    let Some(raw) = attr else {
        return Mat::IDENTITY;
    };
    let mut result = Mat::IDENTITY;
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'-') {
            i += 1;
        }
        if name_start == i {
            break;
        }
        let name = &raw[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'(' {
            break;
        }
        i += 1;
        let args_start = i;
        while i < bytes.len() && bytes[i] != b')' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let args = &raw[args_start..i];
        i += 1;
        let nums: Vec<f32> = {
            let mut scanner = NumberScanner::new(args);
            let mut out = Vec::new();
            while let Some(n) = scanner.next() {
                out.push(n);
            }
            out
        };
        let local = match name.to_ascii_lowercase().as_str() {
            "translate" => match nums.as_slice() {
                [tx] => Mat::translate(*tx, 0.0),
                [tx, ty, ..] => Mat::translate(*tx, *ty),
                _ => Mat::IDENTITY,
            },
            "scale" => match nums.as_slice() {
                [sx] => Mat::scale(*sx, *sx),
                [sx, sy, ..] => Mat::scale(*sx, *sy),
                _ => Mat::IDENTITY,
            },
            "rotate" => match nums.as_slice() {
                [angle] => {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    Mat {
                        a: cos,
                        b: sin,
                        c: -sin,
                        d: cos,
                        e: 0.0,
                        f: 0.0,
                    }
                }
                [angle, cx, cy, ..] => {
                    let (sin, cos) = angle.to_radians().sin_cos();
                    let rot = Mat {
                        a: cos,
                        b: sin,
                        c: -sin,
                        d: cos,
                        e: 0.0,
                        f: 0.0,
                    };
                    Mat::translate(*cx, *cy)
                        .compose(rot)
                        .compose(Mat::translate(-*cx, -*cy))
                }
                _ => Mat::IDENTITY,
            },
            "matrix" => match nums.as_slice() {
                [a, b, c, d, e, f, ..] => Mat {
                    a: *a,
                    b: *b,
                    c: *c,
                    d: *d,
                    e: *e,
                    f: *f,
                },
                _ => Mat::IDENTITY,
            },
            _ => Mat::IDENTITY,
        };
        result = result.compose(local);
    }
    result
}
