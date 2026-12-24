
struct Globals {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var backdrop_sampler: sampler;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) border_color: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) screen: vec2<f32>,
    @location(6) clip_rect: vec4<f32>,
    @location(7) @interpolate(flat) radii: vec4<f32>,
    @location(8) @interpolate(flat) round_rect: vec4<f32>,
    @location(9) @interpolate(flat) round_radii: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    @location(2) border_color: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) clip_rect: vec4<f32>,
    @location(5) radii: vec4<f32>,
    @location(6) round_rect: vec4<f32>,
    @location(7) round_radii: vec4<f32>,
) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let px = rect.xy + c * rect.zw;
    let ndc = vec2<f32>(
        (px.x / globals.size.x) * 2.0 - 1.0,
        1.0 - (px.y / globals.size.y) * 2.0,
    );
    var out: VsOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.local = c * rect.zw;
    out.size = rect.zw;
    out.color = color;
    out.border_color = border_color;
    out.params = params;
    out.screen = px;
    out.clip_rect = clip_rect;
    out.radii = radii;
    out.round_rect = round_rect;
    out.round_radii = round_radii;
    return out;
}

// Pick the corner radius for the quadrant of `p` (centre-relative, y down).
// `radii` is ordered top-left, top-right, bottom-right, bottom-left and is
// already clamped to the rect on the CPU.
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
    if (
        in.screen.x < in.clip_rect.x ||
        in.screen.y < in.clip_rect.y ||
        in.screen.x > in.clip_rect.z ||
        in.screen.y > in.clip_rect.w
    ) {
        discard;
    }
    // Rounded clip (`clip_rounded`): anti-aliased SDF coverage of the
    // clipping element's rounded outline. All-zero radii skip it entirely.
    var clip_cov = 1.0;
    if (in.round_radii.x + in.round_radii.y + in.round_radii.z + in.round_radii.w > 0.0) {
        let centre = (in.round_rect.xy + in.round_rect.zw) * 0.5;
        let half_extent = (in.round_rect.zw - in.round_rect.xy) * 0.5;
        let q = in.screen - centre;
        let dc = sd_rounded_box(q, half_extent, corner_radius(q, in.round_radii));
        clip_cov = clamp(0.5 - dc, 0.0, 1.0);
        if (clip_cov <= 0.0) {
            discard;
        }
    }
    let screen_uv = clamp(in.screen / globals.size, vec2<f32>(0.0), vec2<f32>(1.0));
    if (in.params.w > 0.5) {
        let bg = textureSampleLevel(backdrop_tex, backdrop_sampler, screen_uv, 0.0);
        return vec4<f32>(bg.rgb, 1.0);
    }

    let half = in.size * 0.5;
    let p = in.local - half;
    let rad = corner_radius(p, in.radii);
    let d = sd_rounded_box(p, half, rad);
    let aa = 1.0;
    let outer = clamp(0.5 - d / aa, 0.0, 1.0);
    let bw = in.params.y;
    let inner = clamp(0.5 - (d + bw) / aa, 0.0, 1.0);
    var t = 1.0;
    if (bw > 0.0) {
        t = inner / max(outer, 0.0001);
    }

    if (in.params.z > 0.5) {
        let bg = textureSampleLevel(backdrop_tex, backdrop_sampler, screen_uv, 0.0).rgb;
        let tinted = mix(bg, in.color.rgb, in.color.a);
        let sheen = (1.0 - clamp(in.local.y / max(in.size.y, 1.0), 0.0, 1.0)) * 0.035;
        let glass = tinted + vec3<f32>(sheen, sheen, sheen);
        let border_cov = 1.0 - t;
        let rgb = mix(glass, in.border_color.rgb, border_cov * in.border_color.a);
        return vec4<f32>(rgb, outer * clip_cov);
    }

    // Mix premultiplied: a transparent fill must not pull the border colour towards black in the
    // partly covered pixels of a rounded corner.
    let border_part = in.border_color.a * (1.0 - t);
    let fill_part = in.color.a * t;
    let mixed = border_part + fill_part;
    let rgb = (in.border_color.rgb * border_part + in.color.rgb * fill_part) / max(mixed, 0.00001);
    let alpha = mixed * outer * clip_cov;
    return vec4<f32>(rgb, alpha);
}
