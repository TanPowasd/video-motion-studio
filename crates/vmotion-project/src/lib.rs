//! Layer 3: Open Declarative PV & AI Video-Editing Project IR (`.vmotion.json`), Validator,
//! Atomic Patch Engine, Starter Templates, and Deterministic `SceneProducer` Runtime.

mod domain_runtime;
pub mod domain_templates;
pub mod error;
pub mod runtime;
pub mod schema;
pub mod templates;
pub mod validate;

pub use domain_templates::{starter_model3d_showcase, starter_music_pv, starter_nle_edit};
pub use error::{DiagnosticSeverity, ProjectError, ValidationDiagnostic, ValidationReport};
pub use runtime::PreparedProject;
pub use schema::{
    AnimScalar, AnimVec3, AssetsSpec, AudioClipSpec, AudioSpec, AutoBeatCutSpec, ColorSpec,
    EasingName, EditClipSpec, EditorialTypoSpec, LayerItemSpec, LayerKindSpec, LightSpec,
    MathCurve2DSpec, MatteGroup2DSpec, MatteTextSpec, MeshAssetSpec, MeshGeneratorSpec,
    PROJECT_SCHEMA_VERSION, Path2DSpec, ProjectSpec, RasterInstanceSpec, RasterMaterialSpec,
    RasterRepeater3DSpec, Repeater2DSpec, RtInstanceSpec, RtMaterialSpec, ScalarKey, Shape2DSpec,
    Vector2DShapeSpec, compact_schema_guide, schema_guide_for_topic,
};
pub use templates::{
    starter_ai_beat_edit, starter_antibody_pv, starter_geometry_2d_pv, starter_glass_rt_pv,
};
pub use validate::{
    ProjectPatch, apply_patches, load_model3d_file, load_music_song_file, load_nle_sequence_file,
    load_project, resolve_asset_path, save_project_atomic, validate_project,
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

    #[test]
    fn topic_schema_guides_stay_under_3kb_budget() {
        for topic in ["overview", "tsx", "nle", "music", "model3d"] {
            let guide = schema_guide_for_topic(topic);
            let json = serde_json::to_string(&guide).unwrap();
            assert!(
                json.len() < 3_000,
                "schema_guide_for_topic({topic:?}) exceeded 3,000 byte budget: {} bytes",
                json.len()
            );
        }
    }

    #[test]
    fn music_model3d_and_nle_validate_prepare_evaluate_and_render_gpu_zero_diff() {
        use vmotion_core::{
            ChromaKeySettings, HslQualifierSettings, VectorMaskSettings, VectorMaskShape,
        };
        use vmotion_gpu::{GpuPreference, GpuRenderer};
        use vmotion_model3d::{
            Color3DSpec, Model3DMaterialSpec, ProceduralTextureKind, ProceduralTextureSpec,
            bake_procedural_texture_png, starter_mecha_bot_model,
        };
        use vmotion_music::starter_cyber_electronic_song;
        use vmotion_native_cpp::diff_rgba8;
        use vmotion_nle::NleEditOp;

        let dir = std::env::temp_dir().join(format!(
            "vmotion_v2_domains_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();

        // 1. Inline MusicSongSpec (`starter_music_pv`) -> PCM + MusicTriggerTrack + deterministic GPU render
        let mut music_spec = starter_music_pv();
        music_spec.duration_sec = 2.0;
        let music_rep = validate_project(&music_spec, &dir);
        assert!(music_rep.valid, "starter_music_pv must validate: {music_rep:?}");

        // Verify SetMusicSong patch works cleanly
        let (patched_music, pm_rep) = apply_patches(
            &music_spec,
            &[ProjectPatch::SetMusicSong {
                song: starter_cyber_electronic_song(),
            }],
            &dir,
        )
        .unwrap();
        assert!(pm_rep.valid);
        assert!(patched_music.audio.music_song.is_some());

        let music_prep = PreparedProject::prepare(patched_music, &dir, Some((320, 180))).unwrap();
        let triggers = music_prep
            .music_triggers
            .as_ref()
            .expect("music_song must populate PreparedProject::music_triggers");
        assert!(!triggers.frames.is_empty());
        assert!(
            music_prep.audio_track.samples.iter().any(|&s| s.abs() > 1e-3),
            "synthesized music track must have non-zero audio signal"
        );
        let m_clk = music_prep.base_clock().unwrap().at_frame(30);
        let m_audio = music_prep.audio_timeline.frame_at(m_clk.frame);
        let m_plan = music_prep.eval_frame(m_clk);
        let m_a = renderer.render_frame(m_clk, m_audio, &m_plan).unwrap();
        let m_b = renderer.render_frame(m_clk, m_audio, &m_plan).unwrap();
        assert_eq!(diff_rgba8(&m_a.rgba8, &m_b.rgba8).unwrap().max_channel_diff, 0);
        assert!(m_a.rgba8.iter().any(|&v| v > 15), "music PV frame must not be blank");

        // 2. Inline Model3D (`starter_model3d_showcase` using `starter_mecha_bot_model()`) -> GPU skinning zero-diff
        let mut m3d_spec = starter_model3d_showcase();
        m3d_spec.duration_sec = 2.0;
        let m3d_rep = validate_project(&m3d_spec, &dir);
        assert!(m3d_rep.valid, "starter_model3d_showcase must validate: {m3d_rep:?}");

        // Also test external `.vm3d.json` + SetModel3DAsset patch
        let vm3d_path = dir.join("mecha.vm3d.json");
        std::fs::write(
            &vm3d_path,
            serde_json::to_string(&starter_mecha_bot_model()).unwrap(),
        )
        .unwrap();
        let (patched_m3d, pm3d_rep) = apply_patches(
            &m3d_spec,
            &[ProjectPatch::SetModel3DAsset {
                id: "hero_bot".into(),
                path: "mecha.vm3d.json".into(),
            }],
            &dir,
        )
        .unwrap();
        assert!(pm3d_rep.valid);
        assert!(patched_m3d.assets.models_3d.contains_key("hero_bot"));

        let m3d_prep = PreparedProject::prepare(patched_m3d, &dir, Some((320, 180))).unwrap();
        let clk_0 = m3d_prep.base_clock().unwrap().at_frame(0);
        let clk_30 = m3d_prep.base_clock().unwrap().at_frame(30);
        let plan_0 = m3d_prep.eval_frame(clk_0);
        let plan_30 = m3d_prep.eval_frame(clk_30);
        let rs0 = plan_0.raster_3d.as_ref().expect("Model3D must emit RasterScene3D");
        let rs30 = plan_30.raster_3d.as_ref().expect("Model3D must emit RasterScene3D");
        assert!(!rs0.bone_matrices.is_empty(), "mecha bot must emit GPU bone palette");
        assert!(!rs0.skin_meshes.is_empty(), "mecha bot must emit GPU skin data");
        assert_ne!(
            rs0.bone_matrices, rs30.bone_matrices,
            "animated clip must produce distinct bone matrices at frame 0 vs frame 30"
        );
        let a30 = m3d_prep.audio_timeline.frame_at(clk_30.frame);
        let r_a = renderer.render_frame(clk_30, a30, &plan_30).unwrap();
        let r_b = renderer.render_frame(clk_30, a30, &plan_30).unwrap();
        assert_eq!(diff_rgba8(&r_a.rgba8, &r_b.rgba8).unwrap().max_channel_diff, 0);
        assert!(r_a.rgba8.iter().any(|&v| v > 20), "Model3D rendered frame must not be blank");

        // 3. Inline NleSequence (`starter_nle_edit` + real PNG media + ChromaKey/Mask/Curves/HSL + ApplyNleOp)
        let png_bytes = bake_procedural_texture_png(
            &Model3DMaterialSpec {
                name: Some("test_plate".into()),
                base_color: Color3DSpec::Rgba([0.05, 0.85, 0.18, 1.0]),
                ..Default::default()
            },
            &ProceduralTextureSpec {
                kind: ProceduralTextureKind::Checker,
                scale: 4.0,
                resolution: 64,
                color_a: Some(Color3DSpec::Rgba([0.0, 0.82, 0.16, 1.0])),
                color_b: Some(Color3DSpec::Rgba([0.92, 0.15, 0.22, 1.0])),
            },
        )
        .unwrap();
        let plate_a = dir.join("plate_a.png");
        let plate_b = dir.join("plate_b.png");
        std::fs::write(&plate_a, &png_bytes).unwrap();
        std::fs::write(&plate_b, &png_bytes).unwrap();

        let mut nle_spec = starter_nle_edit(&["plate_a.png".into(), "plate_b.png".into()]);
        // Enable Chroma Key + Vector Mask + HSL Qualifier on clip_00 to exercise full GPU NleClipEffect pipeline
        if let LayerKindSpec::NleSequence {
            spec: Some(ref mut seq),
            ..
        } = nle_spec.tracks[1].kind
        {
            let clip0 = &mut seq.video_tracks[0].clips[0];
            clip0.effect.chroma_key = ChromaKeySettings {
                enabled: true,
                key_color: [0.0, 0.82, 0.16],
                similarity: 0.30,
                smoothness: 0.10,
                spill_suppress: 0.50,
                edge_shrink: 0.0,
            };
            clip0.effect.mask = VectorMaskSettings {
                shape: VectorMaskShape::Ellipse,
                center: [0.5, 0.5],
                size: [0.85, 0.85],
                corner_radius: 0.0,
                rotation_rad: 0.0,
                feather: 0.04,
                invert: false,
            };
            clip0.effect.hsl_qualifier = HslQualifierSettings {
                enabled: true,
                hue_center: 0.0,
                hue_width: 0.15,
                sat_min: 0.2,
                sat_max: 1.0,
                luma_min: 0.05,
                luma_max: 0.95,
                softness: 0.05,
                hue_shift: 0.05,
                sat_scale: 1.2,
                luma_offset: 0.02,
                invert: false,
            };
        }

        let nle_rep = validate_project(&nle_spec, &dir);
        assert!(nle_rep.valid, "starter_nle_edit must validate: {nle_rep:?}");

        // Exercise ProjectPatch::ApplyNleOp (RazorCut on V1 at 1.0s)
        let (patched_nle, pn_rep) = apply_patches(
            &nle_spec,
            &[ProjectPatch::ApplyNleOp {
                layer_id: "nle-main".into(),
                op: NleEditOp::RazorCut {
                    track_id: "V1".into(),
                    time_sec: 1.0,
                },
            }],
            &dir,
        )
        .unwrap();
        assert!(pn_rep.valid);
        if let LayerKindSpec::NleSequence {
            spec: Some(ref seq),
            ..
        } = patched_nle.tracks[1].kind
        {
            assert_eq!(
                seq.video_tracks[0].clips.len(),
                3,
                "RazorCut at 1.0s must split clip_00 into 2 clips (total 3)"
            );
        } else {
            panic!("expected inline NleSequence after ApplyNleOp");
        }

        let nle_prep = PreparedProject::prepare(patched_nle, &dir, Some((320, 180))).unwrap();
        let nle_clk = nle_prep.base_clock().unwrap().at_frame(30); // t = 0.5s (active clip + ADJ1 + karaoke SUB1)
        let nle_audio = nle_prep.audio_timeline.frame_at(nle_clk.frame);
        let nle_plan = nle_prep.eval_frame(nle_clk);
        assert!(
            nle_plan.nle_effects.len() >= 2,
            "must emit clip NleClipEffect + ADJ1 curve NleClipEffect (got {})",
            nle_plan.nle_effects.len()
        );
        assert!(!nle_plan.text_glyphs.is_empty(), "karaoke subtitle must emit text glyphs");
        let n_a = renderer.render_frame(nle_clk, nle_audio, &nle_plan).unwrap();
        let n_b = renderer.render_frame(nle_clk, nle_audio, &nle_plan).unwrap();
        assert_eq!(diff_rgba8(&n_a.rgba8, &n_b.rgba8).unwrap().max_channel_diff, 0);
        assert!(n_a.rgba8.iter().any(|&v| v > 15), "NLE rendered frame must not be blank");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
