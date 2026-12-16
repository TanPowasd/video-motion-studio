// Linear-HDR GPU PV / NLE Video Transition Engine
// Supports all 6 high-impact PV & AI-editing transitions directly in linear RGBA16F HDR
// (so HDR flashes and diagonal laser wipes naturally feed Kawase HDR Bloom!):
//   0 = CrossDissolve
//   1 = HdrFlash (overexposed beat-cut flash)
//   2 = WhipPan (12-tap directional camera whip-pan motion blur)
//   3 = ZoomPunch (12-tap radial zoom impact blur)
//   4 = GlitchSplit (cyber RGB split + horizontal scan-block slice glitch)
//   5 = DiagonalWipe (razor diagonal geometric wipe with glowing HDR laser edge)

struct TransitionUniform {
    // [progress, intensity, angle_rad, kind_f32]
    params: vec4<f32>,
    // [width, height, inv_w, inv_h]
    resolution: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: TransitionUniform;
@group(0) @binding(1) var from_tex: texture_2d<f32>;
@group(0) @binding(2) var to_tex: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> VsOut {
    let x = f32((vid << 1u) & 2u);
    let y = f32(vid & 2u);
    var out: VsOut;
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

fn ease_in_out(t: f32) -> f32 {
    return t * t * (3.0 - 2.0 * t);
}

fn hash11(p_in: f32) -> f32 {
    var p = fract(p_in * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return fract(p);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = clamp(u.params.x, 0.0, 1.0);
    let intensity = max(u.params.y, 0.1);
    let angle = u.params.z;
    let kind = u32(u.params.w + 0.5);
    let uv = in.uv;
    let bell = sin(p * 3.14159265); // peaks at 1.0 right on the beat cut (p = 0.5)

    // 0: Linear-light optical cross-dissolve
    if (kind == 0u) {
        let a = textureSample(from_tex, samp, uv).rgb;
        let b = textureSample(to_tex, samp, uv).rgb;
        return vec4<f32>(mix(a, b, ease_in_out(p)), 1.0);
    }

    // 1: Iconic PV Beat-Cut HDR Exposure Flash (feeds Kawase HDR Bloom!)
    if (kind == 1u) {
        let ep = ease_in_out(p);
        let zoom_a = (uv - vec2<f32>(0.5)) * (1.0 - p * 0.06) + vec2<f32>(0.5);
        let zoom_b = (uv - vec2<f32>(0.5)) * (1.0 + (1.0 - p) * 0.06) + vec2<f32>(0.5);
        let a = textureSample(from_tex, samp, clamp(zoom_a, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let b = textureSample(to_tex, samp, clamp(zoom_b, vec2<f32>(0.0), vec2<f32>(1.0))).rgb;
        let flash = bell * bell * 2.6 * intensity;
        let col = mix(a, b, smoothstep(0.35, 0.65, ep)) * (1.0 + flash * 0.7) + vec3<f32>(0.92, 0.96, 1.0) * flash;
        return vec4<f32>(col, 1.0);
    }

    // 2: Directional Camera Whip-Pan with 12-tap linear HDR motion blur
    if (kind == 2u) {
        let dir = vec2<f32>(cos(angle), sin(angle));
        let ep = ease_in_out(p);
        let blur_len = bell * bell * 0.11 * intensity;
        var sum = vec3<f32>(0.0);
        for (var i: i32 = 0; i < 12; i = i + 1) {
            let f = (f32(i) / 11.0 - 0.5) * blur_len;
            let s_uv = uv + dir * (ep + f);
            let wrapped = fract(s_uv);
            let proj = dot(uv + dir * f, dir);
            let use_b = (proj + ep) >= 1.0;
            let sample_c = select(
                textureSample(from_tex, samp, wrapped).rgb,
                textureSample(to_tex, samp, wrapped).rgb,
                use_b,
            );
            sum += sample_c;
        }
        return vec4<f32>(sum * (1.0 / 12.0), 1.0);
    }

    // 3: Beat-Drop Radial Zoom-Punch Blur
    if (kind == 3u) {
        let ep = ease_in_out(p);
        let centered = uv - vec2<f32>(0.5);
        let blur_str = bell * bell * 0.16 * intensity;
        var sum_a = vec3<f32>(0.0);
        var sum_b = vec3<f32>(0.0);
        for (var i: i32 = 0; i < 12; i = i + 1) {
            let k = f32(i) / 11.0;
            let scale_a = 1.0 - ep * 0.24 - k * blur_str;
            let scale_b = 1.0 + (1.0 - ep) * 0.28 + k * blur_str;
            let uv_a = clamp(centered * scale_a + vec2<f32>(0.5), vec2<f32>(0.001), vec2<f32>(0.999));
            let uv_b = clamp(centered * scale_b + vec2<f32>(0.5), vec2<f32>(0.001), vec2<f32>(0.999));
            sum_a += textureSample(from_tex, samp, uv_a).rgb;
            sum_b += textureSample(to_tex, samp, uv_b).rgb;
        }
        let col = mix(sum_a, sum_b, smoothstep(0.32, 0.68, ep)) * (1.0 / 12.0);
        // Subtle radial HDR punch brightness
        let punch = 1.0 + bell * bell * 0.35 * intensity;
        return vec4<f32>(col * punch, 1.0);
    }

    // 4: Cyber RGB Channel Split + Horizontal Scan-Block Glitch Slice
    if (kind == 4u) {
        let slice_id = floor(uv.y * 28.0);
        let rnd = hash11(slice_id + floor(p * 24.0) * 17.3);
        let glitch_amp = bell * 0.095 * intensity;
        let shift_x = (rnd - 0.5) * 2.0 * glitch_amp * select(0.25, 1.0, abs(rnd - 0.5) > 0.28);
        let rgb_off = vec2<f32>(bell * 0.018 * intensity, 0.0);

        let use_b = step(0.5, p + (rnd - 0.5) * 0.32 * bell) > 0.5;
        let base_uv = vec2<f32>(fract(uv.x + shift_x), uv.y);

        var col: vec3<f32>;
        if (use_b) {
            col = vec3<f32>(
                textureSample(to_tex, samp, clamp(base_uv + rgb_off, vec2<f32>(0.0), vec2<f32>(1.0))).r,
                textureSample(to_tex, samp, base_uv).g,
                textureSample(to_tex, samp, clamp(base_uv - rgb_off, vec2<f32>(0.0), vec2<f32>(1.0))).b,
            );
        } else {
            col = vec3<f32>(
                textureSample(from_tex, samp, clamp(base_uv + rgb_off, vec2<f32>(0.0), vec2<f32>(1.0))).r,
                textureSample(from_tex, samp, base_uv).g,
                textureSample(from_tex, samp, clamp(base_uv - rgb_off, vec2<f32>(0.0), vec2<f32>(1.0))).b,
            );
        }
        // Subtle cyber cyan/crimson flash scanline
        let scan_glow = step(0.88, hash11(slice_id * 3.7 + p * 31.0)) * bell * 0.85;
        col += vec3<f32>(0.18, 0.95, 1.3) * scan_glow;
        return vec4<f32>(col, 1.0);
    }

    // 5: Diagonal Geometric Wipe with Glowing Linear-HDR Laser Seam
    let dir = normalize(vec2<f32>(cos(angle), sin(angle)));
    let proj = dot(uv - vec2<f32>(0.5), dir) + 0.5;
    let edge = mix(-0.18, 1.18, ease_in_out(p));
    let mask = smoothstep(edge - 0.012, edge + 0.012, proj);
    let a = textureSample(from_tex, samp, uv).rgb;
    let b = textureSample(to_tex, samp, uv).rgb;
    let laser = exp(-abs(proj - edge) * 95.0) * bell * 2.4 * intensity;
    let col = mix(b, a, mask) + vec3<f32>(0.22, 1.15, 1.65) * laser;
    return vec4<f32>(col, 1.0);
}
