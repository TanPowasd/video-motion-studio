//! Hardware Path Tracing & Optical Glass engine (`BLAS`/`TLAS` + WGSL Inline `ray_query` +
//! Emissive-Mesh MIS + Spectral Cauchy Dispersion + Colored Glass Shadow Caustics +
//! TDR-Safe Multi-Dispatch `RGBA32Float` Accumulation + Spatiotemporal SVGF & A-Trous Denoiser).
//!
//! Architecture invariants:
//! - Persistent `BLAS` cache keyed by `(mesh.id, mesh.version)`: static/rigid meshes build once.
//! - Unified GPU vertex/index megabuffers uploaded incrementally: zero steady-state vertex uploads.
//! - Per-frame `TLAS` rebuild via safe `CommandEncoder::build_acceleration_structures`.
//! - All intermediate `RGBA16F` textures are pooled via `TexturePool`.

use crate::error::GpuError;
use crate::pipelines::{BLEND_ADDITIVE, DEPTH_FORMAT, HDR_FORMAT};
use crate::pool::{GrowBuffer, PooledTexture, TextureKey, TexturePool, UniformSlab};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Vec3};
use std::collections::HashMap;
use std::num::NonZeroU64;
use vmotion_core::{
    Camera3D, FrameClock, RayTraceScene, RtAreaLight, RtCompositeMode, RtDenoiseMode, RtMaterial,
    RtMesh, RtVertex,
};

const MAX_AREA_LIGHTS: usize = 8;
const MAX_EMISSIVE_TRIS: usize = 512;
const SPP_PER_DISPATCH: u32 = 4;

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct RtUniforms {
    cam_eye_fov: [f32; 4],
    cam_right_aspect: [f32; 4],
    cam_up_near: [f32; 4],
    cam_fwd_far: [f32; 4],
    res_params: [u32; 4],
    frame_seed: [u32; 4],
    accum_params: [u32; 4],
    sky_zenith: [f32; 4],
    sky_horizon: [f32; 4],
    sky_ground: [f32; 4],
    sun_dir_radius: [f32; 4],
    sun_radiance_clamp: [f32; 4],
    time_pad: [f32; 4],
    hdri_params: [f32; 4],
    fog_color_maxd: [f32; 4],
    fog_height_steps: [f32; 4],
    area_lights: [RtAreaLight; MAX_AREA_LIGHTS],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct RtInstanceMeta {
    normal_col0: [f32; 4],
    normal_col1: [f32; 4],
    normal_col2: [f32; 4],
    offsets: [u32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct RtEmissiveTri {
    v0_area: [f32; 4],
    e1_pad: [f32; 4],
    e2_pad: [f32; 4],
    n_mat: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct DenoiseUniform {
    params_u: [u32; 4],
    params_f: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct SvgfUniform {
    prev_view_proj: [[f32; 4]; 4],
    cam_eye_fov: [f32; 4],
    cam_right_aspect: [f32; 4],
    cam_up_near: [f32; 4],
    cam_fwd_far: [f32; 4],
    params_u: [u32; 4],
    params_f: [f32; 4],
}

/// Camera uniform passed to `rt_composite.wgsl` for depth-aware hybrid compositing.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct RtCompositeUniform {
    pub view_proj: [[f32; 4]; 4],
    pub cam_eye_fov: [f32; 4],
    pub cam_right_aspect: [f32; 4],
    pub cam_up_near: [f32; 4],
    pub cam_fwd_far: [f32; 4],
}

struct CachedBlasMesh {
    version: u64,
    vertex_offset: u32,
    index_offset: u32,
    index_count: u32,
    blas_vb: wgpu::Buffer,
    blas_ib: wgpu::Buffer,
    size_desc: wgpu::BlasTriangleGeometrySizeDescriptor,
    blas: wgpu::Blas,
    built: bool,
}

/// Output pooled textures produced by a single frame's path-tracing pass.
pub(crate) struct RtFrameOutput {
    pub color: PooledTexture,
    pub normal_depth: PooledTexture,
    pub composite_mode: RtCompositeMode,
    pub blas_builds: usize,
    pub instance_count: usize,
}

/// Stateful Hardware Path Tracing subsystem owned by `GpuRenderer` when `supports_ray_query` is true.
pub(crate) struct RayTraceEngine {
    bgl_trace: wgpu::BindGroupLayout,
    pipe_trace: wgpu::ComputePipeline,

    bgl_svgf: wgpu::BindGroupLayout,
    pipe_svgf: wgpu::ComputePipeline,

    bgl_denoise: wgpu::BindGroupLayout,
    pipe_denoise: wgpu::ComputePipeline,

    pub bgl_composite: wgpu::BindGroupLayout,
    pub pipe_composite_backdrop: wgpu::RenderPipeline,
    pub pipe_composite_additive: wgpu::RenderPipeline,

    // Persistent BLAS cache + unified shader-readable geometry megabuffers
    meshes: HashMap<u64, CachedBlasMesh>,
    mega_vertices: Vec<RtVertex>,
    mega_indices: Vec<u32>,
    mega_dirty: bool,
    gpu_vertices: GrowBuffer,
    gpu_indices: GrowBuffer,

    // Per-frame dynamic buffers, 32-bit float accumulation buffer, & reusable TLAS
    gpu_instances: GrowBuffer,
    gpu_materials: GrowBuffer,
    gpu_emissive_tris: GrowBuffer,
    gpu_accum: GrowBuffer,
    tlas: wgpu::Tlas,
    tlas_capacity: u32,
    prev_tlas_instances: usize,
    total_blas_builds: u64,

    // Persistent SVGF temporal history (allocated on demand, auto-reset on non-consecutive seek)
    svgf_hist_color: Option<PooledTexture>,
    svgf_hist_nd: Option<PooledTexture>,
    svgf_prev_view_proj: Mat4,
    svgf_prev_frame: Option<u64>,
    svgf_prev_dims: (u32, u32),

    // Cached 360° equirectangular HDRI IBL texture + wrap-U linear sampler
    hdri_sampler: wgpu::Sampler,
    hdri_dummy_view: wgpu::TextureView,
    hdri_cached_key: Option<(u64, u64)>,
    hdri_cached_view: Option<wgpu::TextureView>,
}

impl RayTraceEngine {
    /// Compile RT path-trace/SVGF/A-Trous/composite pipelines and allocate reusable buffers/TLAS.
    pub(crate) fn new(device: &wgpu::Device) -> Result<Self, GpuError> {
        // 1. Path tracer compute pipeline (`enable wgpu_ray_query;`)
        let trace_sm = compile_rt_shader(
            device,
            "rt-raytrace",
            include_str!("shaders/raytrace.wgsl"),
        )?;
        let bgl_trace = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-rt-trace"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<RtUniforms>() as u64),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::AccelerationStructure {
                        vertex_return: false,
                    },
                    count: None,
                },
                ro_storage_entry(2, wgpu::ShaderStages::COMPUTE),
                ro_storage_entry(3, wgpu::ShaderStages::COMPUTE),
                ro_storage_entry(4, wgpu::ShaderStages::COMPUTE),
                ro_storage_entry(5, wgpu::ShaderStages::COMPUTE),
                ro_storage_entry(6, wgpu::ShaderStages::COMPUTE), // emissive_tris
                ro_storage_entry(7, wgpu::ShaderStages::COMPUTE), // audio
                rw_storage_entry(8, wgpu::ShaderStages::COMPUTE), // accum_buf (RGBA32F)
                rw_tex_entry(9),                                  // out_radiance
                rw_tex_entry(10),                                 // out_albedo
                rw_tex_entry(11),                                 // out_normal_depth
                tex_ro_entry(12, wgpu::ShaderStages::COMPUTE),    // hdri_tex
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let trace_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-rt-trace"),
            bind_group_layouts: &[Some(&bgl_trace)],
            immediate_size: 0,
        });
        let pipe_trace = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pipe-rt-trace"),
            layout: Some(&trace_layout),
            module: &trace_sm,
            entry_point: Some("cs_raytrace"),
            compilation_options: Default::default(),
            cache: None,
        });

        // 2. Spatiotemporal SVGF camera-reprojection compute pipeline
        let svgf_sm = compile_rt_shader(
            device,
            "rt-svgf-temporal",
            include_str!("shaders/svgf_temporal.wgsl"),
        )?;
        let bgl_svgf = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-rt-svgf"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<SvgfUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                tex_ro_entry(1, wgpu::ShaderStages::COMPUTE),
                tex_ro_entry(2, wgpu::ShaderStages::COMPUTE),
                tex_ro_entry(3, wgpu::ShaderStages::COMPUTE),
                tex_ro_entry(4, wgpu::ShaderStages::COMPUTE),
                rw_tex_entry(5),
            ],
        });
        let svgf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-rt-svgf"),
            bind_group_layouts: &[Some(&bgl_svgf)],
            immediate_size: 0,
        });
        let pipe_svgf = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pipe-rt-svgf"),
            layout: Some(&svgf_layout),
            module: &svgf_sm,
            entry_point: Some("cs_svgf_temporal"),
            compilation_options: Default::default(),
            cache: None,
        });

        // 3. Edge-Aware A-Trous Denoiser compute pipeline
        let denoise_sm = compile_rt_shader(
            device,
            "rt-denoise-atrous",
            include_str!("shaders/denoise_atrous.wgsl"),
        )?;
        let bgl_denoise = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-rt-denoise"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<DenoiseUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                tex_ro_entry(1, wgpu::ShaderStages::COMPUTE),
                tex_ro_entry(2, wgpu::ShaderStages::COMPUTE),
                tex_ro_entry(3, wgpu::ShaderStages::COMPUTE),
                rw_tex_entry(4),
            ],
        });
        let denoise_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-rt-denoise"),
            bind_group_layouts: &[Some(&bgl_denoise)],
            immediate_size: 0,
        });
        let pipe_denoise = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("pipe-rt-denoise"),
            layout: Some(&denoise_layout),
            module: &denoise_sm,
            entry_point: Some("cs_denoise_atrous"),
            compilation_options: Default::default(),
            cache: None,
        });

        // 4. Depth-Aware Hybrid RT-to-Raster Compositor pipeline
        let comp_sm = compile_rt_shader(
            device,
            "rt-composite",
            include_str!("shaders/rt_composite.wgsl"),
        )?;
        let bgl_composite = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-rt-composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<RtCompositeUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                tex_ro_entry(1, wgpu::ShaderStages::FRAGMENT),
                tex_ro_entry(2, wgpu::ShaderStages::FRAGMENT),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let comp_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-rt-composite"),
            bind_group_layouts: &[Some(&bgl_composite)],
            immediate_size: 0,
        });
        let make_comp_pipe = |label: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&comp_layout),
                vertex: wgpu::VertexState {
                    module: &comp_sm,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &comp_sm,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipe_composite_backdrop = make_comp_pipe("pipe-rt-composite-backdrop", None);
        let pipe_composite_additive =
            make_comp_pipe("pipe-rt-composite-additive", Some(BLEND_ADDITIVE));

        let initial_tlas_cap = 256u32;
        let tlas = create_tlas(device, initial_tlas_cap);

        let hdri_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rt-hdri-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let hdri_dummy_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rt-hdri-dummy"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let hdri_dummy_view = hdri_dummy_tex.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            bgl_trace,
            pipe_trace,
            bgl_svgf,
            pipe_svgf,
            bgl_denoise,
            pipe_denoise,
            bgl_composite,
            pipe_composite_backdrop,
            pipe_composite_additive,
            meshes: HashMap::new(),
            mega_vertices: Vec::with_capacity(16_384),
            mega_indices: Vec::with_capacity(49_152),
            mega_dirty: false,
            gpu_vertices: GrowBuffer::new(
                device,
                512 * 1024,
                wgpu::BufferUsages::STORAGE,
                "rt-mega-vb",
            ),
            gpu_indices: GrowBuffer::new(
                device,
                256 * 1024,
                wgpu::BufferUsages::STORAGE,
                "rt-mega-ib",
            ),
            gpu_instances: GrowBuffer::new(
                device,
                32 * 1024,
                wgpu::BufferUsages::STORAGE,
                "rt-instances",
            ),
            gpu_materials: GrowBuffer::new(
                device,
                16 * 1024,
                wgpu::BufferUsages::STORAGE,
                "rt-materials",
            ),
            gpu_emissive_tris: GrowBuffer::new(
                device,
                (MAX_EMISSIVE_TRIS * std::mem::size_of::<RtEmissiveTri>()) as u64,
                wgpu::BufferUsages::STORAGE,
                "rt-emissive-tris",
            ),
            gpu_accum: GrowBuffer::new(
                device,
                4096,
                wgpu::BufferUsages::STORAGE,
                "rt-accum-rgba32f",
            ),
            tlas,
            tlas_capacity: initial_tlas_cap,
            prev_tlas_instances: 0,
            total_blas_builds: 0,
            svgf_hist_color: None,
            svgf_hist_nd: None,
            svgf_prev_view_proj: Mat4::IDENTITY,
            svgf_prev_frame: None,
            svgf_prev_dims: (0, 0),
            hdri_sampler,
            hdri_dummy_view,
            hdri_cached_key: None,
            hdri_cached_view: None,
        })
    }

    /// Total hardware BLAS builds performed across the renderer's lifetime (verifies steady-state caching!).
    #[inline]
    pub(crate) fn total_blas_builds(&self) -> u64 {
        self.total_blas_builds
    }

    /// Build any new BLASes, update TLAS & emissive triangle light table, dispatch multi-batch
    /// hardware path tracer + optional SVGF temporal + A-Trous denoiser.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn execute(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        pool: &mut TexturePool,
        uniforms: &mut UniformSlab,
        audio_buffer: &wgpu::Buffer,
        clock: FrameClock,
        camera: Camera3D,
        scene: &RayTraceScene,
    ) -> Result<RtFrameOutput, GpuError> {
        // 1. Sync mesh cache & queue BLAS builds ONLY for newly added or version-bumped meshes
        let mut blas_ids_to_build: Vec<u64> = Vec::new();
        for mesh in &scene.meshes {
            if mesh.vertices.is_empty()
                || mesh.indices.len() < 3
                || !mesh.indices.len().is_multiple_of(3)
            {
                continue;
            }
            let needs_insert = match self.meshes.get(&mesh.id) {
                Some(existing) => existing.version != mesh.version,
                None => true,
            };
            if needs_insert {
                let entry = self.register_mesh(device, queue, mesh);
                self.meshes.insert(mesh.id, entry);
                blas_ids_to_build.push(mesh.id);
            }
        }

        if self.mega_dirty && !self.mega_vertices.is_empty() && !self.mega_indices.is_empty() {
            self.gpu_vertices
                .write(device, queue, bytemuck::cast_slice(&self.mega_vertices));
            self.gpu_indices
                .write(device, queue, bytemuck::cast_slice(&self.mega_indices));
            self.mega_dirty = false;
        }

        // 2. Upload material palette (default fallback material if empty)
        let default_mat = [RtMaterial::diffuse(
            vmotion_core::HdrColor::new(0.7, 0.7, 0.7, 1.0),
            0.5,
        )];
        let mat_slice: &[RtMaterial] = if scene.materials.is_empty() {
            &default_mat
        } else {
            &scene.materials
        };
        self.gpu_materials
            .write(device, queue, bytemuck::cast_slice(mat_slice));
        let max_mat_idx = (mat_slice.len() - 1) as u32;

        // 3. Populate TLAS instances, inverse-transpose normal matrices, & Emissive Triangle MIS table
        let needed_instances = scene.instances.len() as u32;
        if needed_instances > self.tlas_capacity {
            self.tlas_capacity = needed_instances.next_power_of_two().max(256);
            self.tlas = create_tlas(device, self.tlas_capacity);
            self.prev_tlas_instances = 0;
        }

        let mut inst_metas: Vec<RtInstanceMeta> = Vec::with_capacity(scene.instances.len().max(1));
        let mut emissive_tris: Vec<RtEmissiveTri> = Vec::with_capacity(128);
        let mut total_emissive_area = 0.0f32;

        for inst in &scene.instances {
            let Some(cached) = self.meshes.get(&inst.mesh_id) else {
                continue;
            };
            let idx = inst_metas.len();
            let mat_idx = inst.material_index.min(max_mat_idx);
            let is_glass = mat_slice[mat_idx as usize].params0[3] >= 0.15;
            // Bit 0 (0x01) = opaque blocker (hardware TERMINATE_ON_FIRST_HIT shadow fast-path),
            // Bit 1 (0x02) = transmissive optical glass (colored caustic shadow transmittance).
            let tlas_mask = if inst.mask == 0 {
                0
            } else if is_glass {
                0x02
            } else {
                0x01
            };
            let row_major_3x4 = mat4_to_row_major_3x4(inst.transform);
            self.tlas[idx] = Some(wgpu::TlasInstance::new(
                &cached.blas,
                row_major_3x4,
                idx as u32,
                tlas_mask,
                0,
                wgpu::AccelerationStructureInstanceFlags::FORCE_OPAQUE
                    | wgpu::AccelerationStructureInstanceFlags::FRONT_FACE_CCW,
            ));

            let m3 = Mat3::from_mat4(inst.transform);
            let inv_t = if m3.determinant().abs() > 1e-8 {
                m3.inverse().transpose()
            } else {
                Mat3::IDENTITY
            };
            inst_metas.push(RtInstanceMeta {
                normal_col0: [inv_t.x_axis.x, inv_t.x_axis.y, inv_t.x_axis.z, 0.0],
                normal_col1: [inv_t.y_axis.x, inv_t.y_axis.y, inv_t.y_axis.z, 0.0],
                normal_col2: [inv_t.z_axis.x, inv_t.z_axis.y, inv_t.z_axis.z, 0.0],
                offsets: [cached.vertex_offset, cached.index_offset, mat_idx, 0],
            });

            // Extract world-space triangles of emissive meshes for Balance-Heuristic MIS importance sampling!
            if mat_slice[mat_idx as usize].emission[3] > 0.01
                && emissive_tris.len() < MAX_EMISSIVE_TRIS
            {
                let tri_count = (cached.index_count / 3) as usize;
                let room = MAX_EMISSIVE_TRIS - emissive_tris.len();
                let budget_per_mesh = room.clamp(1, 128);
                let stride = tri_count.div_ceil(budget_per_mesh).max(1);
                let sample_weight = stride as f32;
                let ib_start = cached.index_offset as usize;
                let vb_start = cached.vertex_offset as usize;

                for t_i in (0..tri_count).step_by(stride) {
                    if emissive_tris.len() >= MAX_EMISSIVE_TRIS {
                        break;
                    }
                    let i0 = self.mega_indices[ib_start + t_i * 3] as usize;
                    let i1 = self.mega_indices[ib_start + t_i * 3 + 1] as usize;
                    let i2 = self.mega_indices[ib_start + t_i * 3 + 2] as usize;
                    let p0 = inst
                        .transform
                        .transform_point3(Vec3::from(self.mega_vertices[vb_start + i0].position));
                    let p1 = inst
                        .transform
                        .transform_point3(Vec3::from(self.mega_vertices[vb_start + i1].position));
                    let p2 = inst
                        .transform
                        .transform_point3(Vec3::from(self.mega_vertices[vb_start + i2].position));
                    let e1 = p1 - p0;
                    let e2 = p2 - p0;
                    let cross = e1.cross(e2);
                    let dbl_area = cross.length();
                    if dbl_area < 1e-7 {
                        continue;
                    }
                    let area = 0.5 * dbl_area;
                    let eff_area = area * sample_weight;
                    total_emissive_area += eff_area;
                    let n = cross / dbl_area;
                    emissive_tris.push(RtEmissiveTri {
                        v0_area: [p0.x, p0.y, p0.z, eff_area],
                        e1_pad: [e1.x, e1.y, e1.z, 0.0],
                        e2_pad: [e2.x, e2.y, e2.z, 0.0],
                        n_mat: [n.x, n.y, n.z, mat_idx as f32],
                    });
                }
            }
        }

        let active_instances = inst_metas.len();
        for slot in active_instances..self.prev_tlas_instances {
            self.tlas[slot] = None;
        }
        self.prev_tlas_instances = active_instances;

        if inst_metas.is_empty() {
            inst_metas.push(RtInstanceMeta::zeroed());
        }
        self.gpu_instances
            .write(device, queue, bytemuck::cast_slice(&inst_metas));

        let emissive_tri_count = emissive_tris.len() as u32;
        if emissive_tris.is_empty() {
            emissive_tris.push(RtEmissiveTri::zeroed());
        }
        self.gpu_emissive_tris
            .write(device, queue, bytemuck::cast_slice(&emissive_tris));

        // 4. Encode hardware BLAS (only new/updated) + TLAS build in one pass
        let blas_builds = blas_ids_to_build.len();
        {
            let blas_entries: Vec<wgpu::BlasBuildEntry<'_>> = blas_ids_to_build
                .iter()
                .filter_map(|id| self.meshes.get(id))
                .map(|m| wgpu::BlasBuildEntry {
                    blas: &m.blas,
                    geometry: wgpu::BlasGeometries::TriangleGeometries(vec![
                        wgpu::BlasTriangleGeometry {
                            size: &m.size_desc,
                            vertex_buffer: &m.blas_vb,
                            first_vertex: 0,
                            vertex_stride: std::mem::size_of::<RtVertex>() as u64,
                            index_buffer: Some(&m.blas_ib),
                            first_index: Some(0),
                            transform_buffer: None,
                            transform_buffer_offset: None,
                        },
                    ]),
                })
                .collect();
            encoder.build_acceleration_structures(blas_entries.iter(), std::iter::once(&self.tlas));
        }
        for id in &blas_ids_to_build {
            if let Some(m) = self.meshes.get_mut(id) {
                m.built = true;
            }
        }
        self.total_blas_builds += blas_builds as u64;

        // 5. Acquire pooled RGBA16F storage/sampled textures + ensure RGBA32F accum buffer when spp > 4
        let scale = scene.render_scale.clamp(0.5, 1.0);
        let rt_w = ((clock.width as f32 * scale).round() as u32).max(16);
        let rt_h = ((clock.height as f32 * scale).round() as u32).max(16);
        let rt_tex_usage = wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;

        let total_spp = scene.spp.clamp(1, 256);
        if total_spp > SPP_PER_DISPATCH {
            let accum_bytes = u64::from(rt_w) * u64::from(rt_h) * 16;
            self.gpu_accum.ensure_capacity(device, accum_bytes);
        }

        let mut rad_a = pool.acquire(
            device,
            TextureKey {
                width: rt_w,
                height: rt_h,
                format: HDR_FORMAT,
                usage: rt_tex_usage,
            },
            "rt-radiance-a",
        );
        let albedo_tex = pool.acquire(
            device,
            TextureKey {
                width: rt_w,
                height: rt_h,
                format: HDR_FORMAT,
                usage: rt_tex_usage,
            },
            "rt-albedo",
        );
        let normal_depth_tex = pool.acquire(
            device,
            TextureKey {
                width: rt_w,
                height: rt_h,
                format: HDR_FORMAT,
                usage: rt_tex_usage,
            },
            "rt-normal-depth",
        );

        // 6. Sync optional 360° equirectangular HDRI IBL texture (cached by `(id, version)`!)
        let (hdri_intensity, hdri_rot_y) = if let Some(hdri) = &scene.env.hdri {
            if hdri.width > 0
                && hdri.height > 0
                && hdri.rgba32f.len() >= (hdri.width as usize) * (hdri.height as usize) * 4
            {
                let key = (hdri.id, hdri.version);
                if self.hdri_cached_key != Some(key) {
                    let view = upload_hdri_rgba16f(device, queue, hdri);
                    self.hdri_cached_view = Some(view);
                    self.hdri_cached_key = Some(key);
                }
                (hdri.intensity.max(0.0), hdri.rotation_y_rad)
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };
        let hdri_view = if hdri_intensity > 0.0 {
            self.hdri_cached_view.as_ref().unwrap_or(&self.hdri_dummy_view)
        } else {
            &self.hdri_dummy_view
        };

        // 7. Dispatch TDR-safe multi-batch path tracing (`SPP_PER_DISPATCH = 4` per batch; 1 pass when spp <= 4)
        let (cam_eye_fov, cam_right_aspect, cam_up_near, cam_fwd_far) =
            camera_ray_basis(camera, clock.width, clock.height);
        let mut area_lights = [RtAreaLight::zeroed(); MAX_AREA_LIGHTS];
        let light_count = scene.env.area_lights.len().min(MAX_AREA_LIGHTS);
        area_lights[..light_count].copy_from_slice(&scene.env.area_lights[..light_count]);
        let sun_dir = scene.env.sun_direction.normalize_or_zero();
        let atmo = scene.env.atmosphere;

        let bg_trace = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bg-rt-trace"),
            layout: &self.bgl_trace,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: uniforms.buffer(),
                        offset: 0,
                        size: NonZeroU64::new(std::mem::size_of::<RtUniforms>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.tlas.as_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.gpu_vertices.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: self.gpu_indices.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.gpu_instances.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: self.gpu_materials.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: self.gpu_emissive_tris.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: audio_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: self.gpu_accum.buffer().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&rad_a.view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&albedo_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&normal_depth_tex.view),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::TextureView(hdri_view),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: wgpu::BindingResource::Sampler(&self.hdri_sampler),
                },
            ],
        });

        let mut sample_offset = 0u32;
        while sample_offset < total_spp {
            let batch_spp = (total_spp - sample_offset).min(SPP_PER_DISPATCH);
            let is_first = u32::from(sample_offset == 0);
            let is_last = u32::from(sample_offset + batch_spp >= total_spp);

            let rt_u_off = uniforms.push(&RtUniforms {
                cam_eye_fov,
                cam_right_aspect,
                cam_up_near,
                cam_fwd_far,
                res_params: [rt_w, rt_h, batch_spp, scene.max_bounces.clamp(1, 12)],
                frame_seed: [
                    clock.frame as u32,
                    (clock.seed ^ (clock.seed >> 32)) as u32,
                    light_count as u32,
                    emissive_tri_count,
                ],
                accum_params: [sample_offset, total_spp, is_first, is_last],
                sky_zenith: scene.env.sky_zenith.to_array(),
                sky_horizon: scene.env.sky_horizon.to_array(),
                sky_ground: scene.env.sky_ground.to_array(),
                sun_dir_radius: [
                    sun_dir.x,
                    sun_dir.y,
                    sun_dir.z,
                    scene.env.sun_angular_radius.clamp(0.002, 0.5),
                ],
                sun_radiance_clamp: [
                    scene.env.sun_radiance.r,
                    scene.env.sun_radiance.g,
                    scene.env.sun_radiance.b,
                    scene.env.max_radiance_clamp.max(4.0),
                ],
                time_pad: [
                    clock.seconds() as f32,
                    total_emissive_area,
                    camera.aperture_radius.max(0.0),
                    camera.focus_distance.max(0.1),
                ],
                hdri_params: [
                    hdri_intensity,
                    hdri_rot_y,
                    atmo.density.max(0.0),
                    atmo.anisotropy.clamp(-0.85, 0.85),
                ],
                fog_color_maxd: [
                    atmo.scattering_color.r,
                    atmo.scattering_color.g,
                    atmo.scattering_color.b,
                    atmo.max_distance.max(1.0),
                ],
                fog_height_steps: [
                    atmo.height_falloff.max(0.0),
                    atmo.base_height,
                    atmo.steps.clamp(4, 32) as f32,
                    if atmo.enabled { 1.0 } else { 0.0 },
                ],
                area_lights,
            });

            {
                let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("rt-path-trace-batch"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.pipe_trace);
                cpass.set_bind_group(0, &bg_trace, &[rt_u_off]);
                cpass.dispatch_workgroups(rt_w.div_ceil(8), rt_h.div_ceil(8), 1);
            }
            sample_offset += batch_spp;
        }

        // 7. Optional Spatiotemporal SVGF camera-reprojection pass (auto-resets on non-consecutive seek!)
        let atrous_params = match scene.denoise {
            RtDenoiseMode::Off => {
                self.svgf_prev_frame = None;
                None
            }
            RtDenoiseMode::ATrous {
                passes,
                phi_color,
                phi_normal,
                phi_depth,
            } => {
                self.svgf_prev_frame = None;
                Some((passes, phi_color, phi_normal, phi_depth))
            }
            RtDenoiseMode::Svgf {
                temporal_alpha,
                passes,
                phi_color,
                phi_normal,
                phi_depth,
            } => {
                let dims_match = self.svgf_prev_dims == (rt_w, rt_h);
                let is_consecutive = self
                    .svgf_prev_frame
                    .is_some_and(|prev| clock.frame == prev + 1);
                let has_history = dims_match
                    && is_consecutive
                    && self.svgf_hist_color.is_some()
                    && self.svgf_hist_nd.is_some();

                if !dims_match || self.svgf_hist_color.is_none() || self.svgf_hist_nd.is_none() {
                    if let Some(old) = self.svgf_hist_color.take() {
                        pool.release(old);
                    }
                    if let Some(old) = self.svgf_hist_nd.take() {
                        pool.release(old);
                    }
                    self.svgf_hist_color = Some(pool.acquire(
                        device,
                        TextureKey {
                            width: rt_w,
                            height: rt_h,
                            format: HDR_FORMAT,
                            usage: rt_tex_usage,
                        },
                        "svgf-hist-color",
                    ));
                    self.svgf_hist_nd = Some(pool.acquire(
                        device,
                        TextureKey {
                            width: rt_w,
                            height: rt_h,
                            format: HDR_FORMAT,
                            usage: rt_tex_usage,
                        },
                        "svgf-hist-nd",
                    ));
                }

                let mut rad_accum = pool.acquire(
                    device,
                    TextureKey {
                        width: rt_w,
                        height: rt_h,
                        format: HDR_FORMAT,
                        usage: rt_tex_usage,
                    },
                    "svgf-accum-out",
                );

                let hist_c = self.svgf_hist_color.as_ref().expect("hist color allocated");
                let hist_nd = self.svgf_hist_nd.as_ref().expect("hist nd allocated");
                let svgf_off = uniforms.push(&SvgfUniform {
                    prev_view_proj: self.svgf_prev_view_proj.to_cols_array_2d(),
                    cam_eye_fov,
                    cam_right_aspect,
                    cam_up_near,
                    cam_fwd_far,
                    params_u: [rt_w, rt_h, u32::from(has_history), 0],
                    params_f: [temporal_alpha.clamp(0.06, 0.5), 0.0, 0.0, 0.0],
                });

                let bg_svgf = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bg-rt-svgf"),
                    layout: &self.bgl_svgf,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(
                                    std::mem::size_of::<SvgfUniform>() as u64,
                                ),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&rad_a.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&normal_depth_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&hist_c.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&hist_nd.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: wgpu::BindingResource::TextureView(&rad_accum.view),
                        },
                    ],
                });

                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rt-svgf-temporal"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipe_svgf);
                    cpass.set_bind_group(0, &bg_svgf, &[svgf_off]);
                    cpass.dispatch_workgroups(rt_w.div_ceil(8), rt_h.div_ceil(8), 1);
                }

                // Snapshot temporally accumulated color & G-buffer normal/depth for next consecutive frame
                let extent = wgpu::Extent3d {
                    width: rt_w,
                    height: rt_h,
                    depth_or_array_layers: 1,
                };
                encoder.copy_texture_to_texture(
                    rad_accum.texture.as_image_copy(),
                    hist_c.texture.as_image_copy(),
                    extent,
                );
                encoder.copy_texture_to_texture(
                    normal_depth_tex.texture.as_image_copy(),
                    hist_nd.texture.as_image_copy(),
                    extent,
                );

                let aspect = clock.width as f32 / clock.height.max(1) as f32;
                self.svgf_prev_view_proj = camera.view_proj(aspect);
                self.svgf_prev_frame = Some(clock.frame);
                self.svgf_prev_dims = (rt_w, rt_h);

                std::mem::swap(&mut rad_a, &mut rad_accum);
                pool.release(rad_accum);
                Some((passes, phi_color, phi_normal, phi_depth))
            }
        };

        // 8. Optional Edge-Aware A-Trous Wavelet Denoiser (ping-pong pooled RGBA16F)
        if let Some((passes, phi_color, phi_normal, phi_depth)) = atrous_params {
            let n_passes = passes.clamp(1, 5);
            let mut rad_b = pool.acquire(
                device,
                TextureKey {
                    width: rt_w,
                    height: rt_h,
                    format: HDR_FORMAT,
                    usage: rt_tex_usage,
                },
                "rt-radiance-b",
            );

            for p in 0..n_passes {
                let step = 1u32 << p;
                let mut flags = 0u32;
                if p == 0 {
                    flags |= 1; // demodulate albedo on entry
                }
                if p + 1 == n_passes {
                    flags |= 2; // remodulate albedo on exit
                }
                let d_off = uniforms.push(&DenoiseUniform {
                    params_u: [rt_w, rt_h, step, flags],
                    params_f: [phi_color, phi_normal, phi_depth, 0.0],
                });

                let bg_den = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bg-rt-denoise"),
                    layout: &self.bgl_denoise,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: uniforms.buffer(),
                                offset: 0,
                                size: NonZeroU64::new(
                                    std::mem::size_of::<DenoiseUniform>() as u64,
                                ),
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&rad_a.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(&albedo_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&normal_depth_tex.view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::TextureView(&rad_b.view),
                        },
                    ],
                });

                {
                    let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("rt-denoise-atrous"),
                        timestamp_writes: None,
                    });
                    cpass.set_pipeline(&self.pipe_denoise);
                    cpass.set_bind_group(0, &bg_den, &[d_off]);
                    cpass.dispatch_workgroups(rt_w.div_ceil(8), rt_h.div_ceil(8), 1);
                }
                std::mem::swap(&mut rad_a, &mut rad_b);
            }
            pool.release(rad_b);
        }

        pool.release(albedo_tex);

        Ok(RtFrameOutput {
            color: rad_a,
            normal_depth: normal_depth_tex,
            composite_mode: scene.composite,
            blas_builds,
            instance_count: active_instances,
        })
    }

    fn register_mesh(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        mesh: &RtMesh,
    ) -> CachedBlasMesh {
        let vertex_offset = self.mega_vertices.len() as u32;
        let index_offset = self.mega_indices.len() as u32;
        let index_count = mesh.indices.len() as u32;
        self.mega_vertices.extend_from_slice(&mesh.vertices);
        self.mega_indices.extend_from_slice(&mesh.indices);
        self.mega_dirty = true;

        let vb_bytes = bytemuck::cast_slice(&mesh.vertices);
        let ib_bytes = bytemuck::cast_slice(&mesh.indices);

        let blas_vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rt-blas-vb"),
            size: (vb_bytes.len() as u64).max(64),
            usage: wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&blas_vb, 0, vb_bytes);

        let blas_ib = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rt-blas-ib"),
            size: (ib_bytes.len() as u64).max(16),
            usage: wgpu::BufferUsages::BLAS_INPUT | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&blas_ib, 0, ib_bytes);

        let size_desc = wgpu::BlasTriangleGeometrySizeDescriptor {
            vertex_format: wgpu::VertexFormat::Float32x3,
            vertex_count: mesh.vertices.len() as u32,
            index_format: Some(wgpu::IndexFormat::Uint32),
            index_count: Some(index_count),
            flags: wgpu::AccelerationStructureGeometryFlags::OPAQUE,
        };

        let blas = device.create_blas(
            &wgpu::CreateBlasDescriptor {
                label: Some("rt-mesh-blas"),
                flags: wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,
                update_mode: wgpu::AccelerationStructureUpdateMode::Build,
            },
            wgpu::BlasGeometrySizeDescriptors::Triangles {
                descriptors: vec![size_desc.clone()],
            },
        );

        CachedBlasMesh {
            version: mesh.version,
            vertex_offset,
            index_offset,
            index_count,
            blas_vb,
            blas_ib,
            size_desc,
            blas,
            built: false,
        }
    }
}

/// Compute exact ray camera basis matching `Camera3D::view_proj(aspect)` with zero projection drift.
pub(crate) fn camera_ray_basis(
    camera: Camera3D,
    width: u32,
    height: u32,
) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4]) {
    let f = (camera.target - camera.eye).normalize_or_zero();
    let s = f.cross(camera.up).normalize_or_zero();
    let u = s.cross(f);
    let fov_rad = camera
        .fov_y_deg
        .to_radians()
        .clamp(0.05, std::f32::consts::PI - 0.05);
    let tan_half = (fov_rad * 0.5).tan();
    let aspect = width as f32 / height.max(1) as f32;
    (
        [camera.eye.x, camera.eye.y, camera.eye.z, tan_half],
        [s.x, s.y, s.z, aspect],
        [u.x, u.y, u.z, camera.near.max(1e-4)],
        [f.x, f.y, f.z, camera.far.max(camera.near + 1.0)],
    )
}

fn mat4_to_row_major_3x4(m: Mat4) -> [f32; 12] {
    [
        m.x_axis.x, m.y_axis.x, m.z_axis.x, m.w_axis.x, // row 0
        m.x_axis.y, m.y_axis.y, m.z_axis.y, m.w_axis.y, // row 1
        m.x_axis.z, m.y_axis.z, m.z_axis.z, m.w_axis.z, // row 2
    ]
}

fn create_tlas(device: &wgpu::Device, max_instances: u32) -> wgpu::Tlas {
    device.create_tlas(&wgpu::CreateTlasDescriptor {
        label: Some("rt-scene-tlas"),
        max_instances,
        flags: wgpu::AccelerationStructureFlags::PREFER_FAST_BUILD,
        update_mode: wgpu::AccelerationStructureUpdateMode::Build,
    })
}

fn ro_storage_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn rw_storage_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn tex_ro_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn rw_tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: HDR_FORMAT,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

fn upload_hdri_rgba16f(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    hdri: &vmotion_core::RtHdriMap,
) -> wgpu::TextureView {
    let w = hdri.width.max(1);
    let h = hdri.height.max(1);
    let px_count = (w as usize) * (h as usize);
    let mut f16_data = Vec::with_capacity(px_count * 4);
    for &v in &hdri.rgba32f[..px_count * 4] {
        f16_data.push(f32_to_f16_bits(v));
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rt-hdri-envmap"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&f16_data),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 8),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Fast IEEE-754 binary32 -> binary16 bit conversion (clamping non-finite/huge HDR values safely).
#[inline]
fn f32_to_f16_bits(value: f32) -> u16 {
    if !value.is_finite() {
        return 0;
    }
    let clamped = value.clamp(-65504.0, 65504.0);
    let bits = clamped.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mant = bits & 0x007F_FFFF;

    if exp == 0 {
        return sign;
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7BFF; // max finite f16
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let m = (mant | 0x0080_0000) >> (14 - new_exp);
        return sign | (m as u16);
    }
    sign | ((new_exp as u16) << 10) | ((mant >> 13) as u16)
}

fn compile_rt_shader(
    device: &wgpu::Device,
    label: &str,
    source: &str,
) -> Result<wgpu::ShaderModule, GpuError> {
    let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    if let Some(err) = pollster::block_on(guard.pop()) {
        return Err(GpuError::ShaderCompile {
            pass: label.to_owned(),
            message: err.to_string(),
        });
    }
    Ok(sm)
}
