// Hybrid RT-to-Raster Depth-Aware Compositor
// Blits the hardware ray-traced linear RGBA16F buffer into the main HDR target AND writes exact
// hardware Z-buffer depth (`@builtin(frag_depth)`) from the primary RT hit distance so raster 3D
// particles, wireframes, and 3D Sub-Scene cards naturally occlude behind ray-traced geometry!

struct RtCompositeUniform {
    view_proj: mat4x4<f32>,
    cam_eye_fov: vec4<f32>,
    cam_right_aspect: vec4<f32>,
    cam_up_near: vec4<f32>,
    cam_fwd_far: vec4<f32>,
}

@group(0) @binding(0) var<uniform> u: RtCompositeUniform;
@group(0) @binding(1) var rt_color: texture_2d<f32>;
@group(0) @binding(2) var rt_normal_depth: texture_2d<f32>;
@group(0) @binding(3) var rt_sampler: sampler;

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

struct FsOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
}

@fragment
fn fs_main(in: VsOut) -> FsOut {
    let col = textureSample(rt_color, rt_sampler, in.uv);
    let dims = vec2<f32>(textureDimensions(rt_normal_depth));
    let px = clamp(vec2<i32>(in.uv * dims), vec2<i32>(0), vec2<i32>(dims) - vec2<i32>(1));
    let hit_t = textureLoad(rt_normal_depth, px, 0).w;

    var z_ndc = 1.0;
    if (hit_t > 0.0) {
        let ndc_x = in.uv.x * 2.0 - 1.0;
        let ndc_y = 1.0 - in.uv.y * 2.0;
        let ray_dir = normalize(
            u.cam_fwd_far.xyz
                + u.cam_right_aspect.xyz * (ndc_x * u.cam_right_aspect.w * u.cam_eye_fov.w)
                + u.cam_up_near.xyz * (ndc_y * u.cam_eye_fov.w),
        );
        let p_world = u.cam_eye_fov.xyz + ray_dir * hit_t;
        let clip = u.view_proj * vec4<f32>(p_world, 1.0);
        if (clip.w > 1e-5) {
            z_ndc = clamp(clip.z / clip.w, 0.0, 1.0);
        }
    }

    var out: FsOut;
    out.color = vec4<f32>(col.rgb, 1.0);
    out.depth = z_ndc;
    return out;
}
