// High-Speed GPU Instanced 3D Solid Mesh Rasterizer (`PBR` / `ClayMatte` / `CelToon` / `UnlitEmissive` / `TechBlueprint`)
// Upgraded with 2048x2048 9-tap Hardware PCF Soft Directional Shadows, Architectural Crease/Silhouette Ink,
// World-Space Topographic Elevation Contours & 4x MSAA support!

struct CameraUniform {
    view_proj: mat4x4<f32>,
    resolution: vec2<f32>,
    inv_resolution: vec2<f32>,
    focal_px: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

struct Light3D {
    vec_intensity: vec4<f32>, // xyz = dir_to_light (is_point=0) or world_pos (is_point=1), w = intensity
    color_type: vec4<f32>,    // rgb = linear color, w = is_point (0 or 1)
}

struct MeshSceneUniform {
    camera_eye: vec4<f32>,     // xyz = camera world eye, w = shadow_enabled (0 or 1)
    ambient_sky: vec4<f32>,    // rgb = sky ambient, w = light_count
    ambient_ground: vec4<f32>, // rgb = ground bounce, w = fog_density
    fog_params: vec4<f32>,     // rgb = fog_color, w = fog_start
    light_view_proj: mat4x4<f32>,
    lights: array<Light3D, 4>,
}

struct GpuMeshMaterial {
    base_color: vec4<f32>, // rgba
    emissive: vec4<f32>,   // rgb, strength
    pbr: vec4<f32>,        // roughness, metallic, rim_strength, shading_mode
    wire: vec4<f32>,       // wire_r, wire_g, wire_b, wire_overlay_strength
}

struct GpuMeshInstance {
    model_0: vec4<f32>,
    model_1: vec4<f32>,
    model_2: vec4<f32>,
    model_3: vec4<f32>,
    color_tint: vec4<f32>,
    emissive_tint: vec4<f32>,
    flags: vec4<u32>, // x = material_index, y = layer_flags, z = skin_vertex_base_plus_1 (0 = rigid), w = bone_palette_offset
}

struct GpuSkinVertex {
    joints: vec4<u32>,
    weights: vec4<f32>,
}

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(1) @binding(0) var<uniform> scene: MeshSceneUniform;
@group(1) @binding(1) var<storage, read> materials: array<GpuMeshMaterial>;
@group(1) @binding(2) var<storage, read> instances: array<GpuMeshInstance>;
@group(1) @binding(3) var shadow_map: texture_depth_2d;
@group(1) @binding(4) var shadow_sampler: sampler_comparison;
@group(1) @binding(5) var<storage, read> skin_verts: array<GpuSkinVertex>;
@group(1) @binding(6) var<storage, read> bone_matrices: array<mat4x4<f32>>;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) u: f32,
    @location(2) normal: vec3<f32>,
    @location(3) v: f32,
}

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color_tint: vec4<f32>,
    @location(4) emissive_tint: vec4<f32>,
    @location(5) @interpolate(flat) mat_idx: u32,
}

fn mat3_cofactor(m: mat3x3<f32>) -> mat3x3<f32> {
    return mat3x3<f32>(
        cross(m[1], m[2]),
        cross(m[2], m[0]),
        cross(m[0], m[1]),
    );
}

@vertex
fn vs_main(
    in: VsIn,
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VsOut {
    let inst = instances[iid];
    var local_pos = in.position;
    var local_norm = in.normal;

    // Optional GPU linear-blend skinning (zero overhead and bit-identical when inst.flags.z == 0u)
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
                let s3 = mat3x3<f32>(sm[0].xyz, sm[1].xyz, sm[2].xyz);
                local_norm = normalize(mat3_cofactor(s3) * local_norm);
            }
        }
    }

    let model = mat4x4<f32>(inst.model_0, inst.model_1, inst.model_2, inst.model_3);
    let m3 = mat3x3<f32>(inst.model_0.xyz, inst.model_1.xyz, inst.model_2.xyz);
    let normal_mat = mat3_cofactor(m3);

    let wp = (model * vec4<f32>(local_pos, 1.0)).xyz;
    let wn = normalize(normal_mat * local_norm);

    var out: VsOut;
    out.clip_pos = cam.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_normal = wn;
    out.uv = vec2<f32>(in.u, in.v);
    out.color_tint = inst.color_tint;
    out.emissive_tint = inst.emissive_tint;
    out.mat_idx = inst.flags.x;
    return out;
}

const PI: f32 = 3.14159265;

fn d_ggx(ndh: f32, rough: f32) -> f32 {
    let a = rough * rough;
    let a2 = a * a;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(PI * d * d, 1e-5);
}

fn g_schlick(ndv: f32, ndl: f32, rough: f32) -> f32 {
    let k = (rough + 1.0) * (rough + 1.0) * 0.125;
    let gv = ndv / max(ndv * (1.0 - k) + k, 1e-5);
    let gl = ndl / max(ndl * (1.0 - k) + k, 1e-5);
    return gv * gl;
}

// 9-tap hardware-comparison PCF soft shadow sampling (called in uniform control flow!)
fn sample_shadow_pcf(world_pos: vec3<f32>, n: vec3<f32>) -> f32 {
    let biased_pos = world_pos + n * 0.032;
    let lclip = scene.light_view_proj * vec4<f32>(biased_pos, 1.0);
    let ndc = lclip.xyz / max(lclip.w, 1e-5);
    let suv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let z_ref = clamp(ndc.z - 0.0018, 0.0, 1.0);
    let in_bounds = suv.x >= 0.01 && suv.x <= 0.99 && suv.y >= 0.01 && suv.y <= 0.99 && ndc.z >= 0.0 && ndc.z <= 1.0;
    let safe_uv = clamp(suv, vec2<f32>(0.002), vec2<f32>(0.998));

    let texel = 1.0 / 2048.0;
    var sum = 0.0;
    for (var oy = -1; oy <= 1; oy++) {
        for (var ox = -1; ox <= 1; ox++) {
            let off = vec2<f32>(f32(ox), f32(oy)) * texel * 1.45;
            sum += textureSampleCompare(shadow_map, shadow_sampler, safe_uv + off, z_ref);
        }
    }
    let pcf = sum * (1.0 / 9.0);
    return select(1.0, pcf, in_bounds && scene.camera_eye.w > 0.5);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.world_normal);

    // Hoist ALL screen-space derivatives & shadow comparison sampling to uniform control flow!
    let dn = length(dpdx(n)) + length(dpdy(n));
    let bevel_accent = clamp(dn * 1.35, 0.0, 1.0);
    let wp_xz_fw = max(fwidth(in.world_pos.xz), vec2<f32>(1e-4));
    let wp_y_fw = max(fwidth(in.world_pos.y), 1e-4);
    let shadow_vis = sample_shadow_pcf(in.world_pos, n);

    let mtl = materials[in.mat_idx];
    let albedo = mtl.base_color.rgb * in.color_tint.rgb;
    let alpha = mtl.base_color.a * in.color_tint.a;
    let rough = clamp(mtl.pbr.x, 0.04, 1.0);
    let metallic = clamp(mtl.pbr.y, 0.0, 1.0);
    let rim_strength = mtl.pbr.z;
    let shading = u32(mtl.pbr.w + 0.5);

    let v_vec = scene.camera_eye.xyz - in.world_pos;
    let dist = length(v_vec);
    let v = v_vec / max(dist, 1e-4);
    let ndv = max(dot(n, v), 0.001);
    let fresnel_rim = pow(1.0 - ndv, 3.0);

    var color = vec3<f32>(0.0);

    if (shading == 3u) {
        // UnlitEmissive (glowing crimson spires, energy cores, light bars)
        let em = mtl.emissive.rgb * mtl.emissive.w + in.emissive_tint.rgb * in.emissive_tint.w;
        let core = 0.55 + 0.45 * ndv;
        color = max(albedo, vec3<f32>(0.02)) * core + em * (0.75 + 0.55 * fresnel_rim);
    } else {
        let hemi = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
        let ambient = mix(scene.ambient_ground.rgb, scene.ambient_sky.rgb, hemi);
        let light_count = min(u32(scene.ambient_sky.w + 0.5), 4u);

        if (shading == 1u || shading == 4u) {
            // ClayMatte (1) & TechBlueprint (4): Swiss-Tech / Endfield sculptural studio clay with PCF cast shadows
            let ao = clamp(0.64 + 0.36 * hemi - bevel_accent * 0.16, 0.30, 1.05);
            // Subtle cool studio bounce inside cast shadows for architectural depth
            let shadow_ambient_tint = mix(vec3<f32>(0.76, 0.80, 0.88), vec3<f32>(1.0), shadow_vis);
            color = albedo * ambient * ao * shadow_ambient_tint;
            for (var i = 0u; i < light_count; i++) {
                let lt = scene.lights[i];
                var l: vec3<f32>;
                var atten = lt.vec_intensity.w;
                let is_pt = lt.color_type.w > 0.5;
                if (is_pt) {
                    let delta = lt.vec_intensity.xyz - in.world_pos;
                    let d2 = max(dot(delta, delta), 0.15);
                    l = delta * inverseSqrt(d2);
                    atten = atten / (1.0 + d2 * 0.45);
                } else {
                    l = normalize(lt.vec_intensity.xyz);
                }
                let sh_mul = select(1.0, mix(0.14, 1.0, shadow_vis), i == 0u && !is_pt);
                let ndl = max(dot(n, l), 0.0);
                let wrap = clamp((dot(n, l) + 0.18) / 1.18, 0.0, 1.0);
                let h = normalize(l + v);
                let ndh = max(dot(n, h), 0.0);
                let spec = pow(ndh, mix(56.0, 8.0, rough)) * (0.16 + bevel_accent * 0.28) * ndl;
                color += (albedo * wrap * 0.86 + vec3<f32>(spec)) * lt.color_type.rgb * atten * sh_mul;
            }
            color += albedo * fresnel_rim * rim_strength * 0.42;
            color += vec3<f32>(0.065) * bevel_accent * rim_strength;

            if (shading == 4u) {
                // TechBlueprint: world-space XZ architectural grid + topographic elevation contour rings!
                let grid_scale = 1.0;
                let g_coord = abs(fract(in.world_pos.xz * grid_scale - 0.5) - 0.5) / (wp_xz_fw * grid_scale);
                let g_line = 1.0 - min(min(g_coord.x, g_coord.y), 1.0);
                let contour_freq = 4.0;
                let c_coord = abs(fract(in.world_pos.y * contour_freq - 0.5) - 0.5) / (wp_y_fw * contour_freq);
                let c_line = 1.0 - min(c_coord, 1.0);
                let bp_mask = max(g_line * 0.45, c_line * 0.85) * mtl.wire.w;
                color = mix(color, mtl.wire.rgb, clamp(bp_mask, 0.0, 0.92));
            }
        } else if (shading == 2u) {
            // CelToon: crisp 2-band anime shading with cast shadows & rim highlight
            color = albedo * ambient * 0.62;
            for (var i = 0u; i < light_count; i++) {
                let lt = scene.lights[i];
                var l: vec3<f32>;
                var atten = lt.vec_intensity.w;
                let is_pt = lt.color_type.w > 0.5;
                if (is_pt) {
                    let delta = lt.vec_intensity.xyz - in.world_pos;
                    let d2 = max(dot(delta, delta), 0.2);
                    l = delta * inverseSqrt(d2);
                    atten = atten / (1.0 + d2 * 0.5);
                } else {
                    l = normalize(lt.vec_intensity.xyz);
                }
                let sh_mul = select(1.0, smoothstep(0.35, 0.65, shadow_vis), i == 0u && !is_pt);
                let ndl = dot(n, l);
                let band = (smoothstep(0.08, 0.15, ndl) * 0.72 + smoothstep(0.55, 0.62, ndl) * 0.28) * mix(0.22, 1.0, sh_mul);
                color += albedo * band * lt.color_type.rgb * atten * 0.78;
            }
            let toon_rim = smoothstep(0.55, 0.68, 1.0 - ndv) * rim_strength;
            color += mix(albedo, vec3<f32>(1.0), 0.6) * toon_rim * 0.75;
        } else {
            // Pbr: Cook-Torrance GGX metallic-roughness + hardware PCF shadows + studio rim
            let f0 = mix(vec3<f32>(0.04), albedo, metallic);
            color = albedo * (1.0 - metallic * 0.85) * ambient + f0 * ambient * (0.35 + 0.5 * fresnel_rim);
            for (var i = 0u; i < light_count; i++) {
                let lt = scene.lights[i];
                var l: vec3<f32>;
                var atten = lt.vec_intensity.w;
                let is_pt = lt.color_type.w > 0.5;
                if (is_pt) {
                    let delta = lt.vec_intensity.xyz - in.world_pos;
                    let d2 = max(dot(delta, delta), 0.15);
                    l = delta * inverseSqrt(d2);
                    atten = atten / (1.0 + d2 * 0.4);
                } else {
                    l = normalize(lt.vec_intensity.xyz);
                }
                let sh_mul = select(1.0, mix(0.12, 1.0, shadow_vis), i == 0u && !is_pt);
                let ndl = max(dot(n, l), 0.0);
                if (ndl <= 0.0) {
                    continue;
                }
                let h = normalize(l + v);
                let ndh = max(dot(n, h), 0.0);
                let hdv = max(dot(h, v), 0.0);
                let d_term = d_ggx(ndh, rough);
                let g_term = g_schlick(ndv, ndl, rough);
                let f_term = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - hdv, 5.0);
                let spec = (d_term * g_term * f_term) / max(4.0 * ndv * ndl, 1e-4);
                let kd = (vec3<f32>(1.0) - f_term) * (1.0 - metallic);
                color += (kd * albedo / PI + spec) * lt.color_type.rgb * atten * ndl * sh_mul;
            }
            color += mix(vec3<f32>(1.0), albedo, metallic) * fresnel_rim * rim_strength * 0.55;
        }

        color += mtl.emissive.rgb * mtl.emissive.w + in.emissive_tint.rgb * in.emissive_tint.w;
    }

    // Crisp geometric facet-crease, chamfer-edge & Fresnel silhouette ink overlay (non-TechBlueprint).
    // Uses pure screen-space normal derivatives (no UV-diagonal artifacts on quads or cylinder seams!).
    let wire_amt = mtl.wire.w;
    if (wire_amt > 0.005 && shading != 4u) {
        let edge_sharp = smoothstep(0.18, 0.54, bevel_accent);
        let sil_ink = smoothstep(0.76, 0.94, 1.0 - ndv) * 0.58;
        let w_mask = max(edge_sharp * 0.92, sil_ink) * wire_amt;
        color = mix(color, mtl.wire.rgb, clamp(w_mask, 0.0, 1.0));
    }

    // Exponential atmospheric depth fog
    let fog_density = scene.ambient_ground.w;
    if (fog_density > 1e-5) {
        let fog_dist = max(dist - scene.fog_params.w, 0.0);
        let fog_factor = 1.0 - exp(-fog_dist * fog_density);
        color = mix(color, scene.fog_params.rgb, clamp(fog_factor, 0.0, 1.0));
    }

    return vec4<f32>(max(color, vec3<f32>(0.0)), alpha);
}
