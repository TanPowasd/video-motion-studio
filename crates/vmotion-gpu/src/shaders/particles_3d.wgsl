// GPU Instanced 3D Point Cloud / Particle Pipeline (100k+ particles in 1 draw call).

struct CameraUniforms {
    view_proj: mat4x4<f32>,
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
    focal_px: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

struct Particle {
    pos_size: vec4<f32>, // xyz + world diameter
    color: vec4<f32>,    // linear HDR rgba
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;
@group(1) @binding(0) var<storage, read> particles: array<Particle>;

struct Out {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) local_uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vid: u32, @builtin(instance_index) iid: u32) -> Out {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0)
    );
    let p = particles[iid];
    let clip = cam.view_proj * vec4<f32>(p.pos_size.xyz, 1.0);

    var out: Out;
    out.local_uv = corners[vid];
    if (clip.w <= 0.05) {
        out.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.color = vec4<f32>(0.0);
        return out;
    }

    // Perspective-correct screen pixel radius, clamped to avoid sub-pixel flicker or giant explosions.
    let radius_px = clamp((p.pos_size.w * cam.focal_px) / clip.w, 1.15, 64.0);
    let offset_ndc = corners[vid] * vec2<f32>(radius_px * 2.0 * cam.inv_resolution.x, radius_px * 2.0 * cam.inv_resolution.y);
    out.clip_pos = vec4<f32>(clip.xy + offset_ndc * clip.w, clip.z, clip.w);

    // Subtle depth fade for cinematic atmospheric depth
    let depth_fade = clamp(1.4 / (0.65 + clip.w * 0.14), 0.25, 1.35);
    out.color = vec4<f32>(p.color.rgb * depth_fade, p.color.a);
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let r2 = dot(in.local_uv, in.local_uv);
    if (r2 >= 1.0) {
        discard;
    }
    let r = sqrt(r2);
    // Crisp bright core + smooth halo falloff
    let core = exp(-r2 * 5.2);
    let halo = pow(1.0 - r, 2.2) * 0.55;
    let intensity = clamp(core + halo, 0.0, 1.5);
    let alpha = clamp(in.color.a * (1.0 - smoothstep(0.65, 1.0, r)), 0.0, 1.0);
    return vec4<f32>(in.color.rgb * intensity * in.color.a, alpha);
}
