// DaVinci Resolve / Premiere Pro Class GPU NLE Composite & Color Shader:
//   1. YCbCr Chroma Key + Key-Color Spill Suppression + Edge Shrink
//   2. Analytic Aspect-Correct Vector Mask (Rounded Rect / Ellipse + Rotation + Feather + Invert)
//   3. 256-Point Master Luma + Independent R/G/B Curve Lookup Table
//   4. Secondary HSL Qualifier (Circular Hue Window + Saturation/Luma Gating + Softness + Invert)
//
// Operates inside the linear-light RGBA16F HDR Render Graph with zero extra PCIe readbacks.

struct NleCompositeUniform {
    // [key_r, key_g, key_b, chroma_enabled]
    chroma_key: vec4<f32>,
    // [similarity, smoothness, spill_suppress, edge_shrink]
    chroma_params: vec4<f32>,
    // [cx, cy, half_w, half_h] in normalized UV [0..1]
    mask_geom: vec4<f32>,
    // [shape (0=none,1=rect,2=ellipse), corner_radius, rotation_rad, feather]
    mask_params: vec4<f32>,
    // [invert, opacity, curves_enabled, has_source_tex]
    flags: vec4<f32>,
    // [hsl_enabled, hue_center, hue_width, softness]
    hsl_range0: vec4<f32>,
    // [sat_min, sat_max, luma_min, luma_max]
    hsl_range1: vec4<f32>,
    // [hue_shift, sat_scale, luma_offset, hsl_invert]
    hsl_adjust: vec4<f32>,
    // [bg_r, bg_g, bg_b, bg_a]
    bg_color: vec4<f32>,
    // [width, height, curve_base_index_f32, aspect]
    res_curve: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: NleCompositeUniform;
@group(0) @binding(1) var scene_tex: texture_2d<f32>;
@group(0) @binding(2) var source_tex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<storage, read> curve_lut: array<vec4<f32>>;

struct FsIn {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsIn {
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: FsIn;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn linear_to_srgb_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    return select(1.055 * pow(x, 1.0 / 2.4) - 0.055, x * 12.92, x <= 0.0031308);
}

fn srgb_to_linear_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    return select(pow((x + 0.055) / 1.055, 2.4), x / 12.92, x <= 0.04045);
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_ch(c.r),
        linear_to_srgb_ch(c.g),
        linear_to_srgb_ch(c.b),
    );
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        srgb_to_linear_ch(c.r),
        srgb_to_linear_ch(c.g),
        srgb_to_linear_ch(c.b),
    );
}

fn rgb_to_cbcr_bt709(rgb: vec3<f32>) -> vec2<f32> {
    let cb = -0.114572 * rgb.r - 0.385428 * rgb.g + 0.5 * rgb.b;
    let cr =  0.5 * rgb.r - 0.454153 * rgb.g - 0.045847 * rgb.b;
    return vec2<f32>(cb, cr);
}

fn rgb_to_hsl(rgb: vec3<f32>) -> vec3<f32> {
    let cmax = max(rgb.r, max(rgb.g, rgb.b));
    let cmin = min(rgb.r, min(rgb.g, rgb.b));
    let delta = cmax - cmin;
    let l = 0.5 * (cmax + cmin);
    var h = 0.0;
    var s = 0.0;
    if (delta > 1e-5) {
        s = delta / max(1.0 - abs(2.0 * l - 1.0), 1e-5);
        if (cmax == rgb.r) {
            h = (rgb.g - rgb.b) / delta;
            if (h < 0.0) {
                h += 6.0;
            }
        } else if (cmax == rgb.g) {
            h = (rgb.b - rgb.r) / delta + 2.0;
        } else {
            h = (rgb.r - rgb.g) / delta + 4.0;
        }
        h = fract(h / 6.0);
    }
    return vec3<f32>(h, clamp(s, 0.0, 1.0), clamp(l, 0.0, 1.0));
}

fn hue_to_rgb(p: f32, q: f32, t_in: f32) -> f32 {
    let t = fract(t_in);
    if (t < 1.0 / 6.0) {
        return p + (q - p) * 6.0 * t;
    }
    if (t < 0.5) {
        return q;
    }
    if (t < 2.0 / 3.0) {
        return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
    }
    return p;
}

fn hsl_to_rgb(hsl: vec3<f32>) -> vec3<f32> {
    let h = fract(hsl.x);
    let s = clamp(hsl.y, 0.0, 1.0);
    let l = clamp(hsl.z, 0.0, 1.0);
    if (s <= 1e-5) {
        return vec3<f32>(l);
    }
    let q = select(l + s - l * s, l * (1.0 + s), l < 0.5);
    let p = 2.0 * l - q;
    return vec3<f32>(
        hue_to_rgb(p, q, h + 1.0 / 3.0),
        hue_to_rgb(p, q, h),
        hue_to_rgb(p, q, h - 1.0 / 3.0),
    );
}

fn sample_curve(base: u32, channel: u32, x: f32) -> f32 {
    let scaled = clamp(x, 0.0, 1.0) * 255.0;
    let i0 = min(u32(floor(scaled)), 255u);
    let i1 = min(i0 + 1u, 255u);
    let f = scaled - f32(i0);
    let len = arrayLength(&curve_lut);
    let idx0 = min(base + i0, len - 1u);
    let idx1 = min(base + i1, len - 1u);
    let v0 = curve_lut[idx0];
    let v1 = curve_lut[idx1];
    if (channel == 0u) {
        return mix(v0.x, v1.x, f);
    } else if (channel == 1u) {
        return mix(v0.y, v1.y, f);
    } else if (channel == 2u) {
        return mix(v0.z, v1.z, f);
    }
    return mix(v0.w, v1.w, f);
}

fn sd_rounded_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let rc = min(max(r, 0.0), min(b.x, b.y));
    let q = abs(p) - b + vec2<f32>(rc);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - rc;
}

@fragment
fn fs_nle_composite(in: FsIn) -> @location(0) vec4<f32> {
    let bg_texel = textureSample(scene_tex, samp, in.uv);
    let has_source = u.flags.w > 0.5;
    let fg_texel = select(bg_texel, textureSample(source_tex, samp, in.uv), has_source);

    // Separate HDR headroom (> 1.0) so perceptual sRGB keying/curves/HSL preserve HDR bloom highlights
    let fg_lin = max(fg_texel.rgb, vec3<f32>(0.0));
    let peak = max(fg_lin.r, max(fg_lin.g, fg_lin.b));
    let hdr_scale = max(peak, 1.0);
    var srgb = linear_to_srgb(fg_lin / hdr_scale);

    // 1. YCbCr Chroma Key + Key-Color Spill Suppression
    var key_alpha = 1.0;
    if (u.chroma_key.w > 0.5) {
        let key_rgb = clamp(u.chroma_key.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        let px_cc = rgb_to_cbcr_bt709(srgb);
        let key_cc = rgb_to_cbcr_bt709(key_rgb);
        let dist = length(px_cc - key_cc);

        let sim = clamp(u.chroma_params.x + u.chroma_params.w, 0.0, 1.0);
        let smooth_w = max(u.chroma_params.y, 0.002);
        key_alpha = smoothstep(sim, sim + smooth_w, dist);

        let spill_str = clamp(u.chroma_params.z, 0.0, 1.0);
        if (spill_str > 0.001) {
            let spill_zone = clamp(1.0 - dist / max(sim + smooth_w * 2.5, 0.05), 0.0, 1.0);
            let s_amt = spill_zone * spill_str;
            // Suppress excess of the dominant key primary (green / blue / red) without darkening neutrals
            if (key_rgb.g >= key_rgb.r && key_rgb.g >= key_rgb.b) {
                let limit = 0.5 * (srgb.r + srgb.b);
                let excess = max(srgb.g - limit, 0.0);
                srgb.g -= excess * s_amt;
            } else if (key_rgb.b >= key_rgb.r && key_rgb.b >= key_rgb.g) {
                let limit = 0.5 * (srgb.r + srgb.g);
                let excess = max(srgb.b - limit, 0.0);
                srgb.b -= excess * s_amt;
            } else {
                let limit = 0.5 * (srgb.g + srgb.b);
                let excess = max(srgb.r - limit, 0.0);
                srgb.r -= excess * s_amt;
            }
        }
    }

    // 2. 256-Point RGB / Luma Curve LUT
    if (u.flags.z > 0.5) {
        let base = u32(u.res_curve.z + 0.5);
        // Apply master luma curve followed by independent R/G/B channel curves
        let r_m = sample_curve(base, 0u, srgb.r);
        let g_m = sample_curve(base, 0u, srgb.g);
        let b_m = sample_curve(base, 0u, srgb.b);
        srgb = vec3<f32>(
            sample_curve(base, 1u, r_m),
            sample_curve(base, 2u, g_m),
            sample_curve(base, 3u, b_m),
        );
    }

    // 3. Secondary HSL Qualifier
    if (u.hsl_range0.x > 0.5) {
        let hsl = rgb_to_hsl(srgb);
        let soft = max(u.hsl_range0.w, 0.002);
        let dh = abs(fract(hsl.x - u.hsl_range0.y + 0.5) - 0.5);
        let h_m = 1.0 - smoothstep(u.hsl_range0.z, u.hsl_range0.z + soft, dh);
        let s_m = smoothstep(u.hsl_range1.x - soft, u.hsl_range1.x + soft, hsl.y)
                * (1.0 - smoothstep(u.hsl_range1.y - soft, u.hsl_range1.y + soft, hsl.y));
        let l_m = smoothstep(u.hsl_range1.z - soft, u.hsl_range1.z + soft, hsl.z)
                * (1.0 - smoothstep(u.hsl_range1.w - soft, u.hsl_range1.w + soft, hsl.z));
        var qual = clamp(h_m * s_m * l_m, 0.0, 1.0);
        if (u.hsl_adjust.w > 0.5) {
            qual = 1.0 - qual;
        }
        let adj_hsl = vec3<f32>(
            fract(hsl.x + u.hsl_adjust.x),
            clamp(hsl.y * u.hsl_adjust.y, 0.0, 1.0),
            clamp(hsl.z + u.hsl_adjust.z, 0.0, 1.0),
        );
        let adj_rgb = hsl_to_rgb(adj_hsl);
        srgb = mix(srgb, adj_rgb, qual);
    }

    let fg_processed = srgb_to_linear(srgb) * hdr_scale;

    // 4. Analytic Vector Mask (Rect / Ellipse + Rotation + Feather + Invert)
    var mask_alpha = 1.0;
    let mask_shape = u32(u.mask_params.x + 0.5);
    if (mask_shape != 0u) {
        let aspect = max(u.res_curve.w, 0.01);
        let delta = vec2<f32>((in.uv.x - u.mask_geom.x) * aspect, in.uv.y - u.mask_geom.y);
        let ang = -u.mask_params.z;
        let ca = cos(ang);
        let sa = sin(ang);
        let rot = vec2<f32>(delta.x * ca - delta.y * sa, delta.x * sa + delta.y * ca);
        let half_ext = max(vec2<f32>(u.mask_geom.z * aspect, u.mask_geom.w), vec2<f32>(1e-4));

        var dist_uv = 0.0;
        if (mask_shape == 1u) {
            dist_uv = sd_rounded_box(rot, half_ext, u.mask_params.y);
        } else {
            // Smooth approximate Euclidean distance for aspect-aware ellipse
            let q = rot / half_ext;
            let k0 = length(q);
            let k1 = length(q / half_ext);
            dist_uv = select(-min(half_ext.x, half_ext.y), k0 * (k0 - 1.0) / max(k1, 1e-4), k0 > 1e-5);
        }
        let aa = max(1.0 / max(u.res_curve.y, 1.0), u.mask_params.w * 0.5);
        mask_alpha = 1.0 - smoothstep(-aa, aa, dist_uv);
        if (u.flags.x > 0.5) {
            mask_alpha = 1.0 - mask_alpha;
        }
    }

    let eff_alpha = clamp(fg_texel.a * key_alpha * mask_alpha * clamp(u.flags.y, 0.0, 1.0), 0.0, 1.0);
    if (has_source) {
        let out_rgb = mix(bg_texel.rgb, fg_processed, eff_alpha);
        let out_a = clamp(bg_texel.a + eff_alpha * (1.0 - bg_texel.a), 0.0, 1.0);
        return vec4<f32>(out_rgb, out_a);
    } else {
        let back = u.bg_color.rgb * u.bg_color.a;
        let out_rgb = mix(back, fg_processed, eff_alpha);
        let out_a = mix(u.bg_color.a, 1.0, eff_alpha);
        return vec4<f32>(out_rgb, out_a);
    }
}
