// Infinite-Resolution Analytic GPU SDF 2D Geometric Shape Renderer (`Shape2D`)
// Supports 9 precision primitives (RoundedRect, Circle/Ellipse, Dashed Ring, Sweeping Arc,
// Regular N-gon, N-point Swiss Star, Cross, Capsule, Chevron) with rotation, skew,
// 2-stop Linear/Radial HDR gradients, independent crisp stroke, clip_rect, and 5 blend modes.

const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;

struct Globals2D {
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
}

struct Shape2D {
    center_size: vec4<f32>,  // cx, cy, half_w, half_h
    xform: vec4<f32>,        // rotation_rad, skew_x, corner_radius_px, stroke_width_px
    params: vec4<f32>,       // param0, param1, param2, gradient_angle_rad
    fill_start: vec4<f32>,   // linear HDR RGBA
    fill_end: vec4<f32>,     // linear HDR RGBA
    stroke_color: vec4<f32>, // linear HDR RGBA
    clip_rect: vec4<f32>,    // x, y, w, h (w <= 0 = unclipped)
    flags: vec4<u32>,        // shape_kind, blend_mode, gradient_mode, reserved
}

@group(0) @binding(0) var<uniform> g: Globals2D;
@group(1) @binding(0) var<storage, read> shapes: array<Shape2D>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local_px: vec2<f32>,
    @location(1) screen_px: vec2<f32>,
    @location(2) @interpolate(flat) inst_id: u32,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> VsOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
    );
    let c = corners[vid];
    let s = shapes[iid];

    let half_sz = max(s.center_size.zw, vec2<f32>(0.5));
    let stroke_w = max(s.xform.w, 0.0);
    let pad = stroke_w * 0.5 + 3.0;
    let local = c * (half_sz + vec2<f32>(pad));

    // Apply local skew then 2D rotation into screen space
    let skewed = vec2<f32>(local.x + s.xform.y * local.y, local.y);
    let ca = cos(s.xform.x);
    let sa = sin(s.xform.x);
    let rot = vec2<f32>(
        skewed.x * ca - skewed.y * sa,
        skewed.x * sa + skewed.y * ca,
    );
    let px = s.center_size.xy + rot;

    let ndc = vec2<f32>(
        px.x * g.inv_resolution.x * 2.0 - 1.0,
        1.0 - px.y * g.inv_resolution.y * 2.0,
    );

    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.local_px = local;
    out.screen_px = px;
    out.inst_id = iid;
    return out;
}

fn sd_box(p: vec2<f32>, b: vec2<f32>) -> f32 {
    let q = abs(p) - b;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
}

fn eval_shape_sdf(p: vec2<f32>, b: vec2<f32>, corner_r: f32, params: vec4<f32>, kind: u32) -> f32 {
    let min_b = min(b.x, b.y);

    // 0: RoundedRect
    if (kind == 0u) {
        let r = clamp(corner_r, 0.0, min_b);
        return sd_box(p, max(b - vec2<f32>(r), vec2<f32>(0.0))) - r;
    }

    // 1: Circle / Ellipse
    if (kind == 1u) {
        if (abs(b.x - b.y) < 0.05) {
            return length(p) - b.x;
        }
        let q = p / b;
        let k0 = length(q);
        let k1 = length(p / (b * b));
        return select(-min_b, k0 * (k0 - 1.0) / max(k1, 1e-5), k0 > 1e-5);
    }

    // 2: Annular Ring (optional dashed segments when param1 > 0.5)
    if (kind == 2u) {
        let thick = clamp(params.x, 0.5, min_b * 2.0);
        let mid_r = max(min_b - thick * 0.5, 0.5);
        let d_rad = abs(length(p) - mid_r) - thick * 0.5;
        let dash_count = params.y;
        if (dash_count <= 0.5) {
            return d_rad;
        }
        let n = max(1.0, round(dash_count));
        let sector = TAU / n;
        let duty = clamp(params.z, 0.05, 0.98);
        let ang = atan2(p.y, p.x);
        let folded = abs(ang - sector * round(ang / sector));
        let half_dash = 0.5 * sector * duty;
        let d_ang = (folded - half_dash) * max(length(p), 1.0);
        let rr = clamp(corner_r, 0.0, thick * 0.45);
        let dv = vec2<f32>(d_rad + rr, d_ang + rr);
        return length(max(dv, vec2<f32>(0.0))) + min(max(dv.x, dv.y), 0.0) - rr;
    }

    // 3: Sweeping Radial Arc Gauge (exact analytic rounded-cap arc)
    if (kind == 3u) {
        let thick = clamp(params.x, 0.5, min_b * 2.0);
        let mid_r = max(min_b - thick * 0.5, 0.5);
        let sweep = clamp(params.z, -TAU, TAU);
        if (abs(sweep) < 1e-4) {
            return 1e5;
        }
        if (abs(sweep) >= TAU - 1e-3) {
            return abs(length(p) - mid_r) - thick * 0.5;
        }
        let mid_ang = params.y + sweep * 0.5;
        let half_sweep = abs(sweep) * 0.5;
        let cm = cos(mid_ang);
        let sm = sin(mid_ang);
        let q = vec2<f32>(p.x * cm + p.y * sm, abs(-p.x * sm + p.y * cm));
        let cap_dir = vec2<f32>(cos(half_sweep), sin(half_sweep));
        let in_sector = (q.x * cap_dir.y) >= (q.y * cap_dir.x);
        let d_center = select(length(q - cap_dir * mid_r), abs(length(q) - mid_r), in_sector);
        return d_center - thick * 0.5;
    }

    // 4: Regular N-sided Polygon (top vertex pointing up -Y)
    if (kind == 4u) {
        let n = clamp(round(params.x), 3.0, 16.0);
        let rr = clamp(corner_r, 0.0, min_b * 0.45);
        let r_out = max(min_b - rr, 1.0);
        let an = PI / n;
        let sector = 2.0 * an;
        let a = atan2(p.x, -p.y);
        let bn = abs(a - sector * round(a / sector));
        let q = length(p) * vec2<f32>(cos(bn), sin(bn));
        let edge_x = r_out * cos(an);
        let edge_y = r_out * sin(an);
        let closest = vec2<f32>(edge_x, clamp(q.y, 0.0, edge_y));
        let dist = length(q - closest);
        return select(-dist, dist, q.x > edge_x) - rr;
    }

    // 5: N-point Geometric Star (including 4-point Swiss sparkle `✦`)
    if (kind == 5u) {
        let n = clamp(round(params.x), 3.0, 16.0);
        let inner_ratio = clamp(params.y, 0.08, 0.95);
        let rr = clamp(corner_r, 0.0, min_b * 0.25);
        let r_out = max(min_b - rr, 1.0);
        let r_in = r_out * inner_ratio;
        let an = PI / n;
        let sector = 2.0 * an;
        let a = atan2(p.x, -p.y);
        let bn = abs(a - sector * round(a / sector));
        let q = length(p) * vec2<f32>(cos(bn), sin(bn));
        let v0 = vec2<f32>(r_out, 0.0);
        let v1 = vec2<f32>(r_in * cos(an), r_in * sin(an));
        let e = v1 - v0;
        let w = q - v0;
        let t = clamp(dot(w, e) / max(dot(e, e), 1e-6), 0.0, 1.0);
        let dist = length(w - e * t);
        let inside = (e.x * w.y - e.y * w.x) > 0.0;
        return select(dist, -dist, inside) - rr;
    }

    // 6: Swiss `+` / `×` Cross
    if (kind == 6u) {
        let ratio = clamp(params.x, 0.04, 0.85);
        let rr = clamp(corner_r, 0.0, min_b * ratio * 0.45);
        let bh = max(vec2<f32>(b.x - rr, b.y * ratio - rr), vec2<f32>(0.25));
        let bv = max(vec2<f32>(b.x * ratio - rr, b.y - rr), vec2<f32>(0.25));
        return min(sd_box(p, bh), sd_box(p, bv)) - rr;
    }

    // 7: Capsule / Stadium Pill
    if (kind == 7u) {
        if (b.x >= b.y) {
            let pa = vec2<f32>(max(abs(p.x) - (b.x - b.y), 0.0), p.y);
            return length(pa) - b.y;
        } else {
            let pa = vec2<f32>(p.x, max(abs(p.y) - (b.y - b.x), 0.0));
            return length(pa) - b.x;
        }
    }

    // 8: Industrial Directional Chevron (`>` pointing right in local space)
    let ratio = clamp(params.x, 0.08, 0.60);
    let ht = max(min_b * ratio * 0.5, 0.75);
    let q = vec2<f32>(p.x, abs(p.y));
    let a_pt = vec2<f32>(-b.x * 0.72, b.y * 0.82);
    let b_pt = vec2<f32>(b.x * 0.72, 0.0);
    let pa = q - a_pt;
    let ba = b_pt - a_pt;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * h) - ht;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Hoist derivatives to uniform control flow for Naga / DX12 compliance
    let px_dx = dpdx(in.local_px);
    let px_dy = dpdy(in.local_px);
    let aa = max(0.75, 0.65 * max(length(px_dx), length(px_dy)));

    let s = shapes[in.inst_id];
    if (s.clip_rect.z > 0.0) {
        if (in.screen_px.x < s.clip_rect.x
            || in.screen_px.y < s.clip_rect.y
            || in.screen_px.x > s.clip_rect.x + s.clip_rect.z
            || in.screen_px.y > s.clip_rect.y + s.clip_rect.w)
        {
            discard;
        }
    }

    let half_sz = max(s.center_size.zw, vec2<f32>(0.5));
    let d = eval_shape_sdf(in.local_px, half_sz, s.xform.z, s.params, s.flags.x);

    // Evaluate Solid / Linear / Radial HDR fill gradient
    var fill_col = s.fill_start;
    if (s.flags.z == 1u) {
        let ca = cos(s.params.w);
        let sa = sin(s.params.w);
        let uv = in.local_px / half_sz;
        let t = clamp(0.5 + 0.5 * (uv.x * ca + uv.y * sa), 0.0, 1.0);
        fill_col = mix(s.fill_start, s.fill_end, t);
    } else if (s.flags.z == 2u) {
        let uv = in.local_px / half_sz;
        let t = clamp(length(uv), 0.0, 1.0);
        fill_col = mix(s.fill_start, s.fill_end, t);
    }

    let fill_cov = 1.0 - smoothstep(-aa, aa, d);
    let fa = fill_cov * fill_col.a;
    var out_rgb = fill_col.rgb * fa;
    var out_a = fa;

    // Independent crisp border stroke centered on SDF contour `d = 0`
    let sw = s.xform.w;
    if (sw > 0.01 && s.stroke_color.a > 0.001) {
        let stroke_d = abs(d) - sw * 0.5;
        let stroke_cov = 1.0 - smoothstep(-aa, aa, stroke_d);
        let sa_v = stroke_cov * s.stroke_color.a;
        out_rgb = s.stroke_color.rgb * sa_v + out_rgb * (1.0 - sa_v);
        out_a = sa_v + out_a * (1.0 - sa_v);
    }

    if (out_a <= 0.001) {
        discard;
    }
    return vec4<f32>(out_rgb, out_a);
}
