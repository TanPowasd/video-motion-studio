//! Declarative AI-native 3D Modeling, Rigging & Animation IR (`.vm3d.json` / `<Model3D>`).
//!
//! Aligns 1:1 with `@vmotion/sdk` (`v2/sdk/index.d.ts`) and `v2/skills/vmotion/SKILL.md` while
//! staying ergonomic for both external AI JSON authoring and Rust callers.

use crate::error::{Model3DError, Model3DResult};
pub use crate::schema_geo::{
    AutoUvProjection, Axis3D, MeshModifierSpec, ParametricGeometrySpec, PrimitiveShape3D, SdfNode,
    SdfNodeSpec, SdfScale, SdfVolumeSpec, SubdivideAlgorithm,
};
pub use crate::schema_rig::{
    AnimKey3D, AnimValue3D, AnimationClipSpec, AutoSkinMethod, AutoSkinSpec, BeatOscillationSpec,
    BlenderExportOptions, BoneSpec, Easing3D, Model3DAnimTrackSpec, Model3DAnimationSpec,
    Model3DCameraSpec, ModelCameraSpec, ModelLightSpec, MorphTargetMode, MorphTargetSpec,
    RigConstraintSpec, SkeletonSpec,
};
pub use crate::starter::starter_mecha_bot_model;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use vmotion_core::{HdrColor, MeshMaterial3D, MeshShadingMode};

/// Current `.vm3d.json` schema version.
pub const MODEL3D_SCHEMA_VERSION: u32 = 1;

/// Linear HDR RGBA color or sRGB hex literal (`"#E11D48"`, `[r, g, b]`, or `[r, g, b, a]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Color3DSpec {
    /// Explicit linear RGBA `[r, g, b, a]`.
    Rgba([f32; 4]),
    /// Explicit linear RGB `[r, g, b]` (`alpha = 1.0`).
    Rgb([f32; 3]),
    /// sRGB hex string (`"#RRGGBB"` or `"#RRGGBBAA"`), converted to linear light.
    Hex(String),
}

impl Default for Color3DSpec {
    fn default() -> Self {
        Self::Rgba([0.85, 0.85, 0.86, 1.0])
    }
}

impl Color3DSpec {
    /// Construct from an sRGB hex string literal.
    pub fn hex(s: impl Into<String>) -> Self {
        Self::Hex(s.into())
    }

    /// Convert to linear-light `HdrColor` (falls back to white on malformed hex without panicking).
    pub fn to_hdr(&self) -> HdrColor {
        match self {
            Self::Rgba([r, g, b, a]) => HdrColor::new(
                sanitize_finite(*r, 1.0),
                sanitize_finite(*g, 1.0),
                sanitize_finite(*b, 1.0),
                sanitize_finite(*a, 1.0).clamp(0.0, 1.0),
            ),
            Self::Rgb([r, g, b]) => HdrColor::new(
                sanitize_finite(*r, 1.0),
                sanitize_finite(*g, 1.0),
                sanitize_finite(*b, 1.0),
                1.0,
            ),
            Self::Hex(s) => HdrColor::from_hex(s).unwrap_or(HdrColor::WHITE),
        }
    }
}

/// Sanitize a float to avoid NaN/Inf propagation from user JSON.
#[inline]
pub(crate) fn sanitize_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Procedural PBR texture pattern baked into embedded PNG during `.glb` export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProceduralTextureKind {
    /// Architectural hairline grid pattern.
    #[default]
    Grid,
    /// Anisotropic brushed metal streaks.
    BrushedMetal,
    /// Deterministic value-noise micro-surface variation.
    #[serde(alias = "noise")]
    NoiseBump,
    /// Industrial hazard/accent stripes.
    Stripes,
    /// Sci-fi hull panel seams with corner rivets.
    #[serde(alias = "panel")]
    PanelSeams,
    /// Classic high-contrast calibration checker.
    Checker,
}

/// Declarative procedural texture specification baked into a deterministic PNG image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProceduralTextureSpec {
    /// Pattern generator kind.
    pub kind: ProceduralTextureKind,
    /// Pattern UV tiling/frequency multiplier (default `4.0`).
    #[serde(default = "default_tex_scale")]
    pub scale: f32,
    /// Primary pattern color.
    #[serde(default)]
    pub color_a: Option<Color3DSpec>,
    /// Secondary pattern/seam color.
    #[serde(default)]
    pub color_b: Option<Color3DSpec>,
    /// Square PNG texture size in pixels (`16..=512`, default `128`).
    #[serde(default = "default_tex_res")]
    pub resolution: u32,
}

/// PBR material specification supporting glTF 2.0 extensions (`transmission`, `ior`, `emissive_strength`)
/// and optional baked procedural PNG textures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model3DMaterialSpec {
    /// Optional name/id when authored inside a JSON array.
    #[serde(default, skip_serializing_if = "Option::is_none", alias = "id")]
    pub name: Option<String>,
    /// Linear/hex albedo color.
    #[serde(default = "default_base_color")]
    pub base_color: Color3DSpec,
    /// Metallic factor in `[0, 1]`.
    #[serde(default = "default_metallic")]
    pub metallic: f32,
    /// Perceptual roughness in `[0.04, 1.0]`.
    #[serde(default = "default_roughness")]
    pub roughness: f32,
    /// Optional linear/hex self-emission color.
    #[serde(default)]
    pub emissive: Option<Color3DSpec>,
    /// HDR emissive strength multiplier (`KHR_materials_emissive_strength`, default `1.0`).
    #[serde(default = "default_one")]
    pub emissive_strength: f32,
    /// Optical glass transmission factor (`KHR_materials_transmission`, `0..1`).
    #[serde(default)]
    pub transmission: f32,
    /// Dielectric index of refraction (`KHR_materials_ior`, default `1.5`).
    #[serde(default = "default_ior")]
    pub ior: f32,
    /// Real-time Vmotion raster shading model.
    #[serde(default)]
    pub shading: MeshShadingMode,
    /// Disable backface culling for thin shells/fins.
    #[serde(default)]
    pub double_sided: bool,
    /// Optional procedural texture baked into an embedded PNG on `.glb` export.
    #[serde(default)]
    pub procedural_texture: Option<ProceduralTextureSpec>,
}

/// Alias matching the prompt's material type name.
pub type PbrMaterial3DSpec = Model3DMaterialSpec;

impl Default for Model3DMaterialSpec {
    fn default() -> Self {
        Self {
            name: None,
            base_color: default_base_color(),
            metallic: default_metallic(),
            roughness: default_roughness(),
            emissive: None,
            emissive_strength: 1.0,
            transmission: 0.0,
            ior: 1.5,
            shading: MeshShadingMode::Pbr,
            double_sided: false,
            procedural_texture: None,
        }
    }
}

impl Model3DMaterialSpec {
    /// Convert into Vmotion Layer 1 `MeshMaterial3D` for GPU rasterization.
    pub fn to_raster_material(&self) -> MeshMaterial3D {
        let base = self.base_color.to_hdr();
        let em = self.emissive.as_ref().map(Color3DSpec::to_hdr);
        let strength = sanitize_finite(self.emissive_strength, 1.0).max(0.0);
        let emissive = match em {
            Some(c) if strength > 0.0 => [c.r, c.g, c.b, strength],
            _ => [0.0, 0.0, 0.0, 0.0],
        };
        let trans = sanitize_finite(self.transmission, 0.0).clamp(0.0, 1.0);
        let alpha = if trans > 0.0 {
            (base.a * (1.0 - trans * 0.55)).clamp(0.25, 1.0)
        } else {
            base.a
        };
        MeshMaterial3D {
            base_color: [base.r, base.g, base.b, alpha],
            emissive,
            roughness: sanitize_finite(self.roughness, 0.4).clamp(0.04, 1.0),
            metallic: sanitize_finite(self.metallic, 0.1).clamp(0.0, 1.0),
            rim_strength: if trans > 0.1 {
                0.85
            } else {
                0.35 + self.metallic.clamp(0.0, 1.0) * 0.35
            },
            shading: self.shading,
            wireframe_overlay: 0.0,
            wireframe_color: [0.04, 0.04, 0.05],
        }
    }
}

/// Single parametric or SDF-sculpted part/node inside a `Model3DSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model3DNodeSpec {
    /// Unique stable node identifier.
    pub id: String,
    /// Optional parent node identifier for hierarchical transforms.
    #[serde(default)]
    pub parent: Option<String>,
    /// Material key in `Model3DSpec::materials`.
    #[serde(default)]
    pub material: Option<String>,
    /// Local translation `[x, y, z]`.
    #[serde(default)]
    pub position: [f32; 3],
    /// Local XYZ Euler rotation in radians.
    #[serde(default)]
    pub rotation: [f32; 3],
    /// Local scale `[sx, sy, sz]` (default `[1, 1, 1]`).
    #[serde(default = "default_scale_one")]
    pub scale: [f32; 3],
    /// Hard-surface parametric geometry builder.
    #[serde(default)]
    pub parametric: Option<ParametricGeometrySpec>,
    /// Non-destructive modifier stack applied after mesh generation.
    #[serde(default)]
    pub modifiers: Vec<MeshModifierSpec>,
    /// Smooth SDF sculpting volume specification.
    #[serde(default)]
    pub sdf: Option<SdfVolumeSpec>,
    /// Optional rigid bone attachment (sets 100% weight to this bone instead of soft skinning).
    #[serde(default)]
    pub attach_bone: Option<String>,
}

/// Alias matching the prompt's node/part type name.
pub type ModelPartSpec = Model3DNodeSpec;

/// Flexible deserializer accepting either `{ "id": Material }` (canonical `@vmotion/sdk` map)
/// OR `[{ "name": "id", ... }]` (vector form).
fn deserialize_materials<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, Model3DMaterialSpec>, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum MaterialsInput {
        Map(BTreeMap<String, Model3DMaterialSpec>),
        List(Vec<Model3DMaterialSpec>),
    }

    match MaterialsInput::deserialize(deserializer)? {
        MaterialsInput::Map(map) => Ok(map),
        MaterialsInput::List(list) => {
            let mut out = BTreeMap::new();
            for (idx, mat) in list.into_iter().enumerate() {
                let key = mat
                    .name
                    .clone()
                    .unwrap_or_else(|| format!("material_{idx}"));
                out.insert(key, mat);
            }
            Ok(out)
        }
    }
}

/// Top-level `.vm3d.json` AI 3D Modeling, Rigging & Animation IR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model3DSpec {
    /// Schema version (`1`).
    #[serde(default = "default_version")]
    pub version: u32,
    /// Model display name.
    pub name: String,
    /// Named PBR materials (deterministic sorted map; accepts map or list when deserializing).
    #[serde(default, deserialize_with = "deserialize_materials")]
    pub materials: BTreeMap<String, Model3DMaterialSpec>,
    /// Ordered geometry parts/nodes (accepts `"nodes"` or `"parts"` alias in JSON).
    #[serde(default, alias = "parts")]
    pub nodes: Vec<Model3DNodeSpec>,
    /// Optional skeletal rig with automatic capsule-distance skinning.
    #[serde(default)]
    pub skeleton: Option<SkeletonSpec>,
    /// Optional procedural constraints (`two_bone_ik`, `look_at`, `spring_chain`).
    #[serde(default)]
    pub constraints: Vec<RigConstraintSpec>,
    /// Optional declarative morph targets (blend shapes).
    #[serde(default)]
    pub morph_targets: Vec<MorphTargetSpec>,
    /// Named keyframed / beat-synced animation clips.
    #[serde(default)]
    pub animations: Vec<Model3DAnimationSpec>,
    /// Exported studio/hero cameras.
    #[serde(default)]
    pub cameras: Vec<Model3DCameraSpec>,
    /// Scene lighting rig used by Vmotion raster preview and Blender script.
    #[serde(default)]
    pub lights: Vec<ModelLightSpec>,
}

impl Model3DSpec {
    /// Validate referential integrity, unique IDs, skeleton acyclicity, and basic bounds.
    pub fn validate(&self) -> Model3DResult<()> {
        if self.name.trim().is_empty() {
            return Err(Model3DError::InvalidSpec("model name cannot be empty".into()));
        }
        if self.nodes.is_empty() {
            return Err(Model3DError::InvalidSpec("model must contain at least one node".into()));
        }
        let mut node_ids = BTreeSet::new();
        for node in &self.nodes {
            if node.id.trim().is_empty() {
                return Err(Model3DError::InvalidSpec("node id cannot be empty".into()));
            }
            if !node_ids.insert(node.id.as_str()) {
                return Err(Model3DError::InvalidSpec(format!(
                    "duplicate node id '{}'",
                    node.id
                )));
            }
            if let Some(mat) = &node.material
                && !self.materials.contains_key(mat)
            {
                return Err(Model3DError::UnknownMaterial(mat.clone()));
            }
        }
        for node in &self.nodes {
            if let Some(parent) = &node.parent
                && !node_ids.contains(parent.as_str())
            {
                return Err(Model3DError::UnknownNode(parent.clone()));
            }
        }
        let mut bone_ids = BTreeSet::new();
        if let Some(skel) = &self.skeleton {
            for bone in &skel.bones {
                if bone.id.trim().is_empty() {
                    return Err(Model3DError::InvalidSkeleton("bone id cannot be empty".into()));
                }
                if !bone_ids.insert(bone.id.as_str()) {
                    return Err(Model3DError::InvalidSkeleton(format!(
                        "duplicate bone id '{}'",
                        bone.id
                    )));
                }
            }
            let parent_map: BTreeMap<&str, Option<&str>> = skel
                .bones
                .iter()
                .map(|b| (b.id.as_str(), b.parent.as_deref()))
                .collect();
            for bone in &skel.bones {
                if let Some(p) = bone.parent.as_deref()
                    && !bone_ids.contains(p)
                {
                    return Err(Model3DError::UnknownBone(p.to_owned()));
                }
                let mut cur = bone.parent.as_deref();
                let mut hops = 0usize;
                while let Some(p) = cur {
                    hops += 1;
                    if p == bone.id.as_str() || hops > skel.bones.len() {
                        return Err(Model3DError::InvalidSkeleton(format!(
                            "cycle detected involving bone '{}'",
                            bone.id
                        )));
                    }
                    cur = parent_map.get(p).copied().flatten();
                }
            }
            for node in &self.nodes {
                if let Some(b) = &node.attach_bone
                    && !bone_ids.contains(b.as_str())
                {
                    return Err(Model3DError::UnknownBone(b.clone()));
                }
            }
        }
        for c in &self.constraints {
            match c {
                RigConstraintSpec::TwoBoneIk {
                    root_bone,
                    mid_bone,
                    end_bone,
                    ..
                } => {
                    for b in [root_bone, mid_bone, end_bone] {
                        if !bone_ids.contains(b.as_str()) {
                            return Err(Model3DError::UnknownBone(b.clone()));
                        }
                    }
                }
                RigConstraintSpec::LookAt { bone, .. } => {
                    if !bone_ids.contains(bone.as_str()) {
                        return Err(Model3DError::UnknownBone(bone.clone()));
                    }
                }
                RigConstraintSpec::SpringChain { bones, .. } => {
                    for b in bones {
                        if !bone_ids.contains(b.as_str()) {
                            return Err(Model3DError::UnknownBone(b.clone()));
                        }
                    }
                }
            }
        }
        for morph in &self.morph_targets {
            if !node_ids.contains(morph.node_id.as_str()) {
                return Err(Model3DError::UnknownNode(morph.node_id.clone()));
            }
        }
        for clip in &self.animations {
            if !clip.duration_sec.is_finite() || clip.duration_sec <= 0.0 {
                return Err(Model3DError::InvalidSpec(format!(
                    "animation '{}' duration_sec must be finite and > 0",
                    clip.name
                )));
            }
        }
        Ok(())
    }
}

/// Compact `< 2.5 KB` on-demand JSON schema reference for external AI agents (`schema_reference(topic="model3d")`).
pub fn compact_model3d_schema_guide() -> serde_json::Value {
    serde_json::json!({
        "format": ".vm3d.json",
        "version": MODEL3D_SCHEMA_VERSION,
        "root": {
            "name": "string",
            "materials": "{ id: { base_color, metallic, roughness, emissive?, emissive_strength?, transmission?, ior?, double_sided?, procedural_texture?: { kind: grid|brushed_metal|noise_bump|stripes|panel_seams|checker, scale?, color_a?, color_b?, resolution? } } }",
            "nodes": "[{ id, parent?, material?, position?, rotation?, scale?, attach_bone?, parametric?, sdf?, modifiers? }]",
            "skeleton": "{ bones: [{ id, parent?, head, tail, roll_rad?, radius? }], auto_skin?: { method: capsule_heat|distance_falloff, falloff?, max_influences?: 4 } }",
            "constraints": [
                "two_bone_ik: { id, root_bone, mid_bone, end_bone, target, pole_vector?, weight? }",
                "look_at: { id, bone, target, up_axis?, weight? }",
                "spring_chain: { id, bones[], stiffness?, damping?, gravity?, prebake_fps? }"
            ],
            "morph_targets": "[{ name, node_id, default_weight?, mode: { kind: sdf_target|radial_bulge|scale_axis|offset_region|bend_region|vertex_deltas, ... } }]",
            "animations": "[{ name, duration_sec, loop?, bpm_sync?, tracks: [{ target, keys: [{ t, value, ease? }] }], beat_oscillations?: [{ target, beats_per_cycle, phase?, amplitude, sharpness? }] }]",
            "cameras": "[{ name, eye, target, fov_y_deg? }]",
            "lights": "[{ vector, color?, intensity?, is_point? }]"
        },
        "parametric": {
            "extrude_2d": "{ svg_d|contour, depth, bevel_size?, bevel_segments?, center_z? }",
            "lathe": "{ profile: [[r,y]...], segments?, angle_rad? }",
            "loft_sweep": "{ spine: [[x,y,z]...], profile: [[x,y]...], steps?, twist_rad?, scale_start?, scale_end?, closed_spine?, cap_ends? }",
            "primitive": "{ shape: box|beveled_box|sphere|cylinder|cone|torus|capsule|geodesic, size?, radius?, radius_minor?, height?, bevel?, segments? }"
        },
        "modifiers": "subdivide(loop|catmull_clark,levels), mirror(axis), linear_array, polar_array, grid_array, taper, bend, twist, crease(angle_deg), auto_uv(box|cylindrical|spherical)",
        "sdf_ops": "sphere, round_box, capsule, torus, cone, cylinder, prism, ellipsoid, union, subtract, intersect, smooth_union(k), smooth_subtract(k), smooth_intersect(k), transform, mirror, polar_repeat, twist, bend, onion_shell, fbm_displace",
        "track_targets": "bone:<id>.position|rotation|scale, ik:<id>.target, look_at:<id>.target, morph:<name>, node:<id>.position|rotation|scale",
        "export": "Lossless glTF 2.0 binary (.glb) + optional Blender 4.x import_to_blender.py"
    })
}

fn default_version() -> u32 {
    MODEL3D_SCHEMA_VERSION
}
fn default_tex_scale() -> f32 {
    4.0
}
fn default_tex_res() -> u32 {
    128
}
fn default_base_color() -> Color3DSpec {
    Color3DSpec::Rgba([0.85, 0.85, 0.86, 1.0])
}
fn default_metallic() -> f32 {
    0.1
}
fn default_roughness() -> f32 {
    0.4
}
fn default_one() -> f32 {
    1.0
}
fn default_ior() -> f32 {
    1.5
}
fn default_scale_one() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
