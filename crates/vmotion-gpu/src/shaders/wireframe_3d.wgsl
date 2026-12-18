// Screen-space thickness-preserving antialiased 3D glowing wireframe / orbit shader.

struct CameraUniforms {
    view_proj: mat4x4<f32>,
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
    focal_px: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

struct WireEdge {
    start_width: vec4<f32>, // xyz + width_px
    end_feather: vec4<f32>, // xyz + feather_px
    color: vec4<f32>,       // linear HDR rgba
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;
@group(1) @binding(0) var<storage, read> edges: array<WireEdge>;

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) edge_dist: f32,
    @location(1) half_px: f32,
    @location(2) feather: f32,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> Out {
    // 6 vertices forming a screen-aligned quad along segment [A -> B]
    // t_end: 0 = A, 1 = B; side: -1 = left, +1 = right
    var t_arr = array<f32, 6>(0.0, 1.0, 1.0, 0.0, 1.0, 0.0);
    var s_arr = array<f32, 6>(-1.0, -1.0, 1.0, -1.0, 1.0, 1.0);

    let e = edges[iid];
    var ca = cam.view_proj * vec4<f32>(e.start_width.xyz, 1.0);
    var cb = cam.view_proj * vec4<f32>(e.end_feather.xyz, 1.0);

    var out: Out;
    let half_px = max(e.start_width.w * 0.5, 0.5);
    let feather = max(e.end_feather.w, 0.85);
    let geom_half = half_px + feather;
    out.half_px = half_px;
    out.feather = feather;
    out.color = e.color;

    // Simple near-plane clip guard so edges behind the camera never invert
    let near_w = 0.08;
    if (ca.w < near_w && cb.w < near_w) {
        out.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.edge_dist = 10.0;
        return out;
    }
    if (ca.w < near_w) {
        let t = (near_w - ca.w) / (cb.w - ca.w);
        ca = mix(ca, cb, t);
    } else if (cb.w < near_w) {
        let t = (near_w - cb.w) / (ca.w - cb.w);
        cb = mix(cb, ca, t);
    }

    let sa = (ca.xy / ca.w) * cam.resolution * 0.5;
    let sb = (cb.xy / cb.w) * cam.resolution * 0.5;
    let delta = sb - sa;
    let seg_len = length(delta);
    let dir = select(vec2<f32>(1.0, 0.0), delta / seg_len, seg_len > 1e-4);
    let normal_px = vec2<f32>(-dir.y, dir.x);

    let t = t_arr[vid];
    let side = s_arr[vid];
    let base_clip = mix(ca, cb, t);
    let offset_ndc = normal_px * (side * geom_half * 2.0) * cam.inv_resolution;

    out.clip_pos = vec4<f32>(base_clip.xy + offset_ndc * base_clip.w, base_clip.z, base_clip.w);
    out.edge_dist = side * (geom_half / half_px);
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let dist_px = abs(in.edge_dist) * in.half_px;
    let outside = dist_px - in.half_px;
    let cov = 1.0 - smoothstep(0.0, in.feather, outside);
    if (cov <= 0.001) {
        discard;
    }
    let alpha = in.color.a * cov;
    return vec4<f32>(in.color.rgb * alpha, alpha);
}
