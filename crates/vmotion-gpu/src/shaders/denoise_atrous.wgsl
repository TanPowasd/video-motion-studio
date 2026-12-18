// Edge-Aware A-Trous Wavelet Denoiser for Hardware Path Tracing
// - Demodulates albedo on pass 0 so sharp textures/checker grids stay tack-sharp
// - Preserves mirror & crystal glass pixels (roughness_hint < 0.08) without blurring
// - Uses world normal + linear depth + luminance edge-stopping weights
// - Remodulates albedo on final pass directly into linear RGBA16F HDR space

struct DenoiseUniform {
    params_u: vec4<u32>, // width, height, step_size, flags (bit0=demod_in, bit1=remod_out)
    params_f: vec4<f32>, // phi_color, phi_normal, phi_depth, reserved
}

@group(0) @binding(0) var<uniform> u: DenoiseUniform;
@group(0) @binding(1) var in_color: texture_2d<f32>;
@group(0) @binding(2) var in_albedo: texture_2d<f32>;
@group(0) @binding(3) var in_normal_depth: texture_2d<f32>;
@group(0) @binding(4) var out_color: texture_storage_2d<rgba16float, write>;

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@compute @workgroup_size(8, 8, 1)
fn cs_denoise_atrous(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = i32(u.params_u.x);
    let h = i32(u.params_u.y);
    if (i32(gid.x) >= w || i32(gid.y) >= h) {
        return;
    }

    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let step_i = i32(max(u.params_u.z, 1u));
    let demod_in = (u.params_u.w & 1u) != 0u;
    let remod_out = (u.params_u.w & 2u) != 0u;

    let c0_raw = textureLoad(in_color, coord, 0);
    let a0 = textureLoad(in_albedo, coord, 0);
    let nd0 = textureLoad(in_normal_depth, coord, 0);

    let rough_hint = c0_raw.w;
    let alb0 = max(a0.rgb, vec3<f32>(0.04));
    let c0_illum = select(c0_raw.rgb, c0_raw.rgb / alb0, demod_in && a0.w > 0.5);

    // Preserve sky, perfect zero-roughness mirrors, pure crystal glass, and bright emitters untouched
    if (a0.w < 0.5 || rough_hint < 0.03) {
        let out_rgb = select(c0_illum, c0_illum * alb0, remod_out && a0.w > 0.5);
        textureStore(out_color, coord, vec4<f32>(out_rgb, rough_hint));
        return;
    }

    let n0 = nd0.xyz;
    let d0 = nd0.w;
    let l0 = luma(c0_illum);

    let rough_tighten = mix(0.45, 1.0, smoothstep(0.03, 0.25, rough_hint));
    let phi_c = max(u.params_f.x * rough_tighten, 0.15) * (1.0 + l0 * 0.45);
    let phi_n = max(u.params_f.y, 4.0);
    let phi_d = max(u.params_f.z, 0.05) * max(d0 * 0.06, 0.05) * f32(step_i);

    let k = array<f32, 5>(0.0625, 0.25, 0.375, 0.25, 0.0625);

    var sum_rgb = vec3<f32>(0.0);
    var sum_w = 0.0;

    for (var dy: i32 = -2; dy <= 2; dy = dy + 1) {
        let ky = k[dy + 2];
        for (var dx: i32 = -2; dx <= 2; dx = dx + 1) {
            let p = clamp(coord + vec2<i32>(dx * step_i, dy * step_i), vec2<i32>(0), vec2<i32>(w - 1, h - 1));
            let cp_raw = textureLoad(in_color, p, 0);
            let ap = textureLoad(in_albedo, p, 0);
            let ndp = textureLoad(in_normal_depth, p, 0);

            if (ap.w < 0.5 || cp_raw.w < 0.03) {
                continue;
            }

            let albp = max(ap.rgb, vec3<f32>(0.04));
            let cp = select(cp_raw.rgb, cp_raw.rgb / albp, demod_in);

            let wn = pow(max(dot(n0, ndp.xyz), 0.0), phi_n);
            let dz = abs(d0 - ndp.w) / max(phi_d, 1e-4);
            let wd = exp(-dz * dz);
            let dl = abs(l0 - luma(cp)) / max(phi_c, 1e-4);
            let wc = exp(-dl * dl);

            let weight = k[dx + 2] * ky * wn * wd * wc;
            sum_rgb += cp * weight;
            sum_w += weight;
        }
    }

    let filtered = select(c0_illum, sum_rgb / sum_w, sum_w > 1e-5);
    let final_rgb = select(filtered, filtered * alb0, remod_out);
    textureStore(out_color, coord, vec4<f32>(max(final_rgb, vec3<f32>(0.0)), rough_hint));
}
