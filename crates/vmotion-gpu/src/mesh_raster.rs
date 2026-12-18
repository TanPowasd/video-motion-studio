//! High-Speed GPU Instanced 3D Solid Mesh Rasterization Engine (`mesh_3d.wgsl`)
//! + Iconic PV Stylized Post-Process & Frosted Backdrop Glass Panel Pipelines (`pv_stylize.wgsl`).

use crate::pipelines::{BLEND_PREMUL_ALPHA, DEPTH_FORMAT, HDR_FORMAT};
use crate::pool::GrowBuffer;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::num::NonZeroU64;
use vmotion_core::{MeshMaterial3D, RasterScene3D, RtMesh, RtVertex, SkinnedVertexExt};

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct GpuLight3D {
    vec_intensity: [f32; 4],
    color_type: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ShadowUniform {
    pub light_view_proj: [[f32; 4]; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct MeshSceneUniform {
    camera_eye: [f32; 4],
    ambient_sky: [f32; 4],
    ambient_ground: [f32; 4],
    fog_params: [f32; 4],
    light_view_proj: [[f32; 4]; 4],
    lights: [GpuLight3D; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct GpuMeshMaterial {
    base_color: [f32; 4],
    emissive: [f32; 4],
    pbr: [f32; 4],
    wire: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
struct GpuMeshInstance {
    model_0: [f32; 4],
    model_1: [f32; 4],
    model_2: [f32; 4],
    model_3: [f32; 4],
    color_tint: [f32; 4],
    emissive_tint: [f32; 4],
    meta: [u32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct PvStylizeUniform {
    pub quadtree: [f32; 4],
    pub halftone: [f32; 4],
    pub motion_blur: [f32; 4],
    pub dir_grain: [f32; 4],
    pub resolution: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct GlassPanelUniform {
    pub center_size: [f32; 4],
    pub params: [f32; 4],
    pub tint: [f32; 4],
    pub border: [f32; 4],
    pub resolution: [f32; 4],
}

struct CachedGpuMesh {
    version: u64,
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    index_count: u32,
}

pub(crate) struct PreparedDrawCall {
    pub mesh_id: u64,
    pub first_instance: u32,
    pub instance_count: u32,
}

pub(crate) struct PreparedMeshFrame {
    pub scene_uniform: MeshSceneUniform,
    pub shadow_uniform: ShadowUniform,
    pub has_shadow: bool,
    pub main_draws: Vec<PreparedDrawCall>,
    pub breakout_draws: Vec<PreparedDrawCall>,
}

struct CachedMsaaTargets {
    width: u32,
    height: u32,
    _color_tex: wgpu::Texture,
    color_view: wgpu::TextureView,
    _depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
}

/// Persistent GPU subsystem for 200+ FPS 3D solid mesh rasterization (with 2048² PCF shadow map & 4× MSAA)
/// + PV stylized post-processing.
pub(crate) struct MeshAndStylizeEngine {
    pub bgl_mesh_scene: wgpu::BindGroupLayout,
    pub pipe_mesh_opaque: wgpu::RenderPipeline,
    pub pipe_mesh_msaa: wgpu::RenderPipeline,

    pub bgl_shadow: wgpu::BindGroupLayout,
    pub pipe_shadow: wgpu::RenderPipeline,
    _shadow_tex: wgpu::Texture,
    pub shadow_view: wgpu::TextureView,
    pub shadow_sampler: wgpu::Sampler,

    msaa_cache: Option<CachedMsaaTargets>,

    pub bgl_stylize: wgpu::BindGroupLayout,
    pub pipe_pv_stylize: wgpu::RenderPipeline,
    pub bgl_glass_panel: wgpu::BindGroupLayout,
    pub pipe_glass_panel: wgpu::RenderPipeline,

    meshes: HashMap<u64, CachedGpuMesh>,
    pub mat_buf: GrowBuffer,
    pub inst_buf: GrowBuffer,
    pub skin_vert_buf: GrowBuffer,
    pub bone_buf: GrowBuffer,
    mesh_uploads: u64,
}

impl MeshAndStylizeEngine {
    pub(crate) fn new(device: &wgpu::Device, bgl_camera_3d: &wgpu::BindGroupLayout) -> Self {
        let mesh_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh-3d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/mesh_3d.wgsl").into()),
        });
        let bgl_mesh_scene = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-mesh-3d-scene"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<MeshSceneUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let mesh_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-mesh-3d"),
            bind_group_layouts: &[Some(bgl_camera_3d), Some(&bgl_mesh_scene)],
            immediate_size: 0,
        });
        let rt_vert_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RtVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 12,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x3,
                    offset: 16,
                    shader_location: 2,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32,
                    offset: 28,
                    shader_location: 3,
                },
            ],
        };
        let make_mesh_pipe = |label: &str, samples: u32| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&mesh_layout),
                vertex: wgpu::VertexState {
                    module: &mesh_sm,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(rt_vert_layout.clone())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &mesh_sm,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let pipe_mesh_opaque = make_mesh_pipe("pipe-mesh-3d-opaque", 1);
        let pipe_mesh_msaa = make_mesh_pipe("pipe-mesh-3d-msaa4", 4);

        // 2048x2048 Hardware Directional Shadow Depth Map + Comparison Sampler
        let shadow_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow-depth-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shadow_depth.wgsl").into()),
        });
        let bgl_shadow = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-shadow-depth"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<ShadowUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shadow_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-shadow-depth"),
            bind_group_layouts: &[Some(&bgl_shadow)],
            immediate_size: 0,
        });
        let pipe_shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipe-shadow-depth"),
            layout: Some(&shadow_pl),
            vertex: wgpu::VertexState {
                module: &shadow_sm,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(rt_vert_layout)],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mesh-3d-shadow-map-2048"),
            size: wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadow_view = shadow_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mesh-3d-shadow-cmp-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });

        // PV Stylized Post-Process + Backdrop Glass Panel Pipelines
        let stylize_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pv-stylize-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/pv_stylize.wgsl").into()),
        });
        let make_post_bgl = |label: &str, uni_size: usize| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: true,
                            min_binding_size: NonZeroU64::new(uni_size as u64),
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            })
        };
        let bgl_stylize =
            make_post_bgl("bgl-pv-stylize", std::mem::size_of::<PvStylizeUniform>());
        let stylize_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-pv-stylize"),
            bind_group_layouts: &[Some(&bgl_stylize)],
            immediate_size: 0,
        });
        let pipe_pv_stylize = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipe-pv-stylize"),
            layout: Some(&stylize_pl),
            vertex: wgpu::VertexState {
                module: &stylize_sm,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &stylize_sm,
                entry_point: Some("fs_pv_stylize"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let glass_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("glass-panel-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/glass_panel.wgsl").into()),
        });
        let bgl_glass_panel = make_post_bgl(
            "bgl-glass-panel",
            std::mem::size_of::<GlassPanelUniform>(),
        );
        let glass_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-glass-panel"),
            bind_group_layouts: &[Some(&bgl_glass_panel)],
            immediate_size: 0,
        });
        let pipe_glass_panel = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipe-glass-panel"),
            layout: Some(&glass_pl),
            vertex: wgpu::VertexState {
                module: &glass_sm,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &glass_sm,
                entry_point: Some("fs_glass_panel"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(BLEND_PREMUL_ALPHA),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            bgl_mesh_scene,
            pipe_mesh_opaque,
            pipe_mesh_msaa,
            bgl_shadow,
            pipe_shadow,
            _shadow_tex: shadow_tex,
            shadow_view,
            shadow_sampler,
            msaa_cache: None,
            bgl_stylize,
            pipe_pv_stylize,
            bgl_glass_panel,
            pipe_glass_panel,
            meshes: HashMap::new(),
            mat_buf: GrowBuffer::new(
                device,
                4096,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                "mesh-3d-materials",
            ),
            inst_buf: GrowBuffer::new(
                device,
                65536,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                "mesh-3d-instances",
            ),
            skin_vert_buf: GrowBuffer::new(
                device,
                4096,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                "mesh-3d-skin-verts",
            ),
            bone_buf: GrowBuffer::new(
                device,
                4096,
                wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                "mesh-3d-bones",
            ),
            mesh_uploads: 0,
        }
    }

    pub(crate) fn sync_mesh(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mesh: &RtMesh) {
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            return;
        }
        if let Some(existing) = self.meshes.get(&mesh.id)
            && existing.version == mesh.version
        {
            return;
        }
        let v_bytes = bytemuck::cast_slice(&mesh.vertices);
        let i_bytes = bytemuck::cast_slice(&mesh.indices);
        let vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh-3d-vb"),
            size: v_bytes.len().max(32) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ib = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh-3d-ib"),
            size: i_bytes.len().max(16) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&vb, 0, v_bytes);
        queue.write_buffer(&ib, 0, i_bytes);
        self.meshes.insert(
            mesh.id,
            CachedGpuMesh {
                version: mesh.version,
                vb,
                ib,
                index_count: mesh.indices.len() as u32,
            },
        );
        self.mesh_uploads += 1;
    }

    pub(crate) fn prepare_scene(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        camera_eye: glam::Vec3,
        scene: &RasterScene3D,
    ) -> PreparedMeshFrame {
        for m in &scene.meshes {
            self.sync_mesh(device, queue, m);
        }

        let mat_count = scene.materials.len().max(1);
        let mut gpu_mats = Vec::with_capacity(mat_count);
        if scene.materials.is_empty() {
            gpu_mats.push(pack_material(&MeshMaterial3D::default()));
        } else {
            for m in &scene.materials {
                gpu_mats.push(pack_material(m));
            }
        }
        self.mat_buf
            .write(device, queue, bytemuck::cast_slice(&gpu_mats));

        // Pack optional GPU linear-blend skinning vertex tables & bone matrices (zero cost when empty!)
        let mut skin_lookup: HashMap<u64, u32> = HashMap::new();
        let mut packed_skin_verts: Vec<SkinnedVertexExt> = Vec::new();
        for sm in &scene.skin_meshes {
            if !sm.vertices.is_empty() {
                let base = packed_skin_verts.len() as u32;
                packed_skin_verts.extend_from_slice(&sm.vertices);
                skin_lookup.insert(sm.mesh_id, base);
            }
        }
        if packed_skin_verts.is_empty() {
            packed_skin_verts.push(SkinnedVertexExt::default());
        }
        self.skin_vert_buf
            .write(device, queue, bytemuck::cast_slice(&packed_skin_verts));

        let has_bones = !scene.bone_matrices.is_empty();
        if has_bones {
            self.bone_buf
                .write(device, queue, bytemuck::cast_slice(&scene.bone_matrices));
        } else {
            let ident = [glam::Mat4::IDENTITY.to_cols_array_2d()];
            self.bone_buf
                .write(device, queue, bytemuck::cast_slice(&ident));
        }
        let max_bone_idx = scene.bone_matrices.len().saturating_sub(1) as u32;

        // Pack all instances (main layer <= 0 first, breakout layer > 0 second) into one GPU storage buffer!
        let mut gpu_insts: Vec<GpuMeshInstance> = Vec::new();
        let mut main_draws = Vec::new();
        let mut breakout_draws = Vec::new();

        let pack_skin_flags = |mesh_id: u64, palette_off: Option<u32>| -> (u32, u32) {
            if has_bones
                && let Some(off) = palette_off
                && let Some(&base) = skin_lookup.get(&mesh_id)
            {
                (base + 1, off.min(max_bone_idx))
            } else {
                (0, 0)
            }
        };

        for batch in &scene.batches {
            if !self.meshes.contains_key(&batch.mesh_id) {
                continue;
            }
            let first = gpu_insts.len() as u32;
            for inst in &batch.instances {
                if inst.layer <= 0 {
                    let (skin_flag, bone_off) =
                        pack_skin_flags(batch.mesh_id, inst.skin_palette_offset);
                    gpu_insts.push(GpuMeshInstance {
                        model_0: inst.model[0],
                        model_1: inst.model[1],
                        model_2: inst.model[2],
                        model_3: inst.model[3],
                        color_tint: inst.color_tint,
                        emissive_tint: inst.emissive_tint,
                        meta: [
                            inst.material_index.min((mat_count - 1) as u32),
                            0,
                            skin_flag,
                            bone_off,
                        ],
                    });
                }
            }
            let count = (gpu_insts.len() as u32) - first;
            if count > 0 {
                main_draws.push(PreparedDrawCall {
                    mesh_id: batch.mesh_id,
                    first_instance: first,
                    instance_count: count,
                });
            }
        }

        for batch in &scene.batches {
            if !self.meshes.contains_key(&batch.mesh_id) {
                continue;
            }
            let first = gpu_insts.len() as u32;
            for inst in &batch.instances {
                if inst.layer > 0 {
                    let (skin_flag, bone_off) =
                        pack_skin_flags(batch.mesh_id, inst.skin_palette_offset);
                    gpu_insts.push(GpuMeshInstance {
                        model_0: inst.model[0],
                        model_1: inst.model[1],
                        model_2: inst.model[2],
                        model_3: inst.model[3],
                        color_tint: inst.color_tint,
                        emissive_tint: inst.emissive_tint,
                        meta: [
                            inst.material_index.min((mat_count - 1) as u32),
                            1,
                            skin_flag,
                            bone_off,
                        ],
                    });
                }
            }
            let count = (gpu_insts.len() as u32) - first;
            if count > 0 {
                breakout_draws.push(PreparedDrawCall {
                    mesh_id: batch.mesh_id,
                    first_instance: first,
                    instance_count: count,
                });
            }
        }

        if gpu_insts.is_empty() {
            gpu_insts.push(GpuMeshInstance::zeroed());
        }
        self.inst_buf
            .write(device, queue, bytemuck::cast_slice(&gpu_insts));

        let mut lights = [GpuLight3D::zeroed(); 4];
        let light_count = scene.lights.len().min(4);
        for (i, lt) in scene.lights.iter().take(4).enumerate() {
            lights[i] = GpuLight3D {
                vec_intensity: [lt.vector[0], lt.vector[1], lt.vector[2], lt.intensity],
                color_type: [lt.color[0], lt.color[1], lt.color[2], lt.is_point],
            };
        }

        // Compute tight directional orthographic shadow matrix from primary directional light `lights[0]`
        let (has_shadow, light_vp) = if let Some(l0) = scene.lights.first()
            && l0.is_point < 0.5
        {
            let dir = glam::Vec3::from(l0.vector).normalize_or_zero();
            let dir = if dir.length_squared() < 1e-4 {
                glam::Vec3::new(0.5, 0.85, 0.5).normalize()
            } else {
                dir
            };
            let up = if dir.y.abs() > 0.96 {
                glam::Vec3::Z
            } else {
                glam::Vec3::Y
            };
            let eye = dir * 16.0;
            let f = (-eye).normalize();
            let r = f.cross(up).normalize();
            let u = r.cross(f);
            let view = glam::Mat4::from_cols(
                glam::Vec4::new(r.x, u.x, -f.x, 0.0),
                glam::Vec4::new(r.y, u.y, -f.y, 0.0),
                glam::Vec4::new(r.z, u.z, -f.z, 0.0),
                glam::Vec4::new(-r.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
            );
            let half = 8.5f32;
            let near = 0.5f32;
            let far = 36.0f32;
            let inv_d = 1.0 / (far - near);
            let proj = glam::Mat4::from_cols(
                glam::Vec4::new(1.0 / half, 0.0, 0.0, 0.0),
                glam::Vec4::new(0.0, 1.0 / half, 0.0, 0.0),
                glam::Vec4::new(0.0, 0.0, -inv_d, 0.0),
                glam::Vec4::new(0.0, 0.0, -near * inv_d, 1.0),
            );
            (true, (proj * view).to_cols_array_2d())
        } else {
            (false, glam::Mat4::IDENTITY.to_cols_array_2d())
        };

        let scene_uniform = MeshSceneUniform {
            camera_eye: [
                camera_eye.x,
                camera_eye.y,
                camera_eye.z,
                if has_shadow { 1.0 } else { 0.0 },
            ],
            ambient_sky: [
                scene.ambient_sky[0],
                scene.ambient_sky[1],
                scene.ambient_sky[2],
                light_count as f32,
            ],
            ambient_ground: [
                scene.ambient_ground[0],
                scene.ambient_ground[1],
                scene.ambient_ground[2],
                scene.fog_density,
            ],
            fog_params: [
                scene.fog_color[0],
                scene.fog_color[1],
                scene.fog_color[2],
                scene.fog_start,
            ],
            light_view_proj: light_vp,
            lights,
        };

        PreparedMeshFrame {
            scene_uniform,
            shadow_uniform: ShadowUniform {
                light_view_proj: light_vp,
            },
            has_shadow,
            main_draws,
            breakout_draws,
        }
    }

    pub(crate) fn ensure_msaa_targets(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> (&wgpu::TextureView, &wgpu::TextureView) {
        let needs_new = self
            .msaa_cache
            .as_ref()
            .is_none_or(|c| c.width != width || c.height != height);
        if needs_new {
            let color_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("mesh-3d-msaa4-hdr"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
            let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("mesh-3d-msaa4-depth"),
                size: wgpu::Extent3d {
                    width: width.max(1),
                    height: height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 4,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.msaa_cache = Some(CachedMsaaTargets {
                width,
                height,
                _color_tex: color_tex,
                color_view,
                _depth_tex: depth_tex,
                depth_view,
            });
        }
        let c = self.msaa_cache.as_ref().unwrap();
        (&c.color_view, &c.depth_view)
    }

    pub(crate) fn draw_shadow_calls<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        bg_shadow: &'a wgpu::BindGroup,
        shadow_off: u32,
        main_calls: &[PreparedDrawCall],
        breakout_calls: &[PreparedDrawCall],
    ) {
        if main_calls.is_empty() && breakout_calls.is_empty() {
            return;
        }
        rpass.set_pipeline(&self.pipe_shadow);
        rpass.set_bind_group(0, bg_shadow, &[shadow_off]);
        for dc in main_calls.iter().chain(breakout_calls.iter()) {
            if let Some(m) = self.meshes.get(&dc.mesh_id) {
                rpass.set_vertex_buffer(0, m.vb.slice(..));
                rpass.set_index_buffer(m.ib.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(
                    0..m.index_count,
                    0,
                    dc.first_instance..(dc.first_instance + dc.instance_count),
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_calls<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        bg_camera_3d: &'a wgpu::BindGroup,
        cam_off: u32,
        bg_mesh_scene: &'a wgpu::BindGroup,
        scene_off: u32,
        calls: &[PreparedDrawCall],
        msaa: bool,
    ) {
        if calls.is_empty() {
            return;
        }
        rpass.set_pipeline(if msaa {
            &self.pipe_mesh_msaa
        } else {
            &self.pipe_mesh_opaque
        });
        rpass.set_bind_group(0, bg_camera_3d, &[cam_off]);
        rpass.set_bind_group(1, bg_mesh_scene, &[scene_off]);
        for dc in calls {
            if let Some(m) = self.meshes.get(&dc.mesh_id) {
                rpass.set_vertex_buffer(0, m.vb.slice(..));
                rpass.set_index_buffer(m.ib.slice(..), wgpu::IndexFormat::Uint32);
                rpass.draw_indexed(
                    0..m.index_count,
                    0,
                    dc.first_instance..(dc.first_instance + dc.instance_count),
                );
            }
        }
    }

    #[allow(dead_code)]
    pub(crate) fn mesh_uploads(&self) -> u64 {
        self.mesh_uploads
    }
}

fn pack_material(m: &MeshMaterial3D) -> GpuMeshMaterial {
    GpuMeshMaterial {
        base_color: m.base_color,
        emissive: m.emissive,
        pbr: [
            m.roughness,
            m.metallic,
            m.rim_strength,
            m.shading as u32 as f32,
        ],
        wire: [
            m.wireframe_color[0],
            m.wireframe_color[1],
            m.wireframe_color[2],
            m.wireframe_overlay,
        ],
    }
}
