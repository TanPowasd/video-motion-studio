// Multi-Pass Linear-Light HDR Post-Processing Suite:
//   1. Karis-average firefly-free HDR bright extract
//   2. Dual-filter Kawase downsample & upsample bloom pyramid
//   3. Procedural horizon water reflection with animated wave refraction
//   4. Final grade: Bloom combine + Chromatic Aberration + CRT Scanlines + Vignette + ACES/AgX Tone Mapping

struct PostUniforms {
    // [width, height, inv_w, inv_h]
    resolution: vec4<f32>,
    // [time_sec, frame_f32, param0, param1]
    p0: vec4<f32>,
    // [param2, param3, param4, param5]
    p1: vec4<f32>,
    // [lift_r, lift_g, lift_b, contrast]
    lift_contrast: vec4<f32>,
    // [gamma_r, gamma_g, gamma_b, saturation]
    gamma_sat: vec4<f32>,
    // [gain_r, gain_g, gain_b, temperature]
    gain_temp: vec4<f32>,
    // [tint, lut_strength, lut_size, reserved]
    tint_lut: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: PostUniforms;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var lut_3d: texture_3d<f32>;

struct FsIn {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsIn {
    // Oversized single triangle covering [-1, 1]^2 with zero diagonal seam
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: FsIn;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn karis_weight(c: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luma(max(c, vec3<f32>(0.0))));
}

// Pass A: Extract HDR highlights with Karis average to suppress single-pixel fireflies
@fragment
fn fs_bloom_extract(in: FsIn) -> @location(0) vec4<f32> {
    let texel = u.resolution.zw;
    let c0 = max(textureSample(tex_a, samp, in.uv + vec2<f32>(-texel.x, -texel.y) * 0.5).rgb, vec3<f32>(0.0));
    let c1 = max(textureSample(tex_a, samp, in.uv + vec2<f32>( texel.x, -texel.y) * 0.5).rgb, vec3<f32>(0.0));
    let c2 = max(textureSample(tex_a, samp, in.uv + vec2<f32>(-texel.x,  texel.y) * 0.5).rgb, vec3<f32>(0.0));
    let c3 = max(textureSample(tex_a, samp, in.uv + vec2<f32>( texel.x,  texel.y) * 0.5).rgb, vec3<f32>(0.0));

    let w0 = karis_weight(c0);
    let w1 = karis_weight(c1);
    let w2 = karis_weight(c2);
    let w3 = karis_weight(c3);
    let col = (c0 * w0 + c1 * w1 + c2 * w2 + c3 * w3) / max(w0 + w1 + w2 + w3, 1e-4);

    let threshold = u.p0.z;
    let knee = max(u.p0.w, 1e-4);
    let br = max(col.r, max(col.g, col.b));
    let soft = clamp(br - threshold + knee, 0.0, 2.0 * knee);
    let soft_contrib = (soft * soft) / (4.0 * knee);
    let contrib = max(soft_contrib, br - threshold) / max(br, 1e-5);
    return vec4<f32>(col * max(contrib, 0.0), 1.0);
}

// Pass B: Dual-filter Kawase Downsample (5 taps, fast & artifact-free)
@fragment
fn fs_bloom_downsample(in: FsIn) -> @location(0) vec4<f32> {
    let d = u.resolution.zw;
    var sum = textureSample(tex_a, samp, in.uv).rgb * 4.0;
    sum += textureSample(tex_a, samp, in.uv - d).rgb;
    sum += textureSample(tex_a, samp, in.uv + d).rgb;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(d.x, -d.y)).rgb;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(-d.x, d.y)).rgb;
    return vec4<f32>(sum * 0.125, 1.0);
}

// Pass C: Dual-filter Kawase Upsample (9-tap tent filter, blended additively)
@fragment
fn fs_bloom_upsample(in: FsIn) -> @location(0) vec4<f32> {
    let d = u.resolution.zw * u.p0.z; // filter radius
    var sum = textureSample(tex_a, samp, in.uv + vec2<f32>(-d.x, -d.y)).rgb;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(0.0, -d.y)).rgb * 2.0;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(d.x, -d.y)).rgb;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(-d.x, 0.0)).rgb * 2.0;
    sum += textureSample(tex_a, samp, in.uv).rgb * 4.0;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(d.x, 0.0)).rgb * 2.0;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(-d.x, d.y)).rgb;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(0.0, d.y)).rgb * 2.0;
    sum += textureSample(tex_a, samp, in.uv + vec2<f32>(d.x, d.y)).rgb;
    return vec4<f32>(sum * (1.0 / 16.0), 1.0);
}

// Pass D: Procedural Horizon Water Reflection with animated multi-octave ripples
@fragment
fn fs_water_reflect(in: FsIn) -> @location(0) vec4<f32> {
    let base = textureSample(tex_a, samp, in.uv);
    let horizon = u.p0.z;
    if (in.uv.y <= horizon) {
        return base;
    }
    let depth = (in.uv.y - horizon) / max(1.0 - horizon, 1e-4);
    let t = u.p0.x;
    let amp = u.p0.w;
    let freq = u.p1.x;
    let refl_gain = u.p1.y;

    let wave_x = sin(depth * freq * 1.4 - t * 3.8 + in.uv.x * 16.0) * amp * (0.25 + depth * 1.6)
               + cos(depth * freq * 2.7 + t * 2.3 - in.uv.x * 29.0) * amp * 0.45 * depth;
    let wave_y = sin(depth * freq * 2.1 - t * 4.5) * amp * 0.35 * depth;

    let mirror_y = clamp(horizon - (in.uv.y - horizon) * 0.92 + wave_y, 0.001, horizon - 0.001);
    let mirror_uv = vec2<f32>(clamp(in.uv.x + wave_x, 0.001, 0.999), mirror_y);
    let reflected = textureSample(tex_a, samp, mirror_uv).rgb;

    // Subtle shimmer streaks on wave crests + Fresnel distance fade
    let shimmer = pow(max(sin(depth * freq * 3.1 - t * 5.0 + in.uv.x * 24.0), 0.0), 8.0) * 0.06 * (1.0 - depth);
    let fresnel = refl_gain * (1.0 - depth * 0.55);
    let horizon_line = exp(-abs(in.uv.y - horizon) * 260.0) * 0.14;
    let mixed = base.rgb + reflected * fresnel + vec3<f32>(shimmer + horizon_line);
    return vec4<f32>(mixed, 1.0);
}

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

// Pass E: Final Combine (HDR Scene + Bloom) + Chromatic Aberration + CRT Scanlines + Vignette + Tone Map -> sRGB RGBA8
@fragment
fn fs_grade_tonemap(in: FsIn) -> @location(0) vec4<f32> {
    let exposure = u.p0.z;
    let bloom_intensity = u.p0.w;
    let scanlines = u.p1.x;
    let chroma_px = u.p1.y;
    let vignette = u.p1.z;
    let tonemap_mode = u32(u.p1.w + 0.5);

    let centered = in.uv - vec2<f32>(0.5);
    let r2 = dot(centered, centered);
    let chroma_shift = centered * (chroma_px * u.resolution.zw * (0.4 + r2 * 2.2));

    let scene_r = textureSample(tex_a, samp, clamp(in.uv + chroma_shift, vec2<f32>(0.0), vec2<f32>(1.0))).r;
    let scene_g = textureSample(tex_a, samp, in.uv).g;
    let scene_b = textureSample(tex_a, samp, clamp(in.uv - chroma_shift, vec2<f32>(0.0), vec2<f32>(1.0))).b;
    var hdr = max(vec3<f32>(scene_r, scene_g, scene_b), vec3<f32>(0.0));

    if (bloom_intensity > 0.0001) {
        let bloom = max(textureSample(tex_b, samp, in.uv).rgb, vec3<f32>(0.0));
        hdr += bloom * bloom_intensity;
    }

    hdr *= exposure;

    // White balance temperature & tint in linear HDR space
    let temp = u.gain_temp.w;
    let tint = u.tint_lut.x;
    if (abs(temp) > 0.001 || abs(tint) > 0.001) {
        let wb = max(vec3<f32>(1.0 + temp * 0.22 + tint * 0.08, 1.0 - tint * 0.14, 1.0 - temp * 0.22 + tint * 0.08), vec3<f32>(0.2));
        hdr *= wb;
    }

    // Subtle CRT scanlines
    if (scanlines > 0.001) {
        let scan = 0.5 + 0.5 * sin(in.uv.y * u.resolution.y * 3.14159265);
        hdr *= 1.0 - scanlines * (1.0 - scan);
    }

    // Radial cinematic vignette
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

    // DaVinci-style 3-way Lift / Gamma / Gain + Contrast + Saturation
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

    // Hardware trilinear 3D LUT lookup (`.cube` R-fastest -> X, G -> Y, B -> Z)
    let lut_str = u.tint_lut.y;
    let lut_n = max(u.tint_lut.z, 2.0);
    if (lut_str > 0.001) {
        let lut_uv = (srgb * (lut_n - 1.0) + vec3<f32>(0.5)) / lut_n;
        let lut_col = textureSampleLevel(lut_3d, samp, lut_uv, 0.0).rgb;
        srgb = clamp(mix(srgb, lut_col, lut_str), vec3<f32>(0.0), vec3<f32>(1.0));
    }

    return vec4<f32>(srgb, 1.0);
}
