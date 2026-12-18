// Translucent Frosted & Refracted Glass UI Panel / Rotated Diamond Prism (`BackdropGlassRect2D`)
// Samples the live linear-HDR scene backdrop behind it with 9-tap frosted blur + RGB chromatic edge refraction!

struct GlassPanelUniform {
    center_size: vec4<f32>, // cx, cy, width, height (pixels)
    params: vec4<f32>,      // corner_radius, rotation_rad, blur_radius_px, refraction_px
    tint: vec4<f32>,        // linear HDR RGBA tint
    border: vec4<f32>,      // linear HDR RGB border color, w = border_width_px
    resolution: vec4<f32>,  // w, h, inv_w, inv_h
}

@group(0) @binding(0) var<uniform> gp: GlassPanelUniform;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var src_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(pos[vid], 0.0, 1.0);
    out.uv = vec2<f32>(pos[vid].x * 0.5 + 0.5, 0.5 - pos[vid].y * 0.5);
    return out;
}

fn sample_clamped(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(src_tex, src_sampler, clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
}

fn sd_round_box_uniform(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rr = min(r, min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rr);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - rr;
}

@fragment
fn fs_glass_panel(in: VsOut) -> @location(0) vec4<f32> {
    let res = gp.resolution.xy;
    let inv_res = gp.resolution.zw;
    let px = in.uv * res;
    let delta = px - gp.center_size.xy;
    let ang = -gp.params.y;
    let ca = cos(ang);
    let sa = sin(ang);
    let local = vec2<f32>(delta.x * ca - delta.y * sa, delta.x * sa + delta.y * ca);
    let half_sz = gp.center_size.zw * 0.5;
    let d = sd_round_box_uniform(local, half_sz, gp.params.x);

    let aa = 1.0 - smoothstep(-0.75, 0.75, d);
    if (aa <= 0.002) {
        discard;
    }

    // Edge-weighted optical refraction offset + RGB glass prism dispersion
    let edge_prox = clamp(1.0 - abs(d) / max(min(half_sz.x, half_sz.y) * 0.45, 8.0), 0.0, 1.0);
    let refr_dir = normalize(delta + vec2<f32>(1e-4, 1e-4));
    let refr = refr_dir * gp.params.w * (0.35 + 0.65 * edge_prox) * inv_res;
    let blur = gp.params.z * inv_res;

    var blurred = vec3<f32>(0.0);
    let offsets = array<vec2<f32>, 9>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(-1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, -1.0),
        vec2<f32>(0.7, 0.7),
        vec2<f32>(-0.7, 0.7),
        vec2<f32>(0.7, -0.7),
        vec2<f32>(-0.7, -0.7),
    );
    for (var i = 0; i < 9; i++) {
        let base_uv = in.uv + refr + offsets[i] * blur;
        let r_ch = sample_clamped(base_uv + refr * 0.28).r;
        let g_ch = sample_clamped(base_uv).g;
        let b_ch = sample_clamped(base_uv - refr * 0.28).b;
        blurred += vec3<f32>(r_ch, g_ch, b_ch);
    }
    blurred *= (1.0 / 9.0);

    // Glass tint + diagonal prism sheen highlight
    var col = mix(blurred, blurred * 0.48 + gp.tint.rgb, clamp(gp.tint.a, 0.0, 1.0));
    let sheen = smoothstep(0.45, -0.55, (local.x + local.y) / max(half_sz.x + half_sz.y, 1.0)) * 0.16;
    col += vec3<f32>(sheen);

    // Crisp rim border
    let bw = gp.border.w;
    if (bw > 0.1) {
        let border_mask = (1.0 - smoothstep(-0.75, 0.75, d)) * smoothstep(-bw - 0.75, -bw + 0.75, d);
        col = mix(col, gp.border.rgb, clamp(border_mask, 0.0, 1.0));
    }

    return vec4<f32>(col * aa, aa);
}
