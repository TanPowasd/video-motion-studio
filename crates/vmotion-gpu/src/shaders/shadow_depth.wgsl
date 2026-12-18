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

struct GpuSkinVertex {
    joints: vec4<u32>,
    weights: vec4<f32>,
}

@group(0) @binding(0) var<uniform> sh: ShadowUniform;
@group(0) @binding(1) var<storage, read> instances: array<GpuMeshInstance>;
@group(0) @binding(2) var<storage, read> skin_verts: array<GpuSkinVertex>;
@group(0) @binding(3) var<storage, read> bone_matrices: array<mat4x4<f32>>;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) u: f32,
    @location(2) normal: vec3<f32>,
    @location(3) v: f32,
}

@vertex
fn vs_main(
    in: VsIn,
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> @builtin(position) vec4<f32> {
    let inst = instances[iid];
    var local_pos = in.position;

    if (inst.flags.z > 0u) {
        let sv_idx = (inst.flags.z - 1u) + vid;
        if (sv_idx < arrayLength(&skin_verts)) {
            let sv = skin_verts[sv_idx];
            let wsum = sv.weights.x + sv.weights.y + sv.weights.z + sv.weights.w;
            if (wsum > 1e-5) {
                let bone_base = inst.flags.w;
                let max_bone = arrayLength(&bone_matrices) - 1u;
                let inv_w = 1.0 / wsum;
                var sm = mat4x4<f32>(
                    vec4<f32>(0.0),
                    vec4<f32>(0.0),
                    vec4<f32>(0.0),
                    vec4<f32>(0.0),
                );
                if (sv.weights.x > 0.0) {
                    sm += bone_matrices[min(bone_base + sv.joints.x, max_bone)] * (sv.weights.x * inv_w);
                }
                if (sv.weights.y > 0.0) {
                    sm += bone_matrices[min(bone_base + sv.joints.y, max_bone)] * (sv.weights.y * inv_w);
                }
                if (sv.weights.z > 0.0) {
                    sm += bone_matrices[min(bone_base + sv.joints.z, max_bone)] * (sv.weights.z * inv_w);
                }
                if (sv.weights.w > 0.0) {
                    sm += bone_matrices[min(bone_base + sv.joints.w, max_bone)] * (sv.weights.w * inv_w);
                }
                local_pos = (sm * vec4<f32>(local_pos, 1.0)).xyz;
            }
        }
    }

    let model = mat4x4<f32>(inst.model_0, inst.model_1, inst.model_2, inst.model_3);
    let wp = model * vec4<f32>(local_pos, 1.0);
    return sh.light_view_proj * wp;
}
