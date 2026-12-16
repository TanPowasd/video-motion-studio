//! Swiss-Tech / Endfield-Inspired 6-Shot Industrial PV Showcase (`--scene antibody`):
//!
//! Directly validates all 5 newly added PV-grade bottom-layer engine pillars:
//! 1. High-speed GPU Instanced 3D Solid Mesh Rasterization (`ClayMatte` / `PBR` / `UnlitEmissive`
//!    + procedural `displaced_crater_terrain`, `beveled_monolith`, `containment_canister`)
//! 2. Matte-Breakout 3D Foreground Pass (`layer > 0` canisters protruding over black cinema letterbox bars)
//! 3. 3D -> 2D Anchor Projection (`Camera3D::project_to_screen` locking HUD nodes & brackets to 3D cubes)
//! 4. Swiss-Tech Typography & Masks (`layout_redaction_text` solid-bar wipe reveals + `layout_outlined_text`
//!    hollow display text + `BlendMode::Difference` inversion + `BackdropGlassRect2D` frosted refraction)
//! 5. Iconic PV Stylized GPU Post-Process Suite (`Adaptive Quadtree Mosaic`, `Halftone Dot-Matrix`,
//!    12-tap `Radial Motion Blur`, `Analog Halation`, and deterministic `Film Grain`) + `SpringCameraRig`

use glam::{Mat4, Vec2, Vec3};
use std::f32::consts::TAU;
use vmotion_assets::{FontFamily, TextAlign, TextEngine, TextStyle};
use vmotion_core::{
    BackdropGlassRect2D, BlendMode, BloomSettings, Camera3D, DeterministicRng, DrawStream, Easing,
    EvalContext, FramePlan, GradeSettings, HdrColor, MeshBatch3D, MeshInstance3D, MeshMaterial3D,
    PvStylizeSettings, RasterScene3D, RoundedRect2D, RtMesh, SceneLight3D, SceneProducer,
    ShotTimeline, SpringCameraRig, WaterReflectionSettings, WireEdge3D,
};

struct VoxelShard {
    dir: Vec3,
    rot_axis: Vec3,
    rot_speed: f32,
    scale: Vec3,
    base_dist: f32,
    speed: f32,
    is_crimson: bool,
}

struct ClayBlock {
    pos: Vec3,
    scale: Vec3,
    has_wireframe: bool,
    tag: &'static str,
}

/// 6-shot Swiss-Tech monochrome + surgical crimson industrial PV exercising every new PV primitive.
pub(crate) struct AntibodyIndustrialPvScene {
    shots: ShotTimeline,
    rig: SpringCameraRig,
    text_engine: TextEngine,
    meshes: Vec<RtMesh>,
    clay_blocks: Vec<ClayBlock>,
    shards: Vec<VoxelShard>,
    width: u32,
    height: u32,
}

impl AntibodyIndustrialPvScene {
    pub(crate) fn new() -> Self {
        let shots = ShotTimeline::from_durations(&[
            ("shot-01-quadtree-title", 0.90, 0),
            ("shot-02-clay-tracked-hud", 1.05, 1),
            ("shot-03-crater-lockon", 1.30, 2),
            ("shot-04-radial-burst", 1.00, 3),
            ("shot-05-bcm-breakout", 1.00, 4),
            ("shot-06-halftone-endcard", 0.75, 5),
        ]);
        Self {
            shots,
            rig: SpringCameraRig {
                frequency: 26.0,
                damping: 9.0,
                roll_amplitude: 0.045,
                shake_amplitude: 0.08,
                seed: 0xAB71_B0D7,
            },
            text_engine: TextEngine::new(),
            meshes: Vec::new(),
            clay_blocks: Vec::new(),
            shards: Vec::new(),
            width: 1920,
            height: 1080,
        }
    }
}

/// Append the 12 wireframe edges of a 3D bounding box centered at `center` with `half` extents.
fn push_wire_box(
    out: &mut Vec<WireEdge3D>,
    xform: Mat4,
    half: Vec3,
    width_px: f32,
    color: HdrColor,
) {
    let corners = [
        Vec3::new(-half.x, -half.y, -half.z),
        Vec3::new(half.x, -half.y, -half.z),
        Vec3::new(half.x, half.y, -half.z),
        Vec3::new(-half.x, half.y, -half.z),
        Vec3::new(-half.x, -half.y, half.z),
        Vec3::new(half.x, -half.y, half.z),
        Vec3::new(half.x, half.y, half.z),
        Vec3::new(-half.x, half.y, half.z),
    ];
    let world: [Vec3; 8] = std::array::from_fn(|i| xform.transform_point3(corners[i]));
    let pairs = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in pairs {
        out.push(WireEdge3D::new(world[a], world[b], width_px, 0.7, color));
    }
}

impl SceneProducer for AntibodyIndustrialPvScene {
    fn prepare(&mut self, _duration_frames: u64, width: u32, height: u32) {
        self.width = width;
        self.height = height;

        // Pre-build all deterministic procedural 3D meshes ONCE (cached on GPU by id/version!)
        self.meshes = vec![
            // 1: Displaced geological impact crater terrain (`72×72` sharp jagged ridges)
            RtMesh::displaced_crater_terrain(9001, 7.2, 7.2, 72, 1.35, 1.45, 0.95, 2026),
            // 2: Hard-surface beveled architectural monolith / voxel unit cube
            RtMesh::beveled_monolith(9002, Vec3::splat(0.5), 0.06),
            // 3: Tall crimson crystal / spire prism
            RtMesh::beveled_monolith(9003, Vec3::new(0.11, 0.95, 0.11), 0.025),
            // 4: Detailed B.C.M industrial bio-containment canister (matte breakout hero!)
            RtMesh::containment_canister(9004, 0.46, 2.35, 36),
            // 5: Safety-orange / crimson top end-cap collar ring for canister
            RtMesh::containment_canister(9005, 0.48, 0.46, 36),
        ];

        // Brutalist clay cluster layout for Shot 2 (32 sculptural matte monoliths)
        let mut rng = DeterministicRng::from_seed(0xC1A7_2026);
        let tags = ["27", "58", "61", "703", "B-09", "X-14"];
        self.clay_blocks.clear();
        for i in 0..32usize {
            let a = (i as f32 / 32.0) * TAU * 2.0 + rng.next_f32() * 0.4;
            let rad = 0.65 + (i as f32 / 32.0) * 2.45;
            let x = a.cos() * rad * 1.25;
            let y = (rng.next_f32() - 0.5) * 1.8;
            let z = a.sin() * rad * 0.95 - 0.4;
            let sx = 0.28 + rng.next_f32() * 0.58;
            let sy = 0.35 + rng.next_f32() * 1.15;
            let sz = 0.28 + rng.next_f32() * 0.55;
            self.clay_blocks.push(ClayBlock {
                pos: Vec3::new(x, y, z),
                scale: Vec3::new(sx, sy, sz),
                has_wireframe: i % 4 == 0,
                tag: tags[i % tags.len()],
            });
        }

        // 140 radial exploding voxel shards for Shot 4
        let mut rng2 = DeterministicRng::from_seed(0xB057_9999);
        self.shards.clear();
        for i in 0..140usize {
            let theta = rng2.next_f32() * TAU;
            let z_dir = rng2.next_f32() * 2.0 - 1.0;
            let r_xy = (1.0 - z_dir * z_dir).max(0.0).sqrt();
            let dir = Vec3::new(theta.cos() * r_xy, theta.sin() * r_xy * 0.72, z_dir * 0.65)
                .normalize_or_zero();
            let axis = Vec3::new(
                rng2.next_f32() - 0.5,
                rng2.next_f32() - 0.5,
                rng2.next_f32() - 0.5,
            )
            .normalize_or_zero();
            let elongate = 0.35 + rng2.next_f32() * 1.35;
            let thick = 0.08 + rng2.next_f32() * 0.20;
            self.shards.push(VoxelShard {
                dir,
                rot_axis: if axis.length_squared() < 0.1 {
                    Vec3::Y
                } else {
                    axis
                },
                rot_speed: 1.5 + rng2.next_f32() * 4.5,
                scale: Vec3::new(thick, thick, elongate),
                base_dist: 0.45 + rng2.next_f32() * 1.4,
                speed: 1.8 + rng2.next_f32() * 3.6,
                is_crimson: i % 9 == 0,
            });
        }
    }

    fn evaluate(&self, ctx: &EvalContext<'_>) -> FramePlan {
        let w = ctx.clock.width as f32;
        let h = ctx.clock.height as f32;
        let ui = (h / 1080.0).clamp(0.5, 2.2);
        let t_sec = ctx.clock.seconds();
        let t = t_sec as f32;
        let beat = ctx.audio.summary[3];

        // Strict Swiss-Tech 3-Value + 1-Accent Palette (linear light values)
        let white_void = HdrColor::new(0.84, 0.84, 0.82, 1.0);
        let black_void = HdrColor::new(0.004, 0.004, 0.006, 1.0);
        let charcoal_void = HdrColor::new(0.016, 0.017, 0.020, 1.0);
        let ink_black = HdrColor::new(0.02, 0.02, 0.025, 1.0);
        let pure_white = HdrColor::new(0.96, 0.96, 0.95, 1.0);
        let grid_gray = HdrColor::new(0.45, 0.46, 0.48, 0.42);
        let crimson = HdrColor::new(0.76, 0.008, 0.018, 1.0);
        let crimson_glow = HdrColor::new(1.25, 0.014, 0.032, 1.0);
        let safety_orange = HdrColor::new(0.95, 0.24, 0.02, 1.0);

        let active = self.shots.resolve(t_sec).unwrap();
        let lp = active.progress;
        let lt = active.local_sec as f32;
        let impact = self.rig.impulse_value(lt).abs();
        let (shake_off, shake_roll) = self.rig.sample_shake(t, beat * 0.45 + impact * 0.85);

        let mut cmd = DrawStream::with_byte_capacity(64 * 1024);
        let mut glyph_bitmaps = Vec::new();
        let mut text_glyphs = Vec::new();
        let mut glass_panels = Vec::new();
        let mut pv_stylize = PvStylizeSettings {
            film_grain: 0.018,
            halation_strength: 0.24,
            ..Default::default()
        };

        let clear_color;
        let camera;
        let mut raster_3d: Option<RasterScene3D> = None;

        // Shared Swiss-Tech material table:
        // 0: Clinical White Matte Clay (Shot 1 & 2)
        // 1: Dark Graphite Matte Clay (contrast monoliths)
        // 2: Jagged Crater Silver-White Clay (Shot 3)
        // 3: Glowing Surgical Crimson Crystal Spire (UnlitEmissive)
        // 4: Brushed Titanium Hard-Surface Metal (B.C.M Canister body)
        // 5: Safety-Orange Anodized Cap (B.C.M Canister collar)
        let materials = vec![
            MeshMaterial3D::clay(HdrColor::new(0.68, 0.69, 0.71, 1.0), 0.56),
            MeshMaterial3D::clay(HdrColor::new(0.11, 0.115, 0.13, 1.0), 0.45)
                .with_wireframe(0.55, HdrColor::new(0.85, 0.85, 0.86, 1.0)),
            MeshMaterial3D::clay(HdrColor::new(0.44, 0.45, 0.48, 1.0), 0.66),
            MeshMaterial3D::emissive(crimson, 1.35),
            MeshMaterial3D::metal(HdrColor::new(0.52, 0.54, 0.58, 1.0), 0.24, 0.86),
            MeshMaterial3D::metal(safety_orange, 0.28, 0.35),
        ];

        match active.shot.act_index {
            // =========================================================================
            // SHOT 1: Clinical White Title Card + Adaptive Quadtree Mosaic Silhouette
            // =========================================================================
            0 => {
                clear_color = white_void;
                let push = Easing::EaseOutExpo.sample(lp);
                camera = Camera3D {
                    eye: Vec3::new(0.0, 0.25, 5.2 - push * 0.8) + shake_off * 0.3,
                    target: Vec3::ZERO,
                    fov_y_deg: 42.0,
                    ..Default::default()
                };

                // Rotating dark architectural silhouette cluster behind the Swiss grid
                let mut mono_insts = Vec::with_capacity(14);
                let mut spire_insts = Vec::with_capacity(4);
                for i in 0..14usize {
                    let ang = (i as f32 / 14.0) * TAU + lt * 0.65;
                    let r = 0.55 + (i % 3) as f32 * 0.48;
                    let m = Mat4::from_translation(Vec3::new(
                        ang.cos() * r,
                        ((i as f32 * 0.9) - 2.2) * 0.32,
                        ang.sin() * r - 0.5,
                    )) * Mat4::from_rotation_y(ang * 1.2)
                        * Mat4::from_scale(Vec3::new(0.32, 0.85 + (i % 4) as f32 * 0.35, 0.32));
                    mono_insts.push(MeshInstance3D::new(m, 1));
                }
                for i in 0..3usize {
                    let x = (i as f32 - 1.0) * 0.55;
                    let m = Mat4::from_translation(Vec3::new(x, 0.1, 0.2))
                        * Mat4::from_rotation_z((i as f32 - 1.0) * 0.22)
                        * Mat4::from_scale(Vec3::new(0.7, 1.2 + (i % 2) as f32 * 0.5, 0.7));
                    spire_insts.push(MeshInstance3D::new(m, 3));
                }
                raster_3d = Some(RasterScene3D {
                    meshes: self.meshes.clone(),
                    materials: materials.clone(),
                    batches: vec![
                        MeshBatch3D {
                            mesh_id: 9002,
                            mesh_version: 1,
                            instances: mono_insts,
                        },
                        MeshBatch3D {
                            mesh_id: 9003,
                            mesh_version: 1,
                            instances: spire_insts,
                        },
                    ],
                    ambient_sky: [0.65, 0.66, 0.68],
                    ambient_ground: [0.25, 0.26, 0.28],
                    ..Default::default()
                });

                // Signature GPU Multi-Level Adaptive Quadtree Mosaic (bold start -> snaps sharp!)
                pv_stylize.quadtree_strength = (1.0 - Easing::EaseInExpo.sample(lp)) * 0.92;
                pv_stylize.quadtree_max_block_px = 52.0 * ui;
                pv_stylize.quadtree_edge_threshold = 0.065;
                pv_stylize.quadtree_grid_opacity = 0.42;

                // Precision 6x4 cartographic hairline grid + corner '+' marks
                cmd.grid_lines(
                    72.0 * ui,
                    64.0 * ui,
                    w - 144.0 * ui,
                    h - 128.0 * ui,
                    6,
                    4,
                    1.0 * ui,
                    grid_gray,
                    BlendMode::Alpha,
                );
                for gx in 0..=3 {
                    for gy in 0..=2 {
                        let cx = (180.0 + gx as f32 * 520.0) * ui;
                        let cy = (180.0 + gy as f32 * 360.0) * ui;
                        cmd.crosshair(Vec2::new(cx, cy), 9.0 * ui, 1.4 * ui, crimson, BlendMode::Alpha);
                    }
                }

                // Stark Swiss Title Card with Redaction Bar Reveal!
                let title_style = TextStyle {
                    font_size: 74.0 * ui,
                    line_height: 82.0 * ui,
                    family: FontFamily::SansSerif,
                    weight: 800,
                    align: TextAlign::Center,
                    color: ink_black,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_redaction_text(
                    "TARGETED // ANTIBODY",
                    w * 0.14,
                    h * 0.40,
                    w * 0.72,
                    92.0 * ui,
                    &title_style,
                    (lp * 1.45).min(1.0),
                    crimson,
                    &mut cmd,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let micro_style = TextStyle {
                    font_size: 16.0 * ui,
                    line_height: 22.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 600,
                    align: TextAlign::Left,
                    color: ink_black.with_alpha(0.8),
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "SUPPORT WORK // ALDORINE PROTOCOL\nADAPTIVE QUADTREE MOSAIC // FILE 01",
                    96.0 * ui,
                    82.0 * ui,
                    640.0 * ui,
                    56.0 * ui,
                    &micro_style,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );
            }

            // =========================================================================
            // SHOT 2: Brutalist White Clay Cluster + Crimson Spires + 3D-Tracked HUD
            // =========================================================================
            1 => {
                clear_color = white_void;
                let orbit = -0.35 + lp * 0.78;
                let dist = 5.4 - Easing::EaseOutExpo.sample(lp) * 0.9;
                camera = Camera3D {
                    eye: Vec3::new(orbit.sin() * dist, 1.15 - lp * 0.35, orbit.cos() * dist)
                        + shake_off * 0.5,
                    target: Vec3::new(0.15, 0.0, -0.2),
                    fov_y_deg: 44.0,
                    ..Default::default()
                }
                .with_roll(-0.04 + lp * 0.07 + shake_roll * 0.5);

                let mut clay_insts = Vec::with_capacity(self.clay_blocks.len());
                let mut wire_edges = Vec::with_capacity(128);
                let mut anchor_targets: Vec<(Vec3, &'static str)> = Vec::with_capacity(6);

                for (i, blk) in self.clay_blocks.iter().enumerate() {
                    let drift = Vec3::new(0.0, (t * 1.1 + i as f32 * 0.7).sin() * 0.08, 0.0);
                    let pos = blk.pos + drift;
                    let m = Mat4::from_translation(pos) * Mat4::from_scale(blk.scale);
                    clay_insts.push(MeshInstance3D::new(m, 0));
                    if blk.has_wireframe {
                        push_wire_box(
                            &mut wire_edges,
                            Mat4::from_translation(pos),
                            blk.scale * 0.58,
                            1.5 * ui,
                            ink_black.with_alpha(0.82),
                        );
                        if anchor_targets.len() < 5 {
                            anchor_targets.push((pos + Vec3::new(blk.scale.x * 0.55, blk.scale.y * 0.5, 0.0), blk.tag));
                        }
                    }
                }

                // Piercing glowing crimson crystalline tendrils/spires cutting through the clay cluster
                let mut spire_insts = Vec::with_capacity(7);
                for i in 0..7usize {
                    let a = i as f32 * 0.95 + 0.3;
                    let m = Mat4::from_translation(Vec3::new(
                        a.cos() * 0.85,
                        (i as f32 - 3.0) * 0.18,
                        a.sin() * 0.75,
                    )) * Mat4::from_rotation_z(-0.42 + (i as f32 * 0.14))
                        * Mat4::from_rotation_x(0.28 * (i as f32 - 3.0))
                        * Mat4::from_scale(Vec3::new(0.65, 1.35 + (i % 3) as f32 * 0.4, 0.65));
                    spire_insts.push(MeshInstance3D::new(m, 3));
                }
                cmd.wireframe_3d(&wire_edges, BlendMode::Alpha);

                raster_3d = Some(RasterScene3D {
                    meshes: self.meshes.clone(),
                    materials: materials.clone(),
                    batches: vec![
                        MeshBatch3D {
                            mesh_id: 9002,
                            mesh_version: 1,
                            instances: clay_insts,
                        },
                        MeshBatch3D {
                            mesh_id: 9003,
                            mesh_version: 1,
                            instances: spire_insts,
                        },
                    ],
                    lights: vec![
                        SceneLight3D::directional(Vec3::new(0.85, 0.55, 0.35), pure_white, 1.45),
                        SceneLight3D::point(Vec3::new(0.0, 0.2, 0.4), crimson, 2.2),
                    ],
                    ambient_sky: [0.46, 0.47, 0.49],
                    ambient_ground: [0.16, 0.17, 0.19],
                    ..Default::default()
                });

                // Translucent Frosted Crimson Backdrop Glass Bar sampling live clay cubes!
                glass_panels.push(BackdropGlassRect2D {
                    cx: 350.0 * ui,
                    cy: 195.0 * ui,
                    width: 560.0 * ui,
                    height: 92.0 * ui,
                    corner_radius: 2.0 * ui,
                    rotation_rad: 0.0,
                    blur_radius_px: 10.0 * ui,
                    refraction_px: 9.0 * ui,
                    tint: HdrColor::new(0.62, 0.008, 0.018, 0.72),
                    border_color: crimson,
                    border_width: 1.8 * ui,
                });

                // 3D -> 2D Projected Tracked Anchor Nodes (`27`, `58`, `61`, `703`) pinned to moving 3D cubes!
                let node_style = TextStyle {
                    font_size: 16.0 * ui,
                    line_height: 20.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 700,
                    align: TextAlign::Left,
                    color: ink_black,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                for (world_pt, tag) in &anchor_targets {
                    if let Some(proj) = camera.project_to_screen(*world_pt, w, h)
                        && proj.visible
                    {
                        let p = proj.screen_pos;
                        cmd.bracket_box(
                            p.x - 16.0 * ui,
                            p.y - 16.0 * ui,
                            32.0 * ui,
                            32.0 * ui,
                            8.0 * ui,
                            1.6 * ui,
                            crimson,
                            BlendMode::Alpha,
                        );
                        cmd.crosshair(p, 5.0 * ui, 1.3 * ui, ink_black, BlendMode::Alpha);
                        let label_pt = p + Vec2::new(42.0 * ui, -24.0 * ui);
                        cmd.dashed_line(
                            p + Vec2::new(16.0 * ui, -8.0 * ui),
                            label_pt,
                            6.0 * ui,
                            4.0 * ui,
                            1.2 * ui,
                            ink_black.with_alpha(0.75),
                            BlendMode::Alpha,
                        );
                        cmd.rounded_rect(RoundedRect2D {
                            x: label_pt.x,
                            y: label_pt.y - 11.0 * ui,
                            width: 58.0 * ui,
                            height: 24.0 * ui,
                            radii: [0.0; 4],
                            fill: pure_white.with_alpha(0.88).to_array(),
                            stroke: crimson.to_array(),
                            stroke_width: 1.4 * ui,
                            feather_px: 0.6,
                            blend: BlendMode::Alpha as u32,
                            _pad: 0,
                        });
                        self.text_engine.layout_text(
                            tag,
                            label_pt.x + 8.0 * ui,
                            label_pt.y - 9.0 * ui,
                            50.0 * ui,
                            22.0 * ui,
                            &node_style,
                            &mut glyph_bitmaps,
                            &mut text_glyphs,
                        );
                    }
                }

                // Right vertical technical tick ruler (`83`..`89`)
                let rx = w - 68.0 * ui;
                cmd.polyline(
                    &[Vec2::new(rx, 140.0 * ui), Vec2::new(rx, h - 140.0 * ui)],
                    1.2 * ui,
                    0.5,
                    ink_black.with_alpha(0.55),
                    ink_black.with_alpha(0.55),
                    BlendMode::Alpha,
                    false,
                );
                for k in 0..15 {
                    let ty = (150.0 + k as f32 * 54.0) * ui;
                    let tw = if k % 3 == 0 { 20.0 * ui } else { 9.0 * ui };
                    cmd.polyline(
                        &[Vec2::new(rx - tw, ty), Vec2::new(rx, ty)],
                        1.3 * ui,
                        0.5,
                        if k % 3 == 0 { crimson } else { ink_black.with_alpha(0.5) },
                        if k % 3 == 0 { crimson } else { ink_black.with_alpha(0.5) },
                        BlendMode::Alpha,
                        false,
                    );
                }

                // Header inside frosted crimson glass bar + Hollow Outlined Tabular Numerals `05:41`
                let hdr_style = TextStyle {
                    font_size: 40.0 * ui,
                    line_height: 48.0 * ui,
                    family: FontFamily::SansSerif,
                    weight: 800,
                    align: TextAlign::Left,
                    color: pure_white,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_redaction_text(
                    "T.H-374 SPREADING",
                    92.0 * ui,
                    168.0 * ui,
                    510.0 * ui,
                    54.0 * ui,
                    &hdr_style,
                    (lp * 2.55).min(1.0),
                    ink_black,
                    &mut cmd,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let num_style = TextStyle {
                    font_size: 92.0 * ui,
                    line_height: 100.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 800,
                    align: TextAlign::Right,
                    color: crimson,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                let sec_tick = 41 + (lp * 18.0) as u32;
                let timer_str = format!("05:{sec_tick:02}");
                self.text_engine.layout_outlined_text(
                    &timer_str,
                    w - 490.0 * ui,
                    h - 190.0 * ui,
                    390.0 * ui,
                    110.0 * ui,
                    &num_style,
                    2.6 * ui,
                    crimson,
                    Some(white_void),
                    [0.0; 4],
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );
            }

            // =========================================================================
            // SHOT 3 (ICONIC HERO!): Abyssal Black Displaced Crater + Glass Diamond +
            // `WARN. / UNDER ATK.` & `AREA BFR_012 LOST` Redaction Wipe!
            // =========================================================================
            2 => {
                clear_color = black_void;
                let sweep = Easing::EaseOutExpo.sample(lp);
                let cam_ang = -0.32 + lp * 0.44;
                camera = Camera3D {
                    eye: Vec3::new(
                        cam_ang.sin() * (7.8 - sweep * 0.9),
                        5.45 - sweep * 0.60,
                        cam_ang.cos() * (7.8 - sweep * 0.9),
                    ) + shake_off * 0.8,
                    target: Vec3::new(0.0, -0.25, 0.0),
                    fov_y_deg: 41.0,
                    ..Default::default()
                }
                .with_roll(-0.14 + lp * 0.08 + shake_roll);

                // Central glowing crimson spire cluster inside the jagged crater bowl
                let mut spires = Vec::with_capacity(9);
                let spire_layout = [
                    (0.0, 0.0, 1.35, 1.0),
                    (0.28, 0.15, 0.95, 0.72),
                    (-0.26, 0.18, 0.85, 0.68),
                    (0.14, -0.26, 0.78, 0.65),
                    (-0.18, -0.22, 1.08, 0.80),
                    (0.45, -0.12, 0.55, 0.55),
                    (-0.42, 0.02, 0.62, 0.58),
                ];
                for &(sx, sz, sy, thick) in &spire_layout {
                    let pulse = 1.0 + beat * 0.16;
                    let m = Mat4::from_translation(Vec3::new(sx, sy * 0.45 - 0.25, sz))
                        * Mat4::from_scale(Vec3::new(thick, sy * pulse, thick));
                    spires.push(MeshInstance3D::new(m, 3));
                }

                // Floating crimson cubes hovering around the tactical diamond perimeter
                let mut cubes = Vec::with_capacity(3);
                let cube_pts = [
                    Vec3::new(-1.35, 0.72 + (t * 2.0).sin() * 0.08, 0.85),
                    Vec3::new(1.18, 0.65 + (t * 2.2 + 1.5).cos() * 0.08, 0.92),
                    Vec3::new(0.35, 0.95 + (t * 1.8 + 3.0).sin() * 0.08, -1.25),
                ];
                for (i, &cp) in cube_pts.iter().enumerate() {
                    let m = Mat4::from_translation(cp)
                        * Mat4::from_rotation_y(t * 0.9 + i as f32)
                        * Mat4::from_rotation_x(0.45)
                        * Mat4::from_scale(Vec3::splat(0.38));
                    cubes.push(MeshInstance3D::new(m, 3));
                }

                // 3D wireframe tactical diamond & elevation drop-lines locked onto the crater!
                let mut wire_edges = Vec::with_capacity(48);
                let d_rot = Mat4::from_translation(Vec3::new(0.0, 0.55, 0.0))
                    * Mat4::from_rotation_y(0.68 + lp * 0.25);
                push_wire_box(
                    &mut wire_edges,
                    d_rot,
                    Vec3::new(1.65, 0.015, 1.65),
                    2.0 * ui,
                    ink_black,
                );
                // Crisp outer white perimeter lines in 3D space
                push_wire_box(
                    &mut wire_edges,
                    d_rot,
                    Vec3::new(2.15, 0.01, 2.15),
                    1.3 * ui,
                    pure_white.with_alpha(0.65),
                );
                // Vertical drop-tethers from diamond corners down into the crater
                for &(cx, cz) in &[(-1.65, -1.65), (1.65, -1.65), (1.65, 1.65), (-1.65, 1.65)] {
                    let top = d_rot.transform_point3(Vec3::new(cx, 0.0, cz));
                    let bot = Vec3::new(top.x, -0.45, top.z);
                    wire_edges.push(WireEdge3D::new(top, bot, 1.4 * ui, 0.6, crimson_glow));
                }
                cmd.wireframe_3d(&wire_edges, BlendMode::Alpha);

                raster_3d = Some(RasterScene3D {
                    meshes: self.meshes.clone(),
                    materials: materials.clone(),
                    batches: vec![
                        MeshBatch3D {
                            mesh_id: 9001,
                            mesh_version: 1,
                            instances: vec![MeshInstance3D::new(Mat4::IDENTITY, 2)],
                        },
                        MeshBatch3D {
                            mesh_id: 9003,
                            mesh_version: 1,
                            instances: spires,
                        },
                        MeshBatch3D {
                            mesh_id: 9002,
                            mesh_version: 1,
                            instances: cubes,
                        },
                    ],
                    lights: vec![
                        SceneLight3D::directional(Vec3::new(0.88, 0.34, 0.28), pure_white, 1.38),
                        SceneLight3D::directional(
                            Vec3::new(-0.75, 0.22, -0.55),
                            HdrColor::new(0.42, 0.48, 0.58, 1.0),
                            0.38,
                        ),
                        SceneLight3D::point(Vec3::new(0.0, 0.65, 0.0), crimson, 4.2),
                    ],
                    ambient_sky: [0.09, 0.10, 0.12],
                    ambient_ground: [0.012, 0.014, 0.018],
                    fog_color: [0.004, 0.004, 0.006],
                    fog_density: 0.11,
                    fog_start: 6.2,
                    ..Default::default()
                });

                // Rotated Frosted & Refracted Diamond Glass Lens directly over the crater center!
                if let Some(core_proj) =
                    camera.project_to_screen(Vec3::new(0.0, 0.35, 0.0), w, h)
                {
                    let side = (320.0 + impact * 24.0) * ui;
                    glass_panels.push(BackdropGlassRect2D {
                        cx: core_proj.screen_pos.x,
                        cy: core_proj.screen_pos.y,
                        width: side,
                        height: side,
                        corner_radius: 2.0 * ui,
                        rotation_rad: 0.62 + lp * 0.22,
                        blur_radius_px: 4.5 * ui,
                        refraction_px: 14.0 * ui,
                        tint: HdrColor::new(0.85, 0.90, 0.96, 0.10),
                        border_color: pure_white.with_alpha(0.75),
                        border_width: 1.8 * ui,
                    });
                }

                // Project the 4 3D diamond corners to 2D screen space for solid black anchor nodes!
                for &(cx, cz) in &[(-1.65, -1.65), (1.65, -1.65), (1.65, 1.65), (-1.65, 1.65)] {
                    let wp = d_rot.transform_point3(Vec3::new(cx, 0.0, cz));
                    if let Some(p) = camera.project_to_screen(wp, w, h)
                        && p.visible
                    {
                        cmd.rounded_rect(RoundedRect2D {
                            x: p.screen_pos.x - 8.0 * ui,
                            y: p.screen_pos.y - 8.0 * ui,
                            width: 16.0 * ui,
                            height: 16.0 * ui,
                            radii: [0.0; 4],
                            fill: ink_black.to_array(),
                            stroke: pure_white.to_array(),
                            stroke_width: 1.8 * ui,
                            feather_px: 0.5,
                            blend: BlendMode::Alpha as u32,
                            _pad: 0,
                        });
                    }
                }

                // Iconic `WARN. / UNDER ATK.` & `AREA BFR_012 LOST` Redaction Wipe Typography!
                let warn_style = TextStyle {
                    font_size: 46.0 * ui,
                    line_height: 52.0 * ui,
                    family: FontFamily::SansSerif,
                    weight: 800,
                    align: TextAlign::Left,
                    color: crimson_glow,
                    shadow: Some((2.0 * ui, 2.0 * ui, HdrColor::new(0.0, 0.0, 0.0, 0.9))),
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_redaction_text(
                    "WARN. // UNDER ATK.",
                    118.0 * ui,
                    h * 0.44,
                    470.0 * ui,
                    60.0 * ui,
                    &warn_style,
                    ((lp - 0.02) * 1.95).clamp(0.0, 1.0),
                    crimson,
                    &mut cmd,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let area_style = TextStyle {
                    font_size: 52.0 * ui,
                    line_height: 60.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 800,
                    align: TextAlign::Left,
                    color: pure_white,
                    shadow: Some((2.0 * ui, 2.0 * ui, HdrColor::new(0.0, 0.0, 0.0, 0.92))),
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_redaction_text(
                    "AREA BFR_012 LOST",
                    w * 0.53,
                    h * 0.45,
                    620.0 * ui,
                    66.0 * ui,
                    &area_style,
                    ((lp - 0.06) * 1.60).clamp(0.0, 1.0),
                    pure_white,
                    &mut cmd,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                // Minimalist bottom coordinates
                let coord_style = TextStyle {
                    font_size: 14.5 * ui,
                    line_height: 20.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 500,
                    align: TextAlign::Left,
                    color: pure_white.with_alpha(0.75),
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "SECTOR 012 // THERMAL ANOMALY DETECTED // DEPTH LOCK ACTIVE",
                    118.0 * ui,
                    h - 76.0 * ui,
                    720.0 * ui,
                    28.0 * ui,
                    &coord_style,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );
            }

            // =========================================================================
            // SHOT 4: Radial Voxel Burst + 12-Tap GPU Radial Motion Blur (`AREA LOCKED`)
            // =========================================================================
            3 => {
                clear_color = black_void;
                let burst_t = Easing::EaseOutExpo.sample(lp);
                camera = Camera3D {
                    eye: Vec3::new(0.0, 0.0, 6.2 - burst_t * 2.1) + shake_off * 1.2,
                    target: Vec3::ZERO,
                    fov_y_deg: 56.0,
                    ..Default::default()
                }
                .with_roll(shake_roll * 1.4);

                let mut shard_insts = Vec::with_capacity(self.shards.len());
                for sh in &self.shards {
                    let pos = sh.dir * (sh.base_dist + burst_t * sh.speed);
                    let m = Mat4::from_translation(pos)
                        * Mat4::from_axis_angle(sh.rot_axis, lt * sh.rot_speed)
                        * Mat4::from_scale(sh.scale);
                    shard_insts.push(MeshInstance3D::new(m, if sh.is_crimson { 3 } else { 0 }));
                }
                // Central crimson containment core cube
                let core_m = Mat4::from_rotation_y(lt * 2.4)
                    * Mat4::from_rotation_x(lt * 1.6)
                    * Mat4::from_scale(Vec3::splat(0.55 + beat * 0.14));
                shard_insts.push(MeshInstance3D::new(core_m, 3));

                raster_3d = Some(RasterScene3D {
                    meshes: self.meshes.clone(),
                    materials: materials.clone(),
                    batches: vec![MeshBatch3D {
                        mesh_id: 9002,
                        mesh_version: 1,
                        instances: shard_insts,
                    }],
                    lights: vec![
                        SceneLight3D::point(Vec3::ZERO, crimson, 12.0),
                        SceneLight3D::directional(Vec3::new(0.3, 0.8, 0.9), pure_white, 1.8),
                    ],
                    ambient_sky: [0.22, 0.24, 0.28],
                    ambient_ground: [0.06, 0.06, 0.08],
                    ..Default::default()
                });

                // Heavy 12-Tap Optical Radial Motion Blur surging from screen center!
                pv_stylize.radial_blur_strength = 0.68 * (1.0 - lp * 0.35) + beat * 0.18;
                pv_stylize.radial_blur_center = [0.5, 0.5];

                // Flanking crimson '+' targeting crosshairs + central crimson AREA LOCKED badge
                for &(fx, fy) in &[
                    (0.18, 0.24),
                    (0.82, 0.24),
                    (0.18, 0.76),
                    (0.82, 0.76),
                    (0.50, 0.18),
                    (0.50, 0.82),
                ] {
                    cmd.crosshair(
                        Vec2::new(w * fx, h * fy),
                        14.0 * ui,
                        2.0 * ui,
                        crimson_glow,
                        BlendMode::Alpha,
                    );
                }

                cmd.rounded_rect(RoundedRect2D {
                    x: w * 0.5 - 230.0 * ui,
                    y: h * 0.5 - 38.0 * ui,
                    width: 460.0 * ui,
                    height: 76.0 * ui,
                    radii: [0.0; 4],
                    fill: crimson.to_array(),
                    stroke: pure_white.to_array(),
                    stroke_width: 2.0 * ui,
                    feather_px: 0.6,
                    blend: BlendMode::Alpha as u32,
                    _pad: 0,
                });

                let lock_style = TextStyle {
                    font_size: 46.0 * ui,
                    line_height: 54.0 * ui,
                    family: FontFamily::SansSerif,
                    weight: 800,
                    align: TextAlign::Center,
                    color: pure_white,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "AREA LOCKED",
                    w * 0.5 - 220.0 * ui,
                    h * 0.5 - 25.0 * ui,
                    440.0 * ui,
                    58.0 * ui,
                    &lock_style,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let micro_w = TextStyle {
                    font_size: 15.0 * ui,
                    line_height: 20.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 600,
                    align: TextAlign::Center,
                    color: pure_white.with_alpha(0.88),
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "RESETTLEMENT AREA CONFIRMED // 0024   |   ACL-304   |   XCM-574",
                    w * 0.15,
                    h * 0.5 + 54.0 * ui,
                    w * 0.70,
                    28.0 * ui,
                    &micro_w,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );
            }

            // =========================================================================
            // SHOT 5 (HERO MATTE BREAKOUT!): Black Cinema Letterbox + White Inner Strip
            // + Two 3D Hard-Surface B.C.M Canisters Physically Breaking OUT Over Black Bars!
            // =========================================================================
            4 => {
                clear_color = black_void;
                let slide = Easing::EaseOutExpo.sample(lp);
                camera = Camera3D {
                    eye: Vec3::new(0.0, 0.0, 5.2),
                    target: Vec3::ZERO,
                    fov_y_deg: 40.0,
                    ..Default::default()
                };

                // Crisp clinical white inner horizontal matte strip (middle 54% of viewport)
                let strip_y = h * 0.23;
                let strip_h = h * 0.54;
                cmd.rounded_rect(RoundedRect2D {
                    x: 0.0,
                    y: strip_y,
                    width: w,
                    height: strip_h,
                    radii: [0.0; 4],
                    fill: white_void.to_array(),
                    stroke: [0.0; 4],
                    stroke_width: 0.0,
                    feather_px: 0.5,
                    blend: BlendMode::Alpha as u32,
                    _pad: 0,
                });
                // Precision thin crimson hairline along top & bottom edges of white strip
                cmd.polyline(
                    &[Vec2::new(0.0, strip_y), Vec2::new(w, strip_y)],
                    2.0 * ui,
                    0.5,
                    crimson,
                    crimson,
                    BlendMode::Alpha,
                    false,
                );
                cmd.polyline(
                    &[Vec2::new(0.0, strip_y + strip_h), Vec2::new(w, strip_y + strip_h)],
                    2.0 * ui,
                    0.5,
                    crimson,
                    crimson,
                    BlendMode::Alpha,
                    false,
                );

                // Giant Swiss typography inside the white strip (which the 3D canisters overlap!)
                let bcm_style = TextStyle {
                    font_size: 168.0 * ui,
                    line_height: 175.0 * ui,
                    family: FontFamily::SansSerif,
                    weight: 900,
                    align: TextAlign::Left,
                    color: crimson,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "B.C.M",
                    110.0 * ui,
                    strip_y + 72.0 * ui,
                    680.0 * ui,
                    190.0 * ui,
                    &bcm_style,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let out_style = TextStyle {
                    font_size: 46.0 * ui,
                    line_height: 54.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 800,
                    align: TextAlign::Left,
                    color: ink_black,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_outlined_text(
                    "BIO-CONTAINMENT",
                    118.0 * ui,
                    strip_y + 258.0 * ui,
                    640.0 * ui,
                    64.0 * ui,
                    &out_style,
                    2.0 * ui,
                    ink_black,
                    Some(white_void),
                    [0.0; 4],
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                // Technical micro-labels on BOTH the white strip and black letterbox bar!
                let spec_dark = TextStyle {
                    font_size: 16.0 * ui,
                    line_height: 24.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 700,
                    align: TextAlign::Left,
                    color: ink_black,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "UNIT XK-207 // CLASS-IV SEALED\nUNIT XK-502 // PRESSURE NOMINAL",
                    122.0 * ui,
                    strip_y + 345.0 * ui,
                    520.0 * ui,
                    60.0 * ui,
                    &spec_dark,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let bar_white = TextStyle {
                    font_size: 15.0 * ui,
                    line_height: 22.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 600,
                    align: TextAlign::Right,
                    color: pure_white.with_alpha(0.8),
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "ALDORINE HARDWARE ARCHIVE  //  MATTE-BREAKOUT 3D FOREGROUND PASS",
                    w * 0.35,
                    h - 72.0 * ui,
                    w * 0.60,
                    32.0 * ui,
                    &bar_white,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                // MATTE-BREAKOUT 3D PASS (`layer = 1`): Two large metallic + safety-orange-capped
                // `containment_canister` 3D models PHYSICALLY BREAKING OUT over the black cinema bars!
                let c1_base = Mat4::from_translation(Vec3::new(0.65 + (1.0 - slide) * 0.8, 0.08, 0.35))
                    * Mat4::from_rotation_z(-0.24 + lp * 0.06)
                    * Mat4::from_rotation_y(0.45 + lp * 1.1)
                    * Mat4::from_scale(Vec3::splat(1.18));
                let c2_base = Mat4::from_translation(Vec3::new(2.05 + (1.0 - slide) * 1.1, -0.14, -0.25))
                    * Mat4::from_rotation_z(0.18 - lp * 0.05)
                    * Mat4::from_rotation_y(-0.6 - lp * 0.95)
                    * Mat4::from_scale(Vec3::splat(1.08));

                let cap_offset = Mat4::from_translation(Vec3::new(0.0, 0.96, 0.0));
                raster_3d = Some(RasterScene3D {
                    meshes: self.meshes.clone(),
                    materials: materials.clone(),
                    batches: vec![
                        MeshBatch3D {
                            mesh_id: 9004,
                            mesh_version: 1,
                            instances: vec![
                                MeshInstance3D::new(c1_base, 4).as_matte_breakout(),
                                MeshInstance3D::new(c2_base, 4).as_matte_breakout(),
                            ],
                        },
                        MeshBatch3D {
                            mesh_id: 9005,
                            mesh_version: 1,
                            instances: vec![
                                MeshInstance3D::new(c1_base * cap_offset, 5).as_matte_breakout(),
                                MeshInstance3D::new(c2_base * cap_offset, 5).as_matte_breakout(),
                            ],
                        },
                    ],
                    lights: vec![
                        SceneLight3D::directional(Vec3::new(0.7, 0.8, 0.7), pure_white, 2.5),
                        SceneLight3D::directional(Vec3::new(-0.8, 0.2, 0.4), HdrColor::new(0.85, 0.90, 1.0, 1.0), 1.3),
                        SceneLight3D::point(Vec3::new(-0.5, -0.6, 1.8), crimson, 2.2),
                    ],
                    ambient_sky: [0.42, 0.44, 0.48],
                    ambient_ground: [0.16, 0.16, 0.18],
                    ..Default::default()
                });
            }

            // =========================================================================
            // SHOT 6: Graphic Halftone Dot-Matrix Fade -> Matte Charcoal End-Card Lockup
            // =========================================================================
            _ => {
                clear_color = charcoal_void;
                camera = Camera3D {
                    eye: Vec3::new(0.0, 0.0, 5.5),
                    target: Vec3::ZERO,
                    fov_y_deg: 42.0,
                    ..Default::default()
                };

                // Subtle rotating monolith emblem behind end-card processed by GPU Halftone early in the shot
                let m = Mat4::from_rotation_y(lt * 1.2)
                    * Mat4::from_rotation_x(0.45)
                    * Mat4::from_scale(Vec3::new(1.1, 1.1, 1.1));
                let fade = (1.0 - (lp * 1.8).min(1.0)).max(0.0);
                if fade > 0.01 {
                    raster_3d = Some(RasterScene3D {
                        meshes: self.meshes.clone(),
                        materials: materials.clone(),
                        batches: vec![MeshBatch3D {
                            mesh_id: 9002,
                            mesh_version: 1,
                            instances: vec![
                                MeshInstance3D::new(m, 0)
                                    .with_tint(HdrColor::new(fade, fade, fade, 1.0)),
                            ],
                        }],
                        ..Default::default()
                    });
                    pv_stylize.halftone_strength = fade * 0.92;
                    pv_stylize.halftone_cell_px = 8.0 * ui;
                    pv_stylize.halftone_angle_rad = 0.52;
                }

                // Precision minimalist Swiss corporate lockup emblem
                let cx = w * 0.5;
                let cy = h * 0.43;
                cmd.bracket_box(
                    cx - 280.0 * ui,
                    cy - 76.0 * ui,
                    560.0 * ui,
                    152.0 * ui,
                    22.0 * ui,
                    1.6 * ui,
                    crimson,
                    BlendMode::Alpha,
                );
                cmd.crosshair(Vec2::new(cx, cy - 110.0 * ui), 10.0 * ui, 1.6 * ui, pure_white, BlendMode::Alpha);

                let brand_style = TextStyle {
                    font_size: 62.0 * ui,
                    line_height: 70.0 * ui,
                    family: FontFamily::SansSerif,
                    weight: 800,
                    align: TextAlign::Center,
                    color: pure_white,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_redaction_text(
                    "VMOTION // v2",
                    cx - 260.0 * ui,
                    cy - 54.0 * ui,
                    520.0 * ui,
                    74.0 * ui,
                    &brand_style,
                    (lp * 1.8).min(1.0),
                    pure_white,
                    &mut cmd,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let sub_brand = TextStyle {
                    font_size: 20.0 * ui,
                    line_height: 28.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 600,
                    align: TextAlign::Center,
                    color: crimson_glow,
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "NATIVE RUST + C++20 + DX12 PV & AI EDITING ENGINE",
                    cx - 380.0 * ui,
                    cy + 26.0 * ui,
                    760.0 * ui,
                    36.0 * ui,
                    &sub_brand,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );

                let legal = TextStyle {
                    font_size: 13.0 * ui,
                    line_height: 18.0 * ui,
                    family: FontFamily::Monospace,
                    weight: 500,
                    align: TextAlign::Left,
                    color: pure_white.with_alpha(0.45),
                    shadow: None,
                    glow: None,
                    blend: BlendMode::Alpha,
                };
                self.text_engine.layout_text(
                    "DETERMINISTIC ZERO-DRIFT PIPELINE  //  CLAY-PBR 3D + MATTE BREAKOUT + QUADTREE + HALFTONE",
                    76.0 * ui,
                    h - 54.0 * ui,
                    1100.0 * ui,
                    24.0 * ui,
                    &legal,
                    &mut glyph_bitmaps,
                    &mut text_glyphs,
                );
            }
        }

        FramePlan {
            camera,
            clear_color,
            sub_scenes: Vec::new(),
            main_commands: cmd,
            images: Vec::new(),
            image_quads: Vec::new(),
            glass_panels,
            transition: None,
            glyph_bitmaps,
            text_glyphs,
            raster_3d,
            ray_trace: None,
            custom_shaders: Vec::new(),
            pv_stylize,
            bloom: BloomSettings {
                enabled: true,
                threshold: 1.48,
                soft_knee: 0.38,
                intensity: 0.24 + beat * 0.06,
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
                chromatic_aberration_px: 0.22 + impact * 0.45,
                vignette: 0.14,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
