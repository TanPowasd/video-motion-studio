// Iconic PV Stylized GPU Post-Process & Backdrop Frosted/Refractive Glass Panel Suite:
// - `fs_glass_panel`: Rotated SDF translucent frosted glass HUD / refractive diamond prism sampling live HDR backdrop
// - `fs_pv_stylize` : 12-tap Radial/Directional Motion Blur + Multi-Level Adaptive Quadtree Mosaic +
//                     Halftone Dot-Matrix + Warm Film Halation + Deterministic Photographic Film Grain

struct PvStylizeUniform {
    quadtree: vec4<f32>,    // strength, max_block_px, edge_threshold, grid_opacity
    halftone: vec4<f32>,    // strength, cell_px, angle_rad, frame_seed
    motion_blur: vec4<f32>, // radial_strength, center_x, center_y, halation_strength
    dir_grain: vec4<f32>,   // dir_dx_px, dir_dy_px, film_grain, unused
    resolution: vec4<f32>,  // w, h, inv_w, inv_h
}

@group(0) @binding(0) var<uniform> u: PvStylizeUniform;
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

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn hash12(p: vec2<f32>, seed: f32) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031 + vec3<f32>(seed * 0.0713));
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn sample_clamped(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(src_tex, src_sampler, clamp(uv, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
}

fn block_variance(cell_origin_px: vec2<f32>, block_px: f32, inv_res: vec2<f32>) -> f32 {
    let c00 = luma(sample_clamped((cell_origin_px + vec2<f32>(block_px * 0.25, block_px * 0.25)) * inv_res));
    let c10 = luma(sample_clamped((cell_origin_px + vec2<f32>(block_px * 0.75, block_px * 0.25)) * inv_res));
    let c01 = luma(sample_clamped((cell_origin_px + vec2<f32>(block_px * 0.25, block_px * 0.75)) * inv_res));
    let c11 = luma(sample_clamped((cell_origin_px + vec2<f32>(block_px * 0.75, block_px * 0.75)) * inv_res));
    let mn = min(min(c00, c10), min(c01, c11));
    let mx = max(max(c00, c10), max(c01, c11));
    return mx - mn;
}

// Genuine 4-Level Adaptive Quadtree Mosaic (exact 《靶向抗体》 signature visual!)
fn eval_quadtree_mosaic(px: vec2<f32>, max_block: f32, thresh: f32, grid_op: f32, inv_res: vec2<f32>) -> vec3<f32> {
    var block = max(max_block, 8.0);
    var origin = floor(px / block) * block;

    // Subdivide up to 3 additional levels where local luminance contrast exceeds threshold!
    for (var lvl = 0u; lvl < 3u; lvl++) {
        let var_l = block_variance(origin, block, inv_res);
        if (var_l > thresh * (1.0 + f32(lvl) * 0.35)) {
            block *= 0.5;
            origin = floor(px / block) * block;
        } else {
            break;
        }
    }

    let center_uv = (origin + vec2<f32>(block * 0.5)) * inv_res;
    var col = sample_clamped(center_uv);

    // Subtle crisp 1px architectural hairline around each quadtree block
    if (grid_op > 0.005) {
        let local = px - origin;
        let on_edge = (local.x < 1.1) || (local.y < 1.1);
        if (on_edge) {
            let line_col = select(vec3<f32>(0.18), vec3<f32>(0.78), luma(col) < 0.35);
            col = mix(col, line_col, grid_op * 0.65);
        }
    }
    return col;
}

@fragment
fn fs_pv_stylize(in: VsOut) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let res = u.resolution.xy;
    let inv_res = u.resolution.zw;
    let px = uv * res;

    var col = sample_clamped(uv);

    // 1. 12-Tap Linear-HDR Optical Radial + Directional Motion Blur
    let rad_str = u.motion_blur.x;
    let dir_vec = u.dir_grain.xy;
    let has_dir = (abs(dir_vec.x) + abs(dir_vec.y)) > 0.25;
    if (rad_str > 0.002 || has_dir) {
        let center = u.motion_blur.yz;
        let to_c = uv - center;
        let rad_delta = to_c * rad_str * 0.14;
        let dir_delta = dir_vec * inv_res;
        let total_delta = rad_delta + dir_delta;

        var acc = vec3<f32>(0.0);
        var wsum = 0.0;
        for (var i = 0; i < 12; i++) {
            let fi = f32(i) / 11.0;
            let w = 1.0 - fi * 0.55;
            let s_uv = uv - total_delta * fi;
            acc += sample_clamped(s_uv) * w;
            wsum += w;
        }
        col = acc / max(wsum, 1e-4);
    }

    // 2. Multi-Level Adaptive Quadtree Mosaic (`《靶向抗体》` pixel-block decomposition)
    let qt_str = u.quadtree.x;
    if (qt_str > 0.002) {
        let qt = eval_quadtree_mosaic(px, u.quadtree.y, u.quadtree.z, u.quadtree.w, inv_res);
        col = mix(col, qt, clamp(qt_str, 0.0, 1.0));
    }

    // 3. Graphic Rotated Halftone Dot-Matrix (`world.execute(me);` FRAGMENTS aesthetic)
    let ht_str = u.halftone.x;
    if (ht_str > 0.002) {
        let pitch = max(u.halftone.y, 3.0);
        let ang = u.halftone.z;
        let ca = cos(ang);
        let sa = sin(ang);
        let rp = vec2<f32>(px.x * ca - px.y * sa, px.x * sa + px.y * ca);
        let cell = (fract(rp / pitch) - 0.5) * 2.0;
        let dist = length(cell);
        let lum = clamp(luma(col), 0.0, 1.2);
        // Dot radius scales with luminance; crisp AA edge
        let radius = sqrt(clamp(lum, 0.0, 1.0)) * 1.15;
        let dot_mask = 1.0 - smoothstep(radius - 0.14, radius + 0.14, dist);
        let mono_ink = mix(vec3<f32>(0.035, 0.038, 0.044), max(col * 1.25, vec3<f32>(0.78)), dot_mask);
        col = mix(col, mono_ink, clamp(ht_str, 0.0, 1.0));
    }

    // 4. Warm Analog Film Halation (subtle red-orange bleed around high-luminance edges)
    let hal_str = u.motion_blur.w;
    if (hal_str > 0.002) {
        let rad = 5.5 * inv_res;
        var h_acc = vec3<f32>(0.0);
        h_acc += sample_clamped(uv + vec2<f32>(rad.x, 0.0));
        h_acc += sample_clamped(uv - vec2<f32>(rad.x, 0.0));
        h_acc += sample_clamped(uv + vec2<f32>(0.0, rad.y));
        h_acc += sample_clamped(uv - vec2<f32>(0.0, rad.y));
        h_acc += sample_clamped(uv + vec2<f32>(rad.x, rad.y) * 1.4);
        h_acc += sample_clamped(uv - vec2<f32>(rad.x, rad.y) * 1.4);
        h_acc *= (1.0 / 6.0);
        let bright = max(luma(h_acc) - 0.75, 0.0);
        col += vec3<f32>(1.0, 0.24, 0.14) * bright * hal_str * 0.55;
    }

    // 5. Deterministic Seeded Photographic Film Grain (zero drift across re-renders!)
    let grain = u.dir_grain.z;
    if (grain > 0.0005) {
        let n = hash12(floor(px), u.halftone.w) - 0.5;
        col = max(col + vec3<f32>(n * grain), vec3<f32>(0.0));
    }

    return vec4<f32>(col, 1.0);
}
