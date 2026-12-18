//! Layer 1 High-Speed 3D Solid Mesh Rasterization IR (`PBR` / `ClayMatte` / `CelToon` / `Wireframe`
//! + GPU Instancing + Matte-Breakout Foreground Pass + Procedural PV Geometry Generators).
//!
//! Reuses `RtMesh` (`RtVertex` + `indices`) so any glTF `.glb` or procedural geometry works seamlessly
//! in BOTH 200+ FPS GPU 3D rasterization AND DXR 1.1 hardware ray tracing!

use crate::clock::DeterministicRng;
use crate::color::HdrColor;
use crate::rt::{RtMesh, RtVertex};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

/// Per-vertex linear-blend skinning influence record (`JOINTS_0` + `WEIGHTS_0`, 32 bytes GPU-aligned).
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
#[repr(C)]
pub struct SkinnedVertexExt {
    /// Up to 4 bone indices relative to `MeshInstance3D::skin_palette_offset`.
    pub joints: [u32; 4],
    /// Corresponding normalized blend weights (expected to sum to `1.0`).
    pub weights: [f32; 4],
}

impl Default for SkinnedVertexExt {
    fn default() -> Self {
        Self {
            joints: [0, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }
}

impl SkinnedVertexExt {
    /// Construct from glTF-style `u16` joint indices and `f32` weights (auto-normalizing positive weights).
    #[inline]
    pub fn from_u16(joints: [u16; 4], weights: [f32; 4]) -> Self {
        let sum = weights.iter().copied().filter(|w| *w > 0.0).sum::<f32>();
        let norm = if sum > 1e-6 {
            [
                weights[0].max(0.0) / sum,
                weights[1].max(0.0) / sum,
                weights[2].max(0.0) / sum,
                weights[3].max(0.0) / sum,
            ]
        } else {
            [1.0, 0.0, 0.0, 0.0]
        };
        Self {
            joints: [
                u32::from(joints[0]),
                u32::from(joints[1]),
                u32::from(joints[2]),
                u32::from(joints[3]),
            ],
            weights: norm,
        }
    }

    /// Rigid single-bone attachment (`weight = 1.0` on `joint`).
    #[inline]
    pub const fn rigid(joint: u16) -> Self {
        Self {
            joints: [joint as u32, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }
}

/// Optional per-mesh GPU skinning vertex table paired with an `RtMesh` by `(mesh_id, mesh_version)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshSkinData {
    /// Target `RtMesh::id`.
    pub mesh_id: u64,
    /// Target `RtMesh::version`.
    pub mesh_version: u64,
    /// Per-vertex joint/weight list matching `RtMesh::vertices.len()`.
    pub vertices: Vec<SkinnedVertexExt>,
}

/// Per-vertex morph target (blend shape) delta offsets for facial or mechanical 3D deformation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MorphTarget3D {
    /// Human-readable morph target name (e.g. `"blink"`, `"open_visor"`).
    pub name: String,
    /// Per-vertex object-space position deltas `[dx, dy, dz]`.
    pub position_deltas: Vec<[f32; 3]>,
    /// Optional per-vertex normal deltas `[dx, dy, dz]`.
    #[serde(default)]
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Deterministically evaluate linear blend shapes (`MorphTarget3D`) onto a base `RtMesh`, bumping
/// `version` to `new_version` so GPU vertex caches update cleanly.
pub fn apply_morph_targets(
    base: &RtMesh,
    targets: &[MorphTarget3D],
    weights: &[f32],
    new_version: u64,
) -> RtMesh {
    let mut vertices = base.vertices.clone();
    for (target, &w) in targets.iter().zip(weights.iter()) {
        if w.abs() <= 1e-6 {
            continue;
        }
        for (v, d) in vertices.iter_mut().zip(target.position_deltas.iter()) {
            v.position[0] += d[0] * w;
            v.position[1] += d[1] * w;
            v.position[2] += d[2] * w;
        }
        for (v, d) in vertices.iter_mut().zip(target.normal_deltas.iter()) {
            let n = Vec3::new(
                v.normal[0] + d[0] * w,
                v.normal[1] + d[1] * w,
                v.normal[2] + d[2] * w,
            )
            .normalize_or_zero();
            if n.length_squared() > 0.5 {
                v.normal = n.to_array();
            }
        }
    }
    RtMesh {
        id: base.id,
        version: new_version,
        vertices,
        indices: base.indices.clone(),
    }
}

/// Shading model for 3D rasterized meshes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum MeshShadingMode {
    /// Metallic-roughness microfacet PBR with studio specular & rim lighting.
    #[default]
    Pbr = 0,
    /// Swiss-Tech / brutalist studio matte clay with crisp hemisphere occlusion & sharp bevel contrast.
    ClayMatte = 1,
    /// Stylized 2-band anime cel shading with crisp rim edge light.
    CelToon = 2,
    /// Pure linear HDR emissive unlit material (feeds Kawase Bloom directly).
    UnlitEmissive = 3,
    /// Swiss-Tech topographic elevation contours + anti-aliased world-space XZ blueprint grid over matte clay!
    TechBlueprint = 4,
}

/// Material description for 3D rasterized meshes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MeshMaterial3D {
    /// Linear base albedo color `[r, g, b, a]`.
    pub base_color: [f32; 4],
    /// Linear HDR self-emission `[r, g, b, strength]`.
    pub emissive: [f32; 4],
    /// Microfacet roughness (`0.04..1.0`).
    pub roughness: f32,
    /// Metallic factor (`0.0..1.0`).
    pub metallic: f32,
    /// Edge Fresnel rim highlight intensity (`0.0..2.0`).
    pub rim_strength: f32,
    /// Shading mode (`Pbr` / `ClayMatte` / `CelToon` / `UnlitEmissive`).
    pub shading: MeshShadingMode,
    /// Optional screen-space/barycentric wireframe overlay strength (`0.0..1.0`).
    pub wireframe_overlay: f32,
    /// Wireframe overlay color `[r, g, b]` when `wireframe_overlay > 0`.
    pub wireframe_color: [f32; 3],
}

impl Default for MeshMaterial3D {
    fn default() -> Self {
        Self {
            base_color: [0.85, 0.85, 0.86, 1.0],
            emissive: [0.0, 0.0, 0.0, 0.0],
            roughness: 0.45,
            metallic: 0.05,
            rim_strength: 0.25,
            shading: MeshShadingMode::Pbr,
            wireframe_overlay: 0.0,
            wireframe_color: [0.04, 0.04, 0.05],
        }
    }
}

impl MeshMaterial3D {
    /// Clinical white / matte light-gray brutalist clay material (Endfield / Swiss-Tech aesthetic).
    pub fn clay(color: HdrColor, roughness: f32) -> Self {
        Self {
            base_color: color.to_array(),
            roughness: roughness.clamp(0.08, 1.0),
            metallic: 0.02,
            rim_strength: 0.35,
            shading: MeshShadingMode::ClayMatte,
            ..Default::default()
        }
    }

    /// Brushed/anodized hard-surface metal material for industrial canisters, weapons & frames.
    pub fn metal(color: HdrColor, roughness: f32, metallic: f32) -> Self {
        Self {
            base_color: color.to_array(),
            roughness: roughness.clamp(0.05, 1.0),
            metallic: metallic.clamp(0.0, 1.0),
            rim_strength: 0.55,
            shading: MeshShadingMode::Pbr,
            ..Default::default()
        }
    }

    /// Anime 2-band cel-shaded material.
    pub fn cel(color: HdrColor, rim_strength: f32) -> Self {
        Self {
            base_color: color.to_array(),
            roughness: 0.7,
            metallic: 0.0,
            rim_strength,
            shading: MeshShadingMode::CelToon,
            ..Default::default()
        }
    }

    /// Pure linear HDR emissive material (crystals, laser cores, glowing glyphs).
    pub fn emissive(color: HdrColor, strength: f32) -> Self {
        Self {
            base_color: color.to_array(),
            emissive: [color.r, color.g, color.b, strength.max(0.0)],
            roughness: 0.2,
            metallic: 0.0,
            rim_strength: 0.4,
            shading: MeshShadingMode::UnlitEmissive,
            ..Default::default()
        }
    }

    /// Swiss-Tech architectural blueprint clay with anti-aliased world-space grid & topographic contours.
    pub fn blueprint(base_color: HdrColor, contour_color: HdrColor) -> Self {
        Self {
            base_color: base_color.to_array(),
            roughness: 0.55,
            metallic: 0.02,
            rim_strength: 0.45,
            shading: MeshShadingMode::TechBlueprint,
            wireframe_overlay: 0.85,
            wireframe_color: [contour_color.r, contour_color.g, contour_color.b],
            ..Default::default()
        }
    }

    /// Builder: enable crisp wireframe edges over solid shading.
    #[inline]
    pub fn with_wireframe(mut self, strength: f32, color: HdrColor) -> Self {
        self.wireframe_overlay = strength.clamp(0.0, 1.0);
        self.wireframe_color = [color.r, color.g, color.b];
        self
    }
}

/// Single placed instance of a 3D mesh for GPU instanced rendering.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MeshInstance3D {
    /// Column-major 4x4 world transform.
    pub model: [[f32; 4]; 4],
    /// Per-instance linear color tint multiplier (`[1, 1, 1, 1]` = neutral).
    pub color_tint: [f32; 4],
    /// Per-instance linear emissive boost `[r, g, b, mult]`.
    pub emissive_tint: [f32; 4],
    /// Index into `RasterScene3D::materials`.
    pub material_index: u32,
    /// Render layer (`<= 0` = main 3D depth pass behind 2D HUD; `> 0` = Matte-Breakout 3D pass
    /// rendered *above* 2D letterbox bars & matte frames with its own crisp depth buffer!).
    pub layer: i32,
    /// Optional starting index into `RasterScene3D::bone_matrices` enabling GPU linear-blend skinning
    /// (`None` = unskinned rigid mesh with zero skinning overhead).
    #[serde(default)]
    pub skin_palette_offset: Option<u32>,
}

impl MeshInstance3D {
    /// Create a main-pass 3D mesh instance (`layer = 0`).
    #[inline]
    pub fn new(model: Mat4, material_index: u32) -> Self {
        Self {
            model: model.to_cols_array_2d(),
            color_tint: [1.0, 1.0, 1.0, 1.0],
            emissive_tint: [0.0, 0.0, 0.0, 0.0],
            material_index,
            layer: 0,
            skin_palette_offset: None,
        }
    }

    /// Enable GPU linear-blend skinning reading bone matrices starting at `palette_offset` in
    /// `RasterScene3D::bone_matrices`.
    #[inline]
    pub fn with_skin_palette(mut self, palette_offset: u32) -> Self {
        self.skin_palette_offset = Some(palette_offset);
        self
    }

    /// Mark this instance for the **Matte-Breakout 3D Foreground Pass** (`layer = 1`),
    /// allowing 3D canisters, weapons, or crystals to physically protrude over black letterbox bars!
    #[inline]
    pub fn as_matte_breakout(mut self) -> Self {
        self.layer = 1;
        self
    }

    /// Apply a per-instance linear color tint multiplier.
    #[inline]
    pub fn with_tint(mut self, tint: HdrColor) -> Self {
        self.color_tint = tint.to_array();
        self
    }

    /// Apply a per-instance emissive glow override/boost.
    #[inline]
    pub fn with_emissive(mut self, color: HdrColor, strength: f32) -> Self {
        self.emissive_tint = [color.r, color.g, color.b, strength.max(0.0)];
        self
    }
}

/// Instanced draw batch referencing a single cached `RtMesh` by `(mesh_id, mesh_version)`.
#[derive(Debug, Clone)]
pub struct MeshBatch3D {
    /// Matches `RtMesh::id` in `RasterScene3D::meshes`.
    pub mesh_id: u64,
    /// Matches `RtMesh::version` (bump only when vertices change).
    pub mesh_version: u64,
    /// One or thousands of transforms rendered in a single instanced GPU draw call.
    pub instances: Vec<MeshInstance3D>,
}

/// Directional or point light illuminating `RasterScene3D`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SceneLight3D {
    /// Normalized direction *toward* the light (`is_point = false`), or world position (`is_point = true`).
    pub vector: [f32; 3],
    /// Light intensity multiplier.
    pub intensity: f32,
    /// Linear RGB light color.
    pub color: [f32; 3],
    /// `0.0` = directional studio/sun light, `1.0` = inverse-square point light.
    pub is_point: f32,
}

impl SceneLight3D {
    /// Create a directional studio/key/rim light pointing *from* `dir_to_light`.
    #[inline]
    pub fn directional(dir_to_light: Vec3, color: HdrColor, intensity: f32) -> Self {
        let d = dir_to_light.normalize_or_zero();
        Self {
            vector: d.to_array(),
            intensity: intensity.max(0.0),
            color: [color.r, color.g, color.b],
            is_point: 0.0,
        }
    }

    /// Create a world-space point light (for crimson spires, prisms, or accent cores).
    #[inline]
    pub fn point(position: Vec3, color: HdrColor, intensity: f32) -> Self {
        Self {
            vector: position.to_array(),
            intensity: intensity.max(0.0),
            color: [color.r, color.g, color.b],
            is_point: 1.0,
        }
    }
}

/// Complete high-speed 3D solid mesh rasterization scene attached to `FramePlan`.
#[derive(Debug, Clone)]
pub struct RasterScene3D {
    /// Mesh assets cached on GPU by `(id, version)`.
    pub meshes: Vec<RtMesh>,
    /// Material table indexed by `MeshInstance3D::material_index`.
    pub materials: Vec<MeshMaterial3D>,
    /// Instanced draw batches (`layer <= 0` renders in Main 3D; `layer > 0` renders in Matte-Breakout 3D).
    pub batches: Vec<MeshBatch3D>,
    /// Up to 4 directional/point lights.
    pub lights: Vec<SceneLight3D>,
    /// Hemisphere sky ambient color (linear RGB).
    pub ambient_sky: [f32; 3],
    /// Hemisphere ground bounce ambient color (linear RGB).
    pub ambient_ground: [f32; 3],
    /// Exponential distance fog color (linear RGB).
    pub fog_color: [f32; 3],
    /// Exponential distance fog density (`0.0` disables fog).
    pub fog_density: f32,
    /// Fog start distance from camera in world units.
    pub fog_start: f32,
    /// Optional per-mesh skinning vertex tables (`JOINTS_0` + `WEIGHTS_0`) for rigged 3D characters.
    pub skin_meshes: Vec<MeshSkinData>,
    /// Global column-major `4×4` bone palette matrices (`joint_global * inverse_bind_matrix`) indexed
    /// by `MeshInstance3D::skin_palette_offset + joint_index`.
    pub bone_matrices: Vec<[[f32; 4]; 4]>,
}

impl Default for RasterScene3D {
    fn default() -> Self {
        Self {
            meshes: Vec::new(),
            materials: Vec::new(),
            batches: Vec::new(),
            lights: vec![
                SceneLight3D::directional(Vec3::new(0.55, 0.85, 0.65), HdrColor::WHITE, 2.2),
                SceneLight3D::directional(
                    Vec3::new(-0.7, 0.35, -0.5),
                    HdrColor::new(0.75, 0.85, 1.0, 1.0),
                    0.9,
                ),
            ],
            ambient_sky: [0.34, 0.36, 0.40],
            ambient_ground: [0.10, 0.11, 0.13],
            fog_color: [0.02, 0.02, 0.025],
            fog_density: 0.0,
            fog_start: 4.0,
            skin_meshes: Vec::new(),
            bone_matrices: Vec::new(),
        }
    }
}

// ============================================================================
// Procedural PV 3D Geometry Generators (Displaced Terrain, Beveled Monoliths,
// Industrial Bio-Containment Canisters, Curved Piano Bridge)
// ============================================================================

fn hash2(ix: i32, iz: i32, seed: u32) -> f32 {
    let mut n = (ix.wrapping_mul(374_761_393))
        .wrapping_add(iz.wrapping_mul(668_265_263))
        .wrapping_add((seed as i32).wrapping_mul(1_442_695_041)) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn value_noise_2d(x: f32, z: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iz = z.floor() as i32;
    let fx = x - ix as f32;
    let fz = z - iz as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uz = fz * fz * (3.0 - 2.0 * fz);
    let a = hash2(ix, iz, seed);
    let b = hash2(ix + 1, iz, seed);
    let c = hash2(ix, iz + 1, seed);
    let d = hash2(ix + 1, iz + 1, seed);
    (a + (b - a) * ux) + ((c + (d - c) * ux) - (a + (b - a) * ux)) * uz
}

fn ridged_fbm(x: f32, z: f32, seed: u32) -> f32 {
    let mut sum = 0.0f32;
    let mut amp = 0.55f32;
    let mut freq = 1.0f32;
    for oct in 0..5u32 {
        let n = value_noise_2d(x * freq, z * freq, seed.wrapping_add(oct * 97));
        let ridge = 1.0 - (n * 2.0 - 1.0).abs();
        sum += ridge * ridge * amp;
        freq *= 2.08;
        amp *= 0.50;
    }
    sum
}

impl RtMesh {
    /// Procedural jagged impact-crater heightmap terrain with sharp geological ridges & outward CCW normals
    /// (Swiss-Tech / Endfield tactical crater aesthetic).
    #[allow(clippy::too_many_arguments)]
    pub fn displaced_crater_terrain(
        id: u64,
        size_x: f32,
        size_z: f32,
        grid_n: u32,
        height_scale: f32,
        crater_radius: f32,
        crater_depth: f32,
        seed: u32,
    ) -> Self {
        let n = grid_n.clamp(12, 160) as usize;
        let stride = n + 1;
        let mut heights = vec![0.0f32; stride * stride];
        let mut positions = vec![Vec3::ZERO; stride * stride];

        let hx = size_x * 0.5;
        let hz = size_z * 0.5;
        let max_r = hx.min(hz).max(0.1);

        for gz in 0..stride {
            let vz = gz as f32 / n as f32;
            let z = (vz - 0.5) * size_z;
            for gx in 0..stride {
                let vx = gx as f32 / n as f32;
                let x = (vx - 0.5) * size_x;
                let r = (x * x + z * z).sqrt();

                // Irregular radial mask so the terrain floats cleanly as a jagged island in void
                let angle = z.atan2(x);
                let edge_warp = 0.78 + 0.22 * value_noise_2d(angle.cos() * 2.4 + 3.0, angle.sin() * 2.4 + 3.0, seed + 17);
                let edge_falloff = (1.0 - (r / (max_r * edge_warp)).powf(3.2)).clamp(0.0, 1.0);

                // Ridged geological terrain + central impact crater bowl + raised ejecta rim
                let ridge = ridged_fbm(x * 0.85, z * 0.85, seed) * height_scale;
                let cr_norm = r / crater_radius.max(0.15);
                let bowl = if cr_norm < 1.0 {
                    -crater_depth * (1.0 - cr_norm * cr_norm).powf(1.3)
                } else {
                    0.0
                };
                let rim = (-(cr_norm - 1.08).powi(2) * 5.5).exp() * (crater_depth * 0.85);

                let y = (ridge + bowl + rim) * edge_falloff - (1.0 - edge_falloff) * 0.65;
                heights[gz * stride + gx] = y;
                positions[gz * stride + gx] = Vec3::new(x, y, z);
            }
        }

        // Compute crisp smoothed outward (+Y) normals via central differences
        let mut vertices = Vec::with_capacity(stride * stride);
        for gz in 0..stride {
            for gx in 0..stride {
                let p = positions[gz * stride + gx];
                let xl = positions[gz * stride + gx.saturating_sub(1)];
                let xr = positions[gz * stride + (gx + 1).min(n)];
                let zd = positions[gz.saturating_sub(1) * stride + gx];
                let zu = positions[(gz + 1).min(n) * stride + gx];
                let dx = xr - xl;
                let dz = zu - zd;
                // Right-handed +Y normal: dz × dx points upward (+Y) when z increases forward!
                let mut normal = dz.cross(dx).normalize_or_zero();
                if normal.y < 0.0 || normal.length_squared() < 0.5 {
                    normal = Vec3::Y;
                }
                vertices.push(RtVertex {
                    position: p.to_array(),
                    u: gx as f32 / n as f32,
                    normal: normal.to_array(),
                    v: gz as f32 / n as f32,
                });
            }
        }

        let mut indices = Vec::with_capacity(n * n * 6);
        for gz in 0..n {
            for gx in 0..n {
                let i00 = (gz * stride + gx) as u32;
                let i10 = (gz * stride + gx + 1) as u32;
                let i01 = ((gz + 1) * stride + gx) as u32;
                let i11 = ((gz + 1) * stride + gx + 1) as u32;
                // CCW winding facing +Y (since +Z points toward viewer and +X points right):
                // (i00 -> i01 -> i11) has (0,+dz) x (+dx,+dz) = (+Y)!
                indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
            }
        }

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }

    /// Hard-surface beveled architectural monolith / voxel block with crisp faceted specular bevels.
    pub fn beveled_monolith(id: u64, half: Vec3, bevel: f32) -> Self {
        let hx = half.x.abs().max(0.02);
        let hy = half.y.abs().max(0.02);
        let hz = half.z.abs().max(0.02);
        let b = bevel.clamp(0.0, hx.min(hy).min(hz) * 0.35);
        if b < 1e-4 {
            return Self::box_mesh(id, half);
        }

        // Build clean 26-face chamfered box (6 main faces + 12 edge bevels + 8 corner triangles)
        let mut vertices = Vec::with_capacity(96);
        let mut indices = Vec::with_capacity(144);

        let mut push_quad = |a: Vec3, b_pt: Vec3, c: Vec3, d: Vec3| {
            let mut n = (b_pt - a).cross(c - a);
            if n.length_squared() < 1e-10 {
                return;
            }
            let centroid = (a + b_pt + c + d) * 0.25;
            let (q0, q1, q2, q3) = if n.dot(centroid) < 0.0 {
                n = -n;
                (a, d, c, b_pt)
            } else {
                (a, b_pt, c, d)
            };
            let n = n.normalize();
            let base = vertices.len() as u32;
            for (pt, uv) in [
                (q0, [0.0, 0.0]),
                (q1, [1.0, 0.0]),
                (q2, [1.0, 1.0]),
                (q3, [0.0, 1.0]),
            ] {
                vertices.push(RtVertex {
                    position: pt.to_array(),
                    u: uv[0],
                    normal: n.to_array(),
                    v: uv[1],
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };

        let ix = hx - b;
        let iy = hy - b;
        let iz = hz - b;

        // 6 inset main faces
        for &sx in &[-1.0f32, 1.0] {
            push_quad(
                Vec3::new(sx * hx, -iy, -iz),
                Vec3::new(sx * hx, iy, -iz),
                Vec3::new(sx * hx, iy, iz),
                Vec3::new(sx * hx, -iy, iz),
            );
        }
        for &sy in &[-1.0f32, 1.0] {
            push_quad(
                Vec3::new(-ix, sy * hy, -iz),
                Vec3::new(ix, sy * hy, -iz),
                Vec3::new(ix, sy * hy, iz),
                Vec3::new(-ix, sy * hy, iz),
            );
        }
        for &sz in &[-1.0f32, 1.0] {
            push_quad(
                Vec3::new(-ix, -iy, sz * hz),
                Vec3::new(ix, -iy, sz * hz),
                Vec3::new(ix, iy, sz * hz),
                Vec3::new(-ix, iy, sz * hz),
            );
        }

        // 12 chamfered edge strips
        for &sy in &[-1.0f32, 1.0] {
            for &sz in &[-1.0f32, 1.0] {
                push_quad(
                    Vec3::new(-ix, sy * hy, sz * iz),
                    Vec3::new(ix, sy * hy, sz * iz),
                    Vec3::new(ix, sy * iy, sz * hz),
                    Vec3::new(-ix, sy * iy, sz * hz),
                );
            }
        }
        for &sx in &[-1.0f32, 1.0] {
            for &sz in &[-1.0f32, 1.0] {
                push_quad(
                    Vec3::new(sx * hx, -iy, sz * iz),
                    Vec3::new(sx * hx, iy, sz * iz),
                    Vec3::new(sx * ix, iy, sz * hz),
                    Vec3::new(sx * ix, -iy, sz * hz),
                );
            }
        }
        for &sx in &[-1.0f32, 1.0] {
            for &sy in &[-1.0f32, 1.0] {
                push_quad(
                    Vec3::new(sx * hx, sy * iy, -iz),
                    Vec3::new(sx * hx, sy * iy, iz),
                    Vec3::new(sx * ix, sy * hy, iz),
                    Vec3::new(sx * ix, sy * hy, -iz),
                );
            }
        }

        // 8 corner bevel triangles
        let mut push_tri = |a: Vec3, b_pt: Vec3, c: Vec3| {
            let mut n = (b_pt - a).cross(c - a);
            if n.length_squared() < 1e-10 {
                return;
            }
            let centroid = (a + b_pt + c) / 3.0;
            let (p1, p2) = if n.dot(centroid) < 0.0 {
                n = -n;
                (c, b_pt)
            } else {
                (b_pt, c)
            };
            let n = n.normalize();
            let base = vertices.len() as u32;
            for (pt, uv) in [(a, [0.0, 0.0]), (p1, [1.0, 0.0]), (p2, [0.5, 1.0])] {
                vertices.push(RtVertex {
                    position: pt.to_array(),
                    u: uv[0],
                    normal: n.to_array(),
                    v: uv[1],
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        };
        for &sx in &[-1.0f32, 1.0] {
            for &sy in &[-1.0f32, 1.0] {
                for &sz in &[-1.0f32, 1.0] {
                    push_tri(
                        Vec3::new(sx * hx, sy * iy, sz * iz),
                        Vec3::new(sx * ix, sy * hy, sz * iz),
                        Vec3::new(sx * ix, sy * iy, sz * hz),
                    );
                }
            }
        }

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }

    /// Detailed hard-surface industrial `Bio-Containment Module` (`B.C.M`) canister lathe mesh
    /// with flanged caps, recessed ribbed cylinder waist, and top valve collar.
    pub fn containment_canister(id: u64, radius: f32, height: f32, segs: u32) -> Self {
        let s = segs.clamp(12, 64) as usize;
        let r = radius.max(0.05);
        let h = height.max(0.2);

        // Lathe profile (radius_ratio, y_norm in [-0.5, 0.5]) from bottom cap to top cap
        let profile: &[(f32, f32)] = &[
            (0.001, -0.50),
            (0.84, -0.50),
            (0.96, -0.46),
            (1.00, -0.42),
            (1.00, -0.32),
            (0.88, -0.29),
            (0.88, -0.24),
            (0.96, -0.22),
            (0.96, 0.22),
            (0.88, 0.24),
            (0.88, 0.29),
            (1.00, 0.32),
            (1.00, 0.42),
            (0.92, 0.46),
            (0.52, 0.46),
            (0.48, 0.50),
            (0.001, 0.50),
        ];

        let mut vertices = Vec::with_capacity(profile.len() * (s + 1));
        let mut indices = Vec::with_capacity((profile.len() - 1) * s * 6);

        for (pi, &(rr, yn)) in profile.iter().enumerate() {
            let rad = rr * r;
            let y = yn * h;
            let prev = profile[pi.saturating_sub(1)];
            let next = profile[(pi + 1).min(profile.len() - 1)];
            let dr = (next.0 - prev.0) * r;
            let dy = (next.1 - prev.1) * h;
            // Outward 2D normal of lathe curve (r(t), y(t)): (dy, -dr)
            let nr = dy;
            let ny = -dr;
            let nlen = (nr * nr + ny * ny).sqrt().max(1e-5);
            let (nr, ny) = (nr / nlen, ny / nlen);

            for si in 0..=s {
                let u = si as f32 / s as f32;
                let a = u * TAU;
                let (sa, ca) = a.sin_cos();
                let pos = Vec3::new(ca * rad, y, sa * rad);
                let mut normal = Vec3::new(ca * nr, ny, sa * nr).normalize_or_zero();
                if pi == 0 {
                    normal = Vec3::NEG_Y;
                } else if pi == profile.len() - 1 {
                    normal = Vec3::Y;
                }
                vertices.push(RtVertex {
                    position: pos.to_array(),
                    u,
                    normal: normal.to_array(),
                    v: yn + 0.5,
                });
            }
        }

        let ring = (s + 1) as u32;
        for pi in 0..(profile.len() - 1) as u32 {
            for si in 0..s as u32 {
                let i00 = pi * ring + si;
                let i10 = i00 + 1;
                let i01 = (pi + 1) * ring + si;
                let i11 = i01 + 1;
                // Outward CCW winding around +Y axis when angle advances in (+X -> +Z)
                indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
            }
        }

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }

    /// Curved 3D spiral piano-key viaduct bridge (`Testify`-style procedural spline geometry).
    pub fn spline_piano_ribbon(
        id: u64,
        key_count: u32,
        radius: f32,
        arc_rad: f32,
        rise_y: f32,
    ) -> Self {
        let count = key_count.clamp(8, 128);
        let key_base = Self::box_mesh(0, Vec3::new(0.45, 0.055, 0.14));
        let mut vertices = Vec::with_capacity(count as usize * key_base.vertices.len());
        let mut indices = Vec::with_capacity(count as usize * key_base.indices.len());
        let mut rng = DeterministicRng::from_seed(id ^ 0x51A0_CAFE);

        for i in 0..count {
            let u = i as f32 / (count - 1).max(1) as f32;
            let a = (u - 0.5) * arc_rad;
            let y = (u - 0.5) * rise_y + (u * TAU * 1.5).sin() * 0.25;
            let pos = Vec3::new(a.cos() * radius, y, a.sin() * radius);
            let jitter_y = (rng.next_f32() - 0.5) * 0.03;
            let mat = Mat4::from_translation(pos + Vec3::new(0.0, jitter_y, 0.0))
                * Mat4::from_rotation_y(-a)
                * Mat4::from_rotation_z((u - 0.5) * 0.35);

            let base_v = vertices.len() as u32;
            for v in &key_base.vertices {
                let p = mat.transform_point3(Vec3::from(v.position));
                let n = mat.transform_vector3(Vec3::from(v.normal)).normalize_or_zero();
                vertices.push(RtVertex {
                    position: p.to_array(),
                    u: v.u,
                    normal: n.to_array(),
                    v: v.v,
                });
            }
            for &idx in &key_base.indices {
                indices.push(base_v + idx);
            }
        }

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }

    /// Sharp flat-faceted brutalist icosahedron / geodesic polyhedron (`subdivisions: 0..=2`).
    /// Emits crisp per-face normals & barycentric-friendly triangle UVs for razor wireframe overlays!
    pub fn geodesic_icosahedron(id: u64, radius: f32, subdivisions: u32) -> Self {
        let r = radius.max(0.05);
        let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
        let base_verts: Vec<Vec3> = [
            Vec3::new(-1.0, phi, 0.0),
            Vec3::new(1.0, phi, 0.0),
            Vec3::new(-1.0, -phi, 0.0),
            Vec3::new(1.0, -phi, 0.0),
            Vec3::new(0.0, -1.0, phi),
            Vec3::new(0.0, 1.0, phi),
            Vec3::new(0.0, -1.0, -phi),
            Vec3::new(0.0, 1.0, -phi),
            Vec3::new(phi, 0.0, -1.0),
            Vec3::new(phi, 0.0, 1.0),
            Vec3::new(-phi, 0.0, -1.0),
            Vec3::new(-phi, 0.0, 1.0),
        ]
        .into_iter()
        .map(Vec3::normalize)
        .collect();

        let mut tris: Vec<[Vec3; 3]> = [
            [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
            [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
            [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
            [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
        ]
        .into_iter()
        .map(|[a, b, c]| [base_verts[a], base_verts[b], base_verts[c]])
        .collect();

        for _ in 0..subdivisions.min(2) {
            let mut next = Vec::with_capacity(tris.len() * 4);
            for [a, b, c] in tris {
                let ab = (a + b).normalize();
                let bc = (b + c).normalize();
                let ca = (c + a).normalize();
                next.push([a, ab, ca]);
                next.push([b, bc, ab]);
                next.push([c, ca, bc]);
                next.push([ab, bc, ca]);
            }
            tris = next;
        }

        let mut vertices = Vec::with_capacity(tris.len() * 3);
        let mut indices = Vec::with_capacity(tris.len() * 3);
        for [a, b, c] in tris {
            let pa = a * r;
            let pb = b * r;
            let pc = c * r;
            let mut n = (pb - pa).cross(pc - pa).normalize_or_zero();
            let centroid = (pa + pb + pc) * (1.0 / 3.0);
            let (p0, p1, p2) = if n.dot(centroid) < 0.0 {
                n = -n;
                (pa, pc, pb)
            } else {
                (pa, pb, pc)
            };
            let base = vertices.len() as u32;
            vertices.push(RtVertex { position: p0.to_array(), u: 0.0, normal: n.to_array(), v: 0.0 });
            vertices.push(RtVertex { position: p1.to_array(), u: 1.0, normal: n.to_array(), v: 0.0 });
            vertices.push(RtVertex { position: p2.to_array(), u: 0.0, normal: n.to_array(), v: 1.0 });
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }

    /// 3D Architectural Gyroscope / Celestial Astrolabe (`rings` orthogonal chamfered rings + struts).
    pub fn gyro_astrolabe(id: u64, outer_radius: f32, ring_thickness: f32, rings: u32) -> Self {
        let r_out = outer_radius.max(0.25);
        let thick = ring_thickness.clamp(0.02, r_out * 0.2);
        let ring_count = rings.clamp(1, 4);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        let append_mesh = |verts: &mut Vec<RtVertex>, idxs: &mut Vec<u32>, src: &RtMesh, xf: Mat4| {
            let base = verts.len() as u32;
            for v in &src.vertices {
                let p = xf.transform_point3(Vec3::from(v.position));
                let n = xf.transform_vector3(Vec3::from(v.normal)).normalize_or_zero();
                verts.push(RtVertex {
                    position: p.to_array(),
                    u: v.u,
                    normal: n.to_array(),
                    v: v.v,
                });
            }
            for &ix in &src.indices {
                idxs.push(base + ix);
            }
        };

        let rots = [
            Mat4::IDENTITY,
            Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_rotation_z(0.32),
            Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2) * Mat4::from_rotation_y(-0.38),
            Mat4::from_rotation_x(0.785) * Mat4::from_rotation_y(0.785),
        ];

        for ri in 0..ring_count as usize {
            let rad = r_out * (1.0 - ri as f32 * 0.16);
            let ring_mesh = Self::torus(0, rad, thick * (1.0 - ri as f32 * 0.12), 48, 8);
            append_mesh(&mut vertices, &mut indices, &ring_mesh, rots[ri % rots.len()]);
        }

        // Precision cross-axis architectural struts connecting the outer ring
        let strut_x = Self::beveled_monolith(0, Vec3::new(r_out * 0.96, thick * 0.55, thick * 0.55), thick * 0.12);
        let strut_z = Self::beveled_monolith(0, Vec3::new(thick * 0.55, thick * 0.55, r_out * 0.96), thick * 0.12);
        append_mesh(&mut vertices, &mut indices, &strut_x, Mat4::IDENTITY);
        append_mesh(&mut vertices, &mut indices, &strut_z, Mat4::IDENTITY);

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }

    /// Brutalist tiered architectural monolith / ziggurat sculpture (`steps` in `2..=6`).
    pub fn stepped_monolith(id: u64, half: Vec3, steps: u32) -> Self {
        let s = steps.clamp(2, 6);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let total_h = (half.y * 2.0).max(0.2);
        let tier_h = total_h / s as f32;

        for i in 0..s {
            let u = i as f32 / (s - 1).max(1) as f32;
            let shrink = 1.0 - u * 0.48;
            let tier_half = Vec3::new(
                (half.x * shrink).max(0.05),
                (tier_h * 0.49).max(0.03),
                (half.z * shrink).max(0.05),
            );
            let y = -half.y + (i as f32 + 0.5) * tier_h;
            let slab = Self::beveled_monolith(0, tier_half, (tier_half.min_element() * 0.12).min(0.06));
            let base = vertices.len() as u32;
            for v in &slab.vertices {
                vertices.push(RtVertex {
                    position: [v.position[0], v.position[1] + y, v.position[2]],
                    u: v.u,
                    normal: v.normal,
                    v: v.v,
                });
            }
            for &ix in &slab.indices {
                indices.push(base + ix);
            }
        }

        Self {
            id,
            version: 1,
            vertices,
            indices,
        }
    }
}
