use crate::hash::{fnv_mix, fnv_start};
use lumen_ui::{Color, RectPrimitive, RoundedClip, Scene};
use wgpu::{BufferDescriptor, BufferUsages, Device, Queue};

/// Floats per instanced rect: rect, fill, border colour, params
/// (`[unused, border_width, glass, blit]`), clip rect, per-corner radii,
/// rounded-clip rect `[x0, y0, x1, y1]` and rounded-clip radii (all zero
/// radii = axis-aligned clip only).
pub(crate) const INSTANCE_FLOATS: usize = 32;

/// Floats per icon vertex: position, uv, rounded-clip rect, rounded-clip radii.
pub(crate) const ICON_VERTEX_FLOATS: usize = 12;

pub(crate) use lumen_ui::resolve_corner_radii;

/// Rounded-clip shader parameters `(rect [x0, y0, x1, y1], radii)`; all-zero
/// radii (the fast path) when there is no rounded clip, it is degenerate, or
/// every corner resolves to 0.
pub(crate) fn round_clip_params(clip: Option<RoundedClip>) -> ([f32; 4], [f32; 4]) {
    const NONE: ([f32; 4], [f32; 4]) = ([0.0; 4], [0.0; 4]);
    let Some(clip) = clip else {
        return NONE;
    };
    let r = clip.rect;
    if !r.is_finite() || r.w <= 0.0 || r.h <= 0.0 {
        return NONE;
    }
    let radii = clip.resolved_radii();
    if radii.iter().all(|v| *v <= 0.0) {
        return NONE;
    }
    ([r.x, r.y, r.right(), r.bottom()], radii)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one primitive per call, a parameter struct would have a single user"
)]
pub(crate) fn push_instance(
    out: &mut Vec<f32>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: Color,
    border: Color,
    radii: [f32; 4],
    border_width: f32,
    glass: bool,
    blit: bool,
    clip: [f32; 4],
    round_clip: ([f32; 4], [f32; 4]),
) {
    let fill = color_to_f32(fill);
    let border = color_to_f32(border);
    out.extend_from_slice(&[
        x,
        y,
        w,
        h,
        fill[0],
        fill[1],
        fill[2],
        fill[3],
        border[0],
        border[1],
        border[2],
        border[3],
        0.0,
        border_width,
        if glass { 1.0 } else { 0.0 },
        if blit { 1.0 } else { 0.0 },
        clip[0],
        clip[1],
        clip[2],
        clip[3],
        radii[0],
        radii[1],
        radii[2],
        radii[3],
        round_clip.0[0],
        round_clip.0[1],
        round_clip.0[2],
        round_clip.0[3],
        round_clip.1[0],
        round_clip.1[1],
        round_clip.1[2],
        round_clip.1[3],
    ]);
}

pub(crate) fn push_rect(out: &mut Vec<f32>, rect: &RectPrimitive, glass: bool) {
    let r = rect.rect;
    if !r.is_finite() || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let clip = match rect.clip {
        Some(c) => {
            if !c.is_finite() {
                return;
            }
            if c.w <= 0.0
                || c.h <= 0.0
                || r.x >= c.x + c.w
                || r.x + r.w <= c.x
                || r.y >= c.y + c.h
                || r.y + r.h <= c.y
            {
                return;
            }
            [c.x, c.y, c.x + c.w, c.y + c.h]
        }
        None => [-1.0e6, -1.0e6, 1.0e6, 1.0e6],
    };
    push_instance(
        out,
        rect.rect.x,
        rect.rect.y,
        rect.rect.w,
        rect.rect.h,
        rect.fill,
        rect.border_color,
        resolve_corner_radii(rect.corner_radii(), rect.rect.w, rect.rect.h),
        rect.border_width.max(0.0),
        glass,
        false,
        clip,
        round_clip_params(rect.clip_round),
    );
}

pub(crate) fn upload_instances(
    device: &Device,
    queue: &Queue,
    buffer: &mut wgpu::Buffer,
    capacity: &mut u64,
    floats: &[f32],
    label: &str,
) {
    if floats.is_empty() {
        return;
    }
    let required = size_of_val(floats) as u64;
    if required > *capacity {
        let size = required.next_power_of_two().max(64 * 1024);
        *buffer = device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        *capacity = size;
    }
    queue.write_buffer(buffer, 0, bytemuck::cast_slice(floats));
}

pub(crate) fn backdrop_hash(scene: &Scene, width: u32, height: u32) -> u64 {
    let mut hash = fnv_start();
    hash = fnv_mix(hash, u64::from(width));
    hash = fnv_mix(hash, u64::from(height));
    for rect in &scene.rects {
        if !rect.backdrop {
            continue;
        }
        hash = fnv_mix(hash, u64::from(rect.rect.x.to_bits()));
        hash = fnv_mix(hash, u64::from(rect.rect.y.to_bits()));
        hash = fnv_mix(hash, u64::from(rect.rect.w.to_bits()));
        hash = fnv_mix(hash, u64::from(rect.rect.h.to_bits()));
        for radius in rect.corner_radii() {
            hash = fnv_mix(hash, u64::from(radius.to_bits()));
        }
        hash = fnv_mix(hash, u64::from(rect.border_width.to_bits()));
        for channel in rect.fill.to_f32() {
            hash = fnv_mix(hash, u64::from(channel.to_bits()));
        }
        for channel in rect.border_color.to_f32() {
            hash = fnv_mix(hash, u64::from(channel.to_bits()));
        }
        if let Some(round) = rect.clip_round {
            for value in [round.rect.x, round.rect.y, round.rect.w, round.rect.h]
                .into_iter()
                .chain(round.radii)
            {
                hash = fnv_mix(hash, u64::from(value.to_bits()));
            }
        }
        if let Some(clip) = rect.clip {
            hash = fnv_mix(hash, u64::from(clip.x.to_bits()));
            hash = fnv_mix(hash, u64::from(clip.y.to_bits()));
            hash = fnv_mix(hash, u64::from(clip.w.to_bits()));
            hash = fnv_mix(hash, u64::from(clip.h.to_bits()));
        }
    }
    hash
}

fn color_to_f32(color: Color) -> [f32; 4] {
    color.to_f32()
}
