//! Layer 1: Core deterministic engine primitives, binary draw command stream, and extensible traits.

pub mod anim;
pub mod assets;
pub mod clock;
pub mod color;
pub mod draw;
pub mod error;
pub mod geom2d;
pub mod mesh3d;
pub mod rt;
pub mod scene;
pub mod timeline;
pub mod traits;

pub use anim::{Easing, Interpolate, Keyframe, KeyframeTrack, SpeedRamp, SpringCameraRig};
pub use assets::{GlyphBitmap, ImageAsset, ImageQuad2D, TextGlyphInstance};
pub use clock::{BeatClock, DeterministicRng, FrameClock, Rational, smoothstep};
pub use color::{HdrColor, srgb_to_linear};
pub use draw::{
    BlendMode, DrawCommand, DrawDecoder, DrawStream, Particle3D, RadialGlow2D, RoundedRect2D,
    StrokeHeader2D, SubSceneCard3D, WireEdge3D,
};
pub use error::CoreError;
pub use geom2d::{
    FillVertex2D, FilledMesh2D, GradientMode2D, MathCurve2D, MatteGroup2D, Path2D, PathCmd2D,
    Repeater2D, Shape2D, Shape2DKind,
};
pub use mesh3d::{
    MeshBatch3D, MeshInstance3D, MeshMaterial3D, MeshShadingMode, MeshSkinData, MorphTarget3D,
    RasterScene3D, SceneLight3D, SkinnedVertexExt, apply_morph_targets,
};
pub use rt::{
    RayTraceScene, RtAreaLight, RtAtmosphere, RtCompositeMode, RtDenoiseMode, RtEnvironment,
    RtHdriMap, RtInstance, RtMaterial, RtMesh, RtVertex,
};
pub use scene::{
    BackdropGlassRect2D, BloomSettings, BrushStrokeOverlay, Camera3D, CustomShaderPass, FramePlan,
    GradeSettings, ProjectedAnchor, PvStylizeSettings, SafeAreaGuidesOverlay, SelectionBoxOverlay,
    SubScenePlan, ViewportOverlay, WaterReflectionSettings,
};
pub use timeline::{
    ActiveEditSlice, ActiveShot, ChromaKeySettings, ColorGrade3Way, CurveLut256, EditClip,
    EditTimeline, HslQualifierSettings, Lut3D, NleClipEffect, Shot, ShotTimeline, TransitionKind,
    TransitionSpec, VectorMaskSettings, VectorMaskShape,
};
pub use traits::{
    AUDIO_SPECTRUM_BINS, AUDIO_WAVEFORM_SAMPLES, ActiveLyric, AudioGpuFrame, EvalContext,
    FrameProfile, FrameSink, Nv12FrameSink, PassTiming, RenderedFrame, RenderedNv12Frame,
    SceneProducer,
};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec2, Vec3};

    #[test]
    fn rational_clock_has_zero_drift() {
        let fps = Rational::FPS_60;
        let clock = FrameClock::new(3600, 7200, fps, 1920, 1080, 42).unwrap();
        assert!((clock.seconds() - 60.0).abs() < 1e-12);
        assert_eq!(fps.seconds_to_frame(60.0), 3600);

        let ntsc = Rational::FPS_23_976;
        assert!((ntsc.frame_to_seconds(24000) - 1001.0).abs() < 1e-9);
    }

    #[test]
    fn beat_clock_and_rng_are_deterministic_and_seekable() {
        let beat = BeatClock::new(128.0, 0.0, 4).unwrap();
        assert_eq!(beat.beat_index(0.0), 0);
        assert_eq!(beat.bar(60.0 / 128.0 * 4.0 + 1e-6), 1);
        assert!(beat.pulse(0.0, 6.0) > 0.99);

        let clock = FrameClock::new(100, 600, Rational::FPS_60, 1920, 1080, 999).unwrap();
        let mut r1 = clock.rng(1);
        let mut r2 = clock.rng(1);
        let mut r3 = clock.rng(2);
        assert_eq!(r1.next_u64(), r2.next_u64());
        assert_ne!(r1.next_u64(), r3.next_u64());
    }

    #[test]
    fn binary_draw_stream_roundtrips_all_command_types() {
        let mut stream = DrawStream::with_byte_capacity(4096);
        let cyan = HdrColor::from_hex("#22d3ee").unwrap().emission(2.5);
        let red = HdrColor::from_hex("#ff2a55").unwrap().emission(3.0);

        stream
            .clear_color(HdrColor::BLACK)
            .rounded_rect(RoundedRect2D {
                x: 10.0,
                y: 20.0,
                width: 300.0,
                height: 120.0,
                radii: [12.0, 4.0, 20.0, 0.0],
                fill: cyan.to_array(),
                stroke: red.to_array(),
                stroke_width: 2.0,
                feather_px: 1.0,
                blend: BlendMode::Alpha as u32,
                _pad: 0,
            })
            .radial_glow(RadialGlow2D {
                cx: 960.0,
                cy: 540.0,
                inner_radius: 10.0,
                outer_radius: 200.0,
                falloff_power: 3.0,
                blend: BlendMode::Additive as u32,
                _pad0: 0.0,
                _pad1: 0.0,
                color: cyan.to_array(),
            })
            .polyline(
                &[Vec2::new(0.0, 0.0), Vec2::new(100.0, 50.0)],
                3.0,
                1.2,
                cyan,
                red,
                BlendMode::Additive,
                false,
            )
            .cubic_bezier(
                &[
                    Vec2::new(0.0, 0.0),
                    Vec2::new(30.0, 80.0),
                    Vec2::new(70.0, 80.0),
                    Vec2::new(100.0, 0.0),
                ],
                2.5,
                1.0,
                0.25,
                cyan,
                red,
                BlendMode::Alpha,
                false,
            )
            .point_cloud_3d(
                &[Particle3D::new(Vec3::new(1.0, 2.0, 3.0), 0.1, cyan)],
                BlendMode::Additive,
            )
            .wireframe_3d(
                &[WireEdge3D::new(Vec3::ZERO, Vec3::Y, 2.0, 1.0, red)],
                BlendMode::Additive,
            )
            .sub_scene_card_3d(SubSceneCard3D::new(Mat4::IDENTITY, 0, 1.0, 0.02, 0.05, cyan));

        assert_eq!(stream.command_count(), 8);
        let decoded = DrawStream::from_bytes(stream.as_bytes()).unwrap();
        assert_eq!(decoded.command_count(), 8);
        let cmds: Vec<_> = decoded.iter().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(cmds.len(), 8);
    }

    #[test]
    fn rejects_truncated_or_unknown_draw_stream() {
        assert!(DrawStream::from_bytes(&[1, 2, 3]).is_err());
        let bad_op = 999u32.to_le_bytes();
        assert!(DrawStream::from_bytes(&bad_op).is_err());
    }

    #[test]
    fn procedural_rt_meshes_have_valid_indices_and_outward_ccw_winding() {
        let meshes = [
            RtMesh::plane_xz(1, 5.0, 5.0),
            RtMesh::box_mesh(2, Vec3::new(1.0, 2.0, 0.5)),
            RtMesh::uv_sphere(3, 1.2, 16, 24),
            RtMesh::torus(4, 1.5, 0.35, 24, 16),
            RtMesh::crystal_octahedron(5, 1.0, 1.8),
            RtMesh::gothic_arch(6, 2.0, 3.0, 2.2, 0.25, 0.3, 12),
            RtMesh::triangular_prism(7, 1.0, 0.8),
            RtMesh::cut_diamond(8, 1.0, 16),
            RtMesh::glass_chalice(9, 1.0, 24),
            RtMesh::glass_lens(10, 1.0, 0.4, 24),
            RtMesh::displaced_crater_terrain(11, 6.0, 6.0, 24, 0.85, 1.2, 0.7, 42),
            RtMesh::beveled_monolith(12, Vec3::new(0.6, 1.2, 0.4), 0.08),
            RtMesh::containment_canister(13, 0.45, 1.8, 24),
            RtMesh::spline_piano_ribbon(14, 24, 3.2, 2.4, 1.5),
        ];

        for m in &meshes {
            assert!(!m.vertices.is_empty());
            assert!(!m.indices.is_empty());
            assert_eq!(m.indices.len() % 3, 0);
            for tri in m.indices.as_chunks::<3>().0 {
                let v0 = &m.vertices[tri[0] as usize];
                let v1 = &m.vertices[tri[1] as usize];
                let v2 = &m.vertices[tri[2] as usize];
                let p0 = Vec3::from(v0.position);
                let p1 = Vec3::from(v1.position);
                let p2 = Vec3::from(v2.position);
                let geo_n = (p1 - p0).cross(p2 - p0);
                assert!(
                    geo_n.length_squared() > 1e-10,
                    "mesh {} has degenerate triangle",
                    m.id
                );
                let avg_n = (Vec3::from(v0.normal) + Vec3::from(v1.normal) + Vec3::from(v2.normal))
                    .normalize();
                assert!(
                    geo_n.dot(avg_n) > 0.0,
                    "mesh {} has inverted triangle winding (dot={})",
                    m.id,
                    geo_n.dot(avg_n)
                );
            }
        }
    }

    #[test]
    fn keyframes_speed_ramp_and_beat_cut_timeline_are_exact_and_seekable() {
        // CubicBezier & KeyframeTrack evaluation
        let track = KeyframeTrack::new(vec![
            Keyframe {
                time: 0.0,
                value: 0.0f32,
                easing: Easing::CubicBezier(0.22, 1.0, 0.36, 1.0),
            },
            Keyframe {
                time: 2.0,
                value: 100.0f32,
                easing: Easing::Linear,
            },
        ]);
        assert!((track.evaluate(0.0).unwrap() - 0.0).abs() < 1e-5);
        assert!((track.evaluate(2.0).unwrap() - 100.0).abs() < 1e-5);
        let mid = track.evaluate(1.0).unwrap();
        assert!(mid > 75.0 && mid < 99.0, "ease-out cubic-bezier mid={mid}");

        // Monotonic SpeedRamp integration: linear ramp from 1.0 to 3.0 over 2s -> exact area = 4.0s!
        let ramp = SpeedRamp::from_knots(vec![(0.0, 1.0), (2.0, 3.0)]);
        assert!((ramp.integrate_source_time(2.0) - 4.0).abs() < 1e-6);
        assert!((ramp.integrate_source_time(1.0) - 1.5).abs() < 1e-6);

        // Beat-cut montage timeline generation & transition resolution
        let tl = EditTimeline::from_beat_cuts(&[1.0, 2.0, 3.0], 4.0, 3, &[5.0, 5.0, 5.0], 0.3);
        assert_eq!(tl.clips.len(), 4);
        assert!(matches!(
            tl.resolve_at(0.25),
            Some(ActiveEditSlice::Single { .. })
        ));
        assert!(matches!(
            tl.resolve_at(1.02),
            Some(ActiveEditSlice::Transition { .. })
        ));

        // 3D -> 2D anchor projection, Dutch roll, SpringCameraRig & ShotTimeline
        let cam = Camera3D {
            eye: Vec3::new(0.0, 0.0, 5.0),
            target: Vec3::ZERO,
            ..Default::default()
        };
        let center = cam.project_to_screen(Vec3::ZERO, 1920.0, 1080.0).unwrap();
        assert!(center.visible);
        assert!((center.screen_pos.x - 960.0).abs() < 1.0);
        assert!((center.screen_pos.y - 540.0).abs() < 1.0);
        let rolled = cam.with_roll(0.25);
        assert!(rolled.up.x.abs() > 0.1);
        let rig = SpringCameraRig::default();
        assert!(rig.impulse_value(0.0) > 0.99);
        let shots = ShotTimeline::from_durations(&[("s1", 1.5, 0), ("s2", 2.0, 1)]);
        let active = shots.resolve(2.0).unwrap();
        assert_eq!(active.shot.id, "s2");
        assert!((active.progress - 0.25).abs() < 1e-4);

        // 2D SVG Path parsing, C++20 concave fill triangulation, Trim Paths & Repeater2D
        let svg_star = Path2D::from_svg_d("M 0 -100 L 24 -24 L 100 0 L 24 24 L 0 100 L -24 24 L -100 0 L -24 -24 Z");
        let mesh = svg_star.to_filled_mesh(
            HdrColor::WHITE,
            HdrColor::new(0.8, 0.02, 0.04, 1.0),
            0.0,
            BlendMode::Alpha,
            0.5,
        );
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.indices.len(), 18);
        let mut ds = DrawStream::with_byte_capacity(1024);
        svg_star.emit_trimmed_stroke(
            &mut ds,
            3.0,
            1.0,
            HdrColor::WHITE,
            HdrColor::WHITE,
            BlendMode::Alpha,
            0.1,
            0.65,
            0.0,
            0.5,
        );
        assert_eq!(ds.command_count(), 1);
        let heart = MathCurve2D::heart_curve(Vec2::new(500.0, 500.0), 120.0, 64);
        assert_eq!(heart.len(), 64);
        let tip = MathCurve2D::emit_trimmed_polyline(
            &heart,
            true,
            &mut ds,
            3.0,
            1.0,
            HdrColor::WHITE,
            HdrColor::WHITE,
            BlendMode::Alpha,
            0.0,
            1.0,
            0.0,
        );
        assert!(tip.is_some(), "full closed MathCurve2D trim must emit cleanly");
        let radial = Repeater2D::radial(
            Shape2D::swiss_sparkle(0.0, 0.0, 18.0, HdrColor::WHITE),
            12,
            Vec2::new(960.0, 540.0),
            240.0,
            0.0,
            std::f32::consts::TAU,
            true,
            None,
        );
        assert_eq!(radial.len(), 12);
    }
}
