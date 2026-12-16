// Single-Pass Linear-Light HDR Grade + Tone Mapping + BT.709 Limited-Range NV12 Compute Shader.
//
// Runs directly on the GPU so PCIe readback drops from 8.29 MB (RGBA8) to 3.11 MB (NV12) at 1080p
// (-62.5% PCIe traffic, ZERO CPU color conversion, ZERO 8.3 MB per-frame host allocations!).
//
// Thread mapping: each invocation computes a 4x2 pixel block (4 horizontal x 2 vertical):
//   - Writes 1 coalesced u32 (4 Y bytes) to row 2*gy
//   - Writes 1 coalesced u32 (4 Y bytes) to row 2*gy + 1
//   - Writes 1 coalesced u32 (u0, v0, u1, v1) to interleaved UV row gy

struct PostUniforms {
    resolution: vec4<f32>,    // [width, height, inv_w, inv_h]
    p0: vec4<f32>,            // [time_sec, frame_f32, exposure, bloom_intensity]
    p1: vec4<f32>,            // [scanlines, chroma_px, vignette, tonemap_mode]
    lift_contrast: vec4<f32>, // [lift_r, lift_g, lift_b, contrast]
    gamma_sat: vec4<f32>,     // [gamma_r, gamma_g, gamma_b, saturation]
    gain_temp: vec4<f32>,     // [gain_r, gain_g, gain_b, temperature]
    tint_lut: vec4<f32>,      // [tint, lut_strength, lut_size, reserved]
};

@group(0) @binding(0) var<uniform> u: PostUniforms;
@group(0) @binding(1) var tex_scene: texture_2d<f32>;
@group(0) @binding(2) var tex_bloom: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<storage, read_write> nv12_out: array<u32>;
@group(0) @binding(5) var lut_3d: texture_3d<f32>;

fn tonemap_aces(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn tonemap_reinhard(x: vec3<f32>) -> vec3<f32> {
    return x / (vec3<f32>(1.0) + x);
}

fn linear_to_srgb_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    return select(1.055 * pow(x, 1.0 / 2.4) - 0.055, x * 12.92, x <= 0.0031308);
}

fn sample_graded_srgb255(px: u32, py: u32) -> vec3<f32> {
    let uv = (vec2<f32>(f32(px), f32(py)) + vec2<f32>(0.5)) * u.resolution.zw;
    let exposure = u.p0.z;
    let bloom_intensity = u.p0.w;
    let scanlines = u.p1.x;
    let chroma_px = u.p1.y;
    let vignette = u.p1.z;
    let tonemap_mode = u32(u.p1.w + 0.5);

    let centered = uv - vec2<f32>(0.5);
    let r2 = dot(centered, centered);
    let chroma_shift = centered * (chroma_px * u.resolution.zw * (0.4 + r2 * 2.2));

    let scene_r = textureSampleLevel(tex_scene, samp, clamp(uv + chroma_shift, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).r;
    let scene_g = textureSampleLevel(tex_scene, samp, uv, 0.0).g;
    let scene_b = textureSampleLevel(tex_scene, samp, clamp(uv - chroma_shift, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).b;
    var hdr = max(vec3<f32>(scene_r, scene_g, scene_b), vec3<f32>(0.0));

    if (bloom_intensity > 0.0001) {
        let bloom = max(textureSampleLevel(tex_bloom, samp, uv, 0.0).rgb, vec3<f32>(0.0));
        hdr += bloom * bloom_intensity;
    }

    hdr *= exposure;

    let temp = u.gain_temp.w;
    let tint = u.tint_lut.x;
    if (abs(temp) > 0.001 || abs(tint) > 0.001) {
        let wb = max(vec3<f32>(1.0 + temp * 0.22 + tint * 0.08, 1.0 - tint * 0.14, 1.0 - temp * 0.22 + tint * 0.08), vec3<f32>(0.2));
        hdr *= wb;
    }

    if (scanlines > 0.001) {
        let scan = 0.5 + 0.5 * sin(uv.y * u.resolution.y * 3.14159265);
        hdr *= 1.0 - scanlines * (1.0 - scan);
    }

    if (vignette > 0.001) {
        let vig = clamp(1.0 - r2 * vignette * 1.9, 0.12, 1.0);
        hdr *= vig;
    }

    var mapped: vec3<f32>;
    if (tonemap_mode == 0u) {
        mapped = clamp(hdr, vec3<f32>(0.0), vec3<f32>(1.0));
    } else if (tonemap_mode == 1u) {
        mapped = tonemap_reinhard(hdr);
    } else {
        mapped = tonemap_aces(hdr);
    }

    var srgb = vec3<f32>(
        linear_to_srgb_ch(mapped.r),
        linear_to_srgb_ch(mapped.g),
        linear_to_srgb_ch(mapped.b),
    );

    let lift = u.lift_contrast.xyz;
    let contrast = u.lift_contrast.w;
    let gamma = max(u.gamma_sat.xyz, vec3<f32>(0.1));
    let sat = u.gamma_sat.w;
    let gain = u.gain_temp.xyz;
    srgb = clamp((srgb + lift * (vec3<f32>(1.0) - srgb)) * gain, vec3<f32>(0.0), vec3<f32>(1.0));
    srgb = pow(max(srgb, vec3<f32>(1e-5)), vec3<f32>(1.0) / gamma);
    srgb = clamp((srgb - vec3<f32>(0.5)) * contrast + vec3<f32>(0.5), vec3<f32>(0.0), vec3<f32>(1.0));
    let lum = dot(srgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    srgb = clamp(mix(vec3<f32>(lum), srgb, sat), vec3<f32>(0.0), vec3<f32>(1.0));

    let lut_str = u.tint_lut.y;
    let lut_n = max(u.tint_lut.z, 2.0);
    if (lut_str > 0.001) {
        let lut_uv = (srgb * (lut_n - 1.0) + vec3<f32>(0.5)) / lut_n;
        let lut_col = textureSampleLevel(lut_3d, samp, lut_uv, 0.0).rgb;
        srgb = clamp(mix(srgb, lut_col, lut_str), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    return vec3<f32>(
        floor(srgb.r * 255.0 + 0.5),
        floor(srgb.g * 255.0 + 0.5),
        floor(srgb.b * 255.0 + 0.5)
    );
}

// Exact fixed-point BT.709 limited range matching Layer 0 C++20 `vm_rgba8_to_nv12_bt709`:
//   Y = (( 47*R + 157*G +  16*B + 128) >> 8) + 16
//   U = ((-26*R -  87*G + 112*B + 128) >> 8) + 128
//   V = ((112*R - 102*G -  10*B + 128) >> 8) + 128
fn rgb_to_y(rgb: vec3<f32>) -> u32 {
    let r = i32(rgb.r);
    let g = i32(rgb.g);
    let b = i32(rgb.b);
    let y = ((47 * r + 157 * g + 16 * b + 128) >> 8) + 16;
    return u32(clamp(y, 0, 255));
}

fn rgb_to_u(rgb: vec3<f32>) -> u32 {
    let r = i32(rgb.r);
    let g = i32(rgb.g);
    let b = i32(rgb.b);
    let uv = ((-26 * r - 87 * g + 112 * b + 128) >> 8) + 128;
    return u32(clamp(uv, 0, 255));
}

fn rgb_to_v(rgb: vec3<f32>) -> u32 {
    let r = i32(rgb.r);
    let g = i32(rgb.g);
    let b = i32(rgb.b);
    let uv = ((112 * r - 102 * g - 10 * b + 128) >> 8) + 128;
    return u32(clamp(uv, 0, 255));
}

@compute @workgroup_size(16, 8, 1)
fn cs_grade_nv12(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = u32(u.resolution.x + 0.5);
    let h = u32(u.resolution.y + 0.5);
    let x0 = gid.x * 4u;
    let y0 = gid.y * 2u;
    if (x0 + 3u >= w || y0 + 1u >= h) {
        return;
    }

    let c00 = sample_graded_srgb255(x0 + 0u, y0);
    let c10 = sample_graded_srgb255(x0 + 1u, y0);
    let c20 = sample_graded_srgb255(x0 + 2u, y0);
    let c30 = sample_graded_srgb255(x0 + 3u, y0);

    let c01 = sample_graded_srgb255(x0 + 0u, y0 + 1u);
    let c11 = sample_graded_srgb255(x0 + 1u, y0 + 1u);
    let c21 = sample_graded_srgb255(x0 + 2u, y0 + 1u);
    let c31 = sample_graded_srgb255(x0 + 3u, y0 + 1u);

    let y_row0 = rgb_to_y(c00)
        | (rgb_to_y(c10) << 8u)
        | (rgb_to_y(c20) << 16u)
        | (rgb_to_y(c30) << 24u);
    let y_row1 = rgb_to_y(c01)
        | (rgb_to_y(c11) << 8u)
        | (rgb_to_y(c21) << 16u)
        | (rgb_to_y(c31) << 24u);

    let words_per_row = w >> 2u;
    nv12_out[y0 * words_per_row + gid.x] = y_row0;
    nv12_out[(y0 + 1u) * words_per_row + gid.x] = y_row1;

    // 2x2 averaged chroma for left pair (x0..x0+1) and right pair (x0+2..x0+3)
    let avg_l = floor((c00 + c10 + c01 + c11 + vec3<f32>(2.0)) * 0.25);
    let avg_r = floor((c20 + c30 + c21 + c31 + vec3<f32>(2.0)) * 0.25);

    let uv_word = rgb_to_u(avg_l)
        | (rgb_to_v(avg_l) << 8u)
        | (rgb_to_u(avg_r) << 16u)
        | (rgb_to_v(avg_r) << 24u);

    let uv_base_words = (w * h) >> 2u;
    nv12_out[uv_base_words + gid.y * words_per_row + gid.x] = uv_word;
}
