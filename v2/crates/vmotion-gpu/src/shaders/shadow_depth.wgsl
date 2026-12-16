// Instanced 2048x2048 Hardware Directional Shadow Depth Pass (`Depth32Float`)
// Shares exact `RtVertex` and `GpuMeshInstance` buffers with `mesh_3d.wgsl`!

struct ShadowUniform {
    light_view_proj: mat4x4<f32>,
}

struct GpuMeshInstance {
    model_0: vec4<f32>,
    model_1: vec4<f32>,
    model_2: vec4<f32>,
    model_3: vec4<f32>,
    color_tint: vec4<f32>,
    emissive_tint: vec4<f32>,
    flags: vec4<u32>,
}

@group(0) @binding(0) var<uniform> sh: ShadowUniform;
@group(0) @binding(1) var<storage, read> instances: array<GpuMeshInstance>;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) u: f32,
    @location(2) normal: vec3<f32>,
    @location(3) v: f32,
}

@vertex
fn vs_main(in: VsIn, @builtin(instance_index) iid: u32) -> @builtin(position) vec4<f32> {
    let inst = instances[iid];
    let model = mat4x4<f32>(inst.model_0, inst.model_1, inst.model_2, inst.model_3);
    let wp = model * vec4<f32>(in.position, 1.0);
    return sh.light_view_proj * wp;
}
