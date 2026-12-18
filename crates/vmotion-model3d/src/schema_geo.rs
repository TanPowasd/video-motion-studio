//! Geometry & SDF sculpting schema types (`ParametricGeometrySpec`, `MeshModifierSpec`, `SdfNode`).

use crate::schema::sanitize_finite;
use serde::{Deserialize, Serialize};

/// Principal 3D coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis3D {
    /// X axis (`+1, 0, 0`).
    X,
    /// Y axis (`0, +1, 0`, default up axis).
    #[default]
    Y,
    /// Z axis (`0, 0, +1`).
    Z,
}

/// Built-in parametric primitive shape variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrimitiveShape3D {
    /// Sharp-edged axis-aligned box.
    #[default]
    Box,
    /// Chamfered/beveled hard-surface box.
    #[serde(alias = "monolith")]
    BeveledBox,
    /// UV sphere.
    Sphere,
    /// Capped cylinder along Y.
    Cylinder,
    /// Capped cone along Y.
    Cone,
    /// Smooth torus in XZ plane.
    Torus,
    /// Hemispherical-capped capsule along Y.
    Capsule,
    /// Subdivided geodesic sphere / icosahedron.
    #[serde(alias = "icosahedron")]
    Geodesic,
}

/// Hard-surface parametric geometry generators.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ParametricGeometrySpec {
    /// Extrude a 2D SVG path `d` or polyline contour along `Z` with optional multi-segment bevel.
    #[serde(rename = "extrude_2d", alias = "extrude2d")]
    Extrude2d {
        /// SVG `d` contour string (e.g. `"M -0.2 0 L 0 0.4 L 0.2 0 Z"`).
        #[serde(default)]
        svg_d: Option<String>,
        /// Explicit 2D polyline contour `[x, y]` vertices.
        #[serde(default)]
        contour: Option<Vec<[f32; 2]>>,
        /// Extrusion depth along Z.
        #[serde(default = "default_depth")]
        depth: f32,
        /// Bevel inset/outset chamfer radius.
        #[serde(default)]
        bevel_size: f32,
        /// Number of bevel profile rings (`1..=8`, default `2`).
        #[serde(default = "default_bevel_segs")]
        bevel_segments: u32,
        /// Center extrusion symmetrically around `z = 0` (default `true`).
        #[serde(default = "default_true")]
        center_z: bool,
    },
    /// Revolve a 2D `[radius, y]` profile around the `+Y` axis.
    Lathe {
        /// Profile vertices `[radius, y]` from bottom to top.
        profile: Vec<[f32; 2]>,
        /// Radial segments around revolution (`6..=128`, default `24`).
        #[serde(default = "default_segments")]
        segments: u32,
        /// Total revolution angle in radians (default `TAU`).
        #[serde(default = "default_tau")]
        angle_rad: f32,
    },
    /// Sweep a 2D cross-section profile along a 3D Catmull-Rom spline with twist and scale curves.
    LoftSweep {
        /// 3D spline control points.
        spine: Vec<[f32; 3]>,
        /// 2D closed cross-section profile `[x, y]`.
        profile: Vec<[f32; 2]>,
        /// Number of subdivisions along the spine (`4..=256`, default `24`).
        #[serde(default = "default_segments")]
        steps: u32,
        /// Total twist angle in radians from start to end.
        #[serde(default)]
        twist_rad: f32,
        /// Profile scale at `t = 0` (default `1.0`).
        #[serde(default = "default_one")]
        scale_start: f32,
        /// Profile scale at `t = 1` (default `1.0`).
        #[serde(default = "default_one")]
        scale_end: f32,
        /// Optional piecewise scale curve `[t_01, scale]` overriding `scale_start..scale_end`.
        #[serde(default)]
        scale_curve: Option<Vec<[f32; 2]>>,
        /// Optional piecewise twist curve `[t_01, angle_rad]` overriding linear `twist_rad`.
        #[serde(default)]
        twist_curve: Option<Vec<[f32; 2]>>,
        /// Connect end of spine smoothly back to start.
        #[serde(default)]
        closed_spine: bool,
        /// Cap start and end cross-sections when open (default `true`).
        #[serde(default = "default_true")]
        cap_ends: bool,
    },
    /// Built-in parametric hard-surface primitive.
    Primitive {
        /// Primitive shape kind.
        shape: PrimitiveShape3D,
        /// Full dimensions `[width, height, depth]` for box/beveled_box.
        #[serde(default)]
        size: Option<[f32; 3]>,
        /// Primary radius (sphere, cylinder, cone, torus major, capsule, geodesic).
        #[serde(default)]
        radius: Option<f32>,
        /// Secondary radius (torus minor).
        #[serde(default)]
        radius_minor: Option<f32>,
        /// Height along Y (cylinder, cone, capsule).
        #[serde(default)]
        height: Option<f32>,
        /// Bevel radius for `beveled_box`.
        #[serde(default)]
        bevel: Option<f32>,
        /// Tessellation segment / subdivision count.
        #[serde(default)]
        segments: Option<u32>,
    },
}

/// Mesh subdivision algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubdivideAlgorithm {
    /// Loop triangle subdivision (smooth organic/bevel rounding).
    #[default]
    Loop,
    /// Catmull-Clark style face-centroid/edge-midpoint smoothing subdivision.
    CatmullClark,
}

/// Automatic UV projection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoUvProjection {
    /// 6-sided box / triplanar projection.
    #[default]
    #[serde(alias = "triplanar")]
    Box,
    /// Cylindrical projection around Y axis.
    Cylindrical,
    /// Spherical lat/lon projection.
    Spherical,
}

/// Non-destructive modifier stack applied sequentially to parametric or SDF meshes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MeshModifierSpec {
    /// Surface subdivision (`1..=3` levels).
    Subdivide {
        /// Subdivision algorithm.
        #[serde(default)]
        algorithm: SubdivideAlgorithm,
        /// Iteration levels (`1..=3`).
        #[serde(default = "default_subdiv_level")]
        levels: u32,
    },
    /// Mirror geometry across an axis plane while preserving outward CCW winding.
    Mirror {
        /// Mirror axis.
        axis: Axis3D,
        /// Optional offset along the mirror axis.
        #[serde(default)]
        offset: f32,
        /// Merge vertices closer than threshold to the symmetry plane.
        #[serde(default = "default_merge_threshold")]
        merge_threshold: f32,
    },
    /// Linearly duplicate geometry `count` times with incremental transform offsets.
    LinearArray {
        /// Copy count (`1..=64`).
        count: u32,
        /// Per-step translation offset.
        offset: [f32; 3],
        /// Optional per-step XYZ Euler rotation in radians.
        #[serde(default)]
        rotation_step: Option<[f32; 3]>,
        /// Optional per-step scale multiplier delta.
        #[serde(default)]
        scale_step: Option<[f32; 3]>,
    },
    /// Circularly duplicate geometry around an axis.
    PolarArray {
        /// Radial copy count (`1..=64`).
        count: u32,
        /// Rotation axis (default `Y`).
        #[serde(default)]
        axis: Axis3D,
        /// Optional radial offset applied before rotation.
        #[serde(default)]
        radius: f32,
        /// Total angular sweep in radians (default `TAU`).
        #[serde(default = "default_tau")]
        sweep_rad: f32,
    },
    /// 3D lattice duplication.
    GridArray {
        /// Repeat counts `[nx, ny, nz]`.
        counts: [u32; 3],
        /// Spacing `[dx, dy, dz]`.
        spacing: [f32; 3],
    },
    /// Taper perpendicular coordinates linearly along an axis.
    Taper {
        /// Taper axis (default `Y`).
        #[serde(default)]
        axis: Axis3D,
        /// Taper factor (e.g. `-0.35` narrows toward the +axis end).
        factor: f32,
    },
    /// Smoothly bend mesh along an axis by `angle_rad`.
    Bend {
        /// Bend axis (default `Y`).
        #[serde(default)]
        axis: Axis3D,
        /// Total bend angle in radians.
        angle_rad: f32,
    },
    /// Smoothly twist mesh around an axis by `angle_rad`.
    Twist {
        /// Twist axis (default `Y`).
        #[serde(default)]
        axis: Axis3D,
        /// Total twist angle in radians across the mesh span.
        angle_rad: f32,
    },
    /// Recompute normals splitting sharp creases above `angle_deg` and smoothing below.
    #[serde(alias = "crease_normals")]
    Crease {
        /// Crease angle threshold in degrees (default `35.0`).
        #[serde(default = "default_crease_deg")]
        angle_deg: f32,
    },
    /// Project automatic UV coordinates cleanly onto vertices.
    AutoUv {
        /// Projection mode (`box`, `cylindrical`, `spherical`, `triplanar`).
        #[serde(default)]
        projection: AutoUvProjection,
        /// UV tiling scale (default `1.0`).
        #[serde(default = "default_one")]
        scale: f32,
    },
}

/// Uniform or non-uniform SDF scale parameter (`number | [x, y, z]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SdfScale {
    /// Uniform isotropic scale factor.
    Uniform(f32),
    /// Per-axis non-uniform scale `[sx, sy, sz]`.
    Vec3([f32; 3]),
}

impl Default for SdfScale {
    fn default() -> Self {
        Self::Uniform(1.0)
    }
}

impl SdfScale {
    /// Convert to positive clamped `[sx, sy, sz]`.
    pub fn to_vec3(self) -> glam::Vec3 {
        match self {
            Self::Uniform(s) => glam::Vec3::splat(sanitize_finite(s, 1.0).abs().max(1e-3)),
            Self::Vec3([x, y, z]) => glam::Vec3::new(
                sanitize_finite(x, 1.0).abs().max(1e-3),
                sanitize_finite(y, 1.0).abs().max(1e-3),
                sanitize_finite(z, 1.0).abs().max(1e-3),
            ),
        }
    }
}

/// Recursive Smooth SDF Sculpting Tree evaluated to signed distances and extracted via Surface Nets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SdfNode {
    /// Analytic sphere.
    Sphere {
        /// Sphere radius.
        radius: f32,
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Rounded axis-aligned box.
    RoundBox {
        /// Box half-extents `[hx, hy, hz]`.
        half: [f32; 3],
        /// Corner rounding radius.
        #[serde(default)]
        radius: f32,
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Line-segment capsule from `a` to `b` with `radius`.
    Capsule {
        /// Segment start point.
        a: [f32; 3],
        /// Segment end point.
        b: [f32; 3],
        /// Capsule radius.
        radius: f32,
    },
    /// Torus in the XZ plane around Y.
    Torus {
        /// Major ring radius.
        major: f32,
        /// Tube minor radius.
        minor: f32,
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Capped vertical cone centered at `center`.
    Cone {
        /// Base radius.
        radius: f32,
        /// Cone height along Y.
        height: f32,
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Capped vertical cylinder centered at `center`.
    Cylinder {
        /// Cylinder radius.
        radius: f32,
        /// Cylinder height along Y.
        height: f32,
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Regular N-sided extruded prism centered at `center`.
    Prism {
        /// Number of polygon sides (`3..=16`).
        sides: u32,
        /// Circumradius.
        radius: f32,
        /// Height along Y.
        height: f32,
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Analytic ellipsoid with radii `[rx, ry, rz]`.
    Ellipsoid {
        /// Semi-axis radii.
        radii: [f32; 3],
        /// Optional center offset.
        #[serde(default)]
        center: [f32; 3],
    },
    /// Exact CSG union (`min`).
    Union {
        /// Child SDF operands.
        children: Vec<SdfNode>,
    },
    /// Exact CSG subtraction (`children[0] \ children[1..]`).
    Subtract {
        /// First child minus remaining children.
        children: Vec<SdfNode>,
    },
    /// Exact CSG intersection (`max`).
    Intersect {
        /// Child SDF operands.
        children: Vec<SdfNode>,
    },
    /// Smooth polynomial minimum blend union with radius `k`.
    SmoothUnion {
        /// Blend radius `k > 0`.
        k: f32,
        /// Child SDF operands.
        children: Vec<SdfNode>,
    },
    /// Smooth polynomial subtraction (`children[0] \ children[1..]`) with blend radius `k`.
    SmoothSubtract {
        /// Blend radius `k > 0`.
        k: f32,
        /// First child minus remaining children.
        children: Vec<SdfNode>,
    },
    /// Smooth polynomial intersection with blend radius `k`.
    SmoothIntersect {
        /// Blend radius `k > 0`.
        k: f32,
        /// Child SDF operands.
        children: Vec<SdfNode>,
    },
    /// Combined rigid + scale domain transform.
    Transform {
        /// Translation vector.
        #[serde(default)]
        translate: [f32; 3],
        /// XYZ Euler rotation in radians.
        #[serde(default)]
        rotate: [f32; 3],
        /// Uniform or per-axis scale.
        #[serde(default)]
        scale: SdfScale,
        /// Transformed child SDF.
        child: Box<SdfNode>,
    },
    /// Pure domain translation convenience node.
    Translate {
        /// Translation offset.
        offset: [f32; 3],
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Pure domain XYZ Euler rotation convenience node.
    Rotate {
        /// XYZ Euler angles in radians.
        euler: [f32; 3],
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Pure domain scale convenience node.
    Scale {
        /// Scale factor.
        factor: SdfScale,
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Domain symmetry mirror across an axis (`p[axis] = |p[axis]|`).
    Mirror {
        /// Symmetry axis.
        axis: Axis3D,
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Polar domain repetition (`count` sectors around `axis`).
    PolarRepeat {
        /// Sector count (`2..=64`).
        count: u32,
        /// Axis of repetition.
        #[serde(default)]
        axis: Axis3D,
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Domain twist deformation along `axis`.
    Twist {
        /// Twist radians per unit distance.
        strength: f32,
        /// Twist axis.
        #[serde(default)]
        axis: Axis3D,
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Domain bend deformation along `axis`.
    Bend {
        /// Bend curvature radians per unit distance.
        strength: f32,
        /// Bend axis.
        #[serde(default)]
        axis: Axis3D,
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Hollow onion shell (`|d| - thickness`).
    #[serde(alias = "shell")]
    OnionShell {
        /// Shell half-thickness.
        thickness: f32,
        /// Child SDF.
        child: Box<SdfNode>,
    },
    /// Deterministic 3D FBM noise surface displacement.
    #[serde(alias = "noise_displace")]
    FbmDisplace {
        /// Displacement amplitude.
        amplitude: f32,
        /// Spatial noise frequency.
        frequency: f32,
        /// Number of FBM octaves (`1..=5`, default `3`).
        #[serde(default = "default_octaves")]
        octaves: u32,
        /// Deterministic noise seed.
        #[serde(default)]
        seed: u32,
        /// Child SDF.
        child: Box<SdfNode>,
    },
}

/// Alias matching `@vmotion/sdk` naming.
pub type SdfNodeSpec = SdfNode;

/// SDF volume extraction configuration attached to a `Model3DNodeSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SdfVolumeSpec {
    /// Root SDF sculpting tree.
    pub tree: SdfNode,
    /// Voxel resolution along the longest axis (`16..=192`, default `56`).
    #[serde(default = "default_sdf_res")]
    pub resolution: u32,
    /// Optional explicit `[min, max]` bounding box (auto-estimated when omitted).
    #[serde(default)]
    pub bounds: Option<[[f32; 3]; 2]>,
    /// Feature-preserving Laplacian smoothing iterations (`0..=6`, default `2`).
    #[serde(default = "default_smooth_iters")]
    pub smooth_iters: u32,
}

fn default_depth() -> f32 {
    0.2
}
fn default_bevel_segs() -> u32 {
    2
}
fn default_segments() -> u32 {
    24
}
fn default_tau() -> f32 {
    std::f32::consts::TAU
}
fn default_one() -> f32 {
    1.0
}
fn default_true() -> bool {
    true
}
fn default_subdiv_level() -> u32 {
    1
}
fn default_merge_threshold() -> f32 {
    1e-4
}
fn default_crease_deg() -> f32 {
    35.0
}
fn default_octaves() -> u32 {
    3
}
fn default_sdf_res() -> u32 {
    56
}
fn default_smooth_iters() -> u32 {
    2
}
