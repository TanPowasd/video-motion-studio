//! Zero-copy `wgpu` Native Viewport Engine (`ViewportEngine`).
//!
//! Attaches a live `wgpu::Surface` to the native `winit` window, crops/presents every frame
//! zero-copy into the physical pixel rect `[x, y, width, height]` reported by `studio-ui`'s
//! `#viewport-slot` cutout via `GpuRenderer::render_frame_to_view`, supports preview scaling
//! (`1/1`, `1/2`, `1/4`), 3D Forge camera orbit drag offsets, GPU `ViewportOverlay` (safe-area
//! guides, selected node bounding box, Canvas Inbox box/brush previews), and viewport hit-testing.

use crate::assets::{SharedViewportFrame, ViewportFramePacket};
use crate::ipc_types::{
    FrameProfileStateUi, NormBoxUi, NormPointUi, PassTimingUi, PreviewScale, ViewportBounds,
    ViewportTool,
};
use glam::Vec3;
use std::sync::Arc;
use std::time::Instant;
use vmotion_core::{
    AudioGpuFrame, BrushStrokeOverlay, FrameClock, FramePlan, FrameProfile, RenderedFrame,
    SafeAreaGuidesOverlay, SelectionBoxOverlay, ViewportOverlay,
};
use vmotion_gpu::{GpuRenderer, ViewportPresentOptions, compute_letterbox_viewport};
use vmotion_runtime::EvaluatedNodeMeta;
use winit::window::Window;

/// Interactive 3D Forge orbit camera offsets applied non-destructively in live preview.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitCameraOffset {
    /// Horizontal azimuth offset in radians.
    pub yaw_rad: f32,
    /// Vertical elevation offset in radians (clamped to avoid gimbal flip).
    pub pitch_rad: f32,
    /// Multiplicative dolly distance scale (`0.25..=4.0`, default `1.0`).
    pub zoom_scale: f32,
}

impl Default for OrbitCameraOffset {
    fn default() -> Self {
        Self {
            yaw_rad: 0.0,
            pitch_rad: 0.0,
            zoom_scale: 1.0,
        }
    }
}

impl OrbitCameraOffset {
    /// Returns `true` when orbit offsets are effectively identity.
    #[inline]
    pub fn is_identity(self) -> bool {
        self.yaw_rad.abs() < 1e-4
            && self.pitch_rad.abs() < 1e-4
            && (self.zoom_scale - 1.0).abs() < 1e-4
    }

    /// Accumulate a pointer drag / scroll-wheel orbit step.
    pub fn apply_delta(&mut self, dx: f32, dy: f32, wheel: f32) {
        if dx.is_finite() {
            self.yaw_rad = (self.yaw_rad - dx * 0.0085).rem_euclid(std::f32::consts::TAU);
            if self.yaw_rad > std::f32::consts::PI {
                self.yaw_rad -= std::f32::consts::TAU;
            }
        }
        if dy.is_finite() {
            self.pitch_rad = (self.pitch_rad + dy * 0.0065).clamp(-1.35, 1.35);
        }
        if wheel.is_finite() && wheel.abs() > 1e-4 {
            let factor = (1.0 + wheel * 0.0012).clamp(0.75, 1.35);
            self.zoom_scale = (self.zoom_scale * factor).clamp(0.25, 4.0);
        }
    }

    /// Reset orbit back to the project's authored camera.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Zero-copy `wgpu` Swapchain viewport controller shared by Studio's `winit` window & IPC layer.
pub struct ViewportEngine {
    /// Zero-copy `wgpu` Swapchain surface (when directly presenting to an OS surface).
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    shared_frame_mode: bool,
    frame_seq: u64,
    bounds: Option<ViewportBounds>,
    preview_scale: PreviewScale,
    active_tool: ViewportTool,
    safe_area_enabled: bool,
    selected_bbox: Option<[f32; 4]>,
    inbox_box_norm: Option<NormBoxUi>,
    inbox_strokes_norm: Vec<Vec<NormPointUi>>,
    orbit: OrbitCameraOffset,
    last_profile: Option<FrameProfile>,
    fps_window_start: Instant,
    fps_frames: u32,
    measured_fps: f64,
    total_frames_presented: u64,
}

impl Default for ViewportEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewportEngine {
    /// Construct a new unattached `ViewportEngine` (call [`Self::attach_surface`] once the `winit` window opens).
    pub fn new() -> Self {
        Self {
            surface: None,
            surface_config: None,
            shared_frame_mode: false,
            frame_seq: 0,
            bounds: None,
            preview_scale: PreviewScale::Full,
            active_tool: ViewportTool::Select,
            safe_area_enabled: false,
            selected_bbox: None,
            inbox_box_norm: None,
            inbox_strokes_norm: Vec::new(),
            orbit: OrbitCameraOffset::default(),
            last_profile: None,
            fps_window_start: Instant::now(),
            fps_frames: 0,
            measured_fps: 60.0,
            total_frames_presented: 0,
        }
    }

    /// Attach a `wgpu::Surface` for `window` using `renderer`'s existing `wgpu::Instance`/`Adapter`/`Device`.
    pub fn attach_surface(
        &mut self,
        renderer: &GpuRenderer,
        window: Arc<Window>,
    ) -> Result<(), String> {
        let size = window.inner_size();
        let surface = renderer
            .ctx
            .instance
            .create_surface(window)
            .map_err(|e| format!("failed to create wgpu surface: {e}"))?;
        let caps = surface.get_capabilities(&renderer.ctx.adapter);
        let preferred_fmt = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .or_else(|| caps.formats.first().copied())
            .ok_or_else(|| "wgpu surface reported no supported texture formats".to_owned())?;
        let alpha_mode = caps
            .alpha_modes
            .first()
            .copied()
            .unwrap_or(wgpu::CompositeAlphaMode::Opaque);
        let non_srgb = preferred_fmt.remove_srgb_suffix();
        let view_formats = if non_srgb != preferred_fmt {
            vec![non_srgb]
        } else {
            Vec::new()
        };
        let cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: preferred_fmt,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(2),
            height: size.height.max(2),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode,
            view_formats,
        };
        surface.configure(&renderer.ctx.device, &cfg);
        self.surface = Some(surface);
        self.surface_config = Some(cfg);
        Ok(())
    }

    /// Reconfigure the Swapchain surface after a native window resize.
    pub fn resize_surface(&mut self, renderer: &GpuRenderer, width: u32, height: u32) {
        if width < 2 || height < 2 {
            return;
        }
        if let (Some(surface), Some(cfg)) = (self.surface.as_ref(), self.surface_config.as_mut())
            && (cfg.width != width || cfg.height != height)
        {
            cfg.width = width;
            cfg.height = height;
            surface.configure(&renderer.ctx.device, cfg);
        }
    }

    /// Returns `true` if a live `wgpu::Surface` is currently attached.
    #[inline]
    pub fn has_surface(&self) -> bool {
        self.surface.is_some()
    }

    /// Update the physical pixel cutout reported by `studio-ui`'s `#viewport-slot`.
    pub fn set_bounds(&mut self, bounds: ViewportBounds) {
        self.bounds = Some(bounds);
    }

    /// Current reported `#viewport-slot` bounds, if received.
    #[inline]
    pub fn bounds(&self) -> Option<ViewportBounds> {
        self.bounds
    }

    /// Update preview resolution divider (`1/1`, `1/2`, `1/4`).
    pub fn set_preview_scale(&mut self, scale: PreviewScale) {
        self.preview_scale = scale;
    }

    /// Active preview resolution divider.
    #[inline]
    pub fn preview_scale(&self) -> PreviewScale {
        self.preview_scale
    }

    /// Update active interactive viewport tool.
    pub fn set_tool(&mut self, tool: ViewportTool) {
        self.active_tool = tool;
    }

    /// Active interactive viewport tool.
    #[inline]
    pub fn tool(&self) -> ViewportTool {
        self.active_tool
    }

    /// Toggle GPU broadcast action/title safe-area guides.
    pub fn set_safe_area(&mut self, enabled: bool) {
        self.safe_area_enabled = enabled;
    }

    /// Whether GPU safe-area guides are active.
    #[inline]
    pub fn safe_area_enabled(&self) -> bool {
        self.safe_area_enabled
    }

    /// Update the selected node screen-space bounding box `[x, y, w, h]` drawn as a GPU overlay.
    pub fn set_selected_bbox(&mut self, bbox: Option<[f32; 4]>) {
        self.selected_bbox = bbox;
    }

    /// Update optional live GPU Canvas Inbox marquee box / brush strokes overlay.
    pub fn set_inbox_preview(
        &mut self,
        box_norm: Option<NormBoxUi>,
        strokes_norm: Vec<Vec<NormPointUi>>,
    ) {
        self.inbox_box_norm = box_norm;
        self.inbox_strokes_norm = strokes_norm;
    }

    /// Apply a 3D Forge camera orbit/zoom delta.
    pub fn orbit_delta(&mut self, dx: f32, dy: f32, wheel: f32) {
        self.orbit.apply_delta(dx, dy, wheel);
    }

    /// Reset 3D Forge orbit offset back to identity.
    pub fn reset_orbit(&mut self) {
        self.orbit.reset();
    }

    /// Borrow current orbit camera offsets.
    #[inline]
    pub fn orbit(&self) -> OrbitCameraOffset {
        self.orbit
    }

    /// Total frames successfully presented to the live Swapchain surface.
    #[inline]
    pub fn total_frames_presented(&self) -> u64 {
        self.total_frames_presented
    }

    /// Rolling measured presentation FPS.
    #[inline]
    pub fn measured_fps(&self) -> f64 {
        self.measured_fps
    }

    /// Compute scaled preview [`FrameClock`] matching the active [`PreviewScale`].
    pub fn scale_clock(&self, mut clock: FrameClock) -> FrameClock {
        let div = self.preview_scale.divisor();
        if div > 1 {
            let w = ((clock.width / div).max(64)) & !1;
            let h = ((clock.height / div).max(64)) & !1;
            clock.width = w.max(64);
            clock.height = h.max(64);
        }
        clock
    }

    /// Apply interactive 3D Forge orbit camera rotation and zoom around `plan.camera.target`.
    pub fn apply_orbit_camera(&self, plan: &mut FramePlan) {
        if self.orbit.is_identity() {
            return;
        }
        let target = plan.camera.target;
        let offset = plan.camera.eye - target;
        let radius = offset.length().max(0.25) * self.orbit.zoom_scale;
        let dir = offset.normalize_or_zero();
        let base_yaw = dir.x.atan2(dir.z);
        let base_pitch = dir.y.clamp(-0.99, 0.99).asin();

        let yaw = base_yaw + self.orbit.yaw_rad;
        let pitch = (base_pitch + self.orbit.pitch_rad).clamp(-1.45, 1.45);
        let cos_p = pitch.cos();
        let new_dir = Vec3::new(yaw.sin() * cos_p, pitch.sin(), yaw.cos() * cos_p);
        plan.camera.eye = target + new_dir * radius;
        plan.camera.up = Vec3::Y;
    }

    /// Construct the GPU [`ViewportOverlay`] for the active frame dimensions.
    pub fn build_overlay(&self, canvas_w: u32, canvas_h: u32) -> Option<ViewportOverlay> {
        let cw = canvas_w.max(1) as f32;
        let ch = canvas_h.max(1) as f32;
        let mut overlay = ViewportOverlay::default();

        if self.safe_area_enabled {
            overlay.safe_guides = SafeAreaGuidesOverlay {
                enabled: true,
                action_margin: 0.05,
                title_margin: 0.10,
                show_center_cross: true,
                color: [0.22, 0.74, 0.97, 0.45],
            };
        }

        if let Some([bx, by, bw, bh]) = self.selected_bbox
            && bw > 1.0
            && bh > 1.0
            && (bw < cw * 0.995 || bh < ch * 0.995)
        {
            overlay.selection_boxes.push(SelectionBoxOverlay {
                rect: [bx, by, bw, bh],
                color: [0.22, 0.74, 0.97, 0.95],
                fill_color: [0.22, 0.74, 0.97, 0.08],
                stroke_width: 2.0,
                show_handles: true,
            });
        }

        if let Some(b) = self.inbox_box_norm
            && b.w > 0.005
            && b.h > 0.005
        {
            overlay.inbox_box = Some(SelectionBoxOverlay {
                rect: [b.x * cw, b.y * ch, b.w * cw, b.h * ch],
                color: [0.88, 0.11, 0.28, 0.95],
                fill_color: [0.88, 0.11, 0.28, 0.12],
                stroke_width: 2.5,
                show_handles: false,
            });
        }

        for stroke in &self.inbox_strokes_norm {
            if stroke.len() >= 2 {
                overlay.inbox_strokes.push(BrushStrokeOverlay {
                    points: stroke.iter().map(|p| [p.x * cw, p.y * ch]).collect(),
                    radius_px: 14.0,
                    color: [0.88, 0.11, 0.28, 0.85],
                });
            }
        }

        if overlay.is_active() {
            Some(overlay)
        } else {
            None
        }
    }

    /// Compute [`ViewportPresentOptions`] matching `#viewport-slot` clamped safely inside the Swapchain.
    pub fn present_options(&self, surface_w: u32, surface_h: u32) -> ViewportPresentOptions {
        // Obsidian `#0B0D12` in linear light
        const OBSIDIAN_CLEAR: [f32; 4] = [0.0033, 0.0044, 0.0070, 1.0];

        if let Some(b) = self.bounds {
            let x = b.x.max(0) as u32;
            let y = b.y.max(0) as u32;
            if x < surface_w && y < surface_h && b.width >= 2 && b.height >= 2 {
                let w = b.width.min(surface_w.saturating_sub(x)).max(2);
                let h = b.height.min(surface_h.saturating_sub(y)).max(2);
                return ViewportPresentOptions {
                    surface_width: surface_w,
                    surface_height: surface_h,
                    sub_rect: Some([x, y, w, h]),
                    preserve_aspect: true,
                    clear_surface: true,
                    clear_color: OBSIDIAN_CLEAR,
                };
            }
        }

        ViewportPresentOptions {
            surface_width: surface_w,
            surface_height: surface_h,
            sub_rect: None,
            preserve_aspect: true,
            clear_surface: true,
            clear_color: OBSIDIAN_CLEAR,
        }
    }

    /// Present one frame zero-copy onto the live `wgpu::Surface` via `GpuRenderer::render_frame_to_view`.
    pub fn present_frame(
        &mut self,
        renderer: &mut GpuRenderer,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &mut FramePlan,
    ) -> Result<Option<FrameProfile>, String> {
        let (Some(surface), Some(cfg)) = (self.surface.as_ref(), self.surface_config.as_ref())
        else {
            return Ok(None);
        };

        let frame_tex = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&renderer.ctx.device, cfg);
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(None);
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("wgpu swapchain validation error".to_owned());
            }
        };

        let non_srgb_fmt = cfg.format.remove_srgb_suffix();
        let view = frame_tex.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(non_srgb_fmt),
            ..Default::default()
        });

        self.apply_orbit_camera(plan);
        let scaled_clock = self.scale_clock(clock);
        if plan.viewport_overlay.is_none() {
            plan.viewport_overlay = self.build_overlay(scaled_clock.width, scaled_clock.height);
        }

        let present_opts = self.present_options(cfg.width, cfg.height);
        let profile = renderer
            .render_frame_to_view(&view, non_srgb_fmt, Some(present_opts), scaled_clock, audio, plan)
            .map_err(|e| format!("render_frame_to_view failed: {e}"))?;

        renderer.ctx.queue.present(frame_tex);

        self.total_frames_presented = self.total_frames_presented.saturating_add(1);
        self.fps_frames = self.fps_frames.saturating_add(1);
        let dt = self.fps_window_start.elapsed().as_secs_f64();
        if dt >= 0.35 {
            self.measured_fps = f64::from(self.fps_frames) / dt;
            self.fps_frames = 0;
            self.fps_window_start = Instant::now();
        } else if profile.total_micros > 0 && self.total_frames_presented <= 4 {
            self.measured_fps = (1_000_000.0 / (profile.total_micros as f64)).min(1000.0);
        }

        self.last_profile = Some(profile.clone());
        Ok(Some(profile))
    }

    /// Enable in-process binary shared-frame presentation for WebView2 `<canvas>` compositing.
    pub fn enable_shared_frame_mode(&mut self) {
        self.shared_frame_mode = true;
    }

    /// Returns `true` when either a live `wgpu::Surface` or shared-frame WebView2 presentation is active.
    #[inline]
    pub fn is_presentation_active(&self) -> bool {
        self.surface.is_some() || self.shared_frame_mode
    }

    /// Render one live GPU frame (with orbit camera & GPU overlays) into `shared` for WebView2
    /// `vmotion://localhost/viewport-frame` presentation — zero Win32 white-box DWM artifacts and
    /// full `backdrop-filter: blur()` glass HUD support over live video!
    pub fn present_to_shared_frame(
        &mut self,
        renderer: &mut GpuRenderer,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &mut FramePlan,
        shared: &SharedViewportFrame,
    ) -> Result<(u64, u32, u32), String> {
        self.apply_orbit_camera(plan);
        let scaled_clock = self.scale_clock(clock);
        if plan.viewport_overlay.is_none() {
            plan.viewport_overlay = self.build_overlay(scaled_clock.width, scaled_clock.height);
        }
        let frame = renderer
            .render_frame(scaled_clock, audio, plan)
            .map_err(|e| format!("render_frame failed: {e}"))?;

        self.frame_seq = self.frame_seq.saturating_add(1);
        let seq = self.frame_seq;
        let w = frame.width;
        let h = frame.height;

        let mut bytes = Vec::with_capacity(12 + frame.rgba8.len());
        bytes.extend_from_slice(&w.to_le_bytes());
        bytes.extend_from_slice(&h.to_le_bytes());
        bytes.extend_from_slice(&(seq as u32).to_le_bytes());
        bytes.extend_from_slice(&frame.rgba8);

        *shared.write() = Some(ViewportFramePacket {
            seq,
            width: w,
            height: h,
            bytes,
        });

        self.total_frames_presented = self.total_frames_presented.saturating_add(1);
        self.fps_frames = self.fps_frames.saturating_add(1);
        let dt = self.fps_window_start.elapsed().as_secs_f64();
        if dt >= 0.35 {
            self.measured_fps = f64::from(self.fps_frames) / dt;
            self.fps_frames = 0;
            self.fps_window_start = Instant::now();
        } else if frame.profile.total_micros > 0 && self.total_frames_presented <= 4 {
            self.measured_fps = (1_000_000.0 / (frame.profile.total_micros as f64)).min(1000.0);
        }

        self.last_profile = Some(frame.profile);
        Ok((seq, w, h))
    }

    /// Render the current frame to sRGB `RGBA8` (used for snapshots, Canvas Inbox captures, scopes, and smoke-test).
    pub fn render_rgba8_frame(
        &mut self,
        renderer: &mut GpuRenderer,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &mut FramePlan,
    ) -> Result<RenderedFrame, String> {
        self.apply_orbit_camera(plan);
        let frame = renderer
            .render_frame(clock, audio, plan)
            .map_err(|e| format!("render_frame failed: {e}"))?;
        self.last_profile = Some(frame.profile.clone());
        Ok(frame)
    }

    /// Build a UI-ready [`FrameProfileStateUi`] from the latest recorded [`FrameProfile`].
    pub fn frame_profile_ui(&self, renderer: Option<&GpuRenderer>) -> FrameProfileStateUi {
        let prof = self
            .last_profile
            .clone()
            .or_else(|| renderer.and_then(GpuRenderer::last_frame_profile))
            .unwrap_or_default();
        let fps = if self.measured_fps.is_finite() && self.measured_fps > 0.1 {
            self.measured_fps
        } else if prof.total_micros > 0 {
            1_000_000.0 / (prof.total_micros as f64)
        } else {
            60.0
        };
        let pool_allocs = renderer.map(GpuRenderer::pool_allocations).unwrap_or(4);
        let vram_mb = ((pool_allocs * 12).clamp(32, 2048)) as u32;
        FrameProfileStateUi {
            frame: prof.frame,
            total_micros: prof.total_micros,
            fps,
            vram_mb,
            draw_calls: prof.passes.len().max(1),
            draw_commands: prof.draw_commands,
            ribbon_vertices: prof.ribbon_vertices,
            particle_count: prof.particle_count,
            wireframe_edges: prof.wireframe_edges,
            passes: prof
                .passes
                .into_iter()
                .map(|p| PassTimingUi {
                    name: p.name,
                    micros: p.micros,
                })
                .collect(),
        }
    }

    /// Hit-test a normalized `[0..1]` pointer click inside `#viewport-slot` against evaluated
    /// retained node bounding boxes, accounting for aspect-preserving letterbox/pillarbox bars.
    pub fn hit_test_normalized<'a>(
        &self,
        nodes: &'a [EvaluatedNodeMeta],
        canvas_w: u32,
        canvas_h: u32,
        nx: f32,
        ny: f32,
    ) -> Option<&'a EvaluatedNodeMeta> {
        let cw = canvas_w.max(1) as f32;
        let ch = canvas_h.max(1) as f32;
        let (cx, cy) = if let Some(b) = self.bounds {
            let slot_w = b.width.max(1) as f32;
            let slot_h = b.height.max(1) as f32;
            let [vx, vy, vw, vh] = compute_letterbox_viewport(canvas_w, canvas_h, [0.0, 0.0, slot_w, slot_h]);
            let px = nx.clamp(0.0, 1.0) * slot_w;
            let py = ny.clamp(0.0, 1.0) * slot_h;
            let local_x = ((px - vx) / vw.max(1.0)).clamp(0.0, 1.0);
            let local_y = ((py - vy) / vh.max(1.0)).clamp(0.0, 1.0);
            (local_x * cw, local_y * ch)
        } else {
            (nx.clamp(0.0, 1.0) * cw, ny.clamp(0.0, 1.0) * ch)
        };

        let full_area = cw * ch;
        let mut best_specific: Option<(&EvaluatedNodeMeta, f32)> = None;
        let mut fallback_container: Option<&EvaluatedNodeMeta> = None;

        for node in nodes.iter().rev() {
            let [x, y, w, h] = node.bbox;
            if w <= 0.5 || h <= 0.5 {
                continue;
            }
            if cx >= x && cx <= x + w && cy >= y && cy <= y + h {
                let area = w * h;
                if area < full_area * 0.92 {
                    match best_specific {
                        None => best_specific = Some((node, area)),
                        Some((_, prev_area)) if area < prev_area => {
                            best_specific = Some((node, area));
                        }
                        _ => {}
                    }
                } else if fallback_container.is_none() {
                    fallback_container = Some(node);
                }
            }
        }

        best_specific.map(|(n, _)| n).or(fallback_container)
    }
}
