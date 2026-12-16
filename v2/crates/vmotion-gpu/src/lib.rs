//! Layer 2: Unified Linear-Light `RGBA16F` HDR `wgpu` Render Graph Engine.

pub mod context;
pub mod error;
pub mod graph;
pub mod pipelines;
pub mod pool;
pub mod readback;
pub(crate) mod geom2d_gpu;
pub(crate) mod mesh_raster;
pub(crate) mod nle;
pub(crate) mod rt;
pub(crate) mod text_image;

pub use context::{AdapterReport, GpuContext, GpuPreference};
pub use error::GpuError;
pub use graph::{
    CustomGraphPass, GpuRenderer, GraphPassContext, ViewportPresentOptions,
    compute_letterbox_viewport,
};
pub use vmotion_core::{Nv12FrameSink, RenderedNv12Frame};

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Mat4, Vec2, Vec3};
    use vmotion_core::{
        AudioGpuFrame, BlendMode, BloomSettings, Camera3D, CustomShaderPass, DrawStream,
        FrameClock, FramePlan, GlyphBitmap, HdrColor, ImageAsset, ImageQuad2D, Particle3D,
        Rational, RayTraceScene, RtAreaLight, RtAtmosphere, RtCompositeMode, RtDenoiseMode,
        RtEnvironment, RtHdriMap, RtInstance, RtMaterial, RtMesh, SubSceneCard3D, SubScenePlan,
        TextGlyphInstance, WaterReflectionSettings, WireEdge3D,
    };
    use vmotion_native_cpp::{diff_rgba8, rgba8_to_nv12_bt709};

    fn sample_plan() -> FramePlan {
        let mut sub_cmd = DrawStream::with_byte_capacity(1024);
        sub_cmd.polyline(
            &[Vec2::new(40.0, 180.0), Vec2::new(280.0, 60.0)],
            4.0,
            1.5,
            HdrColor::new(0.2, 2.8, 3.2, 1.0),
            HdrColor::new(3.0, 0.4, 1.2, 1.0),
            BlendMode::Additive,
            false,
        );

        let mut main_cmd = DrawStream::with_byte_capacity(4096);
        let particles: Vec<Particle3D> = (0..1024)
            .map(|i| {
                let a = i as f32 * 0.17;
                Particle3D::new(
                    Vec3::new(a.cos() * 1.5, (a * 0.3).sin(), a.sin() * 1.5),
                    0.04,
                    HdrColor::new(0.2, 2.2, 3.0, 1.0),
                )
            })
            .collect();
        main_cmd
            .point_cloud_3d(&particles, BlendMode::Additive)
            .wireframe_3d(
                &[WireEdge3D::new(
                    Vec3::new(-1.5, -1.0, 0.0),
                    Vec3::new(1.5, 1.0, 0.0),
                    2.5,
                    1.2,
                    HdrColor::new(3.0, 0.3, 0.5, 1.0),
                )],
                BlendMode::Additive,
            )
            .sub_scene_card_3d(SubSceneCard3D::new(
                Mat4::from_rotation_y(0.35),
                0,
                0.95,
                0.02,
                0.04,
                HdrColor::new(0.4, 2.5, 3.0, 1.0),
            ));

        FramePlan {
            camera: Camera3D::default(),
            clear_color: HdrColor::new(0.005, 0.008, 0.02, 1.0),
            sub_scenes: vec![SubScenePlan {
                name: "card-0".into(),
                width: 320,
                height: 180,
                camera: Camera3D::default(),
                clear_color: HdrColor::new(0.02, 0.03, 0.06, 1.0),
                commands: sub_cmd,
            }],
            main_commands: main_cmd,
            custom_shaders: vec![],
            bloom: BloomSettings::default(),
            water: WaterReflectionSettings {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn gpu_render_is_deterministic_zero_diff_and_supports_custom_wgsl() {
        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        let clock = FrameClock::new(12, 120, Rational::FPS_60, 640, 360, 42).unwrap();
        let mut audio = AudioGpuFrame::default();
        audio.spectrum[4] = 0.85;
        let mut plan = sample_plan();

        plan.custom_shaders.push(CustomShaderPass {
            id: "audio-pulse-tint".into(),
            wgsl_source: r#"
@fragment
fn fs_main(in: FsIn) -> @location(0) vec4<f32> {
    let base = textureSample(input_tex, input_sampler, in.uv);
    let boost = 1.0 + audio.spectrum[4] * u.user[0].x;
    return vec4<f32>(base.rgb * boost, base.a);
}
"#
            .into(),
            uniforms: {
                let mut u = [[0.0f32; 4]; 16];
                u[0] = [0.25, 0.0, 0.0, 0.0];
                u
            },
        });

        let a = renderer.render_frame(clock, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock, &audio, &plan).unwrap();

        assert_eq!(a.rgba8.len(), 640 * 360 * 4);
        assert!(a.rgba8.iter().any(|&v| v > 20), "rendered frame should not be blank");

        let diff = diff_rgba8(&a.rgba8, &b.rgba8).unwrap();
        assert_eq!(
            diff.max_channel_diff, 0,
            "deterministic GPU render must produce zero pixel drift"
        );

        // Verify GPU-native NV12 compute output matches CPU C++20 AVX2 NV12 within <= 2 LSB!
        let gpu_nv12 = renderer.render_frame_nv12(clock, &audio, &plan).unwrap();
        let y_bytes = (clock.width * clock.height) as usize;
        let mut cpu_y = vec![0u8; y_bytes];
        let mut cpu_uv = vec![0u8; y_bytes / 2];
        rgba8_to_nv12_bt709(
            &a.rgba8,
            clock.width,
            clock.height,
            clock.width * 4,
            &mut cpu_y,
            &mut cpu_uv,
            false,
        )
        .unwrap();
        let max_y_diff = gpu_nv12.nv12[..y_bytes]
            .iter()
            .zip(cpu_y.iter())
            .map(|(&g, &c)| g.abs_diff(c))
            .max()
            .unwrap_or(0);
        let max_uv_diff = gpu_nv12.nv12[y_bytes..]
            .iter()
            .zip(cpu_uv.iter())
            .map(|(&g, &c)| g.abs_diff(c))
            .max()
            .unwrap_or(0);
        assert!(
            max_y_diff <= 2 && max_uv_diff <= 2,
            "GPU NV12 vs CPU AVX2 NV12 mismatch: max_y={max_y_diff} max_uv={max_uv_diff}"
        );

        // Broken custom WGSL must return a clean ShaderCompile error instead of crashing
        let mut bad_plan = plan;
        bad_plan.custom_shaders[0].wgsl_source = "fn broken_wgsl( { ??? }".into();
        let err = renderer.render_frame(clock, &audio, &bad_plan);
        assert!(matches!(err, Err(GpuError::ShaderCompile { .. })));
    }

    #[test]
    fn hardware_ray_tracing_path_tracer_is_deterministic_and_caches_blas() {
        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        eprintln!(
            "[rt-test] adapter={} backend={} supports_ray_query={}",
            renderer.ctx.report.name,
            renderer.ctx.report.backend,
            renderer.ctx.report.supports_ray_query
        );
        if !renderer.ctx.report.supports_ray_query {
            return;
        }

        let clock = FrameClock::new(24, 240, Rational::FPS_60, 640, 360, 777).unwrap();
        let mut audio = AudioGpuFrame::default();
        audio.bands_lo[1] = 0.75; // bass
        audio.summary[3] = 0.6;   // beat_pulse
        audio.spectrum[4] = 0.9;

        let rt_scene = RayTraceScene {
            spp: 2,
            max_bounces: 4,
            render_scale: 1.0,
            composite: RtCompositeMode::Backdrop,
            denoise: RtDenoiseMode::default(),
            meshes: vec![
                RtMesh::plane_xz(1, 20.0, 20.0),
                RtMesh::uv_sphere(2, 0.85, 20, 32),
                RtMesh::crystal_octahedron(3, 0.7, 1.6),
                RtMesh::torus(4, 1.35, 0.12, 32, 16),
                RtMesh::gothic_arch(5, 2.4, 2.2, 1.8, 0.28, 0.35, 14),
            ],
            materials: vec![
                RtMaterial::metal(HdrColor::new(0.14, 0.16, 0.22, 1.0), 0.08).with_checker(1.25, 0.8),
                RtMaterial::metal(HdrColor::new(0.92, 0.95, 1.0, 1.0), 0.02),
                RtMaterial::glass(HdrColor::new(1.0, 0.18, 0.38, 1.0), 1.65, 0.02),
                RtMaterial::emissive(HdrColor::new(0.15, 0.9, 1.0, 1.0), 6.0, Some(4)),
                RtMaterial::diffuse(HdrColor::new(0.18, 0.22, 0.30, 1.0), 0.45),
            ],
            instances: vec![
                RtInstance::new(1, Mat4::from_translation(Vec3::new(0.0, -1.2, 0.0)), 0),
                RtInstance::new(2, Mat4::from_translation(Vec3::new(-1.3, -0.35, 0.0)), 1),
                RtInstance::new(
                    3,
                    Mat4::from_translation(Vec3::new(1.25, 0.1, 0.2)) * Mat4::from_rotation_y(0.5),
                    2,
                ),
                RtInstance::new(
                    4,
                    Mat4::from_translation(Vec3::new(0.0, 0.2, -0.4)) * Mat4::from_rotation_x(1.1),
                    3,
                ),
                RtInstance::new(5, Mat4::from_translation(Vec3::new(0.0, -1.2, -3.5)), 4),
            ],
            env: RtEnvironment {
                area_lights: vec![
                    RtAreaLight::new(
                        Vec3::new(-2.8, 2.4, 2.2),
                        0.45,
                        HdrColor::new(0.2, 0.9, 1.0, 1.0),
                        16.0,
                    ),
                    RtAreaLight::new(
                        Vec3::new(2.8, 2.2, 1.8),
                        0.45,
                        HdrColor::new(1.0, 0.22, 0.45, 1.0),
                        14.0,
                    ),
                ],
                ..Default::default()
            },
        };

        let mut main_cmd = DrawStream::with_byte_capacity(2048);
        main_cmd.point_cloud_3d(
            &[Particle3D::new(
                Vec3::new(0.0, 0.2, 0.8),
                0.08,
                HdrColor::new(0.2, 2.8, 3.5, 1.0),
            )],
            BlendMode::Additive,
        );

        let plan = FramePlan {
            camera: Camera3D {
                eye: Vec3::new(0.0, 0.9, 5.2),
                target: Vec3::new(0.0, 0.1, -0.5),
                ..Default::default()
            },
            main_commands: main_cmd,
            ray_trace: Some(rt_scene),
            ..Default::default()
        };

        let a = renderer.render_frame(clock, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock, &audio, &plan).unwrap();

        assert_eq!(
            renderer.rt_blas_builds(),
            5,
            "all 5 static RT meshes must build BLAS once and hit cache on frame 2"
        );
        assert!(
            a.rgba8.iter().any(|&v| v > 80),
            "ray-traced frame should have vivid illuminated pixels"
        );
        let diff = diff_rgba8(&a.rgba8, &b.rgba8).unwrap();
        assert_eq!(
            diff.max_channel_diff, 0,
            "hardware ray-traced path tracer must be 100% deterministic (zero pixel drift)"
        );
    }

    #[test]
    fn optical_glass_multidispatch_path_tracer_and_svgf_work_deterministically() {
        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        if !renderer.ctx.report.supports_ray_query {
            return;
        }

        let clock0 = FrameClock::new(10, 120, Rational::FPS_60, 320, 180, 99).unwrap();
        let clock1 = clock0.at_frame(11);
        let audio = AudioGpuFrame::default();

        // Multi-dispatch 12 SPP (3 batches of 4 SPP in RGBA32Float accum_buf) + optical glass + MIS emissive panel!
        let glass_scene = RayTraceScene {
            spp: 12,
            max_bounces: 10,
            render_scale: 1.0,
            composite: RtCompositeMode::Backdrop,
            denoise: RtDenoiseMode::Off,
            meshes: vec![
                RtMesh::plane_xz(11, 12.0, 12.0),
                RtMesh::box_mesh(12, Vec3::new(1.5, 0.04, 1.5)),
                RtMesh::glass_chalice(13, 0.9, 24),
                RtMesh::cut_diamond(14, 0.5, 12),
                RtMesh::triangular_prism(15, 0.5, 0.5),
            ],
            materials: vec![
                RtMaterial::diffuse(HdrColor::new(0.55, 0.55, 0.55, 1.0), 0.35),
                RtMaterial::emissive(HdrColor::new(1.0, 0.95, 0.9, 1.0), 7.0, None),
                RtMaterial::prism_glass(HdrColor::new(0.95, 0.99, 1.0, 1.0), 1.52, 0.04),
                RtMaterial::diamond(HdrColor::new(0.95, 0.98, 1.0, 1.0)),
                RtMaterial::frosted_glass(HdrColor::new(0.3, 0.95, 0.85, 1.0), 1.5, 0.2),
            ],
            instances: vec![
                RtInstance::new(11, Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0)), 0),
                RtInstance::new(12, Mat4::from_translation(Vec3::new(0.0, 3.2, 0.0)), 1),
                RtInstance::new(13, Mat4::from_translation(Vec3::new(0.0, -0.5, 0.0)), 2),
                RtInstance::new(14, Mat4::from_translation(Vec3::new(1.2, 0.1, 0.3)), 3),
                RtInstance::new(15, Mat4::from_translation(Vec3::new(-1.2, -0.1, 0.3)), 4),
            ],
            env: RtEnvironment::default(),
        };

        let mut plan = FramePlan {
            camera: Camera3D {
                eye: Vec3::new(0.0, 1.1, 4.2),
                target: Vec3::new(0.0, 0.2, 0.0),
                ..Default::default()
            },
            ray_trace: Some(glass_scene),
            ..Default::default()
        };

        // 1. Multi-dispatch unbiased 12 SPP x 10 bounces must be bit-exact deterministic!
        let a = renderer.render_frame(clock0, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock0, &audio, &plan).unwrap();
        assert_eq!(renderer.rt_blas_builds(), 5);
        assert!(a.rgba8.iter().any(|&v| v > 100));
        assert_eq!(diff_rgba8(&a.rgba8, &b.rgba8).unwrap().max_channel_diff, 0);

        // 2. Spatiotemporal SVGF consecutive frames (10 -> 11) execute cleanly without validation errors
        if let Some(rt) = plan.ray_trace.as_mut() {
            rt.spp = 2;
            rt.denoise = RtDenoiseMode::Svgf {
                temporal_alpha: 0.15,
                passes: 3,
                phi_color: 1.5,
                phi_normal: 64.0,
                phi_depth: 1.1,
            };
        }
        let f0 = renderer.render_frame(clock0, &audio, &plan).unwrap();
        let f1 = renderer.render_frame(clock1, &audio, &plan).unwrap();
        assert!(f0.rgba8.iter().any(|&v| v > 100));
        assert!(f1.rgba8.iter().any(|&v| v > 100));
    }

    #[test]
    fn gpu_glyph_atlas_image_quad_dof_hdri_and_volumetric_fog_render_deterministically() {
        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        if !renderer.ctx.report.supports_ray_query {
            return;
        }

        let clock = FrameClock::new(5, 120, Rational::FPS_60, 320, 180, 1234).unwrap();
        let audio = AudioGpuFrame::default();

        // Synthetic 16x8 equirectangular HDRI
        let mut hdri_rgba = Vec::with_capacity(16 * 8 * 4);
        for y in 0..8 {
            for _ in 0..16 {
                let sky = (1.0 - y as f32 / 7.0) * 1.5;
                hdri_rgba.extend_from_slice(&[0.2 + sky, 0.4 + sky, 0.8 + sky, 1.0]);
            }
        }
        let hdri = RtHdriMap {
            id: 777,
            version: 1,
            width: 16,
            height: 8,
            rgba32f: hdri_rgba,
            intensity: 1.0,
            rotation_y_rad: 0.25,
        };

        // Synthetic 8x8 glyph bitmap + 8x8 RGBA8 image
        let glyph_bmp = GlyphBitmap {
            key: 4242,
            width: 8,
            height: 8,
            alpha: vec![255u8; 64],
        };
        let img = ImageAsset {
            id: 888,
            version: 1,
            width: 8,
            height: 8,
            rgba8: [40, 200, 255, 255].repeat(64),
        };

        let rt_scene = RayTraceScene {
            spp: 2,
            max_bounces: 4,
            render_scale: 1.0,
            composite: RtCompositeMode::Backdrop,
            denoise: RtDenoiseMode::default(),
            meshes: vec![
                RtMesh::plane_xz(301, 10.0, 10.0),
                RtMesh::uv_sphere(302, 0.8, 16, 24),
            ],
            materials: vec![
                RtMaterial::diffuse(HdrColor::new(0.25, 0.25, 0.3, 1.0), 0.4),
                RtMaterial::metal(HdrColor::new(0.95, 0.96, 1.0, 1.0), 0.02),
            ],
            instances: vec![
                RtInstance::new(301, Mat4::from_translation(Vec3::new(0.0, -0.8, 0.0)), 0),
                RtInstance::new(302, Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0)), 1),
            ],
            env: RtEnvironment {
                atmosphere: RtAtmosphere {
                    enabled: true,
                    density: 0.04,
                    anisotropy: 0.65,
                    steps: 10,
                    ..Default::default()
                },
                hdri: Some(hdri),
                ..Default::default()
            },
        };

        let plan = FramePlan {
            camera: Camera3D {
                eye: Vec3::new(0.0, 0.8, 4.5),
                target: Vec3::ZERO,
                ..Default::default()
            }
            .with_autofocus_dof(0.06),
            images: vec![img],
            image_quads: vec![ImageQuad2D::new(888, 16.0, 16.0, 48.0, 48.0).with_radius(8.0)],
            glyph_bitmaps: vec![glyph_bmp],
            text_glyphs: vec![TextGlyphInstance {
                x: 80.0,
                y: 24.0,
                width: 24.0,
                height: 24.0,
                glyph_key: 4242,
                color: HdrColor::new(0.3, 2.5, 3.0, 1.0),
                blend: BlendMode::Alpha,
                clip_rect: [0.0; 4],
                xform: [0.0; 4],
            }],
            ray_trace: Some(rt_scene),
            ..Default::default()
        };

        let a = renderer.render_frame(clock, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock, &audio, &plan).unwrap();
        assert_eq!(renderer.glyph_atlas_uploads(), 1);
        assert!(a.rgba8.iter().any(|&v| v > 120));
        assert_eq!(diff_rgba8(&a.rgba8, &b.rgba8).unwrap().max_channel_diff, 0);
    }

    #[test]
    fn gpu_transitions_3way_grade_and_3d_lut_match_nv12_and_are_deterministic() {
        use vmotion_core::{ColorGrade3Way, GradeSettings, Lut3D, TransitionKind, TransitionSpec};

        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        let clock = FrameClock::new(15, 120, Rational::FPS_60, 320, 180, 2026).unwrap();
        let audio = AudioGpuFrame::default();

        // Two distinct synthetic video clips (cyan diagonal pattern vs crimson grid)
        let mut rgba_a = Vec::with_capacity(64 * 36 * 4);
        let mut rgba_b = Vec::with_capacity(64 * 36 * 4);
        for y in 0..36u32 {
            for x in 0..64u32 {
                let diag = ((x + y) % 8 < 4) as u8;
                rgba_a.extend_from_slice(&[20, 180 + diag * 60, 240, 255]);
                let grid = ((x % 8 == 0) || (y % 8 == 0)) as u8;
                rgba_b.extend_from_slice(&[235, 30 + grid * 90, 85 + grid * 80, 255]);
            }
        }
        let clip_a = ImageAsset {
            id: 5001,
            version: 1,
            width: 64,
            height: 36,
            rgba8: rgba_a,
        };
        let clip_b = ImageAsset {
            id: 5002,
            version: 1,
            width: 64,
            height: 36,
            rgba8: rgba_b,
        };

        // 8x8x8 warm cinema 3D LUT (RGBA32F, R-fastest)
        let n = 8usize;
        let mut lut_data = Vec::with_capacity(n * n * n * 4);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let rf = (r as f32 / (n - 1) as f32).powf(0.92).min(1.0);
                    let gf = g as f32 / (n - 1) as f32;
                    let bf = (b as f32 / (n - 1) as f32 * 0.90 + 0.04).min(1.0);
                    lut_data.extend_from_slice(&[rf, gf, bf, 1.0]);
                }
            }
        }
        let lut = Lut3D {
            id: 9001,
            version: 1,
            size: n as u32,
            rgba32f: lut_data,
            strength: 0.75,
        };

        let all_kinds = [
            TransitionKind::CrossDissolve,
            TransitionKind::HdrFlash,
            TransitionKind::WhipPan,
            TransitionKind::ZoomPunch,
            TransitionKind::GlitchSplit,
            TransitionKind::DiagonalWipe,
        ];

        for kind in all_kinds {
            let plan = FramePlan {
                images: vec![clip_a.clone(), clip_b.clone()],
                transition: Some(TransitionSpec {
                    from_image_id: 5001,
                    to_image_id: 5002,
                    kind,
                    progress: 0.45,
                    intensity: 1.0,
                    angle_rad: 0.35,
                }),
                grade: GradeSettings {
                    exposure: 1.04,
                    tonemap: 2,
                    vignette: 0.22,
                    color_3way: ColorGrade3Way {
                        lift: [0.01, 0.0, 0.02],
                        gamma: [1.0, 1.02, 0.98],
                        gain: [1.06, 1.0, 0.96],
                        contrast: 1.08,
                        saturation: 1.15,
                        temperature: 0.08,
                        tint: -0.02,
                    },
                    lut_3d: Some(lut.clone()),
                    ..Default::default()
                },
                ..Default::default()
            };

            let r1 = renderer.render_frame(clock, &audio, &plan).unwrap();
            let r2 = renderer.render_frame(clock, &audio, &plan).unwrap();
            assert!(
                r1.rgba8.iter().any(|&v| v > 90),
                "transition {kind:?} rendered blank frame"
            );
            assert_eq!(
                diff_rgba8(&r1.rgba8, &r2.rgba8).unwrap().max_channel_diff,
                0,
                "transition {kind:?} must be bit-exact deterministic"
            );

            // Verify GPU NV12 Compute path matches RGBA8+3D LUT+3-Way Grade within <= 2 LSB!
            let gpu_nv12 = renderer.render_frame_nv12(clock, &audio, &plan).unwrap();
            let y_bytes = (clock.width * clock.height) as usize;
            let mut cpu_y = vec![0u8; y_bytes];
            let mut cpu_uv = vec![0u8; y_bytes / 2];
            rgba8_to_nv12_bt709(
                &r1.rgba8,
                clock.width,
                clock.height,
                clock.width * 4,
                &mut cpu_y,
                &mut cpu_uv,
                false,
            )
            .unwrap();
            let max_y_diff = gpu_nv12.nv12[..y_bytes]
                .iter()
                .zip(cpu_y.iter())
                .map(|(&g, &c)| g.abs_diff(c))
                .max()
                .unwrap_or(0);
            let max_uv_diff = gpu_nv12.nv12[y_bytes..]
                .iter()
                .zip(cpu_uv.iter())
                .map(|(&g, &c)| g.abs_diff(c))
                .max()
                .unwrap_or(0);
            assert!(
                max_y_diff <= 2 && max_uv_diff <= 2,
                "transition {kind:?} GPU NV12 vs CPU AVX2 NV12 mismatch: max_y={max_y_diff} max_uv={max_uv_diff}"
            );
        }
    }

    #[test]
    fn pv_3d_mesh_raster_matte_breakout_glass_panels_and_stylize_passes_are_deterministic() {
        use vmotion_core::{
            BackdropGlassRect2D, MeshBatch3D, MeshInstance3D, MeshMaterial3D, PvStylizeSettings,
            RasterScene3D, RoundedRect2D, SceneLight3D,
        };

        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        let clock = FrameClock::new(20, 120, Rational::FPS_60, 320, 180, 909).unwrap();
        let audio = AudioGpuFrame::default();

        let terrain = RtMesh::displaced_crater_terrain(801, 6.0, 6.0, 28, 0.9, 1.3, 0.65, 42);
        let canister = RtMesh::containment_canister(802, 0.42, 1.8, 24);
        let spire = RtMesh::beveled_monolith(803, Vec3::new(0.14, 0.85, 0.14), 0.03);

        let raster_3d = RasterScene3D {
            meshes: vec![terrain, canister, spire],
            materials: vec![
                MeshMaterial3D::clay(HdrColor::new(0.86, 0.86, 0.87, 1.0), 0.55),
                MeshMaterial3D::emissive(HdrColor::new(1.0, 0.05, 0.14, 1.0), 2.8),
                MeshMaterial3D::metal(HdrColor::new(0.65, 0.67, 0.72, 1.0), 0.25, 0.85),
            ],
            batches: vec![
                MeshBatch3D {
                    mesh_id: 801,
                    mesh_version: 1,
                    instances: vec![MeshInstance3D::new(
                        Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0)),
                        0,
                    )],
                },
                MeshBatch3D {
                    mesh_id: 803,
                    mesh_version: 1,
                    instances: vec![MeshInstance3D::new(
                        Mat4::from_translation(Vec3::new(0.0, 0.3, 0.0)),
                        1,
                    )],
                },
                MeshBatch3D {
                    mesh_id: 802,
                    mesh_version: 1,
                    instances: vec![MeshInstance3D::new(
                        Mat4::from_translation(Vec3::new(1.2, 0.0, 1.4)) * Mat4::from_rotation_z(0.2),
                        2,
                    )
                    .as_matte_breakout()],
                },
            ],
            lights: vec![
                SceneLight3D::directional(Vec3::new(0.6, 0.9, 0.5), HdrColor::WHITE, 2.2),
                SceneLight3D::point(Vec3::new(0.0, 0.5, 0.0), HdrColor::new(1.0, 0.08, 0.16, 1.0), 3.0),
            ],
            fog_density: 0.06,
            fog_start: 3.0,
            ..Default::default()
        };

        let mut cmd = DrawStream::with_byte_capacity(2048);
        cmd.rounded_rect(RoundedRect2D {
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 22.0,
            radii: [0.0; 4],
            fill: [0.0, 0.0, 0.0, 1.0],
            stroke: [0.0; 4],
            stroke_width: 0.0,
            feather_px: 0.5,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });
        cmd.crosshair(Vec2::new(160.0, 90.0), 14.0, 1.5, HdrColor::new(1.0, 0.08, 0.16, 1.0), BlendMode::Alpha);
        cmd.bracket_box(80.0, 40.0, 160.0, 100.0, 16.0, 1.5, HdrColor::WHITE, BlendMode::Alpha);

        let glyph = GlyphBitmap {
            key: 9901,
            width: 8,
            height: 8,
            alpha: vec![255u8; 64],
        };

        let plan = FramePlan {
            camera: Camera3D {
                eye: Vec3::new(0.0, 2.2, 5.0),
                target: Vec3::ZERO,
                ..Default::default()
            }
            .with_roll(0.12),
            clear_color: HdrColor::new(0.01, 0.01, 0.015, 1.0),
            main_commands: cmd,
            raster_3d: Some(raster_3d),
            glass_panels: vec![BackdropGlassRect2D {
                cx: 160.0,
                cy: 90.0,
                width: 96.0,
                height: 96.0,
                corner_radius: 4.0,
                rotation_rad: 0.785,
                blur_radius_px: 8.0,
                refraction_px: 10.0,
                tint: HdrColor::new(0.85, 0.05, 0.12, 0.25),
                border_color: HdrColor::WHITE,
                border_width: 1.5,
            }],
            glyph_bitmaps: vec![glyph],
            text_glyphs: vec![TextGlyphInstance {
                x: 110.0,
                y: 80.0,
                width: 32.0,
                height: 20.0,
                glyph_key: 9901,
                color: HdrColor::WHITE,
                blend: BlendMode::Difference,
                clip_rect: [110.0, 75.0, 20.0, 30.0],
                xform: [0.0; 4],
            }],
            pv_stylize: PvStylizeSettings {
                quadtree_strength: 0.35,
                quadtree_max_block_px: 24.0,
                halftone_strength: 0.25,
                radial_blur_strength: 0.20,
                film_grain: 0.025,
                halation_strength: 0.35,
                ..Default::default()
            },
            ..Default::default()
        };

        let a = renderer.render_frame(clock, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock, &audio, &plan).unwrap();
        assert!(a.rgba8.iter().any(|&v| v > 120));
        assert_eq!(
            diff_rgba8(&a.rgba8, &b.rgba8).unwrap().max_channel_diff,
            0,
            "PV 3D raster + matte breakout + glass panels + stylize suite must be bit-exact deterministic"
        );

        let gpu_nv12 = renderer.render_frame_nv12(clock, &audio, &plan).unwrap();
        let y_bytes = (clock.width * clock.height) as usize;
        let mut cpu_y = vec![0u8; y_bytes];
        let mut cpu_uv = vec![0u8; y_bytes / 2];
        rgba8_to_nv12_bt709(
            &a.rgba8,
            clock.width,
            clock.height,
            clock.width * 4,
            &mut cpu_y,
            &mut cpu_uv,
            false,
        )
        .unwrap();
        let max_y = gpu_nv12.nv12[..y_bytes]
            .iter()
            .zip(cpu_y.iter())
            .map(|(&g, &c)| g.abs_diff(c))
            .max()
            .unwrap_or(0);
        let max_uv = gpu_nv12.nv12[y_bytes..]
            .iter()
            .zip(cpu_uv.iter())
            .map(|(&g, &c)| g.abs_diff(c))
            .max()
            .unwrap_or(0);
        assert!(max_y <= 2 && max_uv <= 2, "NV12 mismatch: y={max_y} uv={max_uv}");
    }

    #[test]
    fn gpu_2d_sdf_shapes_filled_svg_paths_and_text_as_mask_matte_are_deterministic() {
        use vmotion_core::{MatteGroup2D, MathCurve2D, Path2D, Repeater2D, Shape2D, Shape2DKind};

        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        let clock = FrameClock::new(30, 120, Rational::FPS_60, 320, 180, 2026).unwrap();
        let audio = AudioGpuFrame::default();

        let mut shapes = vec![
            Shape2D::rounded_rect(42.0, 42.0, 56.0, 36.0, 8.0, HdrColor::new(0.85, 0.05, 0.12, 1.0))
                .with_rotation(0.2)
                .with_skew(0.18)
                .with_stroke(2.0, HdrColor::WHITE),
            Shape2D::circle(115.0, 42.0, 22.0, HdrColor::WHITE)
                .with_radial_gradient(HdrColor::new(1.0, 0.85, 0.2, 1.0), HdrColor::new(0.85, 0.05, 0.12, 1.0)),
            Shape2D::ring(180.0, 42.0, 24.0, 4.0, 12, HdrColor::new(0.15, 0.9, 1.0, 1.0)),
            Shape2D::arc(245.0, 42.0, 24.0, 5.0, -0.5, 4.2, HdrColor::new(1.0, 0.55, 0.1, 1.0)),
            Shape2D::polygon(45.0, 120.0, 24.0, 6, HdrColor::new(0.12, 0.14, 0.18, 1.0))
                .with_corner_radius(3.0)
                .with_stroke(2.0, HdrColor::WHITE),
            Shape2D::swiss_sparkle(115.0, 120.0, 26.0, HdrColor::WHITE)
                .with_linear_gradient(HdrColor::WHITE, HdrColor::new(0.95, 0.1, 0.2, 1.0), 0.785),
            Shape2D::cross(180.0, 120.0, 20.0, 0.28, HdrColor::new(0.95, 0.95, 0.95, 1.0))
                .with_rotation(0.785)
                .with_blend(BlendMode::Difference),
            Shape2D::new(Shape2DKind::Capsule, 245.0, 120.0, 28.0, 11.0, HdrColor::new(0.2, 0.75, 0.95, 1.0)),
            Shape2D::chevron(292.0, 120.0, 26.0, 26.0, 0.25, HdrColor::new(1.0, 0.2, 0.25, 1.0)),
        ];
        shapes.extend(Repeater2D::radial(
            Shape2D::circle(0.0, 0.0, 3.0, HdrColor::WHITE),
            8,
            Vec2::new(180.0, 42.0),
            30.0,
            0.0,
            std::f32::consts::TAU,
            false,
            Some(HdrColor::new(1.0, 0.1, 0.2, 1.0)),
        ));

        // Arbitrary concave SVG path -> C++20 ear-clipped filled mesh + C++20 Trim Paths stroke!
        let star_path = Path2D::from_svg_d(
            "M 0 -24 L 6 -6 L 24 0 L 6 6 L 0 24 L -6 6 L -24 0 L -6 -6 Z",
        )
        .transformed(Vec2::new(160.0, 90.0), 0.25, Vec2::splat(1.2));
        let filled = star_path.to_filled_mesh(
            HdrColor::new(1.0, 0.92, 0.4, 1.0),
            HdrColor::new(0.9, 0.08, 0.2, 1.0),
            0.5,
            BlendMode::Alpha,
            0.5,
        );
        let mut cmd = DrawStream::with_byte_capacity(4096);
        star_path.emit_trimmed_stroke(
            &mut cmd,
            2.5,
            1.0,
            HdrColor::WHITE,
            HdrColor::new(0.2, 0.9, 1.0, 1.0),
            BlendMode::Alpha,
            0.0,
            0.75,
            0.1,
            0.5,
        );
        let sine = MathCurve2D::sine_wave(Vec2::new(12.0, 162.0), 296.0, 10.0, 3.0, 0.4, 96);
        cmd.polyline(
            &sine,
            2.0,
            0.8,
            HdrColor::new(1.0, 0.55, 0.2, 1.0),
            HdrColor::new(0.95, 0.9, 0.8, 1.0),
            BlendMode::Alpha,
            false,
        );

        // Text-as-Mask Alpha Matte + Inverted Star Wipe Matte
        let glyph = GlyphBitmap {
            key: 5511,
            width: 8,
            height: 8,
            alpha: vec![255u8; 64],
        };
        let text_mask_group = MatteGroup2D {
            invert: false,
            matte_glyphs: vec![TextGlyphInstance {
                x: 20.0,
                y: 72.0,
                width: 48.0,
                height: 24.0,
                glyph_key: 5511,
                color: HdrColor::WHITE,
                blend: BlendMode::Alpha,
                clip_rect: [0.0; 4],
                xform: [0.0; 4],
            }],
            content_shapes: Repeater2D::linear(
                Shape2D::rounded_rect(22.0, 84.0, 8.0, 34.0, 0.0, HdrColor::new(0.95, 0.08, 0.16, 1.0))
                    .with_skew(-0.35),
                6,
                Vec2::new(10.0, 0.0),
                0.0,
                0.0,
                Some(HdrColor::new(1.0, 0.8, 0.15, 1.0)),
            ),
            ..Default::default()
        };
        let inv_matte_group = MatteGroup2D {
            invert: true,
            matte_shapes: vec![Shape2D::swiss_sparkle(280.0, 42.0, 18.0, HdrColor::WHITE)],
            content_shapes: vec![Shape2D::rounded_rect(
                280.0,
                42.0,
                44.0,
                44.0,
                4.0,
                HdrColor::new(0.08, 0.09, 0.12, 0.95),
            )],
            ..Default::default()
        };

        let plan = FramePlan {
            clear_color: HdrColor::new(0.03, 0.03, 0.04, 1.0),
            main_commands: cmd,
            glyph_bitmaps: vec![glyph],
            shapes_2d: shapes,
            filled_meshes_2d: vec![filled],
            matte_groups_2d: vec![text_mask_group, inv_matte_group],
            ..Default::default()
        };

        let a = renderer.render_frame(clock, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock, &audio, &plan).unwrap();
        assert!(a.rgba8.iter().any(|&v| v > 150), "2D geometric frame must not be blank");
        assert_eq!(
            diff_rgba8(&a.rgba8, &b.rgba8).unwrap().max_channel_diff,
            0,
            "2D SDF shapes + filled SVG paths + Text-as-Mask matte must be bit-exact deterministic"
        );

        let gpu_nv12 = renderer.render_frame_nv12(clock, &audio, &plan).unwrap();
        let y_bytes = (clock.width * clock.height) as usize;
        let mut cpu_y = vec![0u8; y_bytes];
        let mut cpu_uv = vec![0u8; y_bytes / 2];
        rgba8_to_nv12_bt709(
            &a.rgba8,
            clock.width,
            clock.height,
            clock.width * 4,
            &mut cpu_y,
            &mut cpu_uv,
            false,
        )
        .unwrap();
        let max_y = gpu_nv12.nv12[..y_bytes]
            .iter()
            .zip(cpu_y.iter())
            .map(|(&g, &c)| g.abs_diff(c))
            .max()
            .unwrap_or(0);
        let max_uv = gpu_nv12.nv12[y_bytes..]
            .iter()
            .zip(cpu_uv.iter())
            .map(|(&g, &c)| g.abs_diff(c))
            .max()
            .unwrap_or(0);
        assert!(max_y <= 2 && max_uv <= 2, "2D geom NV12 mismatch: y={max_y} uv={max_uv}");
    }

    #[test]
    fn gpu_linear_blend_skinning_and_morph_targets_deform_deterministically() {
        use vmotion_core::{
            MeshBatch3D, MeshInstance3D, MeshMaterial3D, MeshSkinData, MorphTarget3D,
            RasterScene3D, SceneLight3D, SkinnedVertexExt, apply_morph_targets,
        };

        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        let clock = FrameClock::new(8, 120, Rational::FPS_60, 320, 180, 303).unwrap();
        let audio = AudioGpuFrame::default();

        // Tall column box spanning y in [-1, 1]; bottom half bound to bone 0, top half bound to bone 1!
        let base_mesh = RtMesh::box_mesh(9101, Vec3::new(0.35, 1.0, 0.35));
        let morph = MorphTarget3D {
            name: "widen".into(),
            position_deltas: base_mesh
                .vertices
                .iter()
                .map(|v| [v.position[0] * 0.25, 0.0, 0.0])
                .collect(),
            normal_deltas: Vec::new(),
        };
        let morphed = apply_morph_targets(&base_mesh, &[morph], &[0.5], 2);
        assert_eq!(morphed.version, 2);

        let skin_verts: Vec<SkinnedVertexExt> = morphed
            .vertices
            .iter()
            .map(|v| {
                let top_w = ((v.position[1] + 1.0) * 0.5).clamp(0.0, 1.0);
                SkinnedVertexExt::from_u16([0, 1, 0, 0], [1.0 - top_w, top_w, 0.0, 0.0])
            })
            .collect();

        let make_plan = |bone1: Mat4| FramePlan {
            camera: Camera3D {
                eye: Vec3::new(0.0, 0.4, 4.2),
                target: Vec3::ZERO,
                ..Default::default()
            },
            clear_color: HdrColor::new(0.02, 0.02, 0.03, 1.0),
            raster_3d: Some(RasterScene3D {
                meshes: vec![morphed.clone(), RtMesh::plane_xz(9102, 5.0, 5.0)],
                materials: vec![
                    MeshMaterial3D::clay(HdrColor::new(0.9, 0.9, 0.92, 1.0), 0.45),
                    MeshMaterial3D::clay(HdrColor::new(0.25, 0.28, 0.32, 1.0), 0.7),
                ],
                batches: vec![
                    MeshBatch3D {
                        mesh_id: 9101,
                        mesh_version: 2,
                        instances: vec![MeshInstance3D::new(Mat4::IDENTITY, 0).with_skin_palette(0)],
                    },
                    MeshBatch3D {
                        mesh_id: 9102,
                        mesh_version: 1,
                        instances: vec![MeshInstance3D::new(
                            Mat4::from_translation(Vec3::new(0.0, -1.05, 0.0)),
                            1,
                        )],
                    },
                ],
                lights: vec![SceneLight3D::directional(
                    Vec3::new(0.6, 0.85, 0.5),
                    HdrColor::WHITE,
                    2.2,
                )],
                skin_meshes: vec![MeshSkinData {
                    mesh_id: 9101,
                    mesh_version: 2,
                    vertices: skin_verts.clone(),
                }],
                bone_matrices: vec![
                    Mat4::IDENTITY.to_cols_array_2d(),
                    bone1.to_cols_array_2d(),
                ],
                ..Default::default()
            }),
            ..Default::default()
        };

        let rest_plan = make_plan(Mat4::IDENTITY);
        let bent_plan = make_plan(
            Mat4::from_translation(Vec3::new(0.65, 0.0, 0.0)) * Mat4::from_rotation_z(-0.55),
        );

        let rest = renderer.render_frame(clock, &audio, &rest_plan).unwrap();
        let bent_a = renderer.render_frame(clock, &audio, &bent_plan).unwrap();
        let bent_b = renderer.render_frame(clock, &audio, &bent_plan).unwrap();

        assert_eq!(
            diff_rgba8(&bent_a.rgba8, &bent_b.rgba8)
                .unwrap()
                .max_channel_diff,
            0,
            "GPU linear-blend skinning must be bit-exact deterministic"
        );
        let pose_diff = diff_rgba8(&rest.rgba8, &bent_a.rgba8).unwrap();
        assert!(
            pose_diff.max_channel_diff > 40,
            "bending bone 1 must visibly deform skinned mesh (got max_diff={})",
            pose_diff.max_channel_diff
        );
    }

    #[test]
    fn gpu_nle_composite_chroma_key_mask_curves_hsl_is_deterministic() {
        use vmotion_core::{
            ChromaKeySettings, CurveLut256, HslQualifierSettings, NleClipEffect,
            VectorMaskSettings, VectorMaskShape,
        };

        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        let clock = FrameClock::new(14, 120, Rational::FPS_60, 320, 180, 404).unwrap();
        let audio = AudioGpuFrame::default();

        // Foreground image: studio green screen border with a bright red/orange subject rectangle in center
        let mut fg_rgba = Vec::with_capacity(64 * 36 * 4);
        for y in 0..36u32 {
            for x in 0..64u32 {
                let in_subject = (20..44).contains(&x) && (8..28).contains(&y);
                if in_subject {
                    fg_rgba.extend_from_slice(&[230, 70, 45, 255]);
                } else {
                    fg_rgba.extend_from_slice(&[10, 215, 38, 255]); // Green screen!
                }
            }
        }
        let fg_img = ImageAsset {
            id: 7701,
            version: 1,
            width: 64,
            height: 36,
            rgba8: fg_rgba,
        };

        let luma_curve = CurveLut256::sample_knots(&[(0.0, 0.0), (0.5, 0.62), (1.0, 1.0)]);
        let mut curves = CurveLut256::identity(true);
        curves.luma = luma_curve;

        let effect = NleClipEffect {
            source_image_id: Some(7701),
            chroma_key: ChromaKeySettings {
                enabled: true,
                key_color: [0.04, 0.84, 0.15],
                similarity: 0.28,
                smoothness: 0.08,
                spill_suppress: 0.75,
                edge_shrink: 0.0,
            },
            mask: VectorMaskSettings {
                shape: VectorMaskShape::Ellipse,
                center: [0.5, 0.5],
                size: [0.85, 0.85],
                corner_radius: 0.0,
                rotation_rad: 0.0,
                feather: 0.04,
                invert: false,
            },
            curves,
            hsl_qualifier: HslQualifierSettings {
                enabled: true,
                hue_center: 0.02, // red-orange subject
                hue_width: 0.12,
                sat_min: 0.2,
                sat_max: 1.0,
                luma_min: 0.1,
                luma_max: 0.9,
                softness: 0.05,
                hue_shift: 0.08,
                sat_scale: 1.15,
                luma_offset: 0.04,
                invert: false,
            },
            opacity: 1.0,
            background_color: [0.0; 4],
        };

        // Deep blue linear HDR background behind the keyed green-screen foreground
        let plan = FramePlan {
            clear_color: HdrColor::new(0.02, 0.08, 0.55, 1.0),
            images: vec![fg_img],
            nle_effects: vec![effect],
            bloom: BloomSettings {
                enabled: false,
                ..Default::default()
            },
            ..Default::default()
        };

        let a = renderer.render_frame(clock, &audio, &plan).unwrap();
        let b = renderer.render_frame(clock, &audio, &plan).unwrap();

        assert_eq!(
            diff_rgba8(&a.rgba8, &b.rgba8).unwrap().max_channel_diff,
            0,
            "NLE GPU composite shader must be bit-exact deterministic"
        );

        // Corner pixel (16, 16) was green screen -> must reveal deep blue HDR background (B > R, B > G)!
        let corner = &a.rgba8[(16 * 320 + 16) * 4..][..4];
        assert!(
            corner[2] > corner[1] + 40 && corner[2] > corner[0] + 40,
            "green screen corner must key cleanly to reveal blue backdrop, got {corner:?}"
        );
        // Center pixel (160, 90) was red-orange subject -> must remain warm foreground (R > B)!
        let center = &a.rgba8[(90 * 320 + 160) * 4..][..4];
        assert!(
            center[0] > center[2] + 60,
            "foreground subject center must remain opaque warm color, got {center:?}"
        );
    }

    #[test]
    fn viewport_letterbox_sub_rect_overlay_and_last_frame_profile_work() {
        use vmotion_core::{
            BrushStrokeOverlay, SafeAreaGuidesOverlay, SelectionBoxOverlay, ViewportOverlay,
        };

        // 1. Verify exact letterbox & pillarbox math
        let pillar = compute_letterbox_viewport(1920, 1080, [0.0, 0.0, 2000.0, 1000.0]);
        assert!((pillar[3] - 1000.0).abs() < 1e-3);
        assert!((pillar[2] - (1000.0 * 16.0 / 9.0)).abs() < 1e-2);
        assert!(pillar[0] > 0.0 && pillar[1].abs() < 1e-3);

        let letter = compute_letterbox_viewport(1920, 1080, [100.0, 50.0, 800.0, 800.0]);
        assert!((letter[2] - 800.0).abs() < 1e-3);
        assert!((letter[3] - 450.0).abs() < 1e-2);
        assert!((letter[0] - 100.0).abs() < 1e-3);
        assert!((letter[1] - (50.0 + 175.0)).abs() < 1e-2);

        // 2. Render into a real TextureView with sub-rect + letterbox + ViewportOverlay
        let mut renderer = GpuRenderer::new(GpuPreference::HighPerformance).unwrap();
        assert!(renderer.last_frame_profile().is_none());

        let clock = FrameClock::new(3, 60, Rational::FPS_60, 320, 180, 505).unwrap();
        let audio = AudioGpuFrame::default();
        let plan = FramePlan {
            clear_color: HdrColor::new(0.05, 0.08, 0.14, 1.0),
            viewport_overlay: Some(ViewportOverlay {
                selection_boxes: vec![SelectionBoxOverlay {
                    rect: [40.0, 30.0, 120.0, 70.0],
                    ..Default::default()
                }],
                safe_guides: SafeAreaGuidesOverlay {
                    enabled: true,
                    ..Default::default()
                },
                inbox_box: Some(SelectionBoxOverlay {
                    rect: [180.0, 50.0, 90.0, 80.0],
                    color: [1.0, 0.25, 0.45, 0.95],
                    fill_color: [1.0, 0.25, 0.45, 0.12],
                    stroke_width: 2.0,
                    show_handles: false,
                }),
                inbox_strokes: vec![BrushStrokeOverlay {
                    points: vec![[60.0, 140.0], [160.0, 150.0], [260.0, 130.0]],
                    radius_px: 4.0,
                    color: [1.0, 0.8, 0.15, 0.9],
                }],
            }),
            ..Default::default()
        };

        let surf_tex = renderer.ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test-surface-view"),
            size: wgpu::Extent3d {
                width: 640,
                height: 480,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let surf_view = surf_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let prof = renderer
            .render_frame_to_view(
                &surf_view,
                wgpu::TextureFormat::Rgba8Unorm,
                Some(ViewportPresentOptions::sub_rect(
                    640,
                    480,
                    [80, 40, 480, 400],
                )),
                clock,
                &audio,
                &plan,
            )
            .unwrap();
        assert_eq!(prof.frame, 3);
        assert!(
            prof.passes.iter().any(|p| p.name == "viewport_overlay"),
            "expected viewport_overlay pass in FrameProfile"
        );
        let last = renderer
            .last_frame_profile()
            .expect("last_frame_profile should be populated");
        assert_eq!(last.frame, 3);
        assert_eq!(last.passes.len(), prof.passes.len());

        // Determinism check for ViewportOverlay in RGBA8 readback path
        let r1 = renderer.render_frame(clock, &audio, &plan).unwrap();
        let r2 = renderer.render_frame(clock, &audio, &plan).unwrap();
        assert_eq!(diff_rgba8(&r1.rgba8, &r2.rgba8).unwrap().max_channel_diff, 0);
    }
}
