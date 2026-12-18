//! Cinema Studio Path-Traced Optical Glass & Caustics Gallery.
//!
//! Showcases full hardware path tracing + optical glass physics on RTX RT Cores:
//! - True multi-bounce path tracing (8-12 bounces) with Balance-Heuristic MIS over real emissive softbox meshes
//! - Thick-walled crystal chalice (real inner + outer walls showing genuine double refraction)
//! - Brilliant-cut diamond gemstone (IOR 2.417, high Cauchy spectral dispersion & internal fire)
//! - Optical equilateral dispersion prism splitting light into rainbow fringes
//! - Clear ruby Beer-Lambert glass sphere projecting a vivid colored lens caustic onto the gallery floor
//! - Frosted sandblasted sapphire-emerald glass sphere using Heitz VNDF GGX microfacet transmission
//! - Floating biconvex optical lens magnifying an audio-reactive emissive ring behind it

use glam::{Mat4, Vec3};
use vmotion_core::{
    BloomSettings, Camera3D, DrawStream, EvalContext, FramePlan, GradeSettings, HdrColor,
    RayTraceScene, RtAreaLight, RtCompositeMode, RtDenoiseMode, RtEnvironment, RtInstance,
    RtMaterial, RtMesh, SceneProducer, WaterReflectionSettings,
};

/// Studio path-traced optical glass gallery scene.
pub(crate) struct PathTracedGlassGalleryScene {
    meshes: Vec<RtMesh>,
    spp: u32,
    max_bounces: u32,
    render_scale: f32,
    denoise_mode: String,
}

impl PathTracedGlassGalleryScene {
    /// Construct the studio optical glass gallery with explicit SPP, bounce depth, and denoiser mode.
    pub(crate) fn new(
        spp: u32,
        max_bounces: u32,
        render_scale: f32,
        denoise_mode: String,
    ) -> Self {
        let meshes = vec![
            RtMesh::plane_xz(201, 14.0, 14.0),                         // 201: studio floor
            RtMesh::box_mesh(202, Vec3::new(7.5, 4.2, 0.15)),          // 202: studio back/side wall
            RtMesh::box_mesh(203, Vec3::new(2.2, 0.04, 1.4)),          // 203: emissive softbox panel
            RtMesh::glass_chalice(204, 0.96, 48),                      // 204: thick-walled crystal goblet
            RtMesh::cut_diamond(205, 0.62, 16),                        // 205: brilliant-cut diamond
            RtMesh::triangular_prism(206, 0.56, 0.68),                 // 206: optical dispersion prism
            RtMesh::uv_sphere(207, 0.60, 28, 44),                      // 207: smooth optical glass sphere
            RtMesh::glass_lens(208, 0.78, 0.36, 40),                   // 208: biconvex magnifying lens
            RtMesh::torus(209, 1.15, 0.055, 56, 20),                   // 209: background emissive neon ring
            RtMesh::box_mesh(210, Vec3::new(0.62, 0.16, 0.62)),        // 210: matte display plinth
        ];

        Self {
            meshes,
            spp: spp.clamp(1, 256),
            max_bounces: max_bounces.clamp(1, 12),
            render_scale: render_scale.clamp(0.5, 1.0),
            denoise_mode,
        }
    }
}

impl SceneProducer for PathTracedGlassGalleryScene {
    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let t = ctx.clock.seconds() as f32;
        let progress = ctx.clock.progress() as f32;
        let bass = ctx.audio.bands_lo[1];
        let beat = ctx.audio.summary[3];

        // Smooth cinema studio orbit inspecting all 6 optical glass pieces
        let angle = -0.44 + progress * 0.92;
        let radius = 5.45 - (progress * std::f32::consts::PI).sin() * 0.55;
        let cam_y = 1.65 + (t * 0.5).sin() * 0.14;
        let camera = Camera3D {
            eye: Vec3::new(angle.sin() * radius, cam_y, angle.cos() * radius),
            target: Vec3::new(0.0, 0.58, -0.35),
            up: Vec3::Y,
            fov_y_deg: 40.0,
            near: 0.05,
            far: 60.0,
            ..Default::default()
        };

        // Material palette (indices 0..12) — calibrated luxury dark slate gallery so colored caustics pop!
        let materials = vec![
            // 0: Dark Matte Architectural Slate Floor (displays ruby/emerald/diamond caustics vividly!)
            RtMaterial::diffuse(HdrColor::new(0.16, 0.165, 0.18, 1.0), 0.34).with_checker(0.0, 0.22),
            // 1: Deep Charcoal Studio Backdrop Wall (rich contrast framing glowing crystal silhouettes)
            RtMaterial::diffuse(HdrColor::new(0.045, 0.052, 0.072, 1.0), 0.72),
            // 2: Overhead Neutral Warm White Studio Softbox (real MIS emissive mesh!)
            RtMaterial::emissive(HdrColor::new(1.0, 0.96, 0.90, 1.0), 2.8, None),
            // 3: Left Cool Cyan Rim Softbox (real MIS emissive mesh!)
            RtMaterial::emissive(HdrColor::new(0.22, 0.85, 1.0, 1.0), 2.4, Some(6)),
            // 4: Right Warm Amber-Rose Rim Softbox (real MIS emissive mesh!)
            RtMaterial::emissive(HdrColor::new(1.0, 0.44, 0.24, 1.0), 2.3, Some(16)),
            // 5: Clear Crown Optical Crystal (thick-walled chalice, IOR 1.52, crisp subtle dispersion)
            RtMaterial::prism_glass(HdrColor::new(0.95, 0.99, 1.0, 1.0), 1.52, 0.032)
                .with_optical(0.032, 0.30, 2.2),
            // 6: Brilliant-Cut Diamond (IOR 2.417, vivid rainbow spectral fire!)
            RtMaterial::diamond(HdrColor::new(0.96, 0.98, 1.0, 1.0)),
            // 7: Heavy Flint Dispersion Prism Glass (IOR 1.68, high Cauchy rainbow dispersion!)
            RtMaterial::prism_glass(HdrColor::new(0.92, 0.98, 1.0, 1.0), 1.68, 0.16)
                .with_optical(0.16, 0.26, 2.4),
            // 8: Clear Ruby-Rose Optical Glass Sphere (Beer-Lambert deep crimson absorption + red lens caustic!)
            RtMaterial::glass(HdrColor::new(1.0, 0.14, 0.28, 1.0), 1.56, 0.004)
                .with_optical(0.035, 1.75, 2.6),
            // 9: Frosted Sandblasted Emerald-Teal Glass Sphere (VNDF GGX microfacet transmission!)
            RtMaterial::frosted_glass(HdrColor::new(0.24, 0.96, 0.80, 1.0), 1.50, 0.18)
                .with_optical(0.015, 0.95, 1.4),
            // 10: Optical Biconvex Magnifying Lens (clear sapphire-tinted flint glass)
            RtMaterial::prism_glass(HdrColor::new(0.84, 0.96, 1.0, 1.0), 1.58, 0.045)
                .with_optical(0.045, 0.28, 2.1),
            // 11: Audio-Reactive Background Neon Ring (viewed refracted & magnified through the optical lens!)
            RtMaterial::emissive(HdrColor::new(0.18, 0.88, 1.0, 1.0), 3.4, Some(4)),
            // 12: Brushed Dark Obsidian Display Plinth
            RtMaterial::metal(HdrColor::new(0.12, 0.13, 0.16, 1.0), 0.14),
        ];

        let floor_y = -0.35f32;
        let mut instances = Vec::with_capacity(20);

        // Studio Gallery Floor & Enclosing Walls (real multi-bounce GI enclosure!)
        instances.push(RtInstance::new(
            201,
            Mat4::from_translation(Vec3::new(0.0, floor_y, 0.0)),
            0,
        ));
        // Back wall
        instances.push(RtInstance::new(
            202,
            Mat4::from_translation(Vec3::new(0.0, floor_y + 4.0, -5.2)),
            1,
        ));
        // Left & Right studio walls (reflecting colored softbox GI)
        instances.push(RtInstance::new(
            202,
            Mat4::from_translation(Vec3::new(-6.6, floor_y + 4.0, -0.5))
                * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
            1,
        ));
        instances.push(RtInstance::new(
            202,
            Mat4::from_translation(Vec3::new(6.6, floor_y + 4.0, -0.5))
                * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
            1,
        ));

        // 3 Real Emissive Studio Softbox Panels (importance-sampled via Balance-Heuristic MIS!)
        // Overhead key softbox
        instances.push(RtInstance::new(
            203,
            Mat4::from_translation(Vec3::new(0.0, 4.4, -0.2)),
            2,
        ));
        // Left cyan vertical softbox
        instances.push(RtInstance::new(
            203,
            Mat4::from_translation(Vec3::new(-4.8, 1.85, 0.4))
                * Mat4::from_rotation_z(-1.15),
            3,
        ));
        // Right warm amber vertical softbox
        instances.push(RtInstance::new(
            203,
            Mat4::from_translation(Vec3::new(4.8, 1.85, 0.4))
                * Mat4::from_rotation_z(1.15),
            4,
        ));

        // === HERO OPTICAL GLASSWARE ===
        // 1. Centerpiece: Thick-Walled Crystal Wine Goblet on low dark plinth
        instances.push(RtInstance::new(
            210,
            Mat4::from_translation(Vec3::new(0.0, floor_y + 0.16, -0.15)),
            12,
        ));
        instances.push(RtInstance::new(
            204,
            Mat4::from_translation(Vec3::new(0.0, floor_y + 0.32, -0.15))
                * Mat4::from_rotation_y(t * 0.35),
            5,
        ));

        // 2. Front-Right: Levitating Brilliant-Cut Rotating Diamond (high IOR 2.417 spectral fire!)
        let dia_y = floor_y + 0.82 + (t * 1.2).sin() * 0.08;
        instances.push(RtInstance::new(
            205,
            Mat4::from_translation(Vec3::new(1.52, dia_y, 0.72))
                * Mat4::from_rotation_y(t * 0.9)
                * Mat4::from_rotation_z(0.28),
            6,
        ));

        // 3. Front-Left: Optical Equilateral Dispersion Prism resting on the gallery floor
        instances.push(RtInstance::new(
            206,
            Mat4::from_translation(Vec3::new(-1.55, floor_y + 0.28, 0.85))
                * Mat4::from_rotation_y(0.42 + t * 0.32),
            7,
        ));

        // 4. Mid-Left: Clear Ruby Optical Glass Sphere (vivid glowing red caustic lens pool below!)
        instances.push(RtInstance::new(
            207,
            Mat4::from_translation(Vec3::new(-1.35, floor_y + 0.60, -0.82)),
            8,
        ));

        // 5. Mid-Right: Frosted Sandblasted Emerald-Cyan Glass Sphere (VNDF GGX frosted refraction!)
        instances.push(RtInstance::new(
            207,
            Mat4::from_translation(Vec3::new(1.42, floor_y + 0.60, -0.86)),
            9,
        ));

        // 6. Center-Back: Floating Biconvex Magnifying Lens directly in front of the glowing neon torus!
        let lens_y = floor_y + 1.42 + (t * 0.9).sin() * 0.06;
        instances.push(RtInstance::new(
            208,
            Mat4::from_translation(Vec3::new(0.0, lens_y, -1.75))
                * Mat4::from_rotation_y((t * 0.6).sin() * 0.25),
            10,
        ));
        instances.push(RtInstance::new(
            209,
            Mat4::from_translation(Vec3::new(0.0, lens_y + 0.1, -3.15))
                * Mat4::from_rotation_x(1.38 + (t * 0.7).sin() * 0.16)
                * Mat4::from_rotation_y(t * 0.55),
            11,
        ));

        // Crisp key studio directional light + 2 sculpted accent area lights driving vivid colored caustics!
        let env = RtEnvironment {
            sky_zenith: HdrColor::new(0.018, 0.025, 0.045, 1.0),
            sky_horizon: HdrColor::new(0.032, 0.040, 0.062, 1.0),
            sky_ground: HdrColor::new(0.012, 0.014, 0.018, 1.0),
            sun_direction: Vec3::new(-0.42, 0.74, 0.52).normalize(),
            sun_angular_radius: 0.024,
            sun_radiance: HdrColor::new(2.2, 2.1, 1.95, 1.0),
            area_lights: vec![
                RtAreaLight::new(
                    Vec3::new(2.6, 3.0, 1.6),
                    0.32,
                    HdrColor::new(1.0, 0.88, 0.76, 1.0),
                    9.5 + beat * 2.5,
                ),
                RtAreaLight::new(
                    Vec3::new(-2.8, 2.5, 1.5),
                    0.35,
                    HdrColor::new(0.28, 0.86, 1.0, 1.0),
                    7.5 + bass * 4.5,
                ),
            ],
            max_radiance_clamp: 24.0,
            ..Default::default()
        };

        let denoise = match self.denoise_mode.as_str() {
            "off" | "none" => RtDenoiseMode::Off,
            "svgf" | "temporal" => RtDenoiseMode::Svgf {
                temporal_alpha: 0.14,
                passes: 4,
                phi_color: 1.45,
                phi_normal: 64.0,
                phi_depth: 1.1,
            },
            _ => RtDenoiseMode::ATrous {
                passes: 4,
                phi_color: 1.45,
                phi_normal: 64.0,
                phi_depth: 1.1,
            },
        };

        let rt_scene = RayTraceScene {
            spp: self.spp,
            max_bounces: self.max_bounces,
            render_scale: self.render_scale,
            composite: RtCompositeMode::Backdrop,
            denoise,
            meshes: self.meshes.clone(),
            materials,
            instances,
            env,
        };

        FramePlan {
            camera,
            clear_color: HdrColor::BLACK,
            sub_scenes: Vec::new(),
            main_commands: DrawStream::default(),
            ray_trace: Some(rt_scene),
            custom_shaders: Vec::new(),
            bloom: BloomSettings {
                enabled: true,
                threshold: 1.65,
                soft_knee: 0.45,
                intensity: 0.30 + beat * 0.05,
                mip_levels: 4,
            },
            water: WaterReflectionSettings {
                enabled: false,
                ..Default::default()
            },
            grade: GradeSettings {
                exposure: 0.96,
                tonemap: 2, // ACES Filmic
                scanlines: 0.0,
                chromatic_aberration_px: 0.25,
                vignette: 0.24,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
