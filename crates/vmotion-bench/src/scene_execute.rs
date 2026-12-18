//! 《world.execute(me);》-class 4-Act procedural PV benchmark producer.
//!
//! Stresses every single subsystem simultaneously:
//! - 60,000 GPU-instanced 3D particles (coalescing galaxy -> winged humanoid -> crimson storm)
//! - 1,200 C++20-tessellated dynamic cubic Bezier hair/energy ribbons + Gothic arch
//! - 512-sample real-time audio oscilloscope + 128-band vertical FFT spectrum bars
//! - 6 live Sub-Scene Render-to-Texture 3D orbiting perspective memory cards
//! - Unfolding 3D crimson wireframe cube with hinged faces
//! - Custom AI WGSL shader pass reading live `AudioGpuFrame` storage buffer
//! - Dual-filter Kawase HDR Bloom + procedural water reflection ripples + CRT/ACES grade

use glam::{Mat4, Vec2, Vec3};
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};
use vmotion_core::{
    BlendMode, BloomSettings, Camera3D, CustomShaderPass, DeterministicRng, DrawStream,
    EvalContext, FramePlan, GradeSettings, HdrColor, Particle3D, RadialGlow2D, RoundedRect2D,
    SceneProducer, SubSceneCard3D, SubScenePlan, WaterReflectionSettings, WireEdge3D, smoothstep,
};

const AUDIO_SHOCKWAVE_WGSL: &str = r#"
@fragment
fn fs_main(in: FsIn) -> @location(0) vec4<f32> {
    let base = textureSample(input_tex, input_sampler, in.uv);
    let centered = in.uv - vec2<f32>(0.5, 0.44);
    let aspect = u.resolution.x * u.resolution.w;
    let p = vec2<f32>(centered.x * aspect, centered.y);
    let r = length(p);

    // Beat-driven expanding sonar ring modulated by live GPU FFT bass energy
    let phase = audio.bands_hi.w;
    let bass = audio.bands_lo.y;
    let crimson_mix = u.user[0].x;
    let ring_r = phase * 0.85;
    let ring = exp(-pow((r - ring_r) * 28.0, 2.0)) * (1.0 - phase) * bass * 0.42;

    let cyan_tint = vec3<f32>(0.15, 0.85, 1.35);
    let red_tint = vec3<f32>(1.55, 0.14, 0.28);
    let tint = mix(cyan_tint, red_tint, crimson_mix);

    return vec4<f32>(base.rgb + tint * ring, base.a);
}
"#;

/// Pre-computed deterministic particle home positions (`prepare()` lifecycle demonstration).
struct PreparedParticle {
    galaxy_pos: Vec3,
    humanoid_pos: Vec3,
    phase: f32,
    size: f32,
    accent: f32,
}

/// Multi-act procedural benchmark scene implementing `SceneProducer`.
pub(crate) struct ExecutePvScene {
    particles: Vec<PreparedParticle>,
    particle_count: usize,
    hair_strands: usize,
}

impl ExecutePvScene {
    /// Construct a new benchmark scene with configurable particle and hair strand counts.
    pub(crate) fn new(particle_count: usize, hair_strands: usize) -> Self {
        Self {
            particles: Vec::new(),
            particle_count,
            hair_strands,
        }
    }

    fn build_sub_scene(&self, kind: usize, t: f32, crimson: f32, audio: &vmotion_core::AudioGpuFrame) -> SubScenePlan {
        let w = 480u32;
        let h = 270u32;
        let mut cmd = DrawStream::with_byte_capacity(8192);
        let accent = HdrColor::new(0.18, 1.9, 2.6, 1.0)
            .lerp(HdrColor::new(2.8, 0.2, 0.42, 1.0), crimson);
        let secondary = HdrColor::new(0.75, 0.42, 2.5, 1.0)
            .lerp(HdrColor::new(2.2, 0.65, 0.18, 1.0), crimson);

        match kind % 6 {
            0 => {
                // Sub-scene 0: Rotating 3D wireframe octahedron crystal
                let mut edges = Vec::with_capacity(24);
                let rot = Mat4::from_rotation_y(t * 1.4) * Mat4::from_rotation_x(t * 0.7);
                let verts = [
                    Vec3::new(0.0, 1.4, 0.0),
                    Vec3::new(0.0, -1.4, 0.0),
                    Vec3::new(1.1, 0.0, 0.0),
                    Vec3::new(-1.1, 0.0, 0.0),
                    Vec3::new(0.0, 0.0, 1.1),
                    Vec3::new(0.0, 0.0, -1.1),
                ];
                let pairs = [
                    (0, 2), (0, 3), (0, 4), (0, 5),
                    (1, 2), (1, 3), (1, 4), (1, 5),
                    (2, 4), (4, 3), (3, 5), (5, 2),
                ];
                for &(a, b) in &pairs {
                    edges.push(WireEdge3D::new(
                        rot.transform_point3(verts[a]),
                        rot.transform_point3(verts[b]),
                        2.5,
                        1.4,
                        accent,
                    ));
                }
                cmd.wireframe_3d(&edges, BlendMode::Additive);
            }
            1 => {
                // Sub-scene 1: Live audio oscilloscope card
                let mut pts = Vec::with_capacity(96);
                for i in 0..96 {
                    let u = i as f32 / 95.0;
                    let wf = audio.waveform[(i * 5).min(511)];
                    pts.push(Vec2::new(24.0 + u * 432.0, 135.0 + wf * 92.0));
                }
                cmd.polyline(&pts, 3.0, 1.8, accent, secondary, BlendMode::Additive, false);
            }
            2 => {
                // Sub-scene 2: Cybernetic procedural iris rings
                cmd.radial_glow(RadialGlow2D {
                    cx: 240.0,
                    cy: 135.0,
                    inner_radius: 18.0,
                    outer_radius: 115.0,
                    falloff_power: 2.2,
                    blend: BlendMode::Additive as u32,
                    _pad0: 0.0,
                    _pad1: 0.0,
                    color: accent.to_array(),
                });
                for i in 0..24 {
                    let a = (i as f32 / 24.0) * TAU + t * 0.6;
                    let r0 = 30.0 + audio.spectrum[i * 4] * 18.0;
                    let r1 = 88.0 + audio.spectrum[i * 4] * 30.0;
                    cmd.polyline(
                        &[
                            Vec2::new(240.0 + a.cos() * r0, 135.0 + a.sin() * r0),
                            Vec2::new(240.0 + a.cos() * r1, 135.0 + a.sin() * r1),
                        ],
                        2.0,
                        1.0,
                        accent,
                        secondary,
                        BlendMode::Additive,
                        false,
                    );
                }
            }
            3 => {
                // Sub-scene 3: 3D Chessboard perspective grid
                let mut edges = Vec::with_capacity(20);
                for g in -4..=4 {
                    let f = g as f32 * 0.45;
                    edges.push(WireEdge3D::new(
                        Vec3::new(f, -0.8, -1.8),
                        Vec3::new(f, -0.8, 1.8),
                        1.8,
                        1.0,
                        accent,
                    ));
                    edges.push(WireEdge3D::new(
                        Vec3::new(-1.8, -0.8, f),
                        Vec3::new(1.8, -0.8, f),
                        1.8,
                        1.0,
                        secondary,
                    ));
                }
                cmd.wireframe_3d(&edges, BlendMode::Additive);
            }
            4 => {
                // Sub-scene 4: Terminal log data bars
                for row in 0..7 {
                    let len = 80.0 + audio.spectrum[row * 14] * 280.0;
                    cmd.rounded_rect(RoundedRect2D {
                        x: 34.0,
                        y: 30.0 + row as f32 * 30.0,
                        width: len,
                        height: 14.0,
                        radii: [4.0; 4],
                        fill: if row % 2 == 0 {
                            accent.with_alpha(0.85).to_array()
                        } else {
                            secondary.with_alpha(0.75).to_array()
                        },
                        stroke: [0.0; 4],
                        stroke_width: 0.0,
                        feather_px: 1.0,
                        blend: BlendMode::Alpha as u32,
                        _pad: 0,
                    });
                }
            }
            _ => {
                // Sub-scene 5: Swirling constellation mini-cloud
                let mut pts = Vec::with_capacity(240);
                for i in 0..240 {
                    let a = i as f32 * 0.31 + t * 1.2;
                    let r = 0.25 + (i as f32 / 240.0) * 1.5;
                    pts.push(Particle3D::new(
                        Vec3::new(a.cos() * r, (a * 2.0).sin() * 0.5, a.sin() * r),
                        0.06,
                        accent,
                    ));
                }
                cmd.point_cloud_3d(&pts, BlendMode::Additive);
            }
        }

        SubScenePlan {
            name: format!("memory-card-{kind}"),
            width: w,
            height: h,
            camera: Camera3D {
                eye: Vec3::new(0.0, 0.3, 4.2),
                target: Vec3::ZERO,
                up: Vec3::Y,
                fov_y_deg: 46.0,
                near: 0.1,
                far: 50.0,
                ..Default::default()
            },
            clear_color: HdrColor::new(0.012, 0.016, 0.032, 0.94),
            commands: cmd,
        }
    }
}

impl SceneProducer for ExecutePvScene {
    fn prepare(&mut self, _duration_frames: u64, _width: u32, _height: u32) {
        let mut rng = DeterministicRng::from_seed(0xA574_6300_2026);
        self.particles.clear();
        self.particles.reserve(self.particle_count);

        for i in 0..self.particle_count {
            let f = i as f32 / self.particle_count.max(1) as f32;
            // Galaxy / constellation sphere initial position
            let theta = rng.range_f32(0.0, TAU);
            let phi = (1.0 - 2.0 * rng.next_f32()).acos();
            let rad = if i % 5 == 0 {
                2.8 + rng.range_f32(-0.12, 0.12) // crisp celestial shell
            } else {
                0.6 + rng.next_f32().powf(0.55) * 3.8
            };
            let galaxy_pos = Vec3::new(
                rad * phi.sin() * theta.cos(),
                rad * phi.cos() * 0.85,
                rad * phi.sin() * theta.sin(),
            );

            // Stylized winged humanoid point-cloud target shape
            let humanoid_pos = if f < 0.14 {
                // Head sphere
                let a = rng.range_f32(0.0, TAU);
                let b = (1.0 - 2.0 * rng.next_f32()).acos();
                let r = 0.26 * rng.next_f32().cbrt();
                Vec3::new(r * b.sin() * a.cos(), 1.28 + r * b.cos(), r * b.sin() * a.sin())
            } else if f < 0.42 {
                // Torso + flowing dress cone
                let h = rng.next_f32(); // 0 bottom .. 1 neck
                let y = -1.25 + h * 2.25;
                let waist_r = if h > 0.65 {
                    0.22 + (1.0 - h) * 0.25
                } else {
                    0.18 + (0.65 - h) * 0.95
                };
                let a = rng.range_f32(0.0, TAU);
                let shell = 0.72 + 0.28 * rng.next_f32();
                Vec3::new(a.cos() * waist_r * shell, y, a.sin() * waist_r * 0.55 * shell)
            } else if f < 0.78 {
                // Sweeping symmetrical anime wings
                let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                let span = rng.next_f32();
                let chord = rng.next_f32();
                let x = side * (0.28 + span * 2.15);
                let arch = (span * PI).sin() * 0.95 - span * span * 0.45;
                let y = 0.35 + arch - chord * (0.65 * (1.0 - span * 0.5));
                let z = -0.25 - span * 0.45 + (chord - 0.5) * 0.16;
                Vec3::new(x, y, z)
            } else {
                // Orbiting halo ring & stardust skirt
                let a = rng.range_f32(0.0, TAU);
                let r = 1.65 + rng.range_f32(-0.18, 0.18);
                let y = if i % 3 == 0 {
                    1.72 + (a * 3.0).sin() * 0.05
                } else {
                    -1.28 + rng.range_f32(-0.1, 0.1)
                };
                Vec3::new(a.cos() * r, y, a.sin() * r)
            };

            self.particles.push(PreparedParticle {
                galaxy_pos,
                humanoid_pos,
                phase: rng.range_f32(0.0, TAU),
                size: rng.range_f32(0.006, 0.019),
                accent: rng.next_f32(),
            });
        }
    }

    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let w = ctx.clock.width as f32;
        let h = ctx.clock.height as f32;
        let t = ctx.clock.seconds() as f32;
        let p = ctx.clock.progress() as f32;
        let audio = ctx.audio;

        let bass = audio.bands_lo[1];
        let beat_pulse = audio.summary[3];

        // Act weights:
        // Act 1 (0.00..0.28): Galaxy -> Humanoid point cloud + constellation + hair
        // Act 2 (0.28..0.56): Gothic arch + live oscilloscope + 128-band spectrum + terminal HUD
        // Act 3 (0.56..0.82): Crimson drop! Palette inversion + 6 live 3D Sub-Scene Memory Cards
        // Act 4 (0.82..1.00): Unfolding 3D Crimson Cube + cyber eye climax
        let coalesce = smoothstep(0.05, 0.24, p);
        let arch_vis = smoothstep(0.24, 0.32, p) * (1.0 - smoothstep(0.54, 0.62, p));
        let crimson = smoothstep(0.55, 0.59, p);
        let cards_vis = smoothstep(0.56, 0.63, p) * (1.0 - smoothstep(0.80, 0.86, p));
        let cube_vis = smoothstep(0.78, 0.85, p);

        let cyan_primary = HdrColor::new(0.14, 1.85, 2.75, 1.0);
        let violet_sec = HdrColor::new(0.78, 0.35, 2.45, 1.0);
        let red_primary = HdrColor::new(3.15, 0.14, 0.30, 1.0);
        let amber_sec = HdrColor::new(2.40, 0.55, 0.16, 1.0);

        let primary = cyan_primary.lerp(red_primary, crimson);
        let secondary = violet_sec.lerp(amber_sec, crimson);
        let clear_bg = HdrColor::new(0.004, 0.007, 0.022, 1.0)
            .lerp(HdrColor::new(0.024, 0.003, 0.007, 1.0), crimson);

        // Orbiting camera with subtle beat-synced punch-in
        let cam_angle = t * 0.28 + crimson * 0.9;
        let cam_dist = 6.2 - beat_pulse * 0.22 - cube_vis * 0.7;
        let camera = Camera3D {
            eye: Vec3::new(
                cam_angle.sin() * cam_dist,
                0.35 + (t * 0.45).sin() * 0.25,
                cam_angle.cos() * cam_dist,
            ),
            target: Vec3::new(0.0, 0.08, 0.0),
            up: Vec3::Y,
            fov_y_deg: 44.0,
            near: 0.05,
            far: 120.0,
            ..Default::default()
        };

        let mut cmd = DrawStream::with_byte_capacity(2 * 1024 * 1024);

        // 1. Central pale moon / crimson eclipse halo (2D Additive Radial Glow)
        cmd.radial_glow(RadialGlow2D {
            cx: w * 0.5,
            cy: h * 0.41,
            inner_radius: h * 0.095,
            outer_radius: h * (0.31 + bass * 0.06),
            falloff_power: 2.6,
            blend: BlendMode::Additive as u32,
            _pad0: 0.0,
            _pad1: 0.0,
            color: primary.emission(0.55 + beat_pulse * 0.25).with_alpha(0.75).to_array(),
        });

        // 2. 60,000 GPU-instanced 3D particles evaluated in parallel across CPU cores via Rayon
        let rot_y = t * 0.35;
        let (sy, cy) = rot_y.sin_cos();
        let gpu_particles: Vec<Particle3D> = self
            .particles
            .par_iter()
            .map(|pt| {
                let base = pt.galaxy_pos.lerp(pt.humanoid_pos, coalesce);
                let swirl = (t * 1.4 + pt.phase).sin() * (0.04 + bass * 0.09);
                let rx = base.x * cy - base.z * sy;
                let rz = base.x * sy + base.z * cy;
                let world = Vec3::new(rx + swirl, base.y + (t * 0.9 + pt.phase).cos() * 0.03, rz);
                let col = if pt.accent > 0.68 {
                    secondary.emission(0.55 + beat_pulse * 0.35)
                } else {
                    primary.emission(0.42 + bass * 0.32)
                }
                .with_alpha(0.065 + pt.accent * 0.075);
                Particle3D::new(world, pt.size * (1.0 + beat_pulse * 0.22), col)
            })
            .collect();
        cmd.point_cloud_3d(&gpu_particles, BlendMode::Additive);

        // 3. 3D Glowing Constellation Rings & Unfolding Crimson Cube (Act 4)
        let mut edges = Vec::with_capacity(384);
        // Dual tilted orbital rings
        for ring_idx in 0..2 {
            let segs = 72;
            let r = 2.35 + ring_idx as f32 * 0.65;
            let tilt = if ring_idx == 0 { 0.38 } else { -0.52 };
            let rot = Mat4::from_rotation_y(t * (0.35 - ring_idx as f32 * 0.6))
                * Mat4::from_rotation_z(tilt);
            for s in 0..segs {
                let a0 = (s as f32 / segs as f32) * TAU;
                let a1 = ((s + 1) as f32 / segs as f32) * TAU;
                let p0 = rot.transform_point3(Vec3::new(a0.cos() * r, 0.0, a0.sin() * r));
                let p1 = rot.transform_point3(Vec3::new(a1.cos() * r, 0.0, a1.sin() * r));
                edges.push(WireEdge3D::new(
                    p0,
                    p1,
                    1.6 + beat_pulse * 1.2,
                    1.3,
                    primary.with_alpha(0.65),
                ));
            }
        }

        // Act 4: Unfolding 3D Crimson Cube (6 faces with star diagonals unfolding outward!)
        if cube_vis > 0.01 {
            let unfold = smoothstep(0.82, 0.96, p) * 1.35;
            let cube_rot = Mat4::from_rotation_y(t * 0.75) * Mat4::from_rotation_x(0.45 + t * 0.3);
            let s = 1.15 * cube_vis;
            let face_normals = [
                (Vec3::Z, Vec3::X, Vec3::Y),
                (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
                (Vec3::X, Vec3::NEG_Z, Vec3::Y),
                (Vec3::NEG_X, Vec3::Z, Vec3::Y),
                (Vec3::Y, Vec3::X, Vec3::NEG_Z),
                (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            ];
            for (n, u_axis, v_axis) in face_normals {
                let center = n * (s + unfold * 1.15);
                let c00 = cube_rot.transform_point3(center - u_axis * s - v_axis * s);
                let c10 = cube_rot.transform_point3(center + u_axis * s - v_axis * s);
                let c11 = cube_rot.transform_point3(center + u_axis * s + v_axis * s);
                let c01 = cube_rot.transform_point3(center - u_axis * s + v_axis * s);
                let col = red_primary.emission(1.25).with_alpha(cube_vis);
                for (a, b) in [
                    (c00, c10),
                    (c10, c11),
                    (c11, c01),
                    (c01, c00),
                    (c00, c11),
                    (c10, c01),
                ] {
                    edges.push(WireEdge3D::new(a, b, 2.8, 1.8, col));
                }
            }
        }
        cmd.wireframe_3d(&edges, BlendMode::Additive);

        // 4. Live Sub-Scene Render-to-Texture 3D Orbiting Memory Cards (Act 3)
        let mut sub_scenes = Vec::new();
        if cards_vis > 0.01 {
            for k in 0..6 {
                sub_scenes.push(self.build_sub_scene(k, t, crimson, audio));
                let angle = (k as f32 / 6.0) * TAU + t * 0.55;
                let orbit_r = 3.15;
                let pos = Vec3::new(
                    angle.cos() * orbit_r,
                    0.25 + (t * 1.5 + k as f32).sin() * 0.28,
                    angle.sin() * orbit_r,
                );
                let model = Mat4::from_translation(pos)
                    * Mat4::from_rotation_y(-angle + PI * 0.5)
                    * Mat4::from_scale(Vec3::new(1.75 * cards_vis, 0.98 * cards_vis, 1.0));
                cmd.sub_scene_card_3d(SubSceneCard3D::new(
                    model,
                    k as u32,
                    0.92 * cards_vis,
                    0.018,
                    0.04,
                    primary.emission(1.1),
                ));
            }
        }

        // 5. 1,200 C++20-Tessellated Cubic Bezier Hair / Halo Strands!
        // Directly tests the Layer 0 C++20 curve flattener + analytic AA ribbon pipeline at scale.
        let cx = w * 0.5;
        let cy = h * 0.41;
        let strand_count = self.hair_strands;
        for i in 0..strand_count {
            let fi = i as f32 / strand_count.max(1) as f32;
            let bin = audio.spectrum[(i * 128 / strand_count.max(1)).min(127)];
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let angle = (fi - 0.5) * PI * 1.65;
            let r0 = h * 0.085;
            let len = h * (0.14 + 0.24 * bin + 0.08 * (fi * 17.0 + t * 2.2).sin().abs());
            let wave = (t * 3.2 + fi * 24.0).sin() * (22.0 + 48.0 * bass);

            let p0 = Vec2::new(cx + angle.cos() * r0 * side, cy + angle.sin() * r0);
            let p1 = Vec2::new(
                cx + (angle.cos() * (r0 + len * 0.35)) * side + wave * 0.5,
                cy + angle.sin() * (r0 + len * 0.35) + 18.0,
            );
            let p2 = Vec2::new(
                cx + (angle.cos() * (r0 + len * 0.72)) * side - wave * 0.65,
                cy + angle.sin() * (r0 + len * 0.72) + 46.0,
            );
            let p3 = Vec2::new(
                cx + (angle.cos() * (r0 + len)) * side + wave,
                cy + angle.sin() * (r0 + len) + 75.0,
            );

            let alpha = 0.09 + 0.16 * bin;
            cmd.cubic_bezier(
                &[p0, p1, p2, p3],
                1.35,
                1.1,
                0.85,
                primary.with_alpha(alpha),
                secondary.with_alpha(alpha * 0.35),
                BlendMode::Additive,
                false,
            );
        }

        // 6. Act 2: Procedural Gothic Arch + Live 512-Sample Oscilloscope + 128-Band Vertical Spectrum
        if arch_vis > 0.01 {
            // Layered Gothic pointed arches via C++20 cubic Beziers
            for layer in 0..4 {
                let spread = w * (0.17 + layer as f32 * 0.042);
                let top_y = h * (0.09 + layer as f32 * 0.025);
                let bot_y = h * 0.78;
                let col = secondary.emission(0.95).with_alpha(0.65 * arch_vis);
                cmd.cubic_bezier(
                    &[
                        Vec2::new(cx - spread, bot_y),
                        Vec2::new(cx - spread, h * 0.32),
                        Vec2::new(cx - spread * 0.42, top_y + 40.0),
                        Vec2::new(cx, top_y),
                    ],
                    2.6,
                    1.6,
                    0.5,
                    col,
                    primary.with_alpha(0.8 * arch_vis),
                    BlendMode::Additive,
                    false,
                );
                cmd.cubic_bezier(
                    &[
                        Vec2::new(cx + spread, bot_y),
                        Vec2::new(cx + spread, h * 0.32),
                        Vec2::new(cx + spread * 0.42, top_y + 40.0),
                        Vec2::new(cx, top_y),
                    ],
                    2.6,
                    1.6,
                    0.5,
                    col,
                    primary.with_alpha(0.8 * arch_vis),
                    BlendMode::Additive,
                    false,
                );
            }

            // Live 512-sample audio oscilloscope across center axis
            let mut osc_pts = Vec::with_capacity(256);
            for i in 0..256 {
                let u = i as f32 / 255.0;
                let sample = audio.waveform[(i * 2).min(511)];
                let env = (u * PI).sin().max(0.0).powf(0.6);
                osc_pts.push(Vec2::new(
                    w * 0.14 + u * w * 0.72,
                    h * 0.52 + sample * h * 0.16 * env,
                ));
            }
            cmd.polyline(
                &osc_pts,
                3.0,
                2.0,
                primary.emission(1.2).with_alpha(arch_vis),
                secondary.emission(1.2).with_alpha(arch_vis),
                BlendMode::Additive,
                false,
            );
        }

        // Symmetrical dual-side 64-band FFT spectrum visualizer bars (always subtly alive!)
        let bars = 48usize;
        let bar_h = (h * 0.56) / bars as f32;
        for i in 0..bars {
            let energy = audio.spectrum[(i * 2 + 2).min(127)];
            let bw = 6.0 + energy * (w * 0.085);
            let y = h * 0.16 + i as f32 * bar_h;
            let bar_col = primary
                .lerp(secondary, i as f32 / bars as f32)
                .emission(0.8 + energy * 1.1)
                .with_alpha(0.72);
            // Left spectrum column
            cmd.rounded_rect(RoundedRect2D {
                x: 28.0,
                y,
                width: bw,
                height: (bar_h * 0.58).max(2.0),
                radii: [0.0, 3.0, 3.0, 0.0],
                fill: bar_col.to_array(),
                stroke: [0.0; 4],
                stroke_width: 0.0,
                feather_px: 1.0,
                blend: BlendMode::Additive as u32,
                _pad: 0,
            });
            // Right mirrored spectrum column
            cmd.rounded_rect(RoundedRect2D {
                x: w - 28.0 - bw,
                y,
                width: bw,
                height: (bar_h * 0.58).max(2.0),
                radii: [3.0, 0.0, 0.0, 3.0],
                fill: bar_col.to_array(),
                stroke: [0.0; 4],
                stroke_width: 0.0,
                feather_px: 1.0,
                blend: BlendMode::Additive as u32,
                _pad: 0,
            });
        }

        // Top-right OS mode pill badge (`Approve for me` -> Crimson `Full access`)
        cmd.rounded_rect(RoundedRect2D {
            x: w - 246.0,
            y: 28.0,
            width: 214.0,
            height: 40.0,
            radii: [20.0, 20.0, 20.0, 20.0],
            fill: HdrColor::new(0.015, 0.022, 0.045, 0.82)
                .lerp(HdrColor::new(0.18, 0.01, 0.025, 0.88), crimson)
                .to_array(),
            stroke: primary.emission(0.9).to_array(),
            stroke_width: 1.8,
            feather_px: 1.0,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });

        // Custom AI WGSL shockwave pass consuming live GPU audio spectrum buffer
        let mut user = [[0.0f32; 4]; 16];
        user[0] = [crimson, beat_pulse, bass, 0.0];

        FramePlan {
            camera,
            clear_color: clear_bg,
            sub_scenes,
            main_commands: cmd,
            ray_trace: None,
            custom_shaders: vec![CustomShaderPass {
                id: "audio-shockwave".into(),
                wgsl_source: AUDIO_SHOCKWAVE_WGSL.into(),
                uniforms: user,
            }],
            bloom: BloomSettings {
                enabled: true,
                threshold: 1.05,
                soft_knee: 0.45,
                intensity: 0.65 + beat_pulse * 0.18,
                mip_levels: 4,
            },
            water: WaterReflectionSettings {
                enabled: true,
                horizon_y: 0.77,
                ripple_strength: 0.0075,
                ripple_frequency: 44.0,
                reflectivity: 0.56,
            },
            grade: GradeSettings {
                exposure: 1.05,
                tonemap: 2, // ACES Filmic
                scanlines: 0.06 + crimson * 0.05,
                chromatic_aberration_px: 1.0 + beat_pulse * 1.6 + crimson * 1.4,
                vignette: 0.30,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
