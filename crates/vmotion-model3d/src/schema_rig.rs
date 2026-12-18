//! Rigging, constraint, morph target, animation, camera, light, and Blender bridge schema types.

use crate::schema::{Color3DSpec, sanitize_finite};
use crate::schema_geo::{Axis3D, SdfNode};
use serde::{Deserialize, Serialize};
use vmotion_core::{Easing, SceneLight3D};

/// Single named bone inside `SkeletonSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneSpec {
    /// Unique bone name/ID.
    pub id: String,
    /// Optional parent bone ID (`None` = root bone).
    #[serde(default)]
    pub parent: Option<String>,
    /// World/model-space rest head position (joint pivot).
    pub head: [f32; 3],
    /// World/model-space rest tail position (defines bone direction and length).
    pub tail: [f32; 3],
    /// Optional roll twist around the bone axis in radians.
    #[serde(default)]
    pub roll_rad: f32,
    /// Optional influence capsule radius for automatic skinning weights.
    #[serde(default)]
    pub radius: Option<f32>,
}

/// Automatic skinning weight algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoSkinMethod {
    /// Smooth exponential heat falloff from bone capsule segments.
    #[default]
    CapsuleHeat,
    /// Inverse-power distance falloff from bone segments.
    DistanceFalloff,
}

/// Automatic skinning weight solver settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoSkinSpec {
    /// Weighting kernel method.
    #[serde(default)]
    pub method: AutoSkinMethod,
    /// Falloff sharpness exponent/steepness (default `3.5`).
    #[serde(default = "default_skin_falloff")]
    pub falloff: f32,
    /// Maximum bone influences per vertex (clamped to `1..=4`, default `4`).
    #[serde(default = "default_max_influences")]
    pub max_influences: u8,
}

impl Default for AutoSkinSpec {
    fn default() -> Self {
        Self {
            method: AutoSkinMethod::CapsuleHeat,
            falloff: default_skin_falloff(),
            max_influences: default_max_influences(),
        }
    }
}

/// Declarative skeletal hierarchy and auto-skinning configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkeletonSpec {
    /// Ordered list of bones (parents may appear in any order; resolved topologically).
    pub bones: Vec<BoneSpec>,
    /// Automatic vertex skinning configuration.
    #[serde(default)]
    pub auto_skin: AutoSkinSpec,
}

/// Procedural rigging constraints solved deterministically during pose evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RigConstraintSpec {
    /// Analytic 2-bone inverse kinematics chain (`root -> mid -> end`).
    TwoBoneIk {
        /// Unique constraint identifier (animated via `"ik:<id>.target"`).
        id: String,
        /// Upper bone ID (e.g. `"upper_arm_r"` or `"thigh_l"`).
        root_bone: String,
        /// Lower bone ID (e.g. `"forearm_r"` or `"shin_l"`).
        mid_bone: String,
        /// End effector bone ID (e.g. `"hand_r"` or `"foot_l"`).
        end_bone: String,
        /// Default world/model-space target position.
        target: [f32; 3],
        /// Optional pole hint controlling bend plane (knee forward / elbow back).
        #[serde(default)]
        pole_vector: Option<[f32; 3]>,
        /// Blend weight in `[0, 1]` (default `1.0`).
        #[serde(default = "default_one")]
        weight: f32,
    },
    /// Aim / look-at orientation constraint pointing a bone toward `target`.
    #[serde(alias = "aim")]
    LookAt {
        /// Unique constraint identifier (animated via `"look_at:<id>.target"`).
        id: String,
        /// Target bone ID to orient.
        bone: String,
        /// World/model-space target position to aim at.
        target: [f32; 3],
        /// Up reference axis (default `[0, 1, 0]`).
        #[serde(default = "default_up_axis")]
        up_axis: [f32; 3],
        /// Blend weight in `[0, 1]` (default `1.0`).
        #[serde(default = "default_one")]
        weight: f32,
    },
    /// Pre-baked deterministic secondary spring-chain physics (hair, cape, antenna).
    SpringChain {
        /// Unique constraint identifier.
        id: String,
        /// Ordered chain of bone IDs from base to tip.
        bones: Vec<String>,
        /// Spring restoring stiffness (default `48.0`).
        #[serde(default = "default_stiffness")]
        stiffness: f32,
        /// Velocity damping coefficient (default `7.5`).
        #[serde(default = "default_damping")]
        damping: f32,
        /// Constant gravity vector (default `[0, -9.81, 0]`).
        #[serde(default = "default_gravity")]
        gravity: [f32; 3],
        /// Pre-bake simulation sample rate in Hz (default `60`).
        #[serde(default = "default_prebake_fps")]
        prebake_fps: u32,
    },
}

/// Declarative geometry deformation generating a glTF 2.0 morph target (`targets`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MorphTargetMode {
    /// Pull surface vertices smoothly toward the zero-isosurface of an alternate SDF tree.
    SdfTarget {
        /// Alternate target SDF tree.
        tree: SdfNode,
    },
    /// Spherical radial inflation/deflation bulge around `center` within `radius`.
    RadialBulge {
        /// Center in node local space.
        center: [f32; 3],
        /// Influence radius.
        radius: f32,
        /// Peak displacement magnitude (positive = inflate, negative = indent).
        strength: f32,
    },
    /// Scale vertices along an axis (optionally localized to a sphere around `center`).
    ScaleAxis {
        /// Direction vector to scale along.
        axis: [f32; 3],
        /// Additive scale factor (`0.5` expands by +50% along axis).
        factor: f32,
        /// Optional localization center.
        #[serde(default)]
        center: Option<[f32; 3]>,
        /// Optional localization radius (applied uniformly when `None`).
        #[serde(default)]
        radius: Option<f32>,
    },
    /// Smoothly translate vertices within a spherical region.
    OffsetRegion {
        /// Region center in node local space.
        center: [f32; 3],
        /// Smooth falloff radius.
        radius: f32,
        /// Peak translation delta `[dx, dy, dz]`.
        offset: [f32; 3],
    },
    /// Smoothly bend vertices in a local region around an axis.
    BendRegion {
        /// Bend axis.
        #[serde(default)]
        axis: Axis3D,
        /// Peak bend angle in radians.
        angle_rad: f32,
        /// Region center in node local space.
        #[serde(default)]
        center: [f32; 3],
        /// Influence radius (`<= 0` applies to whole mesh).
        #[serde(default)]
        radius: f32,
    },
    /// Explicit per-vertex object-space delta array.
    VertexDeltas {
        /// Per-vertex `[dx, dy, dz]` displacements.
        deltas: Vec<[f32; 3]>,
    },
}

/// Declarative morph target (blend shape / shape key) attached to a specific node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MorphTargetSpec {
    /// Unique morph target name (animated via `"morph:<name>"`).
    pub name: String,
    /// Target `Model3DNodeSpec::id`.
    pub node_id: String,
    /// Default rest morph weight in `[0, 1]`.
    #[serde(default)]
    pub default_weight: f32,
    /// Deformation operator defining per-vertex deltas.
    pub mode: MorphTargetMode,
}

/// Named easing curve for animation keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Easing3D {
    /// Constant step hold until next keyframe.
    Hold,
    /// Linear interpolation.
    #[default]
    Linear,
    /// Smooth cubic ease-in-out.
    EaseInOutCubic,
    /// Snappy exponential ease-out.
    EaseOutExpo,
    /// Exponential ease-in.
    EaseInExpo,
    /// Overshooting back-out curve.
    BackOut,
}

impl Easing3D {
    /// Convert to `vmotion_core::Easing`.
    #[inline]
    pub fn to_core(self) -> Easing {
        match self {
            Self::Hold => Easing::Hold,
            Self::Linear => Easing::Linear,
            Self::EaseInOutCubic => Easing::EaseInOutCubic,
            Self::EaseOutExpo => Easing::EaseOutExpo,
            Self::EaseInExpo => Easing::EaseInExpo,
            Self::BackOut => Easing::BackOut,
        }
    }
}

/// Keyframe value payload (scalar for morph weights, 3-vector for TRS / IK targets).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AnimValue3D {
    /// Scalar value (morph weight or single parameter).
    Scalar(f32),
    /// 3-component vector (position, XYZ Euler rotation in radians, scale, or IK target).
    Vec3([f32; 3]),
}

impl AnimValue3D {
    /// Extract as scalar (`v[0]` for vec3).
    #[inline]
    pub fn as_scalar(self) -> f32 {
        match self {
            Self::Scalar(v) => sanitize_finite(v, 0.0),
            Self::Vec3(v) => sanitize_finite(v[0], 0.0),
        }
    }

    /// Extract as `Vec3` (`splat` for scalar).
    #[inline]
    pub fn as_vec3(self) -> glam::Vec3 {
        match self {
            Self::Scalar(s) => glam::Vec3::splat(sanitize_finite(s, 0.0)),
            Self::Vec3([x, y, z]) => glam::Vec3::new(
                sanitize_finite(x, 0.0),
                sanitize_finite(y, 0.0),
                sanitize_finite(z, 0.0),
            ),
        }
    }
}

/// Single keyframe stop inside an animation track.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AnimKey3D {
    /// Timestamp in seconds within the clip.
    pub t: f64,
    /// Keyframe value.
    pub value: AnimValue3D,
    /// Outgoing easing curve toward the next keyframe.
    #[serde(default)]
    pub ease: Easing3D,
}

/// Keyframed animation track targeting a bone, IK target, Look-At target, morph weight, or node TRS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model3DAnimTrackSpec {
    /// Target path (`"bone:<id>.rotation"`, `"bone:<id>.position"`, `"bone:<id>.scale"`,
    /// `"ik:<id>.target"`, `"look_at:<id>.target"`, `"morph:<name>"`, `"node:<id>.rotation"`).
    pub target: String,
    /// Ordered keyframe stops.
    pub keys: Vec<AnimKey3D>,
}

/// Procedural beat-synced harmonic oscillation layered additively onto any animation target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeatOscillationSpec {
    /// Target path using the same syntax as `Model3DAnimTrackSpec::target`.
    pub target: String,
    /// Beat multiplier (e.g. `1.0` = once per beat, `0.5` = every 2 beats).
    #[serde(default = "default_one")]
    pub beats_per_cycle: f32,
    /// Phase offset in `[0, 1]`.
    #[serde(default)]
    pub phase: f32,
    /// Additive oscillation amplitude `[x, y, z]` (for scalar targets, uses `amplitude[0]`).
    pub amplitude: [f32; 3],
    /// Waveform power shaping (`1.0` = pure sine, `2.0` = punchy rectified pulse).
    #[serde(default = "default_one")]
    pub sharpness: f32,
}

/// Named animation clip exported into glTF 2.0 `animations[]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model3DAnimationSpec {
    /// Unique animation clip name.
    pub name: String,
    /// Clip duration in seconds (`> 0`).
    pub duration_sec: f64,
    /// Wrap time modulo `duration_sec` when evaluating (default `true`).
    #[serde(rename = "loop", default = "default_true")]
    pub loop_clip: bool,
    /// Optional tempo in BPM used by `beat_oscillations` and beat helpers.
    #[serde(default)]
    pub bpm_sync: Option<f32>,
    /// Keyframed tracks.
    #[serde(default)]
    pub tracks: Vec<Model3DAnimTrackSpec>,
    /// Optional procedural beat-synced oscillations added deterministically on top of keyframes.
    #[serde(default)]
    pub beat_oscillations: Vec<BeatOscillationSpec>,
}

/// Alias matching the prompt's animation clip type name.
pub type AnimationClipSpec = Model3DAnimationSpec;

/// Camera exported into `.glb` and `import_to_blender.py`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Model3DCameraSpec {
    /// Camera node name.
    pub name: String,
    /// World eye position.
    pub eye: [f32; 3],
    /// World look-at target position.
    pub target: [f32; 3],
    /// Vertical field of view in degrees (default `45.0`).
    #[serde(default = "default_fov_deg")]
    pub fov_y_deg: f32,
    /// Near clip distance (default `0.05`).
    #[serde(default = "default_near")]
    pub near: f32,
    /// Far clip distance (default `200.0`).
    #[serde(default = "default_far")]
    pub far: f32,
}

/// Alias matching the prompt's camera type name.
pub type ModelCameraSpec = Model3DCameraSpec;

/// Directional or point light matching `@vmotion/sdk` `LightSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelLightSpec {
    /// Direction toward light (`is_point = false`) or world position (`is_point = true`).
    pub vector: [f32; 3],
    /// Linear/hex light color (default white).
    #[serde(default = "default_white_color")]
    pub color: Color3DSpec,
    /// Light intensity multiplier (default `2.0`).
    #[serde(default = "default_light_intensity")]
    pub intensity: f32,
    /// `false` = directional sun/key light, `true` = point light.
    #[serde(default)]
    pub is_point: bool,
}

impl ModelLightSpec {
    /// Convert to `vmotion_core::SceneLight3D`.
    pub fn to_scene_light(&self) -> SceneLight3D {
        let v = glam::Vec3::new(
            sanitize_finite(self.vector[0], 0.5),
            sanitize_finite(self.vector[1], 0.8),
            sanitize_finite(self.vector[2], 0.6),
        );
        let c = self.color.to_hdr();
        let intensity = sanitize_finite(self.intensity, 2.0).max(0.0);
        if self.is_point {
            SceneLight3D::point(v, c, intensity)
        } else {
            SceneLight3D::directional(v, c, intensity)
        }
    }
}

/// Blender 4.x Python bridge configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlenderExportOptions {
    /// Output `.glb` filename or path imported by the generated Python script.
    pub glb_path: String,
    /// Blender render engine (`"CYCLES"` or `"BLENDER_EEVEE_NEXT"`).
    #[serde(default = "default_render_engine")]
    pub render_engine: String,
    /// Optional HDRI environment map path.
    #[serde(default)]
    pub hdri_path: Option<String>,
    /// Playback FPS configured in Blender scene (default `60`).
    #[serde(default = "default_prebake_fps")]
    pub fps: u32,
}

fn default_one() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_skin_falloff() -> f32 {
    3.5
}
fn default_max_influences() -> u8 {
    4
}
fn default_up_axis() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}
fn default_stiffness() -> f32 {
    48.0
}
fn default_damping() -> f32 {
    7.5
}
fn default_gravity() -> [f32; 3] {
    [0.0, -9.81, 0.0]
}
fn default_prebake_fps() -> u32 {
    60
}
fn default_fov_deg() -> f32 {
    45.0
}
fn default_near() -> f32 {
    0.05
}
fn default_far() -> f32 {
    200.0
}
fn default_white_color() -> Color3DSpec {
    Color3DSpec::Rgba([1.0, 1.0, 1.0, 1.0])
}
fn default_light_intensity() -> f32 {
    2.0
}
fn default_render_engine() -> String {
    "CYCLES".to_owned()
}
