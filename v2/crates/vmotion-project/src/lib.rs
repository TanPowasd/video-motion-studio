//! Layer 3: Open Declarative PV & AI Video-Editing Project IR (`.vmotion.json`), Validator,
//! Atomic Patch Engine, Starter Templates, and Deterministic `SceneProducer` Runtime.

pub mod error;
pub mod runtime;
pub mod schema;
pub mod templates;
pub mod validate;

pub use error::{DiagnosticSeverity, ProjectError, ValidationDiagnostic, ValidationReport};
pub use runtime::PreparedProject;
pub use schema::{
    AnimScalar, AnimVec3, AssetsSpec, AudioClipSpec, AudioSpec, AutoBeatCutSpec, ColorSpec,
    EasingName, EditClipSpec, EditorialTypoSpec, LayerItemSpec, LayerKindSpec, LightSpec,
    MathCurve2DSpec, MatteGroup2DSpec, MatteTextSpec, MeshAssetSpec, MeshGeneratorSpec,
    PROJECT_SCHEMA_VERSION, Path2DSpec, ProjectSpec, RasterInstanceSpec, RasterMaterialSpec,
    RasterRepeater3DSpec, Repeater2DSpec, RtInstanceSpec, RtMaterialSpec, ScalarKey, Shape2DSpec,
    Vector2DShapeSpec, compact_schema_guide,
};
pub use templates::{
    starter_ai_beat_edit, starter_antibody_pv, starter_geometry_2d_pv, starter_glass_rt_pv,
};
pub use validate::{
    ProjectPatch, apply_patches, load_project, resolve_asset_path, save_project_atomic,
    validate_project,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn starter_projects_roundtrip_json_validate_and_evaluate_deterministically() {
        let dir = std::env::temp_dir().join(format!(
            "vmotion_v2_proj_test_{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let proj_path = dir.join("antibody.vmotion.json");
        let spec = starter_antibody_pv();
        save_project_atomic(&proj_path, &spec).unwrap();
        let reloaded = load_project(&proj_path).unwrap();

        let report = validate_project(&reloaded, &dir);
        assert!(report.valid, "starter_antibody_pv should validate: {report:?}");
        assert_eq!(report.total_frames, 240);

        let prepared = PreparedProject::prepare(reloaded, &dir, Some((640, 360))).unwrap();
        let clk = prepared.base_clock().unwrap().at_frame(90); // Shot 2 Crater!
        let plan_a = prepared.eval_frame(clk);
        let plan_b = prepared.eval_frame(clk);
        assert!(plan_a.raster_3d.is_some());
        assert!(!plan_a.glass_panels.is_empty());
        assert_eq!(plan_a.text_glyphs.len(), plan_b.text_glyphs.len());

        // Atomic patch + negative validation rejection test
        let (patched, p_rep) = apply_patches(
            &spec,
            &[ProjectPatch::SetMeta {
                title: Some("Patched Antibody".into()),
                width: Some(1280),
                height: Some(720),
                duration_sec: None,
                bpm: Some(140.0),
                lyrics_lrc: None,
            }],
            &dir,
        )
        .unwrap();
        assert!(p_rep.valid);
        assert_eq!(patched.title, "Patched Antibody");
        assert_eq!(patched.width, 1280);

        // Odd width must fail validation cleanly
        let bad = apply_patches(
            &spec,
            &[ProjectPatch::SetMeta {
                title: None,
                width: Some(1281),
                height: None,
                duration_sec: None,
                bpm: None,
                lyrics_lrc: None,
            }],
            &dir,
        );
        assert!(bad.is_err());

        // Missing video asset must fail validation with structured diagnostic
        let edit_bad = starter_ai_beat_edit(&["does_not_exist_clip.mp4".into()]);
        let edit_rep = validate_project(&edit_bad, Path::new(&dir));
        assert!(!edit_rep.valid);
        assert!(edit_rep.diagnostics.iter().any(|d| d.code == "missing_video_asset"));

        // Pure-2D Geometry & Typography PV template roundtrip + multi-shot evaluation
        let geom_path = dir.join("geometry-2d.vmotion.json");
        let geom_spec = starter_geometry_2d_pv();
        save_project_atomic(&geom_path, &geom_spec).unwrap();
        let geom_reloaded = load_project(&geom_path).unwrap();
        let geom_rep = validate_project(&geom_reloaded, &dir);
        assert!(geom_rep.valid, "starter_geometry_2d_pv should validate: {geom_rep:?}");
        let geom_prep = PreparedProject::prepare(geom_reloaded, &dir, Some((640, 360))).unwrap();
        let shot3_plan = geom_prep.eval_frame(geom_prep.base_clock().unwrap().at_frame(150));
        assert!(shot3_plan.raster_3d.is_none(), "geometry template must be 100% pure 2D");
        assert!(!shot3_plan.matte_groups_2d.is_empty(), "shot 3 must emit Text-as-Mask MatteGroup2D");
        let shot4_plan = geom_prep.eval_frame(geom_prep.base_clock().unwrap().at_frame(210));
        assert!(!shot4_plan.filled_meshes_2d.is_empty(), "shot 4 must emit C++20 triangulated SVG Path2D fill");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
