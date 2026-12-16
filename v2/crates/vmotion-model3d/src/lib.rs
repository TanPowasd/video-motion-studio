#![deny(missing_docs)]
//! Layer 1: AI-native 3D modeling, smooth SDF sculpting, procedural rigging/auto-skinning,
//! analytical 2-Bone IK, Look-At, pre-baked SpringChain secondary physics, Morph targets,
//! `RasterScene3D` GPU bridge, and lossless glTF 2.0 (`.glb`) + Blender 4.x `.py` export.

pub mod blender_bridge;
pub mod compile;
pub mod error;
mod glb_bin;
pub mod glb_export;
pub mod modifiers;
pub mod parametric;
pub mod primitives;
pub mod raster_bridge;
pub mod rig_anim;
pub mod rig_skin;
pub mod schema;
pub mod schema_geo;
pub mod schema_rig;
pub mod sdf_eval;
pub mod sdf_sculpt;
pub mod starter;
pub mod subdivide;
pub mod textures;

/// Workspace version of `vmotion-model3d`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use blender_bridge::{
    generate_blender_import_script, generate_blender_import_script_with_options,
};
pub use compile::{CompiledMaterial, CompiledModel3D, CompiledPart, compile_model3d};
pub use error::{Model3DError, Model3DResult};
pub use glb_export::{export_glb, export_glb_bytes};
pub use modifiers::{
    apply_auto_uv, apply_crease_normals, apply_modifiers, recompute_smooth_normals,
    signed_mesh_volume, subdivide_mesh, transform_mesh,
};
pub use parametric::{
    build_extrude_2d, build_lathe, build_loft_sweep, build_parametric, build_primitive,
};
pub use rig_anim::{
    CompiledBone, CompiledSkeleton, EvaluatedPose, PoseOverrides, SpringBakeCache, TransformTrs,
    compute_auto_skin_weights, compute_auto_skin_weights_from_spec, evaluate_pose,
    evaluate_pose_with_overrides, solve_two_bone_ik, to_raster_scene_3d,
    to_raster_scene_3d_with_transform,
};
pub use schema::{
    AnimKey3D, AnimValue3D, AnimationClipSpec, AutoSkinMethod, AutoSkinSpec, AutoUvProjection,
    Axis3D, BeatOscillationSpec, BlenderExportOptions, BoneSpec, Color3DSpec, Easing3D,
    MODEL3D_SCHEMA_VERSION, MeshModifierSpec, Model3DAnimTrackSpec, Model3DAnimationSpec,
    Model3DCameraSpec, Model3DMaterialSpec, Model3DNodeSpec, Model3DSpec, ModelCameraSpec,
    ModelLightSpec, ModelPartSpec, MorphTargetMode, MorphTargetSpec, ParametricGeometrySpec,
    PbrMaterial3DSpec, PrimitiveShape3D, ProceduralTextureKind, ProceduralTextureSpec,
    RigConstraintSpec, SdfNode, SdfNodeSpec, SdfScale, SdfVolumeSpec, SkeletonSpec,
    SubdivideAlgorithm, compact_model3d_schema_guide,
};
pub use sdf_sculpt::{estimate_sdf_bounds, eval_sdf, eval_sdf_normal, extract_sdf_surface_nets};
pub use starter::starter_mecha_bot_model;
pub use textures::bake_procedural_texture_png;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_version_and_compact_schema_guide_meet_budgets() {
        assert!(!CRATE_VERSION.is_empty());
        let guide = compact_model3d_schema_guide();
        let json = serde_json::to_string(&guide).expect("schema guide serializes");
        assert!(
            json.len() < 2500,
            "compact_model3d_schema_guide exceeded 2.5KB budget: {} bytes",
            json.len()
        );
    }
}
