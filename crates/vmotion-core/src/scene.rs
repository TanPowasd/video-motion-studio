//! 3D camera, sub-scene Render-to-Texture plans, and post-processing IR.

use crate::assets::{GlyphBitmap, ImageAsset, ImageQuad2D, TextGlyphInstance};
use crate::color::HdrColor;
use crate::draw::DrawStream;
use crate::geom2d::{FilledMesh2D, MatteGroup2D, Shape2D};
use crate::mesh3d::RasterScene3D;
use crate::rt::RayTraceScene;
use crate::timeline::{ColorGrade3Way, Lut3D, NleClipEffect, TransitionSpec};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};
use vmotion_native_cpp::ToneMapMode;

/// Perspective 3D camera specification.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Camera3D {
    /// Camera eye position in world space.
    pub eye: Vec3,
    /// Point the camera looks at.
    pub target: Vec3,
    /// Up vector (typically `Vec3::Y`).
    pub up: Vec3,
    /// Vertical field of view in degrees.
    pub fov_y_deg: f32,
    /// Near clip plane (> 0).
    pub near: f32,
    /// Far clip plane (> near).
    pub far: f32,
    /// Thin-lens camera aperture radius in world units (`0.0` = razor-sharp pinhole, `> 0.0` = bokeh DoF).
    pub aperture_radius: f32,
    /// World-space distance to the sharp focal plane when `aperture_radius > 0.0`.
    pub focus_distance: f32,
}

impl Default for Camera3D {
    fn default() -> Self {
        Self {
            eye: Vec3::new(0.0, 0.0, 6.0),
            target: Vec3::ZERO,
            up: Vec3::Y,
            fov_y_deg: 45.0,
            near: 0.05,
            far: 200.0,
            aperture_radius: 0.0,
            focus_distance: 6.0,
        }
    }
}

impl Camera3D {
    /// Enable physically-based thin-lens Depth of Field (circular optical bokeh).
    #[inline]
    pub fn with_dof(mut self, aperture_radius: f32, focus_distance: f32) -> Self {
        self.aperture_radius = aperture_radius.max(0.0);
        self.focus_distance = focus_distance.max(0.1);
        self
    }

    /// Auto-focus thin-lens Depth of Field directly onto `self.target`.
    #[inline]
    pub fn with_autofocus_dof(mut self, aperture_radius: f32) -> Self {
        self.aperture_radius = aperture_radius.max(0.0);
        self.focus_distance = (self.target - self.eye).length().max(0.1);
        self
    }

    /// Apply a Dutch-angle camera roll around the forward view axis (works identically across 3D raster,
    /// DXR ray tracing, and `project_to_screen`!).
    #[inline]
    pub fn with_roll(mut self, roll_rad: f32) -> Self {
        if roll_rad.abs() > 1e-6 {
            let f = (self.target - self.eye).normalize_or_zero();
            if f.length_squared() > 0.5 {
                let q = Quat::from_axis_angle(f, roll_rad);
                self.up = (q * self.up).normalize_or_zero();
            }
        }
        self
    }

    /// Project a 3D world-space anchor coordinate into 2D screen pixels `[0..width, 0..height]`
    /// so 2D vector HUD callouts, crosshairs, node IDs, and targeting frames stay pinned to 3D objects!
    #[inline]
    pub fn project_to_screen(
        &self,
        world_pos: Vec3,
        width: f32,
        height: f32,
    ) -> Option<ProjectedAnchor> {
        let aspect = width.max(1.0) / height.max(1.0);
        let clip = self.view_proj(aspect) * world_pos.extend(1.0);
        if clip.w <= 1e-4 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        let screen_pos = Vec2::new(
            (ndc.x * 0.5 + 0.5) * width,
            (0.5 - ndc.y * 0.5) * height,
        );
        let visible =
            ndc.x.abs() <= 1.0 && ndc.y.abs() <= 1.0 && (0.0..=1.0).contains(&ndc.z);
        Some(ProjectedAnchor {
            screen_pos,
            ndc_depth: ndc.z,
            distance: (world_pos - self.eye).length(),
            visible,
        })
    }
    /// Compute right-handed view-projection matrix targeting `wgpu` NDC (`z in [0, 1]`).
    #[inline]
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let f = (self.target - self.eye).normalize_or_zero();
        let s = f.cross(self.up).normalize_or_zero();
        let u = s.cross(f);

        let view = Mat4::from_cols(
            Vec4::new(s.x, u.x, -f.x, 0.0),
            Vec4::new(s.y, u.y, -f.y, 0.0),
            Vec4::new(s.z, u.z, -f.z, 0.0),
            Vec4::new(-s.dot(self.eye), -u.dot(self.eye), f.dot(self.eye), 1.0),
        );

        let fov_rad = self.fov_y_deg.to_radians().clamp(0.05, std::f32::consts::PI - 0.05);
        let h = 1.0 / (fov_rad * 0.5).tan();
        let w = h / aspect.max(1e-4);
        let near = self.near.max(1e-4);
        let far = self.far.max(near + 1.0);
        let r = far / (near - far);

        let proj = Mat4::from_cols(
            Vec4::new(w, 0.0, 0.0, 0.0),
            Vec4::new(0.0, h, 0.0, 0.0),
            Vec4::new(0.0, 0.0, r, -1.0),
            Vec4::new(0.0, 0.0, r * near, 0.0),
        );
        proj * view
    }
}

/// Offscreen Sub-Scene rendered first into its own GPU `RGBA16F` texture,
/// then sampled as a 3D perspective card texture (`SubSceneCard3D`) or shader input.
#[derive(Debug, Clone)]
pub struct SubScenePlan {
    /// Human-readable label for GPU profiling.
    pub name: String,
    /// Offscreen texture width in pixels.
    pub width: u32,
    /// Offscreen texture height in pixels.
    pub height: u32,
    /// Camera used if the sub-scene contains 3D commands.
    pub camera: Camera3D,
    /// Clear color before rendering the sub-scene.
    pub clear_color: HdrColor,
    /// Draw commands executed for this sub-scene.
    pub commands: DrawStream,
}

/// Dual-filter Kawase HDR Bloom settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BloomSettings {
    /// Enable HDR bloom pass.
    pub enabled: bool,
    /// Linear luminance threshold above which pixels bloom.
    pub threshold: f32,
    /// Soft knee width around `threshold`.
    pub soft_knee: f32,
    /// Final bloom blend intensity.
    pub intensity: f32,
    /// Number of downsample/upsample pyramid mip levels (`1..=5`).
    pub mip_levels: u32,
}

impl Default for BloomSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            threshold: 0.95,
            soft_knee: 0.5,
            intensity: 0.85,
            mip_levels: 4,
        }
    }
}

/// Procedural horizon water reflection & animated ripple refraction pass.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WaterReflectionSettings {
    /// Enable reflection pass.
    pub enabled: bool,
    /// Normalized vertical horizon position (`0.0` top .. `1.0` bottom).
    pub horizon_y: f32,
    /// Ripple distortion amplitude in UV units.
    pub ripple_strength: f32,
    /// Ripple spatial frequency.
    pub ripple_frequency: f32,
    /// Reflection tint/attenuation factor (`0..1`).
    pub reflectivity: f32,
}

impl Default for WaterReflectionSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            horizon_y: 0.78,
            ripple_strength: 0.008,
            ripple_frequency: 42.0,
            reflectivity: 0.52,
        }
    }
}

/// Final cinematic grading, CRT scanlines, chromatic aberration, 3-way color wheels, 3D LUT, and HDR tone mapping.
#[derive(Debug, Clone)]
pub struct GradeSettings {
    /// Linear exposure multiplier before tone mapping.
    pub exposure: f32,
    /// Tone mapping curve (`AcesFilmic` / `AgX` / `Reinhard` / `LinearClamp`).
    pub tonemap: u32,
    /// Subtle CRT horizontal scanline opacity (`0..1`).
    pub scanlines: f32,
    /// Radial RGB chromatic aberration strength in pixels.
    pub chromatic_aberration_px: f32,
    /// Corner vignette darkening strength (`0..1`).
    pub vignette: f32,
    /// DaVinci-style 3-way color grading (lift/gamma/gain + contrast/saturation/temp/tint).
    pub color_3way: ColorGrade3Way,
    /// Optional 3D LUT (`.cube`) applied via hardware trilinear `Texture3D` lookup.
    pub lut_3d: Option<Lut3D>,
}

impl Default for GradeSettings {
    fn default() -> Self {
        Self {
            exposure: 1.0,
            tonemap: ToneMapMode::AcesFilmic as u32,
            scanlines: 0.08,
            chromatic_aberration_px: 1.25,
            vignette: 0.28,
            color_3way: ColorGrade3Way::default(),
            lut_3d: None,
        }
    }
}

/// User/AI-authored custom WGSL full-screen shader pass plugged directly into the Render Graph.
#[derive(Debug, Clone)]
pub struct CustomShaderPass {
    /// Stable identifier (used alongside WGSL source hash for GPU pipeline caching).
    pub id: String,
    /// Complete WGSL fragment/compute shader source.
    pub wgsl_source: String,
    /// Up to 16 user `vec4<f32>` uniform slots passed directly to the shader.
    pub uniforms: [[f32; 4]; 16],
}

/// Result of projecting a 3D world-space point into 2D viewport pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedAnchor {
    /// Pixel coordinates `(x, y)` where `(0, 0)` is top-left.
    pub screen_pos: Vec2,
    /// Normalized `wgpu` NDC depth in `[0, 1]`.
    pub ndc_depth: f32,
    /// Euclidean distance from camera eye in world units.
    pub distance: f32,
    /// `true` if inside the view frustum.
    pub visible: bool,
}

/// Frosted & refractive glass UI panel sampling and blurring the live HDR scene behind it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BackdropGlassRect2D {
    /// Center X in pixels.
    pub cx: f32,
    /// Center Y in pixels.
    pub cy: f32,
    /// Panel width in pixels.
    pub width: f32,
    /// Panel height in pixels.
    pub height: f32,
    /// Uniform corner radius in pixels.
    pub corner_radius: f32,
    /// In-plane rotation in radians (supports rotated tactical diamond prisms!).
    pub rotation_rad: f32,
    /// Backdrop blur sample spread in pixels (`4.0..28.0`).
    pub blur_radius_px: f32,
    /// Optical glass edge refraction / dispersion displacement in pixels (`0.0..24.0`).
    pub refraction_px: f32,
    /// Linear glass tint `[r, g, b, alpha]` (e.g. surgical crimson translucent bar).
    pub tint: HdrColor,
    /// Crisp rim border color.
    pub border_color: HdrColor,
    /// Border thickness in pixels (`0.0` disables border).
    pub border_width: f32,
}

/// Iconic PV stylized GPU post-processing suite (Adaptive Quadtree Mosaic, Halftone Dot-Matrix,
/// Radial & Directional Motion Blur, Photographic Film Grain, and Analog Halation).
///
/// Zero GPU cost when all strengths are `0.0` (the pass is skipped completely).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PvStylizeSettings {
    /// Adaptive Quadtree / variable-block mosaic blend (`0.0` off .. `1.0` full).
    pub quadtree_strength: f32,
    /// Maximum quadtree mosaic cell size in pixels (e.g. `48.0` subdividing down to `6.0`).
    pub quadtree_max_block_px: f32,
    /// Luminance contrast threshold triggering deeper quadtree subdivision (`0.03..0.25`).
    pub quadtree_edge_threshold: f32,
    /// Subtle hairline cell border visibility inside quadtree mosaic (`0.0..1.0`).
    pub quadtree_grid_opacity: f32,
    /// Graphic halftone dot-matrix blend (`0.0` off .. `1.0` full, classic `world.execute(me);` look).
    pub halftone_strength: f32,
    /// Halftone dot cell pitch in pixels (`4.0..18.0`).
    pub halftone_cell_px: f32,
    /// Halftone screen rotation angle in radians (default `0.52` ~ 30°).
    pub halftone_angle_rad: f32,
    /// Optical 12-tap radial zoom/burst motion blur strength (`0.0..1.0`).
    pub radial_blur_strength: f32,
    /// Normalized radial blur focal point (`[0.5, 0.5]` screen center).
    pub radial_blur_center: [f32; 2],
    /// Directional optical motion blur velocity vector in pixels `[dx, dy]`.
    pub directional_blur_vec: [f32; 2],
    /// Deterministic fine photographic film grain intensity (`0.0..0.15`).
    pub film_grain: f32,
    /// Warm crimson/amber analog film halation glow around high-contrast edges (`0.0..1.0`).
    pub halation_strength: f32,
}

impl Default for PvStylizeSettings {
    fn default() -> Self {
        Self {
            quadtree_strength: 0.0,
            quadtree_max_block_px: 48.0,
            quadtree_edge_threshold: 0.08,
            quadtree_grid_opacity: 0.25,
            halftone_strength: 0.0,
            halftone_cell_px: 7.0,
            halftone_angle_rad: 0.52,
            radial_blur_strength: 0.0,
            radial_blur_center: [0.5, 0.5],
            directional_blur_vec: [0.0, 0.0],
            film_grain: 0.0,
            halation_strength: 0.0,
        }
    }
}

impl PvStylizeSettings {
    /// Returns `true` when any stylized PV effect is active.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.quadtree_strength > 1e-4
            || self.halftone_strength > 1e-4
            || self.radial_blur_strength > 1e-4
            || (self.directional_blur_vec[0].abs() + self.directional_blur_vec[1].abs()) > 0.25
            || self.film_grain > 1e-4
            || self.halation_strength > 1e-4
    }
}

/// Interactive Studio selection bounding box or Canvas Inbox marquee rectangle overlay.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SelectionBoxOverlay {
    /// Rectangle `[x, y, width, height]` in project canvas pixels.
    pub rect: [f32; 4],
    /// Linear RGBA border color.
    pub color: [f32; 4],
    /// Optional subtle linear RGBA interior fill tint (`[0, 0, 0, 0]` = wireframe only).
    #[serde(default)]
    pub fill_color: [f32; 4],
    /// Stroke thickness in pixels (default `2.0`).
    pub stroke_width: f32,
    /// Draw crisp corner/midpoint transform handles.
    pub show_handles: bool,
}

impl Default for SelectionBoxOverlay {
    fn default() -> Self {
        Self {
            rect: [0.0; 4],
            color: [0.15, 0.85, 1.0, 0.95],
            fill_color: [0.15, 0.85, 1.0, 0.08],
            stroke_width: 2.0,
            show_handles: true,
        }
    }
}

/// Broadcast action-safe & title-safe viewport guide overlay.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SafeAreaGuidesOverlay {
    /// Enable safe area guide rendering.
    pub enabled: bool,
    /// Action-safe margin fraction per side (default `0.05` = 90% inner frame).
    pub action_margin: f32,
    /// Title-safe margin fraction per side (default `0.10` = 80% inner frame).
    pub title_margin: f32,
    /// Draw a subtle center reticle crosshair.
    pub show_center_cross: bool,
    /// Linear RGBA guide line color.
    pub color: [f32; 4],
}

impl Default for SafeAreaGuidesOverlay {
    fn default() -> Self {
        Self {
            enabled: false,
            action_margin: 0.05,
            title_margin: 0.10,
            show_center_cross: true,
            color: [1.0, 1.0, 1.0, 0.35],
        }
    }
}

/// Freehand Canvas Inbox brush stroke polyline preview rendered directly in the GPU viewport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrushStrokeOverlay {
    /// Polyline vertices `[x, y]` in project canvas pixels.
    pub points: Vec<[f32; 2]>,
    /// Brush stroke radius in pixels.
    pub radius_px: f32,
    /// Linear RGBA brush highlight color.
    pub color: [f32; 4],
}

/// Interactive Studio GPU viewport overlay (selection bounding boxes, broadcast safe guides,
/// and Canvas Inbox marquee box / freehand brush stroke previews).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewportOverlay {
    /// Active selected node bounding boxes.
    #[serde(default)]
    pub selection_boxes: Vec<SelectionBoxOverlay>,
    /// Action/title safe area guides and center reticle.
    #[serde(default)]
    pub safe_guides: SafeAreaGuidesOverlay,
    /// Optional Canvas Inbox marquee box selection preview.
    #[serde(default)]
    pub inbox_box: Option<SelectionBoxOverlay>,
    /// Active Canvas Inbox freehand brush annotation strokes.
    #[serde(default)]
    pub inbox_strokes: Vec<BrushStrokeOverlay>,
}

impl ViewportOverlay {
    /// Returns `true` when any overlay element should be drawn on top of the viewport.
    #[inline]
    pub fn is_active(&self) -> bool {
        self.safe_guides.enabled
            || !self.selection_boxes.is_empty()
            || self.inbox_box.is_some()
            || self.inbox_strokes.iter().any(|s| s.points.len() >= 2)
    }
}

/// Complete declarative frame plan consumed by `vmotion-gpu`'s `RenderGraph`.
#[derive(Debug, Clone)]
pub struct FramePlan {
    /// Main scene 3D camera.
    pub camera: Camera3D,
    /// Main scene linear HDR clear color.
    pub clear_color: HdrColor,
    /// Optional offscreen sub-scenes rendered before the main scene (indexed by `SubSceneCard3D`).
    pub sub_scenes: Vec<SubScenePlan>,
    /// Main scene 2D + 3D binary draw command stream.
    pub main_commands: DrawStream,
    /// Infinite-resolution analytic SDF 2D geometric shapes (`Shape2D`: rotated/skewed boxes, arcs, rings, polygons, Swiss stars `✦`, crosses, chevrons).
    pub shapes_2d: Vec<Shape2D>,
    /// Arbitrary triangulated filled 2D vector path meshes (`Path2D::to_filled_mesh`).
    pub filled_meshes_2d: Vec<FilledMesh2D>,
    /// Sub-pixel anti-aliased 2D Track Matte groups (Alpha / Inverted Matte & Text-as-Mask!).
    pub matte_groups_2d: Vec<MatteGroup2D>,
    /// Optional 2D RGBA8 sRGB image assets cached on the GPU by `(id, version)`.
    pub images: Vec<ImageAsset>,
    /// Optional 2D textured rounded quads rendered into the linear HDR pass.
    pub image_quads: Vec<ImageQuad2D>,
    /// Optional frosted & refractive glass backdrop panels rendered over live scene HDR.
    pub glass_panels: Vec<BackdropGlassRect2D>,
    /// Optional fullscreen GPU transition pass compositing two `ImageAsset` video/image clips cleanly in linear HDR.
    pub transition: Option<TransitionSpec>,
    /// Optional newly rasterized glyph coverage masks uploaded once into the GPU Dynamic Glyph Atlas.
    pub glyph_bitmaps: Vec<GlyphBitmap>,
    /// Optional shaped text glyph instances rendered in one instanced HDR GPU draw call.
    pub text_glyphs: Vec<TextGlyphInstance>,
    /// Optional high-speed 3D solid mesh rasterization scene (`PBR` / `ClayMatte` / `CelToon` / `Wireframe` + Instancing + Matte-Breakout).
    pub raster_3d: Option<RasterScene3D>,
    /// Optional hardware ray-traced 3D scene (`BLAS`/`TLAS` path tracer + denoiser) composited into linear HDR.
    pub ray_trace: Option<RayTraceScene>,
    /// Optional NLE GPU composite passes (Chroma Key + spill suppression, Vector Mask, 256-pt RGB/Luma Curves, HSL Qualifier).
    pub nle_effects: Vec<NleClipEffect>,
    /// Optional custom WGSL passes executed on the linear HDR buffer before bloom/grading.
    pub custom_shaders: Vec<CustomShaderPass>,
    /// Iconic PV stylized GPU post-processing suite (Quadtree Mosaic, Halftone, Radial/Directional Motion Blur, Grain, Halation).
    pub pv_stylize: PvStylizeSettings,
    /// HDR Bloom configuration.
    pub bloom: BloomSettings,
    /// Water reflection configuration.
    pub water: WaterReflectionSettings,
    /// Final tone mapping & CRT/aberration/vignette grading configuration.
    pub grade: GradeSettings,
    /// Optional interactive Studio viewport overlay (selection boxes, safe guides, Canvas Inbox annotations).
    pub viewport_overlay: Option<ViewportOverlay>,
}

impl Default for FramePlan {
    fn default() -> Self {
        Self {
            camera: Camera3D::default(),
            clear_color: HdrColor::BLACK,
            sub_scenes: Vec::new(),
            main_commands: DrawStream::default(),
            shapes_2d: Vec::new(),
            filled_meshes_2d: Vec::new(),
            matte_groups_2d: Vec::new(),
            images: Vec::new(),
            image_quads: Vec::new(),
            glass_panels: Vec::new(),
            transition: None,
            glyph_bitmaps: Vec::new(),
            text_glyphs: Vec::new(),
            raster_3d: None,
            ray_trace: None,
            nle_effects: Vec::new(),
            custom_shaders: Vec::new(),
            pv_stylize: PvStylizeSettings::default(),
            bloom: BloomSettings::default(),
            water: WaterReflectionSettings::default(),
            grade: GradeSettings::default(),
            viewport_overlay: None,
        }
    }
}
