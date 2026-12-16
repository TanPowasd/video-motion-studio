//! Unified All-Pillars Bottom-Layer Showcase (`--scene full`):
//! Exercises EVERY core engine pillar simultaneously in ONE linear `RGBA16F` HDR Render Graph:
//! 1. Hardware Path Tracing (`DXR 1.1` / `VK_KHR_ray_query`) with 10-bounce Optical Glass + Cauchy Dispersion
//! 2. 360° Equirectangular HDRI Environment IBL (`generate_studio_hdri`)
//! 3. Ray-Marched Henyey-Greenstein Volumetric God Rays streaming through Gothic Arches (`RtAtmosphere`)
//! 4. Physically-Based Thin-Lens Camera Bokeh Depth of Field (`Camera3D::with_autofocus_dof`)
//! 5. Real binary glTF 2.0 (`.glb`) 3D asset imported via `vmotion-assets::load_gltf_bytes`
//! 6. Hybrid Depth-Occluded 3D Particles + C++20 Bezier Audio Oscilloscope
//! 7. `taffy` Flex/Grid HUD Layout + HarfBuzz CJK/Latin/Monospace GPU Glyph Atlas + Rounded `ImageQuad2D`

use glam::{Mat4, Vec2, Vec3};
use rayon::prelude::*;
use std::f32::consts::{PI, TAU};
use taffy::prelude::*;
use vmotion_assets::{
    FontFamily, LayoutNode, LoadedGltfScene, TextAlign, TextEngine, TextStyle,
    build_minimal_glb_bytes, generate_studio_hdri, load_gltf_bytes, solve_layout,
};
use vmotion_core::{
    BlendMode, BloomSettings, Camera3D, DeterministicRng, DrawStream, EvalContext, FramePlan,
    GradeSettings, HdrColor, ImageAsset, ImageQuad2D, Particle3D, RayTraceScene, RoundedRect2D,
    RtAreaLight, RtAtmosphere, RtCompositeMode, RtDenoiseMode, RtEnvironment, RtHdriMap,
    RtInstance, RtMaterial, RtMesh, SceneProducer, WaterReflectionSettings, smoothstep,
};

struct DustMote {
    angle: f32,
    radius: f32,
    y: f32,
    z_off: f32,
    speed: f32,
    size: f32,
    hue: f32,
}

/// Complete all-pillars bottom-layer showcase scene.
pub(crate) struct FullEngineShowcaseScene {
    meshes: Vec<RtMesh>,
    gltf_crystal: LoadedGltfScene,
    hdri: RtHdriMap,
    badge_image: ImageAsset,
    text_engine: TextEngine,
    motes: Vec<DustMote>,
    spp: u32,
    max_bounces: u32,
    render_scale: f32,
    denoise_mode: String,
}

impl FullEngineShowcaseScene {
    /// Prepare static meshes, glTF `.glb` asset, 360° studio HDRI, badge image, and HarfBuzz text engine.
    pub(crate) fn new(
        spp: u32,
        max_bounces: u32,
        render_scale: f32,
        denoise_mode: String,
        particle_count: usize,
    ) -> Self {
        let meshes = vec![
            RtMesh::plane_xz(401, 24.0, 24.0),                           // 401: dark mirror slate floor
            RtMesh::gothic_arch(402, 3.6, 2.8, 2.7, 0.36, 0.45, 16),     // 402: Gothic cathedral arch (carves god rays!)
            RtMesh::glass_chalice(403, 1.05, 48),                        // 403: thick-walled crystal goblet
            RtMesh::cut_diamond(404, 0.65, 16),                          // 404: brilliant-cut diamond
            RtMesh::uv_sphere(405, 0.58, 24, 36),                        // 405: ruby & frosted glass spheres
            RtMesh::torus(406, 1.65, 0.055, 56, 20),                     // 406: glowing audio-reactive halo ring
            RtMesh::box_mesh(407, Vec3::new(0.75, 0.16, 0.75)),          // 407: brushed obsidian plinth
        ];

        // Prove real glTF 2.0 `.glb` pipeline end-to-end: serialize a crystal prism into binary `.glb` and import it!
        let glb_src = RtMesh::crystal_octahedron(1, 0.62, 1.45);
        let glb_mat = r#"{
            "name": "GltfSapphireCrystal",
            "pbrMetallicRoughness": {
                "baseColorFactor": [0.35, 0.86, 1.0, 1.0],
                "metallicFactor": 0.0,
                "roughnessFactor": 0.02
            },
            "extensions": {
                "KHR_materials_transmission": { "transmissionFactor": 1.0 },
                "KHR_materials_ior": { "ior": 1.68 }
            }
        }"#;
        let glb_bytes = build_minimal_glb_bytes(&glb_src, glb_mat);
        let gltf_crystal =
            load_gltf_bytes(&glb_bytes, 6000).expect("self-contained glTF .glb must import cleanly");

        // 360° equirectangular studio + cyber-cathedral HDRI IBL map (uploaded ONCE on GPU!)
        let hdri = generate_studio_hdri(9001, 512, 256, 0.85);

        // Crisp procedural 64×64 emblem image uploaded as `Rgba8UnormSrgb` `ImageAsset`
        let badge_image = build_emblem_image(8001, 64);

        let mut rng = DeterministicRng::from_seed(0x4655_4C4C_5F56_3201);
        let motes = (0..particle_count.min(16_000))
            .map(|_| DustMote {
                angle: rng.next_f32() * TAU,
                radius: 1.5 + rng.next_f32() * 5.0,
                y: -0.7 + rng.next_f32() * 4.8,
                z_off: -10.0 + rng.next_f32() * 12.0,
                speed: 0.22 + rng.next_f32() * 0.55,
                size: 0.007 + rng.next_f32() * 0.013,
                hue: rng.next_f32(),
            })
            .collect();

        Self {
            meshes,
            gltf_crystal,
            hdri,
            badge_image,
            text_engine: TextEngine::new(),
            motes,
            spp: spp.clamp(1, 256),
            max_bounces: max_bounces.clamp(1, 12),
            render_scale: render_scale.clamp(0.5, 1.0),
            denoise_mode,
        }
    }
}

impl SceneProducer for FullEngineShowcaseScene {
    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let t = ctx.clock.seconds() as f32;
        let progress = ctx.clock.progress() as f32;
        let w = ctx.clock.width as f32;
        let h = ctx.clock.height as f32;

        let bass = ctx.audio.bands_lo[1];
        let beat = ctx.audio.summary[3];
        let crimson = smoothstep(0.50, 0.82, progress);

        let primary = HdrColor::new(0.16, 0.90, 1.0, 1.0)
            .lerp(HdrColor::new(1.0, 0.18, 0.40, 1.0), crimson);
        let secondary = HdrColor::new(1.0, 0.56, 0.22, 1.0)
            .lerp(HdrColor::new(0.95, 0.82, 0.30, 1.0), crimson);

        // Cinema camera with Thin-Lens Bokeh DoF locked onto the central crystal chalice & diamond!
        let orbit = -0.36 + progress * 0.78;
        let dist = 5.45 - (progress * PI).sin() * 0.45;
        let cam_eye = Vec3::new(orbit.sin() * dist, 1.38 + (t * 0.45).sin() * 0.14, orbit.cos() * dist);
        let focal_target = Vec3::new(0.0, 0.42, -0.35);
        let camera = Camera3D {
            eye: cam_eye,
            target: focal_target,
            up: Vec3::Y,
            fov_y_deg: 42.0,
            near: 0.06,
            far: 80.0,
            ..Default::default()
        }
        .with_autofocus_dof(0.036); // Shallow cinema bokeh melting distant arches & ring!

        let floor_y = -0.85f32;

        let mut rt_meshes = self.meshes.clone();
        let mut materials = vec![
            // 0: Dark Architectural Mirror-Slate Floor with subtle cyan audio grid
            RtMaterial::metal(HdrColor::new(0.14, 0.16, 0.20, 1.0), 0.10).with_checker(0.75, 0.7),
            // 1: Dark Stone Gothic Arches (carve crisp volumetric god-ray light shafts!)
            RtMaterial::diffuse(HdrColor::new(0.14, 0.16, 0.21, 1.0), 0.48),
            // 2: Clear Crown Optical Crystal Chalice
            RtMaterial::prism_glass(HdrColor::new(0.95, 0.99, 1.0, 1.0), 1.52, 0.032)
                .with_optical(0.032, 0.30, 2.1),
            // 3: Brilliant-Cut Diamond (IOR 2.417, rainbow fire)
            RtMaterial::diamond(HdrColor::new(0.96, 0.98, 1.0, 1.0)),
            // 4: Ruby Beer-Lambert Optical Glass Sphere (vivid glowing red caustic!)
            RtMaterial::glass(HdrColor::new(1.0, 0.14, 0.28, 1.0), 1.56, 0.005)
                .with_optical(0.035, 1.65, 2.4),
            // 5: Frosted Emerald-Cyan Glass Sphere (VNDF GGX frosted refraction!)
            RtMaterial::frosted_glass(HdrColor::new(0.24, 0.95, 0.82, 1.0), 1.50, 0.18),
            // 6: Audio-Reactive Glowing Neon Ring (MIS emissive mesh!)
            RtMaterial::emissive(primary, 3.8, Some(5)),
            // 7: Brushed Obsidian Display Plinth
            RtMaterial::metal(HdrColor::new(0.12, 0.13, 0.16, 1.0), 0.14),
        ];

        let mut instances = Vec::with_capacity(24);
        // Floor
        instances.push(RtInstance::new(
            401,
            Mat4::from_translation(Vec3::new(0.0, floor_y, -3.0)),
            0,
        ));
        // 5 Gothic Arches receding into volumetric fog (diagonal key light carves god rays through them!)
        for i in 0..5 {
            let z = 0.8 - i as f32 * 3.0;
            instances.push(RtInstance::new(
                402,
                Mat4::from_translation(Vec3::new(0.0, floor_y, z)),
                1,
            ));
        }

        // Central plinth + thick-walled crystal wine goblet
        instances.push(RtInstance::new(
            407,
            Mat4::from_translation(Vec3::new(0.0, floor_y + 0.16, -0.35)),
            7,
        ));
        instances.push(RtInstance::new(
            403,
            Mat4::from_translation(Vec3::new(0.0, floor_y + 0.32, -0.35))
                * Mat4::from_rotation_y(t * 0.35),
            2,
        ));

        // Rotating brilliant-cut diamond (right foreground)
        instances.push(RtInstance::new(
            404,
            Mat4::from_translation(Vec3::new(1.48, floor_y + 0.85 + (t * 1.1).sin() * 0.08, 0.35))
                * Mat4::from_rotation_y(t * 0.85)
                * Mat4::from_rotation_z(0.25),
            3,
        ));

        // Ruby optical glass sphere (left mid-ground, vivid red caustic on floor)
        instances.push(RtInstance::new(
            405,
            Mat4::from_translation(Vec3::new(-1.45, floor_y + 0.58, -0.45)),
            4,
        ));

        // Frosted emerald glass sphere (right mid-ground)
        instances.push(RtInstance::new(
            405,
            Mat4::from_translation(Vec3::new(1.52, floor_y + 0.58, -1.15)),
            5,
        ));

        // Background audio-reactive neon ring (melts into circular DoF bokeh!)
        instances.push(RtInstance::new(
            406,
            Mat4::from_translation(Vec3::new(0.0, 0.95, -3.4))
                * Mat4::from_rotation_x(1.38 + (t * 0.6).sin() * 0.14)
                * Mat4::from_rotation_y(t * 0.45),
            6,
        ));

        // Append the imported binary glTF 2.0 `.glb` sapphire crystal levitating on the left!
        let gltf_xf = Mat4::from_translation(Vec3::new(-1.55, floor_y + 1.35 + (t * 0.9).cos() * 0.10, 0.45))
            * Mat4::from_rotation_y(-t * 0.75)
            * Mat4::from_rotation_x(0.18);
        self.gltf_crystal
            .append_into(gltf_xf, &mut rt_meshes, &mut materials, &mut instances);

        // Rotating HDRI azimuth + Volumetric God Rays streaming diagonally through the Gothic arches!
        let mut hdri = self.hdri.clone();
        hdri.rotation_y_rad = t * 0.12;

        let env = RtEnvironment {
            sun_direction: Vec3::new(-0.58, 0.62, -0.52).normalize(), // Back-diagonal light carves dramatic shafts through arches!
            sun_angular_radius: 0.032,
            sun_radiance: HdrColor::new(2.8, 2.55, 2.35, 1.0)
                .lerp(HdrColor::new(3.1, 1.75, 1.65, 1.0), crimson),
            area_lights: vec![
                RtAreaLight::new(
                    Vec3::new(2.4, 2.8, 1.6),
                    0.38,
                    secondary,
                    11.0 + beat * 4.0,
                ),
                RtAreaLight::new(
                    Vec3::new(-2.6, 2.4, 1.2),
                    0.42,
                    primary,
                    10.0 + bass * 6.0,
                ),
            ],
            max_radiance_clamp: 24.0,
            atmosphere: RtAtmosphere {
                enabled: true,
                density: 0.036,
                anisotropy: 0.68,
                scattering_color: HdrColor::new(0.72, 0.88, 1.0, 1.0)
                    .lerp(HdrColor::new(1.0, 0.65, 0.72, 1.0), crimson),
                max_distance: 20.0,
                height_falloff: 0.10,
                base_height: floor_y,
                steps: 14,
            },
            hdri: Some(hdri),
            ..Default::default()
        };

        let denoise = match self.denoise_mode.as_str() {
            "off" | "none" => RtDenoiseMode::Off,
            "atrous" => RtDenoiseMode::ATrous {
                passes: 4,
                phi_color: 1.5,
                phi_normal: 64.0,
                phi_depth: 1.15,
            },
            _ => RtDenoiseMode::Svgf {
                temporal_alpha: 0.14,
                passes: 4,
                phi_color: 1.45,
                phi_normal: 64.0,
                phi_depth: 1.15,
            },
        };

        let rt_scene = RayTraceScene {
            spp: self.spp,
            max_bounces: self.max_bounces,
            render_scale: self.render_scale,
            composite: RtCompositeMode::Backdrop,
            denoise,
            meshes: rt_meshes,
            materials,
            instances,
            env,
        };

        // === HYBRID 3D PARTICLES + 2D TAFFY FLEX HUD + HARFBUZZ CJK/LATIN TEXT + ROUNDED IMAGE ===
        let particles: Vec<Particle3D> = self
            .motes
            .par_iter()
            .map(|m| {
                let a = m.angle + t * m.speed;
                let pos = Vec3::new(
                    a.cos() * m.radius,
                    m.y + (t * 0.7 + m.hue * TAU).sin() * 0.2,
                    m.z_off + a.sin() * 1.2,
                );
                let col = primary
                    .lerp(secondary, m.hue)
                    .emission(1.25 + beat * 0.6)
                    .with_alpha(0.095);
                Particle3D::new(pos, m.size, col)
            })
            .collect();

        let mut cmd = DrawStream::with_byte_capacity(512 * 1024);
        cmd.point_cloud_3d(&particles, BlendMode::Additive);

        // Solve responsive HUD layout via `taffy` Flex/Grid (scales cleanly from 1080p to 4K!)
        let ui_scale = (h / 1080.0).clamp(0.6, 2.5);
        let pad = 28.0 * ui_scale;
        let layout_tree = LayoutNode::column(
            "root",
            12.0 * ui_scale,
            pad,
            vec![
                LayoutNode::row(
                    "top_bar",
                    16.0 * ui_scale,
                    0.0,
                    vec![
                        LayoutNode::leaf(
                            "title_card",
                            Style {
                                size: Size {
                                    width: length(640.0 * ui_scale),
                                    height: length(82.0 * ui_scale),
                                },
                                ..Default::default()
                            },
                        ),
                        LayoutNode::leaf(
                            "spacer",
                            Style {
                                flex_grow: 1.0,
                                ..Default::default()
                            },
                        ),
                        LayoutNode::leaf(
                            "emblem",
                            Style {
                                size: Size {
                                    width: length(64.0 * ui_scale),
                                    height: length(64.0 * ui_scale),
                                },
                                ..Default::default()
                            },
                        ),
                    ],
                )
                .with_style(|s| {
                    s.size.width = percent(1.0);
                    s.align_items = AlignItems::CENTER;
                }),
                LayoutNode::leaf(
                    "mid_spacer",
                    Style {
                        flex_grow: 1.0,
                        ..Default::default()
                    },
                ),
                LayoutNode::leaf(
                    "lyric_bar",
                    Style {
                        size: Size {
                            width: percent(1.0),
                            height: length(74.0 * ui_scale),
                        },
                        ..Default::default()
                    },
                ),
            ],
        )
        .with_style(|s| {
            s.size = Size {
                width: length(w),
                height: length(h),
            };
        });

        let rects = solve_layout(&layout_tree, w, h).expect("taffy layout valid");
        let title_r = rects["title_card"];
        let emblem_r = rects["emblem"];
        let lyric_r = rects["lyric_bar"];

        // Frosted-dark HUD glass backing panel behind top-left title
        cmd.rounded_rect(RoundedRect2D {
            x: title_r.x,
            y: title_r.y,
            width: title_r.width,
            height: title_r.height,
            radii: [14.0 * ui_scale; 4],
            fill: HdrColor::new(0.012, 0.018, 0.032, 0.72).to_array(),
            stroke: primary.emission(0.75).with_alpha(0.65).to_array(),
            stroke_width: 1.5 * ui_scale,
            feather_px: 1.0,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });

        // Subtle audio oscilloscope ribbon under the lyric bar
        let osc_n = 96usize;
        let mut osc_pts = Vec::with_capacity(osc_n);
        for i in 0..osc_n {
            let u = i as f32 / (osc_n - 1) as f32;
            let wf = ctx.audio.waveform[(i * 5).min(511)];
            let env_w = (u * PI).sin().max(0.0).powf(0.6);
            osc_pts.push(Vec2::new(
                w * (0.20 + u * 0.60),
                lyric_r.y + lyric_r.height - 6.0 * ui_scale + wf * 22.0 * ui_scale * env_w,
            ));
        }
        cmd.polyline(
            &osc_pts,
            2.0 * ui_scale,
            1.2 * ui_scale,
            primary.emission(1.3).with_alpha(0.75),
            secondary.emission(1.3).with_alpha(0.75),
            BlendMode::Additive,
            false,
        );

        // Shape crisp CJK + Latin + Monospace HDR text into GPU Glyph Atlas
        let mut glyph_bitmaps = Vec::new();
        let mut text_glyphs = Vec::new();

        let title_style = TextStyle {
            font_size: 25.0 * ui_scale,
            line_height: 32.0 * ui_scale,
            family: FontFamily::SansSerif,
            weight: 700,
            align: TextAlign::Left,
            color: HdrColor::new(1.15, 1.25, 1.35, 1.0),
            shadow: Some((1.5 * ui_scale, 2.0 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.8))),
            glow: Some((primary.emission(0.55), 1.5 * ui_scale)),
            blend: BlendMode::Alpha,
        };
        self.text_engine.layout_text(
            "VMOTION v2 · 原生光追与光学玻璃引擎",
            title_r.x + 18.0 * ui_scale,
            title_r.y + 12.0 * ui_scale,
            title_r.width - 36.0 * ui_scale,
            40.0 * ui_scale,
            &title_style,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        let sub_style = TextStyle {
            font_size: 14.5 * ui_scale,
            line_height: 20.0 * ui_scale,
            family: FontFamily::Monospace,
            weight: 500,
            align: TextAlign::Left,
            color: primary.emission(1.05).with_alpha(0.92),
            shadow: Some((1.0 * ui_scale, 1.5 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.75))),
            glow: None,
            blend: BlendMode::Alpha,
        };
        let telemetry = format!(
            "FRAME {:04}  |  DXR 1.1 PATH TRACER  |  glTF + HDRI + DoF + GOD RAYS",
            ctx.clock.frame
        );
        self.text_engine.layout_text(
            &telemetry,
            title_r.x + 18.0 * ui_scale,
            title_r.y + 49.0 * ui_scale,
            title_r.width - 36.0 * ui_scale,
            28.0 * ui_scale,
            &sub_style,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        // Synchronized bottom kinetic lyric caption (CJK + English)
        let lyric_text = match ctx.lyric.as_ref() {
            Some(l) => format!("{}  ·  路径追踪 · 光学色散 · 体积光", l.text),
            None => "路径追踪 · 光学色散 · 体积丁达尔光 · 景深散景".to_owned(),
        };
        let lyric_style = TextStyle {
            font_size: 28.0 * ui_scale,
            line_height: 36.0 * ui_scale,
            family: FontFamily::SansSerif,
            weight: 600,
            align: TextAlign::Center,
            color: HdrColor::new(1.3, 1.35, 1.45, 0.96),
            shadow: Some((2.0 * ui_scale, 2.5 * ui_scale, HdrColor::new(0.0, 0.0, 0.0, 0.85))),
            glow: Some((primary.emission(0.85 + beat * 0.35), 2.0 * ui_scale)),
            blend: BlendMode::Alpha,
        };
        self.text_engine.layout_text(
            &lyric_text,
            lyric_r.x,
            lyric_r.y + 8.0 * ui_scale,
            lyric_r.width,
            46.0 * ui_scale,
            &lyric_style,
            &mut glyph_bitmaps,
            &mut text_glyphs,
        );

        // Top-right rounded textured emblem image (`ImageQuad2D` via hardware sRGB->linear sampling!)
        let image_quads = vec![
            ImageQuad2D::new(
                self.badge_image.id,
                emblem_r.x,
                emblem_r.y,
                emblem_r.width,
                emblem_r.height,
            )
            .with_radius(14.0 * ui_scale)
            .with_tint(HdrColor::new(1.1, 1.1, 1.15, 0.94)),
        ];

        FramePlan {
            camera,
            clear_color: HdrColor::BLACK,
            sub_scenes: Vec::new(),
            main_commands: cmd,
            images: vec![self.badge_image.clone()],
            image_quads,
            glyph_bitmaps,
            text_glyphs,
            ray_trace: Some(rt_scene),
            custom_shaders: Vec::new(),
            bloom: BloomSettings {
                enabled: true,
                threshold: 1.45,
                soft_knee: 0.45,
                intensity: 0.34 + beat * 0.07,
                mip_levels: 4,
            },
            water: WaterReflectionSettings {
                enabled: false,
                ..Default::default()
            },
            grade: GradeSettings {
                exposure: 1.0,
                tonemap: 2, // ACES Filmic
                scanlines: 0.0,
                chromatic_aberration_px: 0.3,
                vignette: 0.24,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// Synthesize a crisp 64×64 cyber-prism emblem image for verifying `ImageAsset` + `ImageQuad2D`.
fn build_emblem_image(id: u64, size: u32) -> ImageAsset {
    let mut rgba8 = Vec::with_capacity((size * size * 4) as usize);
    let inv = 1.0 / (size.max(1) as f32);
    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) * inv * 2.0 - 1.0;
            let v = (y as f32 + 0.5) * inv * 2.0 - 1.0;
            let d_diamond = u.abs() + v.abs();
            let ring = (d_diamond - 0.58).abs();
            let bg_r = (14.0 + (1.0 - v) * 18.0) as u8;
            let bg_g = (22.0 + (1.0 + u) * 24.0) as u8;
            let bg_b = (42.0 + (1.0 - u) * 32.0) as u8;

            if ring < 0.09 {
                rgba8.extend_from_slice(&[64, 235, 255, 255]);
            } else if d_diamond < 0.34 {
                rgba8.extend_from_slice(&[255, 70, 128, 255]);
            } else {
                rgba8.extend_from_slice(&[bg_r, bg_g, bg_b, 235]);
            }
        }
    }
    ImageAsset {
        id,
        version: 1,
        width: size,
        height: size,
        rgba8,
    }
}
