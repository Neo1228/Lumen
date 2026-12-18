struct Globals {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var icon_tex: texture_2d<f32>;
@group(1) @binding(1) var icon_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) screen: vec2<f32>,
    @location(2) @interpolate(flat) round_rect: vec4<f32>,
    @location(3) @interpolate(flat) round_radii: vec4<f32>,
};

@vertex
fn vs_main(
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) round_rect: vec4<f32>,
    @location(3) round_radii: vec4<f32>,
) -> VsOut {
    let ndc = vec2<f32>(
        (pos.x / globals.size.x) * 2.0 - 1.0,
        1.0 - (pos.y / globals.size.y) * 2.0,
    );
    var out: VsOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = uv;
    out.screen = pos;
    out.round_rect = round_rect;
    out.round_radii = round_radii;
    return out;
}

// Pick the corner radius for the quadrant of `p` (centre-relative, y down);
// radii are `[top-left, top-right, bottom-right, bottom-left]`.
fn corner_radius(p: vec2<f32>, radii: vec4<f32>) -> f32 {
    if (p.x < 0.0) {
        return select(radii.w, radii.x, p.y < 0.0);
    }
    return select(radii.z, radii.y, p.y < 0.0);
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r, r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let colour = textureSample(icon_tex, icon_sampler, in.uv);
    // Rounded clip (`clip_rounded`): premultiplied colour scaled by the SDF
    // coverage of the clipping outline. All-zero radii skip it.
    if (in.round_radii.x + in.round_radii.y + in.round_radii.z + in.round_radii.w > 0.0) {
        let centre = (in.round_rect.xy + in.round_rect.zw) * 0.5;
        let half_extent = (in.round_rect.zw - in.round_rect.xy) * 0.5;
        let q = in.screen - centre;
        let d = sd_rounded_box(q, half_extent, corner_radius(q, in.round_radii));
        return colour * clamp(0.5 - d, 0.0, 1.0);
    }
    return colour;
}
