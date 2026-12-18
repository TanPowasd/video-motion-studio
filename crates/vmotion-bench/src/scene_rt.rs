//! Hardware Ray-Traced Cyber-Gothic Crystal Cathedral + Hybrid 3D Particle Showcase.
//!
//! Demonstrates real-time `BLAS`/`TLAS` + WGSL `ray_query` multi-bounce path tracing on RT Cores:
//! - True mirror-grid floor reflections of arches, chrome spheres, glass crystals, and neon gyro rings
//! - Physically refractive dielectric crystal prism & glass monoliths (Snell + Fresnel + Beer-Lambert)
//! - Multi-bounce color-bleed Global Illumination from audio-reactive HDR emissive rings
//! - Physically soft area-light shadows + Edge-Aware A-Trous wavelet denoising
//! - Depth-aware hybrid compositing: 16,000 3D particles & wireframes occlude behind RT geometry!

use glam::{Mat4, Vec2, Vec3};
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};
use vmotion_core::{
    BlendMode, BloomSettings, Camera3D, DeterministicRng, DrawStream, EvalContext, FramePlan,
    GradeSettings, HdrColor, Particle3D, RayTraceScene, RoundedRect2D, RtAreaLight,
    RtCompositeMode, RtDenoiseMode, RtEnvironment, RtInstance, RtMaterial, RtMesh, SceneProducer,
    WaterReflectionSettings, WireEdge3D, smoothstep,
};

struct AmbientMote {
    base_angle: f32,
    radius: f32,
    height: f32,
    speed: f32,
    z_offset: f32,
    size: f32,
    hue: f32,
}

/// Hardware ray-traced + hybrid raster showcase scene.
pub(crate) struct RayTracedCathedralScene {
    meshes: Vec<RtMesh>,
    motes: Vec<AmbientMote>,
    spp: u32,
    max_bounces: u32,
    render_scale: f32,
    denoise: bool,
}

impl RayTracedCathedralScene {
    /// Construct the cathedral scene with explicit RT quality controls.
    pub(crate) fn new(
        spp: u32,
        max_bounces: u32,
        render_scale: f32,
        denoise: bool,
        particle_count: usize,
    ) -> Self {
        // 6 reusable static BLAS meshes (built ONCE on GPU, cached across all frames!)
        let meshes = vec![
            RtMesh::plane_xz(101, 28.0, 28.0),                                 // 101: mirror floor
            RtMesh::gothic_arch(102, 3.4, 2.8, 2.6, 0.34, 0.42, 16),           // 102: cathedral arch
            RtMesh::crystal_octahedron(103, 0.92, 1.75),                       // 103: crystal core
            RtMesh::torus(104, 1.92, 0.048, 56, 20),                           // 104: sleek gyro neon ring
            RtMesh::uv_sphere(105, 0.58, 24, 36),                              // 105: mirror sphere
            RtMesh::box_mesh(106, Vec3::new(0.28, 1.65, 0.28)),                // 106: glass/chrome monolith
        ];

        let mut rng = DeterministicRng::from_seed(0x5254_5F43_4154_4831);
        let motes = (0..particle_count.min(24_000))
            .map(|_| AmbientMote {
                base_angle: rng.next_f32() * TAU,
                radius: 1.4 + rng.next_f32() * 5.2,
                height: -1.0 + rng.next_f32() * 5.6,
                speed: 0.25 + rng.next_f32() * 0.75,
                z_offset: -11.0 + rng.next_f32() * 14.0,
                size: 0.008 + rng.next_f32() * 0.015,
                hue: rng.next_f32(),
            })
            .collect();

        Self {
            meshes,
            motes,
            spp: spp.clamp(1, 64),
            max_bounces: max_bounces.clamp(1, 8),
            render_scale: render_scale.clamp(0.5, 1.0),
            denoise,
        }
    }
}

impl SceneProducer for RayTracedCathedralScene {
    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let t = ctx.clock.seconds() as f32;
        let progress = ctx.clock.progress() as f32;
        let w = ctx.clock.width as f32;
        let h = ctx.clock.height as f32;

        let bass = ctx.audio.bands_lo[1];
        let mid = ctx.audio.bands_lo[3];
        let beat_pulse = ctx.audio.summary[3];

        // Smooth palette arc: Cool Cyber-Cyan Cathedral -> Crimson Execution Overdrive
        let crimson = smoothstep(0.45, 0.78, progress);
        let primary = HdrColor::new(0.14, 0.92, 1.0, 1.0)
            .lerp(HdrColor::new(1.0, 0.14, 0.34, 1.0), crimson);
        let secondary = HdrColor::new(0.95, 0.25, 0.55, 1.0)
            .lerp(HdrColor::new(1.0, 0.68, 0.16, 1.0), crimson);

        // Sweeping cinematic camera orbiting around the refractive crystal sanctuary
        let orbit = -0.52 + progress * 1.18 + (t * 0.45).sin() * 0.08;
        let cam_dist = 6.9 - smoothstep(0.1, 0.75, progress) * 1.35 + (t * 0.7).cos() * 0.25;
        let cam_y = 1.45 + (t * 0.6).sin() * 0.35 + smoothstep(0.5, 1.0, progress) * 0.45;
        let camera = Camera3D {
            eye: Vec3::new(orbit.sin() * cam_dist, cam_y, orbit.cos() * cam_dist),
            target: Vec3::new(0.0, 0.65, -1.2),
            up: Vec3::Y,
            fov_y_deg: 46.0,
            near: 0.08,
            far: 90.0,
            ..Default::default()
        };

        // Material palette (indices 0..8)
        let materials = vec![
            // 0: Reflective Obsidian Grid Floor (real mirror reflections + procedural audio neon grid!)
            RtMaterial::metal(HdrColor::new(0.16, 0.20, 0.28, 1.0), 0.055).with_checker(0.85, 0.9),
            // 1: Brushed Dark Architectural Titanium for Gothic Arches (receives soft GI & specular rim)
            RtMaterial::diffuse(HdrColor::new(0.18, 0.21, 0.28, 1.0), 0.36).with_checker(0.0, 0.45),
            // 2: Central Refractive Crystal Glass (Snell refraction + Beer-Lambert absorption + Fresnel!)
            RtMaterial::glass(
                HdrColor::new(0.58, 0.94, 1.0, 1.0)
                    .lerp(HdrColor::new(1.0, 0.24, 0.40, 1.0), crimson),
                1.68,
                0.008,
            ),
            // 3: Audio-Reactive Primary Neon Emissive Ring (saturated HDR core driving real colored GI!)
            RtMaterial::emissive(primary, 3.8, Some(5)),
            // 4: Audio-Reactive Secondary Neon Emissive Ring
            RtMaterial::emissive(secondary, 3.4, Some(18)),
            // 5: Perfect Mirror Chrome Sphere
            RtMaterial::metal(HdrColor::new(0.94, 0.96, 1.0, 1.0), 0.012),
            // 6: Brushed Rose-Gold Metallic Sphere
            RtMaterial::metal(HdrColor::new(0.98, 0.72, 0.56, 1.0), 0.14),
            // 7: Frosted Sapphire Dielectric Glass Monoliths
            RtMaterial::glass(HdrColor::new(0.50, 0.86, 1.0, 1.0), 1.52, 0.06),
            // 8: Dark Polished Obsidian Monoliths
            RtMaterial::metal(HdrColor::new(0.24, 0.28, 0.36, 1.0), 0.075),
        ];

        let mut instances = Vec::with_capacity(40);

        // Mirror floor at y = -1.35
        instances.push(RtInstance::new(
            101,
            Mat4::from_translation(Vec3::new(0.0, -1.35, -3.0)),
            0,
        ));

        // 5 receding Gothic Cathedral Arches framing the sanctuary
        for i in 0..5 {
            let z = 1.6 - i as f32 * 3.1;
            let scale_xy = 1.0 + i as f32 * 0.05;
            let m = Mat4::from_translation(Vec3::new(0.0, -1.35, z))
                * Mat4::from_scale(Vec3::new(scale_xy, scale_xy, 1.0));
            instances.push(RtInstance::new(102, m, 1));
        }

        // Central Levitating Refractive Crystal Core (breathing with bass!)
        let core_y = 0.75 + (t * 1.4).sin() * 0.18;
        let core_scale = 1.0 + bass * 0.12 + beat_pulse * 0.08;
        let core_xf = Mat4::from_translation(Vec3::new(0.0, core_y, -0.8))
            * Mat4::from_rotation_y(t * 0.85)
            * Mat4::from_rotation_z((t * 0.55).sin() * 0.18)
            * Mat4::from_scale(Vec3::splat(core_scale));
        instances.push(RtInstance::new(103, core_xf, 2));

        // Inner & Outer Audio-Reactive Emissive Gyroscope Torus Rings
        let ring1_xf = Mat4::from_translation(Vec3::new(0.0, core_y, -0.8))
            * Mat4::from_rotation_x(0.85 + t * 0.65)
            * Mat4::from_rotation_y(t * 0.48);
        instances.push(RtInstance::new(104, ring1_xf, 3));

        let ring2_xf = Mat4::from_translation(Vec3::new(0.0, core_y, -0.8))
            * Mat4::from_rotation_z(1.15 - t * 0.52)
            * Mat4::from_rotation_x(-0.6 + t * 0.35)
            * Mat4::from_scale(Vec3::splat(1.24));
        instances.push(RtInstance::new(104, ring2_xf, 4));

        // 6 Orbiting Mirror Chrome & Brushed Gold Spheres (showing curved real-time reflections!)
        for i in 0..6 {
            let a = t * 0.58 + i as f32 * (TAU / 6.0);
            let r = 2.45 + (t * 1.1 + i as f32).sin() * 0.22;
            let sy = -0.72 + ((i % 2) as f32) * 0.52 + (t * 1.5 + i as f32 * 1.3).sin() * 0.16;
            let pos = Vec3::new(a.cos() * r, sy, -0.8 + a.sin() * r * 0.88);
            let mat_idx = if i % 2 == 0 { 5 } else { 6 };
            let s = if i % 2 == 0 { 1.05 } else { 0.82 };
            instances.push(RtInstance::new(
                105,
                Mat4::from_translation(pos) * Mat4::from_scale(Vec3::splat(s)),
                mat_idx,
            ));
        }

        // 10 Flanking Glass & Chrome Monolith Pillars casting soft shadows across the mirror nave
        for side in [-1.0f32, 1.0f32] {
            for k in 0..5 {
                let z = 1.8 - k as f32 * 2.55;
                let x = side * (3.15 + (k as f32 * 0.28));
                let bob = (t * 0.9 + k as f32 * 0.8 + side).sin() * 0.12;
                let m = Mat4::from_translation(Vec3::new(x, 0.35 + bob, z))
                    * Mat4::from_rotation_y(side * 0.25 + (t * 0.25 + k as f32) * 0.12);
                let mat_idx = if k % 2 == 0 { 7 } else { 8 };
                instances.push(RtInstance::new(106, m, mat_idx));
            }
        }

        // Orbiting spherical area lights for rich soft penumbra shadows
        let l1_a = t * 0.7;
        let env = RtEnvironment {
            sky_zenith: HdrColor::new(0.015, 0.032, 0.085, 1.0)
                .lerp(HdrColor::new(0.075, 0.014, 0.038, 1.0), crimson),
            sky_horizon: HdrColor::new(0.055, 0.11, 0.22, 1.0)
                .lerp(HdrColor::new(0.20, 0.045, 0.09, 1.0), crimson),
            sky_ground: HdrColor::new(0.008, 0.012, 0.022, 1.0),
            sun_direction: Vec3::new(0.42, 0.76, 0.48).normalize(),
            sun_angular_radius: 0.065,
            sun_radiance: HdrColor::new(2.0, 2.4, 3.2, 1.0)
                .lerp(HdrColor::new(3.0, 1.6, 1.9, 1.0), crimson),
            area_lights: vec![
                RtAreaLight::new(
                    Vec3::new(l1_a.cos() * 3.4, 2.8, -0.8 + l1_a.sin() * 3.0),
                    0.55,
                    primary,
                    22.0 + bass * 18.0,
                ),
                RtAreaLight::new(
                    Vec3::new(-l1_a.cos() * 3.2, 2.4, -2.5 - l1_a.sin() * 2.8),
                    0.55,
                    secondary,
                    18.0 + mid * 16.0,
                ),
                RtAreaLight::new(
                    Vec3::new(0.0, 3.8, -6.5),
                    0.85,
                    HdrColor::new(0.75, 0.88, 1.0, 1.0),
                    24.0,
                ),
                RtAreaLight::new(
                    Vec3::new(0.0, 0.2, 2.2),
                    0.45,
                    HdrColor::new(1.0, 0.82, 0.65, 1.0),
                    10.0 + beat_pulse * 8.0,
                ),
            ],
            max_radiance_clamp: 20.0,
            ..Default::default()
        };

        let rt_scene = RayTraceScene {
            spp: self.spp,
            max_bounces: self.max_bounces,
            render_scale: self.render_scale,
            composite: RtCompositeMode::Backdrop,
            denoise: if self.denoise {
                RtDenoiseMode::ATrous {
                    passes: 4,
                    phi_color: 1.5,
                    phi_normal: 64.0,
                    phi_depth: 1.15,
                }
            } else {
                RtDenoiseMode::Off
            },
            meshes: self.meshes.clone(),
            materials,
            instances,
            env,
        };

        // Hybrid Depth-Occluded 3D Raster Overlay (swirling motes + orbital wires + 2D audio HUD)
        let particles: Vec<Particle3D> = self
            .motes
            .par_iter()
            .map(|m| {
                let a = m.base_angle + t * m.speed;
                let r = m.radius + (t * 1.2 + m.base_angle).sin() * 0.25;
                let pos = Vec3::new(
                    a.cos() * r,
                    m.height + (t * 0.8 + m.hue * TAU).sin() * 0.28,
                    m.z_offset + a.sin() * 1.4,
                );
                let c = primary
                    .lerp(secondary, m.hue)
                    .emission(1.4 + beat_pulse * 0.9)
                    .with_alpha(0.11);
                Particle3D::new(pos, m.size, c)
            })
            .collect();

        let mut cmd = DrawStream::with_byte_capacity(1024 * 1024);
        cmd.point_cloud_3d(&particles, BlendMode::Additive);

        // Thin 3D orbital laser rings threading around the ray-traced crystal
        let mut wire_edges = Vec::with_capacity(96);
        let segs = 48usize;
        for ring_i in 0..2 {
            let rad = 2.75 + ring_i as f32 * 0.42;
            let tilt = if ring_i == 0 { 0.35 } else { -0.45 };
            let rot = Mat4::from_translation(Vec3::new(0.0, core_y, -0.8))
                * Mat4::from_rotation_x(tilt)
                * Mat4::from_rotation_z(t * (0.25 - ring_i as f32 * 0.5));
            let col = if ring_i == 0 { primary } else { secondary }
                .emission(1.35)
                .with_alpha(0.55);
            for k in 0..segs {
                let a0 = (k as f32 / segs as f32) * TAU;
                let a1 = ((k + 1) as f32 / segs as f32) * TAU;
                let p0 = rot.transform_point3(Vec3::new(a0.cos() * rad, 0.0, a0.sin() * rad));
                let p1 = rot.transform_point3(Vec3::new(a1.cos() * rad, 0.0, a1.sin() * rad));
                wire_edges.push(WireEdge3D::new(p0, p1, 1.4, 1.0, col));
            }
        }
        cmd.wireframe_3d(&wire_edges, BlendMode::Additive);

        // Minimalist bottom audio oscilloscope ribbon
        let osc_n = 128usize;
        let mut osc_pts = Vec::with_capacity(osc_n);
        for i in 0..osc_n {
            let u = i as f32 / (osc_n - 1) as f32;
            let wf = ctx.audio.waveform[(i * 4).min(511)];
            let env_w = (u * PI).sin().max(0.0).powf(0.6);
            osc_pts.push(Vec2::new(
                w * (0.14 + u * 0.72),
                h * 0.91 + wf * h * 0.035 * env_w,
            ));
        }
        cmd.polyline(
            &osc_pts,
            2.2,
            1.4,
            primary.emission(1.4).with_alpha(0.75),
            secondary.emission(1.4).with_alpha(0.75),
            BlendMode::Additive,
            false,
        );

        // Compact side FFT spectrum bars
        let bars = 24usize;
        let bar_h = (h * 0.50) / bars as f32;
        for i in 0..bars {
            let energy = ctx.audio.spectrum[(i * 4).min(127)];
            let bw = 6.0 + energy * (w * 0.036);
            let y = h * 0.25 + i as f32 * bar_h;
            let col = primary
                .lerp(secondary, i as f32 / bars as f32)
                .emission(0.9 + energy * 0.9)
                .with_alpha(0.65);
            cmd.rounded_rect(RoundedRect2D {
                x: 24.0,
                y,
                width: bw,
                height: (bar_h * 0.52).max(2.0),
                radii: [0.0, 2.5, 2.5, 0.0],
                fill: col.to_array(),
                stroke: [0.0; 4],
                stroke_width: 0.0,
                feather_px: 1.0,
                blend: BlendMode::Additive as u32,
                _pad: 0,
            });
            cmd.rounded_rect(RoundedRect2D {
                x: w - 24.0 - bw,
                y,
                width: bw,
                height: (bar_h * 0.52).max(2.0),
                radii: [2.5, 0.0, 0.0, 2.5],
                fill: col.to_array(),
                stroke: [0.0; 4],
                stroke_width: 0.0,
                feather_px: 1.0,
                blend: BlendMode::Additive as u32,
                _pad: 0,
            });
        }

        FramePlan {
            camera,
            clear_color: HdrColor::BLACK,
            sub_scenes: Vec::new(),
            main_commands: cmd,
            ray_trace: Some(rt_scene),
            custom_shaders: Vec::new(),
            bloom: BloomSettings {
                enabled: true,
                threshold: 1.35,
                soft_knee: 0.45,
                intensity: 0.42 + beat_pulse * 0.10,
                mip_levels: 4,
            },
            water: WaterReflectionSettings {
                enabled: false, // REAL hardware ray-traced reflections replace screen-space water!
                ..Default::default()
            },
            grade: GradeSettings {
                exposure: 1.02,
                tonemap: 2, // ACES Filmic
                scanlines: 0.0,
                chromatic_aberration_px: 0.65 + beat_pulse * 0.6,
                vignette: 0.26,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
