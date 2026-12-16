// Analytic anti-aliased 2D ribbon / cubic Bezier / hair strand HDR shader.
// Consumes `RibbonVertex` emitted by Layer 0 C++20 tessellator.

struct Globals2D {
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals2D;

struct VertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) u_edge_half_feather: vec4<f32>, // (u, edge_dist, half_px, feather)
    @location(2) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) edge_dist: f32,
    @location(1) half_px: f32,
    @location(2) feather: f32,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    let ndc_x = v.pos.x * globals.inv_resolution.x * 2.0 - 1.0;
    let ndc_y = 1.0 - v.pos.y * globals.inv_resolution.y * 2.0;
    var out: VertexOut;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.edge_dist = v.u_edge_half_feather.y;
    out.half_px = v.u_edge_half_feather.z;
    out.feather = v.u_edge_half_feather.w;
    out.color = v.color;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // Convert normalized edge coordinate back to pixel distance outside the core stroke half-width.
    let dist_px = abs(in.edge_dist) * in.half_px;
    let outside = dist_px - in.half_px;
    let aa = max(in.feather, 0.75);
    let coverage = 1.0 - smoothstep(0.0, aa, outside);
    if (coverage <= 0.001) {
        discard;
    }
    // Premultiply alpha for clean linear HDR alpha/additive blending.
    let alpha = in.color.a * coverage;
    return vec4<f32>(in.color.rgb * alpha, alpha);
}
