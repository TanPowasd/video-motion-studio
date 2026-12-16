// Spatiotemporal SVGF Camera-Reprojection Pass
// - Reprojects current pixel's 3D world hit into previous frame via `prev_view_proj`
// - Rejects disocclusions via world-normal & linear-depth consistency
// - Applies 3x3 neighborhood variance clamping to eliminate ghosting on moving glass/rings
// - Auto-resets cleanly on frame 0 or random seek (`has_history == 0`)

struct SvgfUniform {
    prev_view_proj: mat4x4<f32>,
    cam_eye_fov: vec4<f32>,
    cam_right_aspect: vec4<f32>,
    cam_up_near: vec4<f32>,
    cam_fwd_far: vec4<f32>,
    params_u: vec4<u32>, // width, height, has_history, reserved
    params_f: vec4<f32>, // temporal_alpha, reserved...
}

@group(0) @binding(0) var<uniform> u: SvgfUniform;
@group(0) @binding(1) var cur_color: texture_2d<f32>;
@group(0) @binding(2) var cur_normal_depth: texture_2d<f32>;
@group(0) @binding(3) var hist_color: texture_2d<f32>;
@group(0) @binding(4) var hist_normal_depth: texture_2d<f32>;
@group(0) @binding(5) var out_accum: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_svgf_temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let w = i32(u.params_u.x);
    let h = i32(u.params_u.y);
    if (i32(gid.x) >= w || i32(gid.y) >= h) {
        return;
    }

    let coord = vec2<i32>(i32(gid.x), i32(gid.y));
    let cur = textureLoad(cur_color, coord, 0);
    let nd = textureLoad(cur_normal_depth, coord, 0);

    if (u.params_u.z == 0u || nd.w <= 0.0) {
        textureStore(out_accum, coord, cur);
        return;
    }

    // Reconstruct world-space hit position and project into previous frame NDC
    let uv = (vec2<f32>(f32(gid.x) + 0.5, f32(gid.y) + 0.5)) / vec2<f32>(f32(w), f32(h));
    let ndc_x = uv.x * 2.0 - 1.0;
    let ndc_y = 1.0 - uv.y * 2.0;
    let ray_dir = normalize(
        u.cam_fwd_far.xyz
            + u.cam_right_aspect.xyz * (ndc_x * u.cam_right_aspect.w * u.cam_eye_fov.w)
            + u.cam_up_near.xyz * (ndc_y * u.cam_eye_fov.w),
    );
    let p_world = u.cam_eye_fov.xyz + ray_dir * nd.w;
    let prev_clip = u.prev_view_proj * vec4<f32>(p_world, 1.0);
    if (prev_clip.w <= 1e-4) {
        textureStore(out_accum, coord, cur);
        return;
    }

    let prev_ndc = prev_clip.xy / prev_clip.w;
    let prev_uv = vec2<f32>(prev_ndc.x * 0.5 + 0.5, 0.5 - prev_ndc.y * 0.5);
    if (prev_uv.x < 0.0 || prev_uv.x >= 1.0 || prev_uv.y < 0.0 || prev_uv.y >= 1.0) {
        textureStore(out_accum, coord, cur);
        return;
    }

    let prev_px = clamp(vec2<i32>(prev_uv * vec2<f32>(f32(w), f32(h))), vec2<i32>(0), vec2<i32>(w - 1, h - 1));
    let h_nd = textureLoad(hist_normal_depth, prev_px, 0);
    let h_col = textureLoad(hist_color, prev_px, 0);

    // Normal & depth disocclusion rejection
    let normal_ok = dot(nd.xyz, h_nd.xyz) > 0.88;
    let depth_ok = h_nd.w > 0.0 && (abs(nd.w - h_nd.w) / max(nd.w, 0.1) < 0.10);
    if (!normal_ok || !depth_ok) {
        textureStore(out_accum, coord, cur);
        return;
    }

    // 3x3 neighborhood mean & standard deviation clamping prevents ghosting on moving shadows/glass
    var m1 = vec3<f32>(0.0);
    var m2 = vec3<f32>(0.0);
    for (var dy: i32 = -1; dy <= 1; dy = dy + 1) {
        for (var dx: i32 = -1; dx <= 1; dx = dx + 1) {
            let p = clamp(coord + vec2<i32>(dx, dy), vec2<i32>(0), vec2<i32>(w - 1, h - 1));
            let c = textureLoad(cur_color, p, 0).rgb;
            m1 += c;
            m2 += c * c;
        }
    }
    let mean = m1 * (1.0 / 9.0);
    let variance = max(m2 * (1.0 / 9.0) - mean * mean, vec3<f32>(0.0));
    let sigma = sqrt(variance);
    let clamped_hist = clamp(h_col.rgb, mean - sigma * 1.65, mean + sigma * 1.65);

    // Slightly faster adaptation on glossy/specular surfaces to keep reflections crisp during motion
    let base_alpha = clamp(u.params_f.x, 0.06, 0.5);
    let alpha = select(base_alpha, max(base_alpha, 0.28), cur.w < 0.05);
    let blended = mix(clamped_hist, cur.rgb, alpha);
    textureStore(out_accum, coord, vec4<f32>(max(blended, vec3<f32>(0.0)), cur.w));
}
