// Window-shape mask: multiplies the target (colour and alpha, i.e.
// premultiplied storage) by the coverage of a rounded rectangle covering the
// whole target. Globals: size.xy = target size, _pad.x = corner radius (px).
struct Globals {
    size: vec2<f32>,
    radius: vec2<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;

@vertex
fn vs_mask(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_mask(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let half_size = globals.size * 0.5;
    let q = abs(frag.xy - half_size) - half_size + vec2<f32>(globals.radius.x, globals.radius.x);
    let d = min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0, 0.0))) - globals.radius.x;
    let coverage = clamp(0.5 - d, 0.0, 1.0);
    return vec4<f32>(0.0, 0.0, 0.0, coverage);
}
