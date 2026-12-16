// Analytic anti-aliased 2D SDF primitives:
//   - Instanced RoundedRect2D with independent per-corner radii [tl, tr, br, bl] + border stroke
//   - Instanced RadialGlow2D for glowing moons, stars, halos, and ambient pools

struct Globals2D {
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
};

struct RoundedRectInstance {
    rect: vec4<f32>,          // x, y, width, height
    radii: vec4<f32>,         // tl, tr, br, bl
    fill: vec4<f32>,          // linear HDR rgba
    stroke: vec4<f32>,        // linear HDR rgba
    params: vec4<f32>,        // stroke_width, feather_px, blend, pad
};

struct RadialGlowInstance {
    geom: vec4<f32>,          // cx, cy, inner_radius, outer_radius
    params: vec4<f32>,        // falloff_power, blend, pad0, pad1
    color: vec4<f32>,         // linear HDR rgba
};

@group(0) @binding(0) var<uniform> globals: Globals2D;
@group(1) @binding(0) var<storage, read> rects: array<RoundedRectInstance>;
@group(1) @binding(1) var<storage, read> glows: array<RadialGlowInstance>;

fn quad_uv(vid: u32) -> vec2<f32> {
    // 2 triangles covering [0, 1]^2
    var pts = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0)
    );
    return pts[vid];
}

struct RectOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
    @location(1) @interpolate(flat) idx: u32,
};

@vertex
fn vs_rect(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> RectOut {
    let r = rects[iid];
    let uv = quad_uv(vid);
    let pad = max(r.params.y, 1.0) + r.params.x + 2.0;
    let pos_px = vec2<f32>(
        r.rect.x - pad + uv.x * (r.rect.z + pad * 2.0),
        r.rect.y - pad + uv.y * (r.rect.w + pad * 2.0)
    );
    let center = r.rect.xy + r.rect.zw * 0.5;
    let ndc = vec2<f32>(
        pos_px.x * globals.inv_resolution.x * 2.0 - 1.0,
        1.0 - pos_px.y * globals.inv_resolution.y * 2.0
    );
    var out: RectOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = pos_px - center;
    out.idx = iid;
    return out;
}

fn sd_rounded_box(p: vec2<f32>, half_size: vec2<f32>, radii: vec4<f32>) -> f32 {
    // radii = (tl, tr, br, bl); p.y < 0 is top in screen coords
    let r_right = select(radii.z, radii.y, p.y < 0.0);
    let r_left  = select(radii.w, radii.x, p.y < 0.0);
    let rad = min(select(r_left, r_right, p.x > 0.0), min(half_size.x, half_size.y));
    let q = abs(p) - half_size + vec2<f32>(rad);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - rad;
}

@fragment
fn fs_rect(in: RectOut) -> @location(0) vec4<f32> {
    let r = rects[in.idx];
    let half_size = r.rect.zw * 0.5;
    let d = sd_rounded_box(in.local_px, half_size, r.radii);
    let aa = max(r.params.y, 0.75);

    let fill_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d);
    var col = vec4<f32>(r.fill.rgb * (r.fill.a * fill_cov), r.fill.a * fill_cov);

    let sw = r.params.x;
    if (sw > 0.001) {
        let border_dist = abs(d + sw * 0.5) - sw * 0.5;
        let stroke_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, border_dist);
        let sa = r.stroke.a * stroke_cov;
        let sc = vec4<f32>(r.stroke.rgb * sa, sa);
        // Porter-Duff source-over border on top of fill
        col = sc + col * (1.0 - sc.a);
    }

    if (col.a <= 0.001) {
        discard;
    }
    return col;
}

struct GlowOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) offset_px: vec2<f32>,
    @location(1) @interpolate(flat) idx: u32,
};

@vertex
fn vs_glow(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> GlowOut {
    let g = glows[iid];
    let uv = quad_uv(vid);
    let radius = max(g.geom.w, g.geom.z + 1.0);
    let offset = (uv * 2.0 - vec2<f32>(1.0)) * radius;
    let pos_px = g.geom.xy + offset;
    let ndc = vec2<f32>(
        pos_px.x * globals.inv_resolution.x * 2.0 - 1.0,
        1.0 - pos_px.y * globals.inv_resolution.y * 2.0
    );
    var out: GlowOut;
    out.clip_pos = vec4<f32>(ndc, 0.0, 1.0);
    out.offset_px = offset;
    out.idx = iid;
    return out;
}

@fragment
fn fs_glow(in: GlowOut) -> @location(0) vec4<f32> {
    let g = glows[in.idx];
    let dist = length(in.offset_px);
    let inner = g.geom.z;
    let outer = max(g.geom.w, inner + 1.0);
    if (dist >= outer) {
        discard;
    }
    let t = clamp((dist - inner) / (outer - inner), 0.0, 1.0);
    let falloff = pow(1.0 - t, max(g.params.x, 0.1));
    let alpha = g.color.a * falloff;
    return vec4<f32>(g.color.rgb * alpha, alpha);
}
