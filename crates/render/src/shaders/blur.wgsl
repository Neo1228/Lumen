
struct BlurOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_blur(@builtin(vertex_index) vi: u32) -> BlurOut {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = positions[vi];
    var out: BlurOut;
    out.clip = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>((p.x + 1.0) * 0.5, (1.0 - p.y) * 0.5);
    return out;
}

@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_sampler: sampler;

@fragment
fn fs_blur(in: BlurOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(src_tex));
    let texel = 1.0 / dims;
    let uv = clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let r = 5.0;
    let axis = vec2<f32>(r, 0.0) * texel;
    let axis_y = vec2<f32>(0.0, r) * texel;
    let diag = vec2<f32>(r * 0.7071, r * 0.7071) * texel;
    let diag2 = vec2<f32>(r * 0.7071, -r * 0.7071) * texel;
    var color = textureSampleLevel(src_tex, src_sampler, uv, 0.0).rgb * 0.25;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv + axis, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.125;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv - axis, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.125;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv + axis_y, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.125;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv - axis_y, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.125;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv + diag, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.0625;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv - diag, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.0625;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv + diag2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.0625;
    color += textureSampleLevel(src_tex, src_sampler, clamp(uv - diag2, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb * 0.0625;
    return vec4<f32>(color, 1.0);
}
