//! VP8 in-loop deblocking filter (RFC 6386 section 15): the simple luma-only filter and the
//! normal filter for luma and chroma, applied to the whole reconstructed frame in macroblock
//! order after prediction has finished.

use super::predict::Plane;

/// Filter parameters of one macroblock.
#[derive(Clone, Copy, Default)]
pub(super) struct MbFilter {
    /// `2 * level + interior`; zero disables filtering for the macroblock.
    pub limit: u8,
    pub interior: u8,
    pub hev: u8,
    pub inner: bool,
}

fn clamp_s8(value: i32) -> i32 {
    value.clamp(-128, 127)
}

fn s2u(value: i32) -> u8 {
    (clamp_s8(value) + 128) as u8
}

/// Adjust the two pixels at the edge; returns the amount subtracted from `q0`.
fn common_adjust(outer_taps: bool, px: &mut [u8], at: usize, step: usize) -> i32 {
    let p1 = i32::from(px[at - 2 * step]) - 128;
    let p0 = i32::from(px[at - step]) - 128;
    let q0 = i32::from(px[at]) - 128;
    let q1 = i32::from(px[at + step]) - 128;
    let base = if outer_taps { clamp_s8(p1 - q1) } else { 0 };
    let a = clamp_s8(base + 3 * (q0 - p0));
    let b = clamp_s8(a + 3) >> 3;
    let a = clamp_s8(a + 4) >> 3;
    px[at] = s2u(q0 - a);
    px[at - step] = s2u(p0 + b);
    a
}

fn edge_ok(px: &[u8], at: usize, step: usize, edge_limit: i32) -> bool {
    let p1 = i32::from(px[at - 2 * step]);
    let p0 = i32::from(px[at - step]);
    let q0 = i32::from(px[at]);
    let q1 = i32::from(px[at + step]);
    (p0 - q0).abs() * 2 + (p1 - q1).abs() / 2 <= edge_limit
}

fn interior_ok(px: &[u8], at: usize, step: usize, interior: i32) -> bool {
    let v = |offset: isize| i32::from(px[(at as isize + offset * step as isize) as usize]);
    (v(-4) - v(-3)).abs() <= interior
        && (v(-3) - v(-2)).abs() <= interior
        && (v(-2) - v(-1)).abs() <= interior
        && (v(3) - v(2)).abs() <= interior
        && (v(2) - v(1)).abs() <= interior
        && (v(1) - v(0)).abs() <= interior
}

fn high_variance(px: &[u8], at: usize, step: usize, threshold: i32) -> bool {
    let p1 = i32::from(px[at - 2 * step]);
    let p0 = i32::from(px[at - step]);
    let q0 = i32::from(px[at]);
    let q1 = i32::from(px[at + step]);
    (p1 - p0).abs() > threshold || (q1 - q0).abs() > threshold
}

fn subblock_segment(px: &mut [u8], at: usize, step: usize, f: MbFilter) {
    if !(edge_ok(px, at, step, i32::from(f.limit))
        && interior_ok(px, at, step, i32::from(f.interior)))
    {
        return;
    }
    let hv = high_variance(px, at, step, i32::from(f.hev));
    let p1 = i32::from(px[at - 2 * step]) - 128;
    let q1 = i32::from(px[at + step]) - 128;
    let a = (common_adjust(hv, px, at, step) + 1) >> 1;
    if !hv {
        px[at + step] = s2u(q1 - a);
        px[at - 2 * step] = s2u(p1 + a);
    }
}

fn macroblock_segment(px: &mut [u8], at: usize, step: usize, f: MbFilter, limit: i32) {
    if !(edge_ok(px, at, step, limit) && interior_ok(px, at, step, i32::from(f.interior))) {
        return;
    }
    if high_variance(px, at, step, i32::from(f.hev)) {
        common_adjust(true, px, at, step);
        return;
    }
    let p2 = i32::from(px[at - 3 * step]) - 128;
    let p1 = i32::from(px[at - 2 * step]) - 128;
    let p0 = i32::from(px[at - step]) - 128;
    let q0 = i32::from(px[at]) - 128;
    let q1 = i32::from(px[at + step]) - 128;
    let q2 = i32::from(px[at + 2 * step]) - 128;
    let w = clamp_s8(clamp_s8(p1 - q1) + 3 * (q0 - p0));
    let a = clamp_s8((27 * w + 63) >> 7);
    px[at] = s2u(q0 - a);
    px[at - step] = s2u(p0 + a);
    let a = clamp_s8((18 * w + 63) >> 7);
    px[at + step] = s2u(q1 - a);
    px[at - 2 * step] = s2u(p1 + a);
    let a = clamp_s8((9 * w + 63) >> 7);
    px[at + 2 * step] = s2u(q2 - a);
    px[at - 3 * step] = s2u(p2 + a);
}

/// One edge of a macroblock: `step` is the distance across the edge, `along` the distance between
/// neighbouring segments and `length` how many segments it has.
#[derive(Clone, Copy)]
struct Edge {
    origin: usize,
    step: usize,
    along: usize,
    length: usize,
    macroblock: bool,
}

fn filter_edge(plane: &mut Plane, edge: Edge, f: MbFilter, simple: bool) {
    let limit = i32::from(f.limit) + if edge.macroblock { 4 } else { 0 };
    for i in 0..edge.length {
        let at = edge.origin + i * edge.along;
        if simple {
            if edge_ok(&plane.data, at, edge.step, limit) {
                common_adjust(true, &mut plane.data, at, edge.step);
            }
        } else if edge.macroblock {
            macroblock_segment(&mut plane.data, at, edge.step, f, limit);
        } else {
            subblock_segment(&mut plane.data, at, edge.step, f);
        }
    }
}

/// Run the loop filter over every macroblock of the frame.
pub(super) fn apply(
    planes: &mut [Plane; 3],
    mb_w: usize,
    mb_h: usize,
    info: &[MbFilter],
    simple: bool,
) {
    for mb_y in 0..mb_h {
        for mb_x in 0..mb_w {
            let f = info[mb_y * mb_w + mb_x];
            if f.limit == 0 {
                continue;
            }
            let plane_count = if simple { 1 } else { 3 };
            for (index, plane) in planes.iter_mut().enumerate().take(plane_count) {
                let size = if index == 0 { 16 } else { 8 };
                let stride = plane.stride;
                let origin = mb_y * size * stride + mb_x * size;
                let vertical = |origin, macroblock| Edge {
                    origin,
                    step: 1,
                    along: stride,
                    length: size,
                    macroblock,
                };
                let horizontal = |origin, macroblock| Edge {
                    origin,
                    step: stride,
                    along: 1,
                    length: size,
                    macroblock,
                };
                if mb_x > 0 {
                    filter_edge(plane, vertical(origin, true), f, simple);
                }
                if f.inner {
                    for offset in (4..size).step_by(4) {
                        filter_edge(plane, vertical(origin + offset, false), f, simple);
                    }
                }
                if mb_y > 0 {
                    filter_edge(plane, horizontal(origin, true), f, simple);
                }
                if f.inner {
                    for offset in (4..size).step_by(4) {
                        let at = origin + offset * stride;
                        filter_edge(plane, horizontal(at, false), f, simple);
                    }
                }
            }
        }
    }
}
