//! Unified Linear-Light HDR Render Graph executor with zero-allocation steady state,
//! GPU-native BT.709 NV12 output, `SubmissionIndex` multi-frame pipelining, and lookahead producer thread.

use crate::context::{GpuContext, GpuPreference};
use crate::error::GpuError;
use crate::geom2d_gpu::{FillMeshUniform, Geom2DEngine, MatteCompositeUniform};
use crate::mesh_raster::{
    GlassPanelUniform, MeshAndStylizeEngine, MeshSceneUniform, PvStylizeUniform, ShadowUniform,
};
use crate::nle::NleCompositeEngine;
use crate::pipelines::{
    BuiltinPipelines, CameraUniform, CardUniform, CustomShaderCache, CustomShaderUniforms,
    DEPTH_FORMAT, Globals2DUniform, HDR_FORMAT, PostUniform, SDR_FORMAT,
};
use crate::pool::{GrowBuffer, PooledTexture, TextureKey, TexturePool, UniformSlab};
use crate::readback::{Nv12ReadbackRing, ReadbackRing, nv12_byte_len};
use crate::rt::{RayTraceEngine, RtCompositeUniform, camera_ray_basis};
use crate::text_image::{ImageQuadUniform, TextAndImageEngine, TransitionUniform};
use crossbeam_channel::{Receiver, bounded};
use std::collections::VecDeque;
use std::num::NonZeroU64;
use std::time::Instant;
use vmotion_core::{
    AudioGpuFrame, BlendMode, Camera3D, DrawCommand, DrawStream, EvalContext, FrameClock,
    FramePlan, FrameProfile, HdrColor, Nv12FrameSink, Particle3D, PassTiming, RadialGlow2D,
    RenderedFrame, RenderedNv12Frame, RoundedRect2D, RtCompositeMode, SceneProducer,
    SubSceneCard3D, ViewportOverlay, WireEdge3D,
};
use vmotion_native_cpp::{
    HdrColor as NativeHdrColor, LineCap, LineJoin, RibbonMeshBuffer, StrokeStyle,
    Vec2 as NativeVec2,
};

/// Resources exposed to pluggable `CustomGraphPass` extensions.
pub struct GraphPassContext<'a> {
    /// Active wgpu device.
    pub device: &'a wgpu::Device,
    /// Active wgpu queue.
    pub queue: &'a wgpu::Queue,
    /// Active frame clock.
    pub clock: FrameClock,
    /// Linear `RGBA16F` input texture view from previous pass.
    pub input_view: &'a wgpu::TextureView,
    /// Linear `RGBA16F` output render target view.
    pub output_view: &'a wgpu::TextureView,
    /// Linear sampler.
    pub sampler: &'a wgpu::Sampler,
    /// Live GPU Storage Buffer containing `AudioGpuFrame`.
    pub audio_buffer: &'a wgpu::Buffer,
}

/// Extensible native GPU Render Graph pass trait.
pub trait CustomGraphPass: Send {
    /// Pass name shown in telemetry profiles.
    fn name(&self) -> &str;

    /// Record GPU commands reading `ctx.input_view` and writing `ctx.output_view`.
    fn execute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        ctx: &GraphPassContext<'_>,
    ) -> Result<(), GpuError>;
}

/// Reusable per-sub-scene GPU buffer bank (eliminates per-frame `create_buffer` for sub-scenes!).
struct SubSceneGpuSlot {
    pt_add: GrowBuffer,
    wire_add: GrowBuffer,
    rect_a: GrowBuffer,
    glow_add: GrowBuffer,
    rib_vb: GrowBuffer,
    rib_ib: GrowBuffer,
}

impl SubSceneGpuSlot {
    fn new(device: &wgpu::Device) -> Self {
        Self {
            pt_add: GrowBuffer::new(device, 16 * 1024, wgpu::BufferUsages::STORAGE, "sub-pt"),
            wire_add: GrowBuffer::new(device, 8 * 1024, wgpu::BufferUsages::STORAGE, "sub-wire"),
            rect_a: GrowBuffer::new(device, 8 * 1024, wgpu::BufferUsages::STORAGE, "sub-rect"),
            glow_add: GrowBuffer::new(device, 8 * 1024, wgpu::BufferUsages::STORAGE, "sub-glow"),
            rib_vb: GrowBuffer::new(device, 32 * 1024, wgpu::BufferUsages::VERTEX, "sub-rib-vb"),
            rib_ib: GrowBuffer::new(device, 16 * 1024, wgpu::BufferUsages::INDEX, "sub-rib-ib"),
        }
    }
}

/// Zero-copy borrowed views for bulk 3D point clouds & wireframes straight from `DrawStream`!
#[derive(Default)]
struct DecodedArena<'a> {
    clear_color: Option<HdrColor>,
    rects_alpha: Vec<RoundedRect2D>,
    rects_additive: Vec<RoundedRect2D>,
    glows_alpha: Vec<RadialGlow2D>,
    glows_additive: Vec<RadialGlow2D>,
    particle_slices_alpha: Vec<&'a [Particle3D]>,
    particle_slices_additive: Vec<&'a [Particle3D]>,
    wire_slices_alpha: Vec<&'a [WireEdge3D]>,
    wire_slices_additive: Vec<&'a [WireEdge3D]>,
    cards_3d: Vec<SubSceneCard3D>,
    draw_commands: usize,
    total_particles_alpha: usize,
    total_particles_additive: usize,
    total_wires_alpha: usize,
    total_wires_additive: usize,
}

fn decode_into<'a>(
    stream: &'a DrawStream,
    ribbons_alpha: &mut RibbonMeshBuffer,
    ribbons_additive: &mut RibbonMeshBuffer,
) -> Result<DecodedArena<'a>, GpuError> {
    ribbons_alpha.clear();
    ribbons_additive.clear();
    let mut out = DecodedArena::default();

    for cmd in stream.iter() {
        let cmd = cmd?;
        out.draw_commands += 1;
        match cmd {
            DrawCommand::Clear(c) => out.clear_color = Some(c),
            DrawCommand::RoundedRect(r) => {
                if r.blend == BlendMode::Additive as u32 {
                    out.rects_additive.push(r);
                } else {
                    out.rects_alpha.push(r);
                }
            }
            DrawCommand::RadialGlow(g) => {
                if g.blend == BlendMode::Additive as u32 {
                    out.glows_additive.push(g);
                } else {
                    out.glows_alpha.push(g);
                }
            }
            DrawCommand::Polyline { header, points } => {
                let style = stroke_style_from_header(&header);
                let native_pts: &[NativeVec2] = bytemuck::cast_slice(points);
                let target = if header.blend == BlendMode::Additive as u32 {
                    &mut *ribbons_additive
                } else {
                    &mut *ribbons_alpha
                };
                target.push_polyline(native_pts, &style)?;
            }
            DrawCommand::CubicBezier {
                header,
                control_points,
            } => {
                let style = stroke_style_from_header(&header);
                let native_pts: &[NativeVec2] = bytemuck::cast_slice(control_points);
                let target = if header.blend == BlendMode::Additive as u32 {
                    &mut *ribbons_additive
                } else {
                    &mut *ribbons_alpha
                };
                target.push_cubic_bezier(native_pts, &style)?;
            }
            DrawCommand::PointCloud3D { blend, particles } => match blend {
                BlendMode::Additive | BlendMode::Screen => {
                    out.total_particles_additive += particles.len();
                    out.particle_slices_additive.push(particles);
                }
                _ => {
                    out.total_particles_alpha += particles.len();
                    out.particle_slices_alpha.push(particles);
                }
            },
            DrawCommand::Wireframe3D { blend, edges } => match blend {
                BlendMode::Additive | BlendMode::Screen => {
                    out.total_wires_additive += edges.len();
                    out.wire_slices_additive.push(edges);
                }
                _ => {
                    out.total_wires_alpha += edges.len();
                    out.wire_slices_alpha.push(edges);
                }
            },
            DrawCommand::SubSceneCard3D(card) => out.cards_3d.push(card),
        }
    }
    Ok(out)
}

fn upload_slices<T: bytemuck::Pod>(
    buf: &mut GrowBuffer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slices: &[&[T]],
    total_items: usize,
) {
    if total_items == 0 {
        return;
    }
    let total_bytes = (total_items * std::mem::size_of::<T>()) as u64;
    buf.ensure_capacity(device, total_bytes);
    let mut offset = 0u64;
    for s in slices {
        let bytes = bytemuck::cast_slice(s);
        buf.write_at(queue, offset, bytes);
        offset += bytes.len() as u64;
    }
}

fn stroke_style_from_header(h: &vmotion_core::StrokeHeader2D) -> StrokeStyle {
    StrokeStyle {
        width_px: h.width_px,
        feather_px: h.feather_px,
        miter_limit: 4.0,
        tolerance_px: h.tolerance_px,
        start_color: NativeHdrColor::new(
            h.start_color[0],
            h.start_color[1],
            h.start_color[2],
            h.start_color[3],
        ),
        end_color: NativeHdrColor::new(
            h.end_color[0],
            h.end_color[1],
            h.end_color[2],
            h.end_color[3],
        ),
        cap: LineCap::Round as u32,
        join: LineJoin::Miter as u32,
        closed: h.closed,
        _pad: 0,
    }
}

/// Presentation viewport configuration for `GpuRenderer::render_frame_to_view`.
///
/// Supports aspect-preserving centered letterbox/pillarbox scaling as well as rendering into an
/// explicit physical sub-rectangle of a larger Studio window swapchain surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportPresentOptions {
    /// Total target surface width in physical pixels.
    pub surface_width: u32,
    /// Total target surface height in physical pixels.
    pub surface_height: u32,
    /// Optional physical sub-rectangle `[x, y, width, height]` inside the surface (`None` = full surface).
    pub sub_rect: Option<[u32; 4]>,
    /// Preserve the project's `clock.width / clock.height` aspect ratio with letterbox/pillarbox bars.
    pub preserve_aspect: bool,
    /// Clear the target surface with `clear_color` before presenting (set `false` to preserve prior pixels).
    pub clear_surface: bool,
    /// RGBA clear color for letterbox/pillarbox bars and outer margin (default dark studio charcoal).
    pub clear_color: [f32; 4],
}

impl ViewportPresentOptions {
    /// Full-surface aspect-preserving letterbox/pillarbox presentation.
    #[inline]
    pub const fn full_surface(surface_width: u32, surface_height: u32) -> Self {
        Self {
            surface_width,
            surface_height,
            sub_rect: None,
            preserve_aspect: true,
            clear_surface: true,
            clear_color: [0.03, 0.032, 0.038, 1.0],
        }
    }

    /// Aspect-preserving presentation targeting an explicit physical sub-rectangle `[x, y, w, h]`.
    #[inline]
    pub const fn sub_rect(surface_width: u32, surface_height: u32, rect: [u32; 4]) -> Self {
        Self {
            surface_width,
            surface_height,
            sub_rect: Some(rect),
            preserve_aspect: true,
            clear_surface: true,
            clear_color: [0.03, 0.032, 0.038, 1.0],
        }
    }
}

/// Compute the centered aspect-preserving letterbox/pillarbox viewport `[x, y, width, height]`
/// fitting a `src_w × src_h` canvas inside `dst_rect = [dx, dy, dw, dh]`.
pub fn compute_letterbox_viewport(src_w: u32, src_h: u32, dst_rect: [f32; 4]) -> [f32; 4] {
    let [dx, dy, dw, dh] = dst_rect;
    if dw <= 0.0 || dh <= 0.0 || src_w == 0 || src_h == 0 {
        return [dx, dy, dw.max(0.0), dh.max(0.0)];
    }
    let src_aspect = src_w as f32 / src_h as f32;
    let dst_aspect = dw / dh;
    if dst_aspect > src_aspect {
        // Pillarbox: fit height, center horizontally
        let vw = (dh * src_aspect).min(dw);
        let vx = dx + (dw - vw) * 0.5;
        [vx, dy, vw, dh]
    } else {
        // Letterbox: fit width, center vertically
        let vh = (dw / src_aspect).min(dh);
        let vy = dy + (dh - vh) * 0.5;
        [dx, vy, dw, vh]
    }
}

#[derive(Clone, Copy)]
enum FrameOutputMode<'a> {
    /// Live preview / GPU ceiling benchmark: no PCIe readback at all.
    GpuOnly,
    /// Full sRGB RGBA8 readback (PNGs, contact sheets, exact pixel-diff checks).
    Rgba8,
    /// GPU-native BT.709 NV12 compute readback (`3.11 MB` @ 1080p, -62.5% PCIe traffic).
    Nv12,
    /// Direct zero-readback presentation onto a native OS Swapchain surface view (`winit` live preview!).
    SurfaceView {
        view: &'a wgpu::TextureView,
        format: wgpu::TextureFormat,
        viewport: Option<ViewportPresentOptions>,
    },
}

/// High-performance linear-light HDR GPU Renderer owning all pools, dynamic uniform slabs, and rings.
pub struct GpuRenderer {
    /// Active GPU context & hardware metadata.
    pub ctx: GpuContext,
    pipelines: BuiltinPipelines,
    rt: Option<RayTraceEngine>,
    text_image: TextAndImageEngine,
    mesh_stylize: MeshAndStylizeEngine,
    geom_2d: Geom2DEngine,
    nle: NleCompositeEngine,
    custom_shaders: CustomShaderCache,
    custom_passes: Vec<Box<dyn CustomGraphPass>>,
    pool: TexturePool,
    rgba_ring: ReadbackRing,
    nv12_ring: Nv12ReadbackRing,

    // Single dynamic-offset uniform slab (1 upload per frame, ZERO per-frame uniform buffers!)
    uniforms: UniformSlab,

    // Reusable CPU C++20 tessellation arenas
    ribbons_alpha: RibbonMeshBuffer,
    ribbons_additive: RibbonMeshBuffer,

    // Persistent main-scene GPU buffers
    audio_buf: GrowBuffer,
    ribbon_vb_alpha: GrowBuffer,
    ribbon_ib_alpha: GrowBuffer,
    ribbon_vb_add: GrowBuffer,
    ribbon_ib_add: GrowBuffer,
    rect_buf_alpha: GrowBuffer,
    rect_buf_add: GrowBuffer,
    glow_buf_alpha: GrowBuffer,
    glow_buf_add: GrowBuffer,
    particles_buf_alpha: GrowBuffer,
    particles_buf_add: GrowBuffer,
    wires_buf_alpha: GrowBuffer,
    wires_buf_add: GrowBuffer,
    dummy_storage: wgpu::Buffer,
    black_tex: PooledTexture,

    // Persistent sub-scene GPU buffer slots (reused across frames, ZERO sub-scene buffer churn!)
    sub_slots: Vec<SubSceneGpuSlot>,
    // Dedicated post-bloom Studio viewport overlay buffers (zero overwrite hazard with main 2D pass)
    overlay_rect_buf: GrowBuffer,
    overlay_rib_vb: GrowBuffer,
    overlay_rib_ib: GrowBuffer,
    // Cached Swapchain surface tone-map pipeline for native interactive preview windows
    surface_grade_cache: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    // Most recent rendered frame telemetry profile
    last_profile: Option<FrameProfile>,
}

impl GpuRenderer {
    /// Initialize a new `GpuRenderer` with pre-allocated texture pools, uniform slab, and 4-slot rings.
    pub fn new(preference: GpuPreference) -> Result<Self, GpuError> {
        let ctx = GpuContext::new(preference)?;
        let pipelines = BuiltinPipelines::new(&ctx.device);
        let text_image = TextAndImageEngine::new(&ctx.device, &ctx.queue, &pipelines.bgl_globals_2d);
        let mesh_stylize = MeshAndStylizeEngine::new(&ctx.device, &pipelines.bgl_camera_3d);
        let geom_2d = Geom2DEngine::new(&ctx.device, &pipelines.bgl_globals_2d);
        let nle = NleCompositeEngine::new(&ctx.device, &ctx.queue);
        let rt = if ctx.report.supports_ray_query {
            Some(RayTraceEngine::new(&ctx.device)?)
        } else {
            None
        };
        let mut pool = TexturePool::new();
        let d = &ctx.device;

        let rgba_ring = ReadbackRing::new(d, 1920, 1080, 3);
        let nv12_ring = Nv12ReadbackRing::new(d, 1920, 1080, 4);
        let uniforms = UniformSlab::new(d, 128 * 1024);

        let audio_buf = GrowBuffer::new(
            d,
            std::mem::size_of::<AudioGpuFrame>() as u64,
            wgpu::BufferUsages::STORAGE,
            "audio-gpu-frame",
        );
        let ribbon_vb_alpha = GrowBuffer::new(d, 64 * 1024, wgpu::BufferUsages::VERTEX, "ribbon-vb-a");
        let ribbon_ib_alpha = GrowBuffer::new(d, 32 * 1024, wgpu::BufferUsages::INDEX, "ribbon-ib-a");
        let ribbon_vb_add = GrowBuffer::new(d, 2 * 1024 * 1024, wgpu::BufferUsages::VERTEX, "ribbon-vb-add");
        let ribbon_ib_add = GrowBuffer::new(d, 512 * 1024, wgpu::BufferUsages::INDEX, "ribbon-ib-add");
        let rect_buf_alpha = GrowBuffer::new(d, 32 * 1024, wgpu::BufferUsages::STORAGE, "rect-a");
        let rect_buf_add = GrowBuffer::new(d, 32 * 1024, wgpu::BufferUsages::STORAGE, "rect-add");
        let glow_buf_alpha = GrowBuffer::new(d, 16 * 1024, wgpu::BufferUsages::STORAGE, "glow-a");
        let glow_buf_add = GrowBuffer::new(d, 16 * 1024, wgpu::BufferUsages::STORAGE, "glow-add");
        let particles_buf_alpha = GrowBuffer::new(d, 64 * 1024, wgpu::BufferUsages::STORAGE, "pt-a");
        let particles_buf_add = GrowBuffer::new(d, 4 * 1024 * 1024, wgpu::BufferUsages::STORAGE, "pt-add");
        let wires_buf_alpha = GrowBuffer::new(d, 32 * 1024, wgpu::BufferUsages::STORAGE, "wire-a");
        let wires_buf_add = GrowBuffer::new(d, 128 * 1024, wgpu::BufferUsages::STORAGE, "wire-add");

        let dummy_storage = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dummy-storage"),
            size: 256,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let black_tex = pool.acquire(
            d,
            TextureKey {
                width: 1,
                height: 1,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            },
            "black-1x1-hdr",
        );
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &black_tex.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0u8; 8],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );

        let sub_slots = (0..8).map(|_| SubSceneGpuSlot::new(d)).collect();
        let overlay_rect_buf = GrowBuffer::new(d, 4096, wgpu::BufferUsages::STORAGE, "ov-rect");
        let overlay_rib_vb = GrowBuffer::new(d, 16 * 1024, wgpu::BufferUsages::VERTEX, "ov-rib-vb");
        let overlay_rib_ib = GrowBuffer::new(d, 8 * 1024, wgpu::BufferUsages::INDEX, "ov-rib-ib");

        Ok(Self {
            ctx,
            pipelines,
            rt,
            text_image,
            mesh_stylize,
            geom_2d,
            nle,
            custom_shaders: CustomShaderCache::default(),
            custom_passes: Vec::new(),
            pool,
            rgba_ring,
            nv12_ring,
            uniforms,
            ribbons_alpha: RibbonMeshBuffer::with_capacity(4096, 12288),
            ribbons_additive: RibbonMeshBuffer::with_capacity(32768, 98304),
            audio_buf,
            ribbon_vb_alpha,
            ribbon_ib_alpha,
            ribbon_vb_add,
            ribbon_ib_add,
            rect_buf_alpha,
            rect_buf_add,
            glow_buf_alpha,
            glow_buf_add,
            particles_buf_alpha,
            particles_buf_add,
            wires_buf_alpha,
            wires_buf_add,
            dummy_storage,
            black_tex,
            sub_slots,
            overlay_rect_buf,
            overlay_rib_vb,
            overlay_rib_ib,
            surface_grade_cache: None,
            last_profile: None,
        })
    }

    /// Register a custom native `CustomGraphPass` plugin to run on the linear HDR buffer.
    pub fn add_custom_pass(&mut self, pass: Box<dyn CustomGraphPass>) {
        self.custom_passes.push(pass);
    }

    /// Total physical GPU textures allocated over the renderer's lifetime.
    #[inline]
    pub fn pool_allocations(&self) -> u64 {
        self.pool.total_allocations()
    }

    /// Total hardware ray-tracing BLAS builds performed over the renderer's lifetime.
    #[inline]
    pub fn rt_blas_builds(&self) -> u64 {
        self.rt.as_ref().map(|r| r.total_blas_builds()).unwrap_or(0)
    }

    /// Total unique glyphs uploaded into the persistent GPU Glyph Atlas.
    #[inline]
    pub fn glyph_atlas_uploads(&self) -> u64 {
        self.text_image.atlas_uploads()
    }

    /// Most recent `FrameProfile` recorded by any render call (`render_frame`, `render_frame_nv12`,
    /// or `render_frame_to_view`), ready for Studio performance telemetry or `perf_profile` MCP queries.
    #[inline]
    pub fn last_frame_profile(&self) -> Option<FrameProfile> {
        self.last_profile.clone()
    }

    /// Render a single frame directly into an external `wgpu::TextureView` (e.g. a live `winit` Swapchain
    /// surface) with ZERO CPU readback, sharing 100% of the exact Render Graph & 3D LUT pipeline as export.
    ///
    /// Pass `viewport = Some(ViewportPresentOptions { .. })` for aspect-preserving letterbox/pillarbox
    /// scaling and/or targeting a physical sub-rectangle inside a Studio window.
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame_to_view(
        &mut self,
        target_view: &wgpu::TextureView,
        target_format: wgpu::TextureFormat,
        viewport: Option<ViewportPresentOptions>,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &FramePlan,
    ) -> Result<FrameProfile, GpuError> {
        let (_sub, profile) = self.enqueue_frame(
            clock,
            audio,
            plan,
            FrameOutputMode::SurfaceView {
                view: target_view,
                format: target_format,
                viewport,
            },
        )?;
        Ok(profile)
    }

    /// Render a single frame synchronously to sRGB `RGBA8` (PNGs, contact sheets, determinism tests).
    pub fn render_frame(
        &mut self,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &FramePlan,
    ) -> Result<RenderedFrame, GpuError> {
        while self.rgba_ring.in_flight_count() > 0 {
            let _ = self.rgba_ring.pop_oldest(&self.ctx.device)?;
        }
        let _ = self.enqueue_frame(clock, audio, plan, FrameOutputMode::Rgba8)?;
        self.rgba_ring
            .pop_oldest(&self.ctx.device)?
            .ok_or_else(|| GpuError::Readback("expected submitted RGBA8 frame".into()))
    }

    /// Render a single frame synchronously to GPU-packed BT.709 `NV12` (for parity testing).
    pub fn render_frame_nv12(
        &mut self,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &FramePlan,
    ) -> Result<RenderedNv12Frame, GpuError> {
        while self.nv12_ring.in_flight_count() > 0 {
            let _ = self.nv12_ring.pop_oldest_into(&self.ctx.device, Vec::new())?;
        }
        let _ = self.enqueue_frame(clock, audio, plan, FrameOutputMode::Nv12)?;
        let expected = nv12_byte_len(clock.width, clock.height) as usize;
        self.nv12_ring
            .pop_oldest_into(&self.ctx.device, Vec::with_capacity(expected))?
            .ok_or_else(|| GpuError::Readback("expected submitted NV12 frame".into()))
    }

    /// Pure GPU-only pipelined sequence benchmark (NO PCIe readback, NO encoder — measures live
    /// Swapchain preview ceiling on the GPU with parallel lookahead Producer thread!).
    pub fn benchmark_gpu_only_pipelined<P, FA, FL>(
        &mut self,
        base_clock: FrameClock,
        start_frame: u64,
        end_frame_exclusive: u64,
        producer: &P,
        audio_at: FA,
        lyric_at: FL,
    ) -> Result<Vec<FrameProfile>, GpuError>
    where
        P: SceneProducer,
        FA: Fn(u64) -> AudioGpuFrame + Send + Sync,
        FL: Fn(f64) -> Option<vmotion_core::ActiveLyric> + Send + Sync,
    {
        let total = end_frame_exclusive.saturating_sub(start_frame) as usize;
        let mut profiles = Vec::with_capacity(total);
        let mut in_flight: VecDeque<wgpu::SubmissionIndex> = VecDeque::with_capacity(4);
        let (tx, rx) = bounded::<(FrameClock, AudioGpuFrame, FramePlan)>(4);

        std::thread::scope(|s| -> Result<(), GpuError> {
            let prod_handle = s.spawn(move || {
                for frame_idx in start_frame..end_frame_exclusive {
                    let clock = base_clock.at_frame(frame_idx);
                    let audio = audio_at(frame_idx);
                    let lyric = lyric_at(clock.seconds());
                    let plan = producer.evaluate(&EvalContext {
                        clock,
                        audio: &audio,
                        lyric,
                    });
                    if tx.send((clock, audio, plan)).is_err() {
                        break;
                    }
                }
            });

            for (clock, audio, plan) in rx {
                // Keep up to 3 frames in flight on GPU simultaneously!
                if in_flight.len() >= 3
                    && let Some(oldest) = in_flight.pop_front()
                {
                    self.ctx
                        .device
                        .poll(wgpu::PollType::Wait {
                            submission_index: Some(oldest),
                            timeout: None,
                        })
                        .map_err(|e| GpuError::Readback(e.to_string()))?;
                }
                let (sub, prof) =
                    self.enqueue_frame(clock, &audio, &plan, FrameOutputMode::GpuOnly)?;
                profiles.push(prof);
                if let Some(idx) = sub {
                    in_flight.push_back(idx);
                }
            }

            // Wait for final GPU work to finish cleanly.
            self.ctx
                .device
                .poll(wgpu::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                })
                .map_err(|e| GpuError::Readback(e.to_string()))?;
            let _ = prod_handle.join();
            Ok(())
        })?;

        Ok(profiles)
    }

    /// Ultra-fast pipelined GPU NV12 export loop:
    /// - Dedicated lookahead Producer thread evaluates Frame `N+1`/`N+2` concurrently with GPU
    /// - GPU Compute Shader packs linear HDR -> BT.709 NV12 (`3.11 MB` @ 1080p)
    /// - 4-slot `SubmissionIndex` `Nv12ReadbackRing` keeps GPU saturated with zero stalls
    /// - Caller supplies a recycled `Vec<u8>` buffer channel for **ZERO per-frame host allocations**!
    #[allow(clippy::too_many_arguments)]
    pub fn render_sequence_nv12_pipelined<P, S, FA, FL>(
        &mut self,
        base_clock: FrameClock,
        start_frame: u64,
        end_frame_exclusive: u64,
        producer: &P,
        audio_at: FA,
        lyric_at: FL,
        sink: &mut S,
        recycle_rx: &Receiver<Vec<u8>>,
    ) -> Result<Vec<FrameProfile>, Box<dyn std::error::Error + Send + Sync>>
    where
        P: SceneProducer,
        S: Nv12FrameSink,
        FA: Fn(u64) -> AudioGpuFrame + Send + Sync,
        FL: Fn(f64) -> Option<vmotion_core::ActiveLyric> + Send + Sync,
    {
        let total = end_frame_exclusive.saturating_sub(start_frame) as usize;
        let expected_bytes = nv12_byte_len(base_clock.width, base_clock.height) as usize;
        let mut profiles = Vec::with_capacity(total);
        let (tx, rx) = bounded::<(FrameClock, AudioGpuFrame, FramePlan)>(4);

        let take_buf = |rx: &Receiver<Vec<u8>>| -> Vec<u8> {
            rx.try_recv()
                .unwrap_or_else(|_| Vec::with_capacity(expected_bytes))
        };

        std::thread::scope(
            |s| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
                let prod_handle = s.spawn(move || {
                    for frame_idx in start_frame..end_frame_exclusive {
                        let clock = base_clock.at_frame(frame_idx);
                        let audio = audio_at(frame_idx);
                        let lyric = lyric_at(clock.seconds());
                        let plan = producer.evaluate(&EvalContext {
                            clock,
                            audio: &audio,
                            lyric,
                        });
                        if tx.send((clock, audio, plan)).is_err() {
                            break;
                        }
                    }
                });

                for (clock, audio, plan) in rx {
                    if self.nv12_ring.is_full() {
                        let buf = take_buf(recycle_rx);
                        if let Some(done) =
                            self.nv12_ring.pop_oldest_into(&self.ctx.device, buf)?
                        {
                            profiles.push(done.profile.clone());
                            sink.push_nv12(done)?;
                        }
                    }
                    let _ = self.enqueue_frame(clock, &audio, &plan, FrameOutputMode::Nv12)?;
                }

                while self.nv12_ring.in_flight_count() > 0 {
                    let buf = take_buf(recycle_rx);
                    if let Some(done) = self.nv12_ring.pop_oldest_into(&self.ctx.device, buf)? {
                        profiles.push(done.profile.clone());
                        sink.push_nv12(done)?;
                    }
                }

                let _ = prod_handle.join();
                Ok(())
            },
        )?;

        Ok(profiles)
    }

    fn enqueue_frame(
        &mut self,
        clock: FrameClock,
        audio: &AudioGpuFrame,
        plan: &FramePlan,
        output_mode: FrameOutputMode<'_>,
    ) -> Result<(Option<wgpu::SubmissionIndex>, FrameProfile), GpuError> {
        let frame_start = Instant::now();
        let mut pass_timings = Vec::with_capacity(8);

        let w = clock.width;
        let h = clock.height;

        // Pre-reserve uniform slab capacity BEFORE creating bind groups so flush() never reallocates.
        // Note: high-SPP path tracing pushes 1 `RtUniforms` (~480B = 2 slots) per 4-SPP batch!
        let rt_slots = plan
            .ray_trace
            .as_ref()
            .map(|rt| (rt.spp.clamp(1, 256).div_ceil(4) as usize) * 3 + 16)
            .unwrap_or(0);
        let matte_slots: usize = plan
            .matte_groups_2d
            .iter()
            .map(|g| 1 + g.matte_meshes.len() + g.content_meshes.len() + g.content_images.len())
            .sum();
        let estimated_slots = plan.sub_scenes.len() * 2
            + plan.custom_shaders.len()
            + plan.nle_effects.len()
            + plan.image_quads.len()
            + plan.glass_panels.len()
            + plan.filled_meshes_2d.len()
            + matte_slots
            + rt_slots
            + 96;
        self.uniforms
            .reset_for_slots(&self.ctx.device, estimated_slots);
        self.audio_buf
            .write(&self.ctx.device, &self.ctx.queue, bytemuck::bytes_of(audio));

        let hdr_usage = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        let depth_usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let sdr_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;

        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("vmotion-frame-encoder"),
            });

        // Pre-ensure persistent sub-scene buffer slots
        while self.sub_slots.len() < plan.sub_scenes.len() {
            self.sub_slots.push(SubSceneGpuSlot::new(&self.ctx.device));
        }

        // Reserve uniform slab bind groups up front (we recreate only if slab buffer grew, which happens 0x in steady state)
        // First stage all uniforms into `self.uniforms`, then flush once, then record passes!
        // Note: wgpu allows recording bind groups referencing `self.uniforms.buffer()` as long as
        // `self.uniforms` does not reallocate mid-frame. Our initial 128 KB slab holds 512 dynamic uniform slots!
        let bg_globals_2d = make_dyn_single_bg(
            &self.ctx.device,
            &self.pipelines.bgl_globals_2d,
            self.uniforms.buffer(),
            std::mem::size_of::<Globals2DUniform>(),
        );
        let bg_camera_3d = make_dyn_single_bg(
            &self.ctx.device,
            &self.pipelines.bgl_camera_3d,
            self.uniforms.buffer(),
            std::mem::size_of::<CameraUniform>(),
        );

        // 1. Sub-Scenes (rendered into pooled offscreen RGBA16F textures using persistent SubSceneGpuSlots!)
        let sub_start = Instant::now();
        let mut sub_textures: Vec<PooledTexture> = Vec::with_capacity(plan.sub_scenes.len());
        for (slot_idx, sub) in plan.sub_scenes.iter().enumerate() {
            let sub_hdr = self.pool.acquire(
                &self.ctx.device,
                TextureKey {
                    width: sub.width.max(1),
                    height: sub.height.max(1),
                    format: HDR_FORMAT,
                    usage: hdr_usage,
                },
                &sub.name,
            );
            let sub_depth = self.pool.acquire(
                &self.ctx.device,
                TextureKey {
                    width: sub.width.max(1),
                    height: sub.height.max(1),
                    format: DEPTH_FORMAT,
                    usage: depth_usage,
                },
                "sub-depth",
            );

            let arena = decode_into(
                &sub.commands,
                &mut self.ribbons_alpha,
                &mut self.ribbons_additive,
            )?;

            let d = &self.ctx.device;
            let q = &self.ctx.queue;
            let slot = &mut self.sub_slots[slot_idx];
            upload_slices(
                &mut slot.pt_add,
                d,
                q,
                &arena.particle_slices_additive,
                arena.total_particles_additive,
            );
            upload_slices(
                &mut slot.wire_add,
                d,
                q,
                &arena.wire_slices_additive,
                arena.total_wires_additive,
            );
            if !arena.rects_alpha.is_empty() {
                slot.rect_a
                    .write(d, q, bytemuck::cast_slice(&arena.rects_alpha));
            }
            if !arena.glows_additive.is_empty() {
                slot.glow_add
                    .write(d, q, bytemuck::cast_slice(&arena.glows_additive));
            }
            if !self.ribbons_additive.vertices.is_empty() {
                slot.rib_vb
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_additive.vertices));
                slot.rib_ib
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_additive.indices));
            }

            let u2d_off = self.uniforms.push(&Globals2DUniform {
                resolution: [sub.width as f32, sub.height as f32],
                inv_resolution: [1.0 / sub.width.max(1) as f32, 1.0 / sub.height.max(1) as f32],
            });
            let ucam_off = self.uniforms.push(&camera_uniform(sub.width, sub.height, sub.camera));
            let clear = arena.clear_color.unwrap_or(sub.clear_color);

            let bg_pt = make_ro_bg(d, &self.pipelines.bgl_storage_ro, slot.pt_add.buffer());
            let bg_wire = make_ro_bg(d, &self.pipelines.bgl_storage_ro, slot.wire_add.buffer());
            let bg_sdf = make_sdf_bg(
                d,
                &self.pipelines.bgl_sdf_storage,
                if arena.rects_alpha.is_empty() {
                    &self.dummy_storage
                } else {
                    slot.rect_a.buffer()
                },
                if arena.glows_additive.is_empty() {
                    &self.dummy_storage
                } else {
                    slot.glow_add.buffer()
                },
            );

            // Sub-scene 3D pass
            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("sub-3d"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &sub_hdr.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: f64::from(clear.r),
                                g: f64::from(clear.g),
                                b: f64::from(clear.b),
                                a: f64::from(clear.a),
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &sub_depth.view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                if arena.total_wires_additive > 0 {
                    rpass.set_pipeline(&self.pipelines.wireframe_additive);
                    rpass.set_bind_group(0, &bg_camera_3d, &[ucam_off]);
                    rpass.set_bind_group(1, &bg_wire, &[]);
                    rpass.draw(0..6, 0..arena.total_wires_additive as u32);
                }
                if arena.total_particles_additive > 0 {
                    rpass.set_pipeline(&self.pipelines.particles_additive);
                    rpass.set_bind_group(0, &bg_camera_3d, &[ucam_off]);
                    rpass.set_bind_group(1, &bg_pt, &[]);
                    rpass.draw(0..6, 0..arena.total_particles_additive as u32);
                }
            }

            // Sub-scene 2D pass
            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("sub-2d"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &sub_hdr.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                if !arena.glows_additive.is_empty() {
                    rpass.set_pipeline(&self.pipelines.glow_additive);
                    rpass.set_bind_group(0, &bg_globals_2d, &[u2d_off]);
                    rpass.set_bind_group(1, &bg_sdf, &[]);
                    rpass.draw(0..6, 0..arena.glows_additive.len() as u32);
                }
                if !arena.rects_alpha.is_empty() {
                    rpass.set_pipeline(&self.pipelines.rect_alpha);
                    rpass.set_bind_group(0, &bg_globals_2d, &[u2d_off]);
                    rpass.set_bind_group(1, &bg_sdf, &[]);
                    rpass.draw(0..6, 0..arena.rects_alpha.len() as u32);
                }
                if !self.ribbons_additive.indices.is_empty() {
                    rpass.set_pipeline(&self.pipelines.ribbon_additive);
                    rpass.set_bind_group(0, &bg_globals_2d, &[u2d_off]);
                    rpass.set_vertex_buffer(0, slot.rib_vb.buffer().slice(..));
                    rpass.set_index_buffer(
                        slot.rib_ib.buffer().slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    rpass.draw_indexed(0..self.ribbons_additive.indices.len() as u32, 0, 0..1);
                }
            }

            self.pool.release(sub_depth);
            sub_textures.push(sub_hdr);
        }
        if !plan.sub_scenes.is_empty() {
            pass_timings.push(PassTiming {
                name: format!("sub_scenes({})", plan.sub_scenes.len()),
                micros: sub_start.elapsed().as_micros() as u64,
            });
        }

        // 1.5 Optional Hardware Ray Tracing pass (`BLAS`/`TLAS` + WGSL `ray_query` + A-Trous denoiser)
        let mut rt_frame_out = None;
        let mut rt_composite_bind: Option<(wgpu::BindGroup, u32, RtCompositeMode)> = None;
        if let Some(rt_scene) = &plan.ray_trace {
            let rt_start = Instant::now();
            let Some(rt_engine) = self.rt.as_mut() else {
                return Err(GpuError::RayTracingUnsupported {
                    adapter: self.ctx.report.name.clone(),
                    backend: self.ctx.report.backend.clone(),
                    reason: "adapter does not expose Features::EXPERIMENTAL_RAY_QUERY".into(),
                });
            };
            let out = rt_engine.execute(
                &self.ctx.device,
                &self.ctx.queue,
                &mut encoder,
                &mut self.pool,
                &mut self.uniforms,
                self.audio_buf.buffer(),
                clock,
                plan.camera,
                rt_scene,
            )?;

            let (cam_eye_fov, cam_right_aspect, cam_up_near, cam_fwd_far) =
                camera_ray_basis(plan.camera, w, h);
            let aspect = w as f32 / h.max(1) as f32;
            let comp_off = self.uniforms.push(&RtCompositeUniform {
                view_proj: plan.camera.view_proj(aspect).to_cols_array_2d(),
                cam_eye_fov,
                cam_right_aspect,
                cam_up_near,
                cam_fwd_far,
            });
            let comp_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-rt-composite"),
                layout: &rt_engine.bgl_composite,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(
                                std::mem::size_of::<RtCompositeUniform>() as u64,
                            ),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&out.color.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&out.normal_depth.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                ],
            });
            pass_timings.push(PassTiming {
                name: format!(
                    "hardware_rt(inst={},blas_built={})",
                    out.instance_count, out.blas_builds
                ),
                micros: rt_start.elapsed().as_micros() as u64,
            });
            let mode = out.composite_mode;
            rt_composite_bind = Some((comp_bg, comp_off, mode));
            rt_frame_out = Some(out);
        }

        // 2. Decode & C++20-tessellate main scene (zero-copy for particles & wireframes!)
        let decode_start = Instant::now();
        let main_arena = decode_into(
            &plan.main_commands,
            &mut self.ribbons_alpha,
            &mut self.ribbons_additive,
        )?;
        let draw_commands = main_arena.draw_commands;
        let ribbon_vertices =
            self.ribbons_alpha.vertices.len() + self.ribbons_additive.vertices.len();
        let particle_count =
            main_arena.total_particles_alpha + main_arena.total_particles_additive;
        let wireframe_edges = main_arena.total_wires_alpha + main_arena.total_wires_additive;
        pass_timings.push(PassTiming {
            name: "decode_and_cpp_tessellate".into(),
            micros: decode_start.elapsed().as_micros() as u64,
        });

        // 3. Upload main-scene geometry directly from zero-copy slices
        let main_start = Instant::now();
        {
            let d = &self.ctx.device;
            let q = &self.ctx.queue;
            if !self.ribbons_alpha.vertices.is_empty() {
                self.ribbon_vb_alpha
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_alpha.vertices));
                self.ribbon_ib_alpha
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_alpha.indices));
            }
            if !self.ribbons_additive.vertices.is_empty() {
                self.ribbon_vb_add
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_additive.vertices));
                self.ribbon_ib_add
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_additive.indices));
            }
            if !main_arena.rects_alpha.is_empty() {
                self.rect_buf_alpha
                    .write(d, q, bytemuck::cast_slice(&main_arena.rects_alpha));
            }
            if !main_arena.rects_additive.is_empty() {
                self.rect_buf_add
                    .write(d, q, bytemuck::cast_slice(&main_arena.rects_additive));
            }
            if !main_arena.glows_alpha.is_empty() {
                self.glow_buf_alpha
                    .write(d, q, bytemuck::cast_slice(&main_arena.glows_alpha));
            }
            if !main_arena.glows_additive.is_empty() {
                self.glow_buf_add
                    .write(d, q, bytemuck::cast_slice(&main_arena.glows_additive));
            }
            upload_slices(
                &mut self.particles_buf_alpha,
                d,
                q,
                &main_arena.particle_slices_alpha,
                main_arena.total_particles_alpha,
            );
            upload_slices(
                &mut self.particles_buf_add,
                d,
                q,
                &main_arena.particle_slices_additive,
                main_arena.total_particles_additive,
            );
            upload_slices(
                &mut self.wires_buf_alpha,
                d,
                q,
                &main_arena.wire_slices_alpha,
                main_arena.total_wires_alpha,
            );
            upload_slices(
                &mut self.wires_buf_add,
                d,
                q,
                &main_arena.wire_slices_additive,
                main_arena.total_wires_additive,
            );
        }

        // 3.5 Sync 2D image textures, GPU Glyph Atlas & 3D Solid Mesh Raster Scene
        self.text_image
            .sync_images(&self.ctx.device, &self.ctx.queue, &plan.images);
        self.text_image
            .sync_glyphs(&self.ctx.queue, &plan.glyph_bitmaps);
        let text_counts = self.text_image.upload_glyph_instances(
            &self.ctx.device,
            &self.ctx.queue,
            &plan.text_glyphs,
        );
        let prepared_geom2d = self.geom_2d.prepare_frame(
            &self.ctx.device,
            &self.ctx.queue,
            &mut self.uniforms,
            &self.text_image,
            &self.pipelines.linear_sampler,
            &plan.shapes_2d,
            &plan.filled_meshes_2d,
            &plan.matte_groups_2d,
        );
        let bg_geom_shapes = prepared_geom2d.has_shapes.then(|| {
            self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-geom2d-shapes"),
                layout: &self.geom_2d.bgl_shapes,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.geom_2d.shape_buf.buffer().as_entire_binding(),
                }],
            })
        });
        let bg_geom_fill = prepared_geom2d.has_fills.then(|| {
            self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-geom2d-fill"),
                layout: &self.geom_2d.bgl_fill,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: self.uniforms.buffer(),
                        offset: 0,
                        size: NonZeroU64::new(std::mem::size_of::<FillMeshUniform>() as u64),
                    }),
                }],
            })
        });
        let bg_matte_text = prepared_geom2d.has_matte_glyphs.then(|| {
            self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-geom2d-matte-text"),
                layout: &self.text_image.bgl_text,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.geom_2d.matte_glyph_buf.buffer().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&self.text_image.atlas_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                ],
            })
        });

        let prepared_mesh = plan.raster_3d.as_ref().map(|r3d| {
            let prep = self.mesh_stylize.prepare_scene(
                &self.ctx.device,
                &self.ctx.queue,
                plan.camera.eye,
                r3d,
            );
            let scene_off = self.uniforms.push(&prep.scene_uniform);
            let shadow_off = self.uniforms.push(&prep.shadow_uniform);
            let bg_shadow = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-mesh-3d-shadow"),
                layout: &self.mesh_stylize.bgl_shadow,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(std::mem::size_of::<ShadowUniform>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.mesh_stylize.inst_buf.buffer().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.mesh_stylize.skin_vert_buf.buffer().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.mesh_stylize.bone_buf.buffer().as_entire_binding(),
                    },
                ],
            });
            let bg_mesh_scene = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-mesh-3d-scene"),
                layout: &self.mesh_stylize.bgl_mesh_scene,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(std::mem::size_of::<MeshSceneUniform>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.mesh_stylize.mat_buf.buffer().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.mesh_stylize.inst_buf.buffer().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(
                            &self.mesh_stylize.shadow_view,
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(
                            &self.mesh_stylize.shadow_sampler,
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: self.mesh_stylize.skin_vert_buf.buffer().as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 6,
                        resource: self.mesh_stylize.bone_buf.buffer().as_entire_binding(),
                    },
                ],
            });
            (prep, bg_mesh_scene, scene_off, bg_shadow, shadow_off)
        });

        let mut image_entries: Vec<(wgpu::BindGroup, u32, BlendMode, i32)> = plan
            .image_quads
            .iter()
            .map(|q| {
                let off = self.uniforms.push(&ImageQuadUniform {
                    rect: [q.x, q.y, q.width, q.height],
                    uv_rect: [q.uv_min[0], q.uv_min[1], q.uv_max[0], q.uv_max[1]],
                    radii: q.radii,
                    tint: q.tint.to_array(),
                    clip_rect: q.clip_rect,
                });
                let bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bg-image-quad"),
                    layout: &self.text_image.bgl_image,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: self.uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(
                                    std::mem::size_of::<ImageQuadUniform>() as u64,
                                ),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(
                                self.text_image.image_view(q.image_id),
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                    ],
                });
                (bg, off, q.blend, q.layer)
            })
            .collect();
        image_entries.sort_by_key(|e| e.3);

        let bg_text: [Option<wgpu::BindGroup>; 5] = std::array::from_fn(|i| {
            (text_counts[i] > 0).then(|| {
                self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bg-text-blend"),
                    layout: &self.text_image.bgl_text,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.text_image.glyph_bufs[i].buffer().as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(
                                &self.text_image.atlas_view,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                    ],
                })
            })
        });

        let transition_entry = plan.transition.map(|tr| {
            let off = self.uniforms.push(&TransitionUniform {
                params: [tr.progress, tr.intensity, tr.angle_rad, tr.kind as u32 as f32],
                resolution: [w as f32, h as f32, 1.0 / w.max(1) as f32, 1.0 / h.max(1) as f32],
            });
            let bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-transition"),
                layout: &self.text_image.bgl_transition,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(
                                std::mem::size_of::<TransitionUniform>() as u64,
                            ),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(
                            self.text_image.image_view(tr.from_image_id),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(
                            self.text_image.image_view(tr.to_image_id),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                ],
            });
            (bg, off)
        });

        let mut hdr_cur = self.pool.acquire(
            &self.ctx.device,
            TextureKey {
                width: w,
                height: h,
                format: HDR_FORMAT,
                usage: hdr_usage,
            },
            "main-hdr-a",
        );
        let mut hdr_alt = self.pool.acquire(
            &self.ctx.device,
            TextureKey {
                width: w,
                height: h,
                format: HDR_FORMAT,
                usage: hdr_usage,
            },
            "main-hdr-b",
        );
        let main_depth = self.pool.acquire(
            &self.ctx.device,
            TextureKey {
                width: w,
                height: h,
                format: DEPTH_FORMAT,
                usage: depth_usage,
            },
            "main-depth",
        );

        let glass_entries: Vec<(wgpu::BindGroup, u32)> = plan
            .glass_panels
            .iter()
            .map(|gp| {
                let off = self.uniforms.push(&GlassPanelUniform {
                    center_size: [gp.cx, gp.cy, gp.width, gp.height],
                    params: [
                        gp.corner_radius,
                        gp.rotation_rad,
                        gp.blur_radius_px,
                        gp.refraction_px,
                    ],
                    tint: gp.tint.to_array(),
                    border: [
                        gp.border_color.r,
                        gp.border_color.g,
                        gp.border_color.b,
                        gp.border_width,
                    ],
                    resolution: [w as f32, h as f32, 1.0 / w.max(1) as f32, 1.0 / h.max(1) as f32],
                });
                let bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bg-glass-panel"),
                    layout: &self.mesh_stylize.bgl_glass_panel,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: self.uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(
                                    std::mem::size_of::<GlassPanelUniform>() as u64,
                                ),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&hdr_alt.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                    ],
                });
                (bg, off)
            })
            .collect();

        let main_u2d_off = self.uniforms.push(&Globals2DUniform {
            resolution: [w as f32, h as f32],
            inv_resolution: [1.0 / w.max(1) as f32, 1.0 / h.max(1) as f32],
        });
        let main_ucam_off = self.uniforms.push(&camera_uniform(w, h, plan.camera));
        let clear = main_arena.clear_color.unwrap_or(plan.clear_color);

        let d = &self.ctx.device;
        let bg_sdf_alpha = make_sdf_bg(
            d,
            &self.pipelines.bgl_sdf_storage,
            if main_arena.rects_alpha.is_empty() {
                &self.dummy_storage
            } else {
                self.rect_buf_alpha.buffer()
            },
            if main_arena.glows_alpha.is_empty() {
                &self.dummy_storage
            } else {
                self.glow_buf_alpha.buffer()
            },
        );
        let bg_sdf_add = make_sdf_bg(
            d,
            &self.pipelines.bgl_sdf_storage,
            if main_arena.rects_additive.is_empty() {
                &self.dummy_storage
            } else {
                self.rect_buf_add.buffer()
            },
            if main_arena.glows_additive.is_empty() {
                &self.dummy_storage
            } else {
                self.glow_buf_add.buffer()
            },
        );
        let bg_pt_alpha = make_ro_bg(
            d,
            &self.pipelines.bgl_storage_ro,
            self.particles_buf_alpha.buffer(),
        );
        let bg_pt_add = make_ro_bg(
            d,
            &self.pipelines.bgl_storage_ro,
            self.particles_buf_add.buffer(),
        );
        let bg_wire_alpha = make_ro_bg(
            d,
            &self.pipelines.bgl_storage_ro,
            self.wires_buf_alpha.buffer(),
        );
        let bg_wire_add = make_ro_bg(
            d,
            &self.pipelines.bgl_storage_ro,
            self.wires_buf_add.buffer(),
        );

        let card_entries: Vec<(wgpu::BindGroup, u32)> = main_arena
            .cards_3d
            .iter()
            .map(|c| {
                let off = self.uniforms.push(&CardUniform {
                    model: c.model,
                    params: [c.opacity, c.border_width, c.corner_radius, 0.0],
                    border_color: c.border_color,
                });
                let tex_view = sub_textures
                    .get(c.sub_scene_index as usize)
                    .map(|t| &t.view)
                    .unwrap_or(&self.black_tex.view);
                let bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("card-bg"),
                    layout: &self.pipelines.bgl_card_3d,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: self.uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(std::mem::size_of::<CardUniform>() as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(tex_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                    ],
                });
                (bg, off)
            })
            .collect();

        // Optional 2048x2048 Hardware Directional Shadow Depth Pass
        if let Some((prep, _, _, bg_shadow, shadow_off)) = prepared_mesh.as_ref()
            && prep.has_shadow
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow-depth-pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.mesh_stylize.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.mesh_stylize.draw_shadow_calls(
                &mut rpass,
                bg_shadow,
                *shadow_off,
                &prep.main_draws,
                &prep.breakout_draws,
            );
        }

        // Hardware 4x MSAA 3D Mesh Pass when rendering solid architectural meshes without RT backdrop!
        let use_msaa_3d = prepared_mesh
            .as_ref()
            .is_some_and(|(prep, _, _, _, _)| !prep.main_draws.is_empty())
            && rt_composite_bind.is_none();
        if use_msaa_3d {
            let _ = self.mesh_stylize.ensure_msaa_targets(&self.ctx.device, w, h);
            if let Some((prep, bg_mesh, scene_off, _, _)) = prepared_mesh.as_ref() {
                let (msaa_color_view, msaa_depth_view) =
                    self.mesh_stylize.ensure_msaa_targets(&self.ctx.device, w, h);
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("main-3d-msaa4-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: msaa_color_view,
                        depth_slice: None,
                        resolve_target: Some(&hdr_cur.view),
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color {
                                r: f64::from(clear.r),
                                g: f64::from(clear.g),
                                b: f64::from(clear.b),
                                a: f64::from(clear.a),
                            }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: msaa_depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    ..Default::default()
                });
                self.mesh_stylize.draw_calls(
                    &mut rpass,
                    &bg_camera_3d,
                    main_ucam_off,
                    bg_mesh,
                    *scene_off,
                    &prep.main_draws,
                    true,
                );
            }
        }

        // Main 3D pass (cards, wires, particles, RT composite, or non-MSAA mesh fallback)
        let need_main_3d = !use_msaa_3d
            || !card_entries.is_empty()
            || main_arena.total_wires_alpha > 0
            || main_arena.total_wires_additive > 0
            || main_arena.total_particles_alpha > 0
            || main_arena.total_particles_additive > 0;
        if need_main_3d {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main-3d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &hdr_cur.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if use_msaa_3d {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: f64::from(clear.r),
                                g: f64::from(clear.g),
                                b: f64::from(clear.b),
                                a: f64::from(clear.a),
                            })
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &main_depth.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });

            if let (Some(rt_engine), Some((comp_bg, comp_off, mode))) =
                (self.rt.as_ref(), rt_composite_bind.as_ref())
            {
                let pipe = match mode {
                    RtCompositeMode::Backdrop => &rt_engine.pipe_composite_backdrop,
                    RtCompositeMode::Additive => &rt_engine.pipe_composite_additive,
                };
                rpass.set_pipeline(pipe);
                rpass.set_bind_group(0, comp_bg, &[*comp_off]);
                rpass.draw(0..3, 0..1);
            }

            // Non-MSAA fallback when composited over RT backdrop
            if !use_msaa_3d
                && let Some((prep, bg_mesh, scene_off, _, _)) = prepared_mesh.as_ref()
            {
                self.mesh_stylize.draw_calls(
                    &mut rpass,
                    &bg_camera_3d,
                    main_ucam_off,
                    bg_mesh,
                    *scene_off,
                    &prep.main_draws,
                    false,
                );
            }

            if !card_entries.is_empty() {
                rpass.set_pipeline(&self.pipelines.card_3d);
                rpass.set_bind_group(0, &bg_camera_3d, &[main_ucam_off]);
                for (bg, off) in &card_entries {
                    rpass.set_bind_group(1, bg, &[*off]);
                    rpass.draw(0..6, 0..1);
                }
            }
            if main_arena.total_wires_alpha > 0 {
                rpass.set_pipeline(&self.pipelines.wireframe_alpha);
                rpass.set_bind_group(0, &bg_camera_3d, &[main_ucam_off]);
                rpass.set_bind_group(1, &bg_wire_alpha, &[]);
                rpass.draw(0..6, 0..main_arena.total_wires_alpha as u32);
            }
            if main_arena.total_wires_additive > 0 {
                rpass.set_pipeline(&self.pipelines.wireframe_additive);
                rpass.set_bind_group(0, &bg_camera_3d, &[main_ucam_off]);
                rpass.set_bind_group(1, &bg_wire_add, &[]);
                rpass.draw(0..6, 0..main_arena.total_wires_additive as u32);
            }
            if main_arena.total_particles_alpha > 0 {
                rpass.set_pipeline(&self.pipelines.particles_alpha);
                rpass.set_bind_group(0, &bg_camera_3d, &[main_ucam_off]);
                rpass.set_bind_group(1, &bg_pt_alpha, &[]);
                rpass.draw(0..6, 0..main_arena.total_particles_alpha as u32);
            }
            if main_arena.total_particles_additive > 0 {
                rpass.set_pipeline(&self.pipelines.particles_additive);
                rpass.set_bind_group(0, &bg_camera_3d, &[main_ucam_off]);
                rpass.set_bind_group(1, &bg_pt_add, &[]);
                rpass.draw(0..6, 0..main_arena.total_particles_additive as u32);
            }
        }

        // Snapshot 3D HDR scene into `hdr_alt` for frosted & refracted glass backdrop panels
        if !glass_entries.is_empty() {
            encoder.copy_texture_to_texture(
                hdr_cur.texture.as_image_copy(),
                hdr_alt.texture.as_image_copy(),
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }

        // Main 2D pass
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main-2d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &hdr_cur.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });

            // Backdrop video/image quads (`layer < 0`) draw below 2D HUD, glows, and ribbons
            for (bg, off, blend, layer) in &image_entries {
                if *layer < 0 {
                    let pipe = &self.text_image.pipe_image[(*blend as usize).min(4)];
                    rpass.set_pipeline(pipe);
                    rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                    rpass.set_bind_group(1, bg, &[*off]);
                    rpass.draw(0..6, 0..1);
                }
            }

            // Optional GPU Video/Clip Transition backdrop (`WhipPan`, `ZoomPunch`, `HdrFlash`, `GlitchSplit`, `DiagonalWipe`, `CrossDissolve`)
            if let Some((tr_bg, tr_off)) = transition_entry.as_ref() {
                rpass.set_pipeline(&self.text_image.pipe_transition);
                rpass.set_bind_group(0, tr_bg, &[*tr_off]);
                rpass.draw(0..3, 0..1);
            }

            // Frosted & refracted glass backdrop HUD panels (`BackdropGlassRect2D`)
            if !glass_entries.is_empty() {
                rpass.set_pipeline(&self.mesh_stylize.pipe_glass_panel);
                for (g_bg, g_off) in &glass_entries {
                    rpass.set_bind_group(0, g_bg, &[*g_off]);
                    rpass.draw(0..3, 0..1);
                }
            }

            if !main_arena.glows_alpha.is_empty() {
                rpass.set_pipeline(&self.pipelines.glow_alpha);
                rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                rpass.set_bind_group(1, &bg_sdf_alpha, &[]);
                rpass.draw(0..6, 0..main_arena.glows_alpha.len() as u32);
            }
            if !main_arena.glows_additive.is_empty() {
                rpass.set_pipeline(&self.pipelines.glow_additive);
                rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                rpass.set_bind_group(1, &bg_sdf_add, &[]);
                rpass.draw(0..6, 0..main_arena.glows_additive.len() as u32);
            }
            if !main_arena.rects_alpha.is_empty() {
                rpass.set_pipeline(&self.pipelines.rect_alpha);
                rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                rpass.set_bind_group(1, &bg_sdf_alpha, &[]);
                rpass.draw(0..6, 0..main_arena.rects_alpha.len() as u32);
            }
            if !main_arena.rects_additive.is_empty() {
                rpass.set_pipeline(&self.pipelines.rect_additive);
                rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                rpass.set_bind_group(1, &bg_sdf_add, &[]);
                rpass.draw(0..6, 0..main_arena.rects_additive.len() as u32);
            }
            // Triangulated SVG/Path fills (`FilledMesh2D`) then precision analytic GPU SDF 2D Shapes (`Shape2D`)
            if let Some(bg_fill) = bg_geom_fill.as_ref() {
                self.geom_2d.draw_fills(
                    &mut rpass,
                    &bg_globals_2d,
                    main_u2d_off,
                    bg_fill,
                    &prepared_geom2d.main_fills,
                );
            }
            if let Some(bg_shapes) = bg_geom_shapes.as_ref() {
                self.geom_2d.draw_shapes(
                    &mut rpass,
                    &bg_globals_2d,
                    main_u2d_off,
                    bg_shapes,
                    &prepared_geom2d.main_shapes,
                );
            }
            if !self.ribbons_alpha.indices.is_empty() {
                rpass.set_pipeline(&self.pipelines.ribbon_alpha);
                rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                rpass.set_vertex_buffer(0, self.ribbon_vb_alpha.buffer().slice(..));
                rpass.set_index_buffer(
                    self.ribbon_ib_alpha.buffer().slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                rpass.draw_indexed(0..self.ribbons_alpha.indices.len() as u32, 0, 0..1);
            }
            if !self.ribbons_additive.indices.is_empty() {
                rpass.set_pipeline(&self.pipelines.ribbon_additive);
                rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                rpass.set_vertex_buffer(0, self.ribbon_vb_add.buffer().slice(..));
                rpass.set_index_buffer(
                    self.ribbon_ib_add.buffer().slice(..),
                    wgpu::IndexFormat::Uint32,
                );
                rpass.draw_indexed(0..self.ribbons_additive.indices.len() as u32, 0, 0..1);
            }
            // Foreground overlay/PiP image quads (`layer >= 0`) draw above 2D shapes and below text
            for (bg, off, blend, layer) in &image_entries {
                if *layer >= 0 {
                    let pipe = &self.text_image.pipe_image[(*blend as usize).min(4)];
                    rpass.set_pipeline(pipe);
                    rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                    rpass.set_bind_group(1, bg, &[*off]);
                    rpass.draw(0..6, 0..1);
                }
            }
            for i in 0..5 {
                if let Some(bg) = bg_text[i].as_ref() {
                    rpass.set_pipeline(&self.text_image.pipe_text[i]);
                    rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                    rpass.set_bind_group(1, bg, &[]);
                    rpass.draw(0..6, 0..text_counts[i]);
                }
            }
        }

        // 2D Track Matte Groups (`MatteGroup2D`: Alpha Matte, Inverted Matte, Text-as-Mask, Video-in-Shape!)
        if !prepared_geom2d.matte_groups.is_empty() {
            let matte_tex = self.pool.acquire(
                &self.ctx.device,
                TextureKey {
                    width: w,
                    height: h,
                    format: HDR_FORMAT,
                    usage: hdr_usage,
                },
                "geom2d-matte-mask",
            );
            let content_tex = self.pool.acquire(
                &self.ctx.device,
                TextureKey {
                    width: w,
                    height: h,
                    format: HDR_FORMAT,
                    usage: hdr_usage,
                },
                "geom2d-matte-content",
            );
            let bg_matte_comp = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-matte-composite"),
                layout: &self.geom_2d.bgl_matte,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(
                                std::mem::size_of::<MatteCompositeUniform>() as u64,
                            ),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&content_tex.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&matte_tex.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                ],
            });

            for grp in &prepared_geom2d.matte_groups {
                // Pass A: Render matte shapes, filled paths & Text-as-Mask glyphs into `matte_tex`
                {
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("matte-mask-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &matte_tex.view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    if let Some(bg_shapes) = bg_geom_shapes.as_ref() {
                        self.geom_2d.draw_shapes(
                            &mut rpass,
                            &bg_globals_2d,
                            main_u2d_off,
                            bg_shapes,
                            &grp.matte_shapes,
                        );
                    }
                    if let Some(bg_fill) = bg_geom_fill.as_ref() {
                        self.geom_2d.draw_fills(
                            &mut rpass,
                            &bg_globals_2d,
                            main_u2d_off,
                            bg_fill,
                            &grp.matte_fills,
                        );
                    }
                    if let Some(bg_mt) = bg_matte_text.as_ref() {
                        for run in &grp.matte_glyphs {
                            rpass.set_pipeline(&self.text_image.pipe_text[(run.blend as usize).min(4)]);
                            rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                            rpass.set_bind_group(1, bg_mt, &[]);
                            rpass.draw(0..6, run.range.clone());
                        }
                    }
                }

                // Pass B: Render content images, shapes, fills & glyphs into `content_tex`
                {
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("matte-content-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &content_tex.view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    for (bg, off, blend) in &grp.content_images {
                        let pipe = &self.text_image.pipe_image[(*blend as usize).min(4)];
                        rpass.set_pipeline(pipe);
                        rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                        rpass.set_bind_group(1, bg, &[*off]);
                        rpass.draw(0..6, 0..1);
                    }
                    if let Some(bg_shapes) = bg_geom_shapes.as_ref() {
                        self.geom_2d.draw_shapes(
                            &mut rpass,
                            &bg_globals_2d,
                            main_u2d_off,
                            bg_shapes,
                            &grp.content_shapes,
                        );
                    }
                    if let Some(bg_fill) = bg_geom_fill.as_ref() {
                        self.geom_2d.draw_fills(
                            &mut rpass,
                            &bg_globals_2d,
                            main_u2d_off,
                            bg_fill,
                            &grp.content_fills,
                        );
                    }
                    if let Some(bg_mt) = bg_matte_text.as_ref() {
                        for run in &grp.content_glyphs {
                            rpass.set_pipeline(&self.text_image.pipe_text[(run.blend as usize).min(4)]);
                            rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                            rpass.set_bind_group(1, bg_mt, &[]);
                            rpass.draw(0..6, run.range.clone());
                        }
                    }
                }

                // Pass C: Sub-pixel anti-aliased composite `content * matte` onto `hdr_cur`
                {
                    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("matte-composite-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &hdr_cur.view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        ..Default::default()
                    });
                    rpass.set_pipeline(&self.geom_2d.pipe_matte);
                    rpass.set_bind_group(0, &bg_matte_comp, &[grp.invert_uniform_off]);
                    rpass.draw(0..3, 0..1);
                }
            }

            self.pool.release(matte_tex);
            self.pool.release(content_tex);
        }

        // Matte-Breakout 3D Foreground Pass (`layer > 0`): renders 3D canisters/weapons/crystals
        // physically protruding OVER 2D letterbox bars and inner matte strips with a clean depth buffer!
        if let Some((prep, bg_mesh, scene_off, _, _)) = prepared_mesh.as_ref()
            && !prep.breakout_draws.is_empty()
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("matte-breakout-3d-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &hdr_cur.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &main_depth.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.mesh_stylize.draw_calls(
                &mut rpass,
                &bg_camera_3d,
                main_ucam_off,
                bg_mesh,
                *scene_off,
                &prep.breakout_draws,
                false,
            );
        }

        self.pool.release(main_depth);
        pass_timings.push(PassTiming {
            name: "main_scene_hdr".into(),
            micros: main_start.elapsed().as_micros() as u64,
        });

        // 3.7 Optional NLE GPU Composite Passes (Chroma Key + Spill Suppression + Vector Mask + RGB/Luma Curves + HSL Qualifier)
        if !plan.nle_effects.is_empty() {
            let nle_start = Instant::now();
            let prepared_nle = self.nle.prepare_effects(
                &self.ctx.device,
                &self.ctx.queue,
                &mut self.uniforms,
                &plan.nle_effects,
                w,
                h,
            );
            let nle_count = prepared_nle.len();
            for eff in prepared_nle {
                let bg_nle = self.nle.make_bind_group(
                    &self.ctx.device,
                    self.uniforms.buffer(),
                    &hdr_cur.view,
                    eff.source_image_id,
                    &self.text_image,
                    &self.pipelines.linear_sampler,
                );
                encode_fullscreen_pass(
                    &mut encoder,
                    &hdr_alt.view,
                    &self.nle.pipe_nle,
                    &bg_nle,
                    eff.uniform_off,
                    None,
                );
                std::mem::swap(&mut hdr_cur, &mut hdr_alt);
            }
            if nle_count > 0 {
                pass_timings.push(PassTiming {
                    name: format!("nle_composite({nle_count})"),
                    micros: nle_start.elapsed().as_micros() as u64,
                });
            }
        }

        // 3.8 Iconic PV Stylized GPU Post-Process Pass (Quadtree Mosaic, Halftone, Radial/Dir Motion Blur, Halation, Grain)
        if plan.pv_stylize.is_active() {
            let st_start = Instant::now();
            let s = plan.pv_stylize;
            let st_off = self.uniforms.push(&PvStylizeUniform {
                quadtree: [
                    s.quadtree_strength,
                    s.quadtree_max_block_px,
                    s.quadtree_edge_threshold,
                    s.quadtree_grid_opacity,
                ],
                halftone: [
                    s.halftone_strength,
                    s.halftone_cell_px,
                    s.halftone_angle_rad,
                    ((clock.frame ^ clock.seed) % 9973) as f32,
                ],
                motion_blur: [
                    s.radial_blur_strength,
                    s.radial_blur_center[0],
                    s.radial_blur_center[1],
                    s.halation_strength,
                ],
                dir_grain: [
                    s.directional_blur_vec[0],
                    s.directional_blur_vec[1],
                    s.film_grain,
                    0.0,
                ],
                resolution: [w as f32, h as f32, 1.0 / w.max(1) as f32, 1.0 / h.max(1) as f32],
            });
            let bg_st = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("bg-pv-stylize"),
                layout: &self.mesh_stylize.bgl_stylize,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(std::mem::size_of::<PvStylizeUniform>() as u64),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&hdr_cur.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                ],
            });
            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pv-stylize-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &hdr_alt.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                rpass.set_pipeline(&self.mesh_stylize.pipe_pv_stylize);
                rpass.set_bind_group(0, &bg_st, &[st_off]);
                rpass.draw(0..3, 0..1);
            }
            std::mem::swap(&mut hdr_cur, &mut hdr_alt);
            pass_timings.push(PassTiming {
                name: "pv_stylize".into(),
                micros: st_start.elapsed().as_micros() as u64,
            });
        }

        // 4. Custom AI WGSL passes
        for custom in &plan.custom_shaders {
            let cs_start = Instant::now();
            let pipeline = self.custom_shaders.get_or_compile(
                &self.ctx.device,
                &self.pipelines.bgl_custom_wgsl,
                &custom.id,
                &custom.wgsl_source,
            )?;
            let uni_off = self.uniforms.push(&CustomShaderUniforms {
                resolution: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
                clock: [
                    clock.seconds() as f32,
                    clock.frame as f32,
                    clock.fps.as_f64() as f32,
                    clock.seed as f32,
                ],
                user: custom.uniforms,
            });
            let bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&custom.id),
                layout: &self.pipelines.bgl_custom_wgsl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: self.uniforms.buffer(),
                            offset: 0,
                            size: NonZeroU64::new(
                                std::mem::size_of::<CustomShaderUniforms>() as u64
                            ),
                        }),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&hdr_cur.view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: self.audio_buf.buffer().as_entire_binding(),
                    },
                ],
            });
            encode_fullscreen_pass(&mut encoder, &hdr_alt.view, pipeline, &bg, uni_off, None);
            std::mem::swap(&mut hdr_cur, &mut hdr_alt);
            pass_timings.push(PassTiming {
                name: format!("custom_wgsl:{}", custom.id),
                micros: cs_start.elapsed().as_micros() as u64,
            });
        }

        // 5. Native `CustomGraphPass` plugins
        for pass in &mut self.custom_passes {
            let p_start = Instant::now();
            let p_ctx = GraphPassContext {
                device: &self.ctx.device,
                queue: &self.ctx.queue,
                clock,
                input_view: &hdr_cur.view,
                output_view: &hdr_alt.view,
                sampler: &self.pipelines.linear_sampler,
                audio_buffer: self.audio_buf.buffer(),
            };
            pass.execute(&mut encoder, &p_ctx)?;
            std::mem::swap(&mut hdr_cur, &mut hdr_alt);
            pass_timings.push(PassTiming {
                name: format!("plugin_pass:{}", pass.name()),
                micros: p_start.elapsed().as_micros() as u64,
            });
        }

        // 6. Water reflection pass
        if plan.water.enabled {
            let w_start = Instant::now();
            let off = self.uniforms.push(&PostUniform::simple(
                [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
                [
                    clock.seconds() as f32,
                    clock.frame as f32,
                    plan.water.horizon_y,
                    plan.water.ripple_strength,
                ],
                [
                    plan.water.ripple_frequency,
                    plan.water.reflectivity,
                    0.0,
                    0.0,
                ],
            ));
            let bg = self.make_post_bg(&hdr_cur.view, &self.black_tex.view);
            encode_fullscreen_pass(
                &mut encoder,
                &hdr_alt.view,
                &self.pipelines.water_reflect,
                &bg,
                off,
                None,
            );
            std::mem::swap(&mut hdr_cur, &mut hdr_alt);
            pass_timings.push(PassTiming {
                name: "water_reflection".into(),
                micros: w_start.elapsed().as_micros() as u64,
            });
        }

        // 7. Dual-Filter Kawase HDR Bloom Pyramid
        let mut bloom_mips: Vec<PooledTexture> = Vec::new();
        if plan.bloom.enabled && plan.bloom.intensity > 0.0001 {
            let b_start = Instant::now();
            let levels = plan.bloom.mip_levels.clamp(1, 5) as usize;
            let mut mw = (w / 2).max(1);
            let mut mh = (h / 2).max(1);
            for _ in 0..levels {
                bloom_mips.push(self.pool.acquire(
                    &self.ctx.device,
                    TextureKey {
                        width: mw,
                        height: mh,
                        format: HDR_FORMAT,
                        usage: hdr_usage,
                    },
                    "bloom-mip",
                ));
                mw = (mw / 2).max(1);
                mh = (mh / 2).max(1);
            }

            let off0 = self.uniforms.push(&PostUniform::simple(
                [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
                [
                    clock.seconds() as f32,
                    clock.frame as f32,
                    plan.bloom.threshold,
                    plan.bloom.soft_knee,
                ],
                [0.0; 4],
            ));
            let bg0 = self.make_post_bg(&hdr_cur.view, &self.black_tex.view);
            encode_fullscreen_pass(
                &mut encoder,
                &bloom_mips[0].view,
                &self.pipelines.bloom_extract,
                &bg0,
                off0,
                None,
            );

            for i in 1..levels {
                let sw = bloom_mips[i - 1].key.width as f32;
                let sh = bloom_mips[i - 1].key.height as f32;
                let off = self.uniforms.push(&PostUniform::simple(
                    [sw, sh, 1.0 / sw, 1.0 / sh],
                    [0.0; 4],
                    [0.0; 4],
                ));
                let bg = self.make_post_bg(&bloom_mips[i - 1].view, &self.black_tex.view);
                encode_fullscreen_pass(
                    &mut encoder,
                    &bloom_mips[i].view,
                    &self.pipelines.bloom_downsample,
                    &bg,
                    off,
                    None,
                );
            }

            for i in (1..levels).rev() {
                let sw = bloom_mips[i].key.width as f32;
                let sh = bloom_mips[i].key.height as f32;
                let off = self.uniforms.push(&PostUniform::simple(
                    [sw, sh, 1.0 / sw, 1.0 / sh],
                    [0.0, 0.0, 1.25, 0.0],
                    [0.0; 4],
                ));
                let bg = self.make_post_bg(&bloom_mips[i].view, &self.black_tex.view);
                encode_fullscreen_pass(
                    &mut encoder,
                    &bloom_mips[i - 1].view,
                    &self.pipelines.bloom_upsample_add,
                    &bg,
                    off,
                    Some(wgpu::LoadOp::Load),
                );
            }

            pass_timings.push(PassTiming {
                name: format!("hdr_bloom({levels}_mips)"),
                micros: b_start.elapsed().as_micros() as u64,
            });
        }

        // 7.5 Optional Interactive Studio Viewport Overlay (selection bboxes, safe guides, Canvas Inbox strokes/box)
        if let Some(overlay) = plan.viewport_overlay.as_ref()
            && overlay.is_active()
        {
            let ov_start = Instant::now();
            let mut ov_stream = DrawStream::with_byte_capacity(4096);
            append_viewport_overlay(overlay, w as f32, h as f32, &mut ov_stream);
            let ov_arena = decode_into(
                &ov_stream,
                &mut self.ribbons_alpha,
                &mut self.ribbons_additive,
            )?;
            let d = &self.ctx.device;
            let q = &self.ctx.queue;
            if !ov_arena.rects_alpha.is_empty() {
                self.overlay_rect_buf
                    .write(d, q, bytemuck::cast_slice(&ov_arena.rects_alpha));
            }
            if !self.ribbons_alpha.vertices.is_empty() {
                self.overlay_rib_vb
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_alpha.vertices));
                self.overlay_rib_ib
                    .write(d, q, bytemuck::cast_slice(&self.ribbons_alpha.indices));
            }
            let bg_ov_sdf = make_sdf_bg(
                d,
                &self.pipelines.bgl_sdf_storage,
                if ov_arena.rects_alpha.is_empty() {
                    &self.dummy_storage
                } else {
                    self.overlay_rect_buf.buffer()
                },
                &self.dummy_storage,
            );
            {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("viewport-overlay-pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &hdr_cur.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                if !ov_arena.rects_alpha.is_empty() {
                    rpass.set_pipeline(&self.pipelines.rect_alpha);
                    rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                    rpass.set_bind_group(1, &bg_ov_sdf, &[]);
                    rpass.draw(0..6, 0..ov_arena.rects_alpha.len() as u32);
                }
                if !self.ribbons_alpha.indices.is_empty() {
                    rpass.set_pipeline(&self.pipelines.ribbon_alpha);
                    rpass.set_bind_group(0, &bg_globals_2d, &[main_u2d_off]);
                    rpass.set_vertex_buffer(0, self.overlay_rib_vb.buffer().slice(..));
                    rpass.set_index_buffer(
                        self.overlay_rib_ib.buffer().slice(..),
                        wgpu::IndexFormat::Uint32,
                    );
                    rpass.draw_indexed(0..self.ribbons_alpha.indices.len() as u32, 0, 0..1);
                }
            }
            pass_timings.push(PassTiming {
                name: "viewport_overlay".into(),
                micros: ov_start.elapsed().as_micros() as u64,
            });
        }

        // 8. Final output pass (Bloom + 3-Way Color Grading + Hardware 3D LUT + Tone Map -> RGBA8 or BT.709 NV12)
        let grade_start = Instant::now();
        let bloom_view = bloom_mips
            .first()
            .map(|t| &t.view)
            .unwrap_or(&self.black_tex.view);
        let (lut_view, lut_strength, lut_size_f32) = self.text_image.sync_lut_3d(
            &self.ctx.device,
            &self.ctx.queue,
            plan.grade.lut_3d.as_ref(),
        );
        let c3 = plan.grade.color_3way;
        let grade_off = self.uniforms.push(&PostUniform {
            resolution: [w as f32, h as f32, 1.0 / w as f32, 1.0 / h as f32],
            p0: [
                clock.seconds() as f32,
                clock.frame as f32,
                plan.grade.exposure,
                if plan.bloom.enabled {
                    plan.bloom.intensity
                } else {
                    0.0
                },
            ],
            p1: [
                plan.grade.scanlines,
                plan.grade.chromatic_aberration_px,
                plan.grade.vignette,
                plan.grade.tonemap as f32,
            ],
            lift_contrast: [c3.lift[0], c3.lift[1], c3.lift[2], c3.contrast],
            gamma_sat: [c3.gamma[0], c3.gamma[1], c3.gamma[2], c3.saturation],
            gain_temp: [c3.gain[0], c3.gain[1], c3.gain[2], c3.temperature],
            tint_lut: [c3.tint, lut_strength, lut_size_f32, 0.0],
        });

        let mut rgba_slot = None;
        let mut nv12_slot = None;
        let mut sdr_out_opt = None;

        match output_mode {
            FrameOutputMode::GpuOnly | FrameOutputMode::Rgba8 => {
                let sdr_out = self.pool.acquire(
                    &self.ctx.device,
                    TextureKey {
                        width: w,
                        height: h,
                        format: SDR_FORMAT,
                        usage: sdr_usage,
                    },
                    "sdr-output",
                );
                let grade_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("grade-rgba-bg"),
                    layout: &self.pipelines.bgl_grade_rgba,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: self.uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(std::mem::size_of::<PostUniform>() as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&hdr_cur.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(bloom_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(lut_view),
                        },
                    ],
                });
                encode_fullscreen_pass(
                    &mut encoder,
                    &sdr_out.view,
                    &self.pipelines.grade_tonemap,
                    &grade_bg,
                    grade_off,
                    None,
                );
                if matches!(output_mode, FrameOutputMode::Rgba8) {
                    rgba_slot = Some(self.rgba_ring.encode_copy(
                        &self.ctx.device,
                        &mut encoder,
                        &sdr_out.texture,
                        w,
                        h,
                    )?);
                }
                sdr_out_opt = Some(sdr_out);
            }
            FrameOutputMode::SurfaceView {
                view,
                format,
                viewport,
            } => {
                let needs_rebuild = self
                    .surface_grade_cache
                    .as_ref()
                    .map(|(f, _)| *f != format)
                    .unwrap_or(true);
                if needs_rebuild {
                    let pipe = self
                        .pipelines
                        .create_grade_pipeline_for_format(&self.ctx.device, format);
                    self.surface_grade_cache = Some((format, pipe));
                }
                let grade_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("surface-grade-bg"),
                    layout: &self.pipelines.bgl_grade_rgba,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: self.uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(std::mem::size_of::<PostUniform>() as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&hdr_cur.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(bloom_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(lut_view),
                        },
                    ],
                });
                let pipe = &self.surface_grade_cache.as_ref().unwrap().1;
                if let Some(opts) = viewport {
                    encode_surface_present_pass(
                        &mut encoder,
                        view,
                        pipe,
                        &grade_bg,
                        grade_off,
                        w,
                        h,
                        opts,
                    );
                } else {
                    encode_fullscreen_pass(&mut encoder, view, pipe, &grade_bg, grade_off, None);
                }
            }
            FrameOutputMode::Nv12 => {
                let (slot_idx, nv12_gpu_buf) =
                    self.nv12_ring.acquire_slot(&self.ctx.device, w, h)?;
                let nv12_bg = self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("grade-nv12-bg"),
                    layout: &self.pipelines.bgl_grade_nv12,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: self.uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(std::mem::size_of::<PostUniform>() as u64),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&hdr_cur.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(bloom_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(
                                &self.pipelines.linear_sampler,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: nv12_gpu_buf.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(lut_view),
                        },
                    ],
                });
                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("grade-nv12-compute"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipelines.grade_nv12);
                    cpass.set_bind_group(0, &nv12_bg, &[grade_off]);
                    // Each thread produces 4x2 pixels; workgroup is 16x8 threads = 64x16 pixels!
                    cpass.dispatch_workgroups(w.div_ceil(64), h.div_ceil(16), 1);
                }
                self.nv12_ring.encode_copy(&mut encoder, slot_idx);
                nv12_slot = Some(slot_idx);
            }
        }

        // Flush ALL staged uniforms for the entire frame in ONE `queue.write_buffer()` call!
        self.uniforms.flush(&self.ctx.device, &self.ctx.queue);
        let submission = self.ctx.queue.submit(Some(encoder.finish()));

        // Recycle all pooled VRAM textures immediately after command submission.
        if let Some(sdr_out) = sdr_out_opt {
            self.pool.release(sdr_out);
        }
        self.pool.release(hdr_cur);
        self.pool.release(hdr_alt);
        if let Some(rt_out) = rt_frame_out {
            self.pool.release(rt_out.color);
            self.pool.release(rt_out.normal_depth);
        }
        for t in bloom_mips {
            self.pool.release(t);
        }
        for t in sub_textures {
            self.pool.release(t);
        }

        pass_timings.push(PassTiming {
            name: "grade_and_submit".into(),
            micros: grade_start.elapsed().as_micros() as u64,
        });

        let profile = FrameProfile {
            frame: clock.frame,
            total_micros: frame_start.elapsed().as_micros() as u64,
            draw_commands,
            ribbon_vertices,
            particle_count,
            wireframe_edges,
            passes: pass_timings,
        };
        self.last_profile = Some(profile.clone());

        if let Some(slot_idx) = rgba_slot {
            self.rgba_ring
                .mark_submitted(slot_idx, submission.clone(), clock.frame, profile.clone());
        }
        if let Some(slot_idx) = nv12_slot {
            self.nv12_ring
                .mark_submitted(slot_idx, submission.clone(), clock.frame, profile.clone());
        }

        Ok((submission, profile))
    }

    fn make_post_bg(
        &self,
        tex_a: &wgpu::TextureView,
        tex_b: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        self.ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post-bg"),
            layout: &self.pipelines.bgl_postfx,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: self.uniforms.buffer(),
                        offset: 0,
                        size: NonZeroU64::new(std::mem::size_of::<PostUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(tex_a),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(tex_b),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.pipelines.linear_sampler),
                },
            ],
        })
    }
}

fn make_dyn_single_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    slab: &wgpu::Buffer,
    struct_bytes: usize,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("dyn-uniform-bg"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: slab,
                offset: 0,
                size: NonZeroU64::new(struct_bytes as u64),
            }),
        }],
    })
}

fn camera_uniform(width: u32, height: u32, camera: Camera3D) -> CameraUniform {
    let aspect = width as f32 / height.max(1) as f32;
    let focal_px = (height as f32 * 0.5) / (camera.fov_y_deg.to_radians() * 0.5).tan().max(1e-4);
    CameraUniform {
        view_proj: camera.view_proj(aspect).to_cols_array_2d(),
        resolution: [width as f32, height as f32],
        inv_resolution: [1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32],
        focal_px,
        _pad: [0.0; 3],
    }
}

fn make_sdf_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    rects: &wgpu::Buffer,
    glows: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bg-sdf"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: rects.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: glows.as_entire_binding(),
            },
        ],
    })
}

fn make_ro_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("bg-ro"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buf.as_entire_binding(),
        }],
    })
}

fn encode_fullscreen_pass(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bg: &wgpu::BindGroup,
    dyn_offset: u32,
    load_op: Option<wgpu::LoadOp<wgpu::Color>>,
) {
    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("fullscreen-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: load_op.unwrap_or(wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)),
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    rpass.set_pipeline(pipeline);
    rpass.set_bind_group(0, bg, &[dyn_offset]);
    rpass.draw(0..3, 0..1);
}

#[allow(clippy::too_many_arguments)]
fn encode_surface_present_pass(
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    pipeline: &wgpu::RenderPipeline,
    bg: &wgpu::BindGroup,
    dyn_offset: u32,
    src_w: u32,
    src_h: u32,
    opts: ViewportPresentOptions,
) {
    let surf_w = opts.surface_width.max(1);
    let surf_h = opts.surface_height.max(1);
    let [dx, dy, dw, dh] = if let Some([rx, ry, rw, rh]) = opts.sub_rect {
        let cx = rx.min(surf_w);
        let cy = ry.min(surf_h);
        let cw = rw.min(surf_w.saturating_sub(cx));
        let ch = rh.min(surf_h.saturating_sub(cy));
        [cx as f32, cy as f32, cw as f32, ch as f32]
    } else {
        [0.0, 0.0, surf_w as f32, surf_h as f32]
    };

    let [vx, vy, vw, vh] = if opts.preserve_aspect {
        compute_letterbox_viewport(src_w, src_h, [dx, dy, dw, dh])
    } else {
        [dx, dy, dw, dh]
    };

    let load = if opts.clear_surface {
        wgpu::LoadOp::Clear(wgpu::Color {
            r: f64::from(opts.clear_color[0]),
            g: f64::from(opts.clear_color[1]),
            b: f64::from(opts.clear_color[2]),
            a: f64::from(opts.clear_color[3]),
        })
    } else {
        wgpu::LoadOp::Load
    };

    let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("surface-present-pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    });

    if vw >= 1.0 && vh >= 1.0 {
        let sx = (vx.floor().max(0.0) as u32).min(surf_w.saturating_sub(1));
        let sy = (vy.floor().max(0.0) as u32).min(surf_h.saturating_sub(1));
        let sw = (vw.ceil().max(1.0) as u32).min(surf_w.saturating_sub(sx));
        let sh = (vh.ceil().max(1.0) as u32).min(surf_h.saturating_sub(sy));
        if sw > 0 && sh > 0 {
            rpass.set_viewport(vx, vy, vw, vh, 0.0, 1.0);
            rpass.set_scissor_rect(sx, sy, sw, sh);
            rpass.set_pipeline(pipeline);
            rpass.set_bind_group(0, bg, &[dyn_offset]);
            rpass.draw(0..3, 0..1);
        }
    }
}

fn append_viewport_overlay(overlay: &ViewportOverlay, w: f32, h: f32, stream: &mut DrawStream) {
    use glam::Vec2;

    // 1. Broadcast Action/Title Safe Area Guides & Center Crosshair
    if overlay.safe_guides.enabled {
        let g = overlay.safe_guides;
        let col = HdrColor::new(g.color[0], g.color[1], g.color[2], g.color[3]);
        for margin in [g.action_margin, g.title_margin] {
            let m = margin.clamp(0.0, 0.45);
            if m > 1e-4 {
                let x0 = w * m;
                let y0 = h * m;
                let x1 = w * (1.0 - m);
                let y1 = h * (1.0 - m);
                stream.polyline(
                    &[
                        Vec2::new(x0, y0),
                        Vec2::new(x1, y0),
                        Vec2::new(x1, y1),
                        Vec2::new(x0, y1),
                    ],
                    1.25,
                    0.75,
                    col,
                    col,
                    BlendMode::Alpha,
                    true,
                );
            }
        }
        if g.show_center_cross {
            let cx = w * 0.5;
            let cy = h * 0.5;
            let arm = (w.min(h) * 0.025).clamp(8.0, 24.0);
            stream.polyline(
                &[Vec2::new(cx - arm, cy), Vec2::new(cx + arm, cy)],
                1.25,
                0.75,
                col,
                col,
                BlendMode::Alpha,
                false,
            );
            stream.polyline(
                &[Vec2::new(cx, cy - arm), Vec2::new(cx, cy + arm)],
                1.25,
                0.75,
                col,
                col,
                BlendMode::Alpha,
                false,
            );
        }
    }

    // 2. Selection Bounding Boxes + Optional Canvas Inbox Marquee Box
    let mut draw_box = |bx: vmotion_core::SelectionBoxOverlay| {
        let [rx, ry, rw, rh] = bx.rect;
        if rw <= 0.5 || rh <= 0.5 {
            return;
        }
        stream.rounded_rect(RoundedRect2D {
            x: rx,
            y: ry,
            width: rw,
            height: rh,
            radii: [0.0; 4],
            fill: bx.fill_color,
            stroke: bx.color,
            stroke_width: bx.stroke_width.max(1.0),
            feather_px: 0.75,
            blend: BlendMode::Alpha as u32,
            _pad: 0,
        });
        if bx.show_handles {
            let hs = (bx.stroke_width * 3.5).clamp(6.0, 12.0);
            let half = hs * 0.5;
            let pts = [
                (rx, ry),
                (rx + rw * 0.5, ry),
                (rx + rw, ry),
                (rx + rw, ry + rh * 0.5),
                (rx + rw, ry + rh),
                (rx + rw * 0.5, ry + rh),
                (rx, ry + rh),
                (rx, ry + rh * 0.5),
            ];
            for (hx, hy) in pts {
                stream.rounded_rect(RoundedRect2D {
                    x: hx - half,
                    y: hy - half,
                    width: hs,
                    height: hs,
                    radii: [1.5; 4],
                    fill: [1.0, 1.0, 1.0, bx.color[3]],
                    stroke: bx.color,
                    stroke_width: 1.25,
                    feather_px: 0.6,
                    blend: BlendMode::Alpha as u32,
                    _pad: 0,
                });
            }
        }
    };

    for &sel in &overlay.selection_boxes {
        draw_box(sel);
    }
    if let Some(inbox_box) = overlay.inbox_box {
        draw_box(inbox_box);
    }

    // 3. Canvas Inbox Freehand Brush Strokes
    for stroke in &overlay.inbox_strokes {
        if stroke.points.len() < 2 {
            continue;
        }
        let pts: Vec<Vec2> = stroke
            .points
            .iter()
            .map(|&[px, py]| Vec2::new(px, py))
            .collect();
        let col = HdrColor::new(
            stroke.color[0],
            stroke.color[1],
            stroke.color[2],
            stroke.color[3],
        );
        let width = (stroke.radius_px * 2.0).max(2.0);
        stream.polyline(&pts, width, 1.25, col, col, BlendMode::Alpha, false);
    }
}
