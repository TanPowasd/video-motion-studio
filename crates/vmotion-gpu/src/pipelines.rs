//! Built-in HDR GPU pipelines (dynamic-offset uniform slab) + GPU NV12 compute + custom WGSL cache.

use crate::error::GpuError;
use bytemuck::{Pod, Zeroable};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::num::NonZeroU64;
use vmotion_native_cpp::RibbonVertex;

/// Internal linear HDR render target format across the entire Render Graph.
pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Final tone-mapped SDR output texture format.
pub const SDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// 3D depth buffer format.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// 2D viewport resolution uniform shared by ribbon and SDF pipelines.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Globals2DUniform {
    /// `[width, height]` in pixels.
    pub resolution: [f32; 2],
    /// `[1.0 / width, 1.0 / height]`.
    pub inv_resolution: [f32; 2],
}

/// 3D camera uniform shared by point cloud, wireframe, and sub-scene card pipelines.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct CameraUniform {
    /// Column-major right-handed view-projection matrix (`wgpu` NDC `z in [0, 1]`).
    pub view_proj: [[f32; 4]; 4],
    /// `[width, height]` in pixels.
    pub resolution: [f32; 2],
    /// `[1.0 / width, 1.0 / height]`.
    pub inv_resolution: [f32; 2],
    /// Vertical focal length in pixels.
    pub focal_px: f32,
    /// Padding.
    pub _pad: [f32; 3],
}

/// Per-card 3D uniform block for `card_3d.wgsl`.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct CardUniform {
    /// World model matrix.
    pub model: [[f32; 4]; 4],
    /// `[opacity, border_width, corner_radius, pad]`.
    pub params: [f32; 4],
    /// Linear HDR border tint.
    pub border_color: [f32; 4],
}

/// Post-processing & 3-way color grading / 3D LUT uniform block shared across Bloom / Water / Grade / NV12 passes.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct PostUniform {
    /// `[width, height, inv_w, inv_h]`.
    pub resolution: [f32; 4],
    /// `[time_sec, frame_f32, param0, param1]`.
    pub p0: [f32; 4],
    /// `[param2, param3, param4, param5]`.
    pub p1: [f32; 4],
    /// `[lift_r, lift_g, lift_b, contrast]`.
    pub lift_contrast: [f32; 4],
    /// `[gamma_r, gamma_g, gamma_b, saturation]`.
    pub gamma_sat: [f32; 4],
    /// `[gain_r, gain_g, gain_b, temperature]`.
    pub gain_temp: [f32; 4],
    /// `[tint, lut_strength, lut_size, reserved]`.
    pub tint_lut: [f32; 4],
}

impl PostUniform {
    /// Construct a neutral `PostUniform` for Bloom / Water passes (neutral 3-way grading & LUT disabled).
    #[inline]
    pub const fn simple(resolution: [f32; 4], p0: [f32; 4], p1: [f32; 4]) -> Self {
        Self {
            resolution,
            p0,
            p1,
            lift_contrast: [0.0, 0.0, 0.0, 1.0],
            gamma_sat: [1.0, 1.0, 1.0, 1.0],
            gain_temp: [1.0, 1.0, 1.0, 0.0],
            tint_lut: [0.0, 0.0, 2.0, 0.0],
        }
    }
}

/// Uniform block automatically supplied to every custom AI WGSL pass at `@group(0) @binding(0)`.
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct CustomShaderUniforms {
    /// `[width, height, inv_w, inv_h]`.
    pub resolution: [f32; 4],
    /// `[seconds, frame_f32, fps, seed_f32]`.
    pub clock: [f32; 4],
    /// 16 user-defined `vec4<f32>` parameter slots.
    pub user: [[f32; 4]; 16],
}

/// Premultiplied alpha blend state for linear HDR compositing.
pub const BLEND_PREMUL_ALPHA: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Pure additive HDR glow blend state (`src + dst`).
pub const BLEND_ADDITIVE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Premultiplied Multiply blend (`src * dst + dst * (1 - src_a)`).
pub const BLEND_MULTIPLY: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Dst,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Optical Screen brightening blend (`src + dst * (1 - src)`).
pub const BLEND_SCREEN: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrc,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Fixed-function Exclusion / Difference inversion (`src*(1-dst) + dst*(1-src)` — exact black/white invert!).
pub const BLEND_DIFFERENCE: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::OneMinusDst,
        dst_factor: wgpu::BlendFactor::OneMinusSrc,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
};

/// Collection of all compiled built-in render & compute pipelines using dynamic uniform offsets.
pub struct BuiltinPipelines {
    /// Linear clamp-to-edge texture sampler.
    pub linear_sampler: wgpu::Sampler,

    // Layouts (binding 0 uniforms use `has_dynamic_offset: true` -> ZERO per-frame buffer allocations!)
    /// `@group(0)` dynamic uniform buffer for 2D passes.
    pub bgl_globals_2d: wgpu::BindGroupLayout,
    /// `@group(1)` storage buffers `[rects, glows]` for SDF 2D passes.
    pub bgl_sdf_storage: wgpu::BindGroupLayout,
    /// `@group(0)` dynamic uniform buffer for 3D passes.
    pub bgl_camera_3d: wgpu::BindGroupLayout,
    /// `@group(1)` single read-only storage buffer for 3D particles / wire edges.
    pub bgl_storage_ro: wgpu::BindGroupLayout,
    /// `@group(1)` dynamic uniform + sampled texture + sampler for 3D sub-scene cards.
    pub bgl_card_3d: wgpu::BindGroupLayout,
    /// `@group(0)` post-processing layout: dynamic uniform + tex_a + tex_b + sampler.
    pub bgl_postfx: wgpu::BindGroupLayout,
    /// `@group(0)` RGBA grade layout: dynamic uniform + scene + bloom + sampler + 3D LUT.
    pub bgl_grade_rgba: wgpu::BindGroupLayout,
    /// `@group(0)` GPU NV12 compute layout: dynamic uniform + scene + bloom + sampler + nv12_out + 3D LUT.
    pub bgl_grade_nv12: wgpu::BindGroupLayout,
    /// `@group(0)` custom AI WGSL pass layout: dynamic uniform + input tex + sampler + audio storage.
    pub bgl_custom_wgsl: wgpu::BindGroupLayout,

    // Render pipelines
    /// 2D Ribbon (Alpha).
    pub ribbon_alpha: wgpu::RenderPipeline,
    /// 2D Ribbon (Additive HDR).
    pub ribbon_additive: wgpu::RenderPipeline,
    /// 2D SDF RoundedRect (Alpha).
    pub rect_alpha: wgpu::RenderPipeline,
    /// 2D SDF RoundedRect (Additive HDR).
    pub rect_additive: wgpu::RenderPipeline,
    /// 2D SDF RadialGlow (Alpha).
    pub glow_alpha: wgpu::RenderPipeline,
    /// 2D SDF RadialGlow (Additive HDR).
    pub glow_additive: wgpu::RenderPipeline,
    /// 3D GPU Instanced Point Cloud (Alpha).
    pub particles_alpha: wgpu::RenderPipeline,
    /// 3D GPU Instanced Point Cloud (Additive HDR).
    pub particles_additive: wgpu::RenderPipeline,
    /// 3D Antialiased Glowing Wireframe (Alpha).
    pub wireframe_alpha: wgpu::RenderPipeline,
    /// 3D Antialiased Glowing Wireframe (Additive HDR).
    pub wireframe_additive: wgpu::RenderPipeline,
    /// 3D Sub-Scene Perspective Card (depth-tested).
    pub card_3d: wgpu::RenderPipeline,
    /// PostFX: Bloom Bright Extract (Karis average).
    pub bloom_extract: wgpu::RenderPipeline,
    /// PostFX: Kawase Downsample.
    pub bloom_downsample: wgpu::RenderPipeline,
    /// PostFX: Kawase Upsample (Additive into upper mip).
    pub bloom_upsample_add: wgpu::RenderPipeline,
    /// PostFX: Horizon Water Reflection & Ripples.
    pub water_reflect: wgpu::RenderPipeline,
    /// PostFX: Final Grade + Tone Mapping -> `Rgba8Unorm`.
    pub grade_tonemap: wgpu::RenderPipeline,
    /// Compute: Single-pass Grade + Tone Mapping + BT.709 NV12 packing directly on GPU!
    pub grade_nv12: wgpu::ComputePipeline,
}

#[inline]
fn dyn_uniform_entry<T>(
    binding: u32,
    visibility: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: NonZeroU64::new(std::mem::size_of::<T>() as u64),
        },
        count: None,
    }
}

impl BuiltinPipelines {
    /// Compile all built-in linear-HDR render and compute pipelines once at engine startup.
    pub fn new(device: &wgpu::Device) -> Self {
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vmotion-linear-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let bgl_globals_2d = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-globals-2d"),
            entries: &[dyn_uniform_entry::<Globals2DUniform>(
                0,
                wgpu::ShaderStages::VERTEX_FRAGMENT,
            )],
        });

        let bgl_sdf_storage = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-sdf-storage"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let bgl_camera_3d = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-camera-3d"),
            entries: &[dyn_uniform_entry::<CameraUniform>(
                0,
                wgpu::ShaderStages::VERTEX_FRAGMENT,
            )],
        });

        let bgl_storage_ro = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-storage-ro"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let bgl_card_3d = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-card-3d"),
            entries: &[
                dyn_uniform_entry::<CardUniform>(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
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
        });

        let bgl_postfx = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-postfx"),
            entries: &[
                dyn_uniform_entry::<PostUniform>(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let bgl_grade_rgba = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-grade-rgba"),
            entries: &[
                dyn_uniform_entry::<PostUniform>(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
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
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let bgl_grade_nv12 = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-grade-nv12"),
            entries: &[
                dyn_uniform_entry::<PostUniform>(0, wgpu::ShaderStages::COMPUTE),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D3,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let bgl_custom_wgsl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-custom-wgsl"),
            entries: &[
                dyn_uniform_entry::<CustomShaderUniforms>(0, wgpu::ShaderStages::VERTEX_FRAGMENT),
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
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        // 1. 2D Ribbon pipelines
        let ribbon_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ribbon-2d-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/ribbon_2d.wgsl").into()),
        });
        let ribbon_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ribbon-2d-layout"),
            bind_group_layouts: &[Some(&bgl_globals_2d)],
            immediate_size: 0,
        });
        let ribbon_vbl = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<RibbonVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 32,
                    shader_location: 2,
                },
            ],
        })];
        let make_ribbon = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&ribbon_layout),
                vertex: wgpu::VertexState {
                    module: &ribbon_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &ribbon_vbl,
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &ribbon_shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let ribbon_alpha = make_ribbon("ribbon-alpha", BLEND_PREMUL_ALPHA);
        let ribbon_additive = make_ribbon("ribbon-additive", BLEND_ADDITIVE);

        // 2. 2D SDF pipelines
        let sdf_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sdf-2d-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/sdf_2d.wgsl").into()),
        });
        let sdf_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sdf-2d-layout"),
            bind_group_layouts: &[Some(&bgl_globals_2d), Some(&bgl_sdf_storage)],
            immediate_size: 0,
        });
        let make_sdf = |label: &str, vs: &str, fs: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&sdf_layout),
                vertex: wgpu::VertexState {
                    module: &sdf_shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &sdf_shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let rect_alpha = make_sdf("rect-alpha", "vs_rect", "fs_rect", BLEND_PREMUL_ALPHA);
        let rect_additive = make_sdf("rect-additive", "vs_rect", "fs_rect", BLEND_ADDITIVE);
        let glow_alpha = make_sdf("glow-alpha", "vs_glow", "fs_glow", BLEND_PREMUL_ALPHA);
        let glow_additive = make_sdf("glow-additive", "vs_glow", "fs_glow", BLEND_ADDITIVE);

        // 3. 3D pipelines
        let depth_ro = Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });
        let depth_rw = Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let layout_3d_storage = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("layout-3d-storage"),
            bind_group_layouts: &[Some(&bgl_camera_3d), Some(&bgl_storage_ro)],
            immediate_size: 0,
        });

        let make_3d = |label: &str,
                       module: &wgpu::ShaderModule,
                       layout: &wgpu::PipelineLayout,
                       depth: Option<wgpu::DepthStencilState>,
                       blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: depth,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let particles_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particles-3d-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/particles_3d.wgsl").into()),
        });
        let particles_alpha = make_3d(
            "particles-alpha",
            &particles_shader,
            &layout_3d_storage,
            depth_ro.clone(),
            BLEND_PREMUL_ALPHA,
        );
        let particles_additive = make_3d(
            "particles-additive",
            &particles_shader,
            &layout_3d_storage,
            depth_ro.clone(),
            BLEND_ADDITIVE,
        );

        let wire_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("wireframe-3d-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/wireframe_3d.wgsl").into()),
        });
        let wireframe_alpha = make_3d(
            "wireframe-alpha",
            &wire_shader,
            &layout_3d_storage,
            depth_ro.clone(),
            BLEND_PREMUL_ALPHA,
        );
        let wireframe_additive = make_3d(
            "wireframe-additive",
            &wire_shader,
            &layout_3d_storage,
            depth_ro,
            BLEND_ADDITIVE,
        );

        let card_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("card-3d-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/card_3d.wgsl").into()),
        });
        let card_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("card-3d-layout"),
            bind_group_layouts: &[Some(&bgl_camera_3d), Some(&bgl_card_3d)],
            immediate_size: 0,
        });
        let card_3d = make_3d(
            "card-3d",
            &card_shader,
            &card_layout,
            depth_rw,
            BLEND_PREMUL_ALPHA,
        );

        // 4. Multi-pass HDR PostFX render pipelines
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("postfx-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/postfx.wgsl").into()),
        });
        let post_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("postfx-layout"),
            bind_group_layouts: &[Some(&bgl_postfx)],
            immediate_size: 0,
        });
        let make_post = |label: &str,
                         fs: &str,
                         format: wgpu::TextureFormat,
                         blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&post_layout),
                vertex: wgpu::VertexState {
                    module: &post_shader,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &post_shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let bloom_extract = make_post("bloom-extract", "fs_bloom_extract", HDR_FORMAT, None);
        let bloom_downsample = make_post("bloom-down", "fs_bloom_downsample", HDR_FORMAT, None);
        let bloom_upsample_add = make_post(
            "bloom-up-add",
            "fs_bloom_upsample",
            HDR_FORMAT,
            Some(BLEND_ADDITIVE),
        );
        let water_reflect = make_post("water-reflect", "fs_water_reflect", HDR_FORMAT, None);
        let grade_rgba_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grade-rgba-layout"),
            bind_group_layouts: &[Some(&bgl_grade_rgba)],
            immediate_size: 0,
        });
        let grade_tonemap = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grade-tonemap"),
            layout: Some(&grade_rgba_layout),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_grade_tonemap"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: SDR_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        // 5. GPU Grade + BT.709 NV12 Compute Pipeline
        let nv12_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("grade-nv12-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/grade_nv12.wgsl").into()),
        });
        let nv12_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grade-nv12-layout"),
            bind_group_layouts: &[Some(&bgl_grade_nv12)],
            immediate_size: 0,
        });
        let grade_nv12 = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("grade-nv12-compute"),
            layout: Some(&nv12_layout),
            module: &nv12_shader,
            entry_point: Some("cs_grade_nv12"),
            compilation_options: Default::default(),
            cache: None,
        });

        Self {
            linear_sampler,
            bgl_globals_2d,
            bgl_sdf_storage,
            bgl_camera_3d,
            bgl_storage_ro,
            bgl_card_3d,
            bgl_postfx,
            bgl_grade_rgba,
            bgl_grade_nv12,
            bgl_custom_wgsl,
            ribbon_alpha,
            ribbon_additive,
            rect_alpha,
            rect_additive,
            glow_alpha,
            glow_additive,
            particles_alpha,
            particles_additive,
            wireframe_alpha,
            wireframe_additive,
            card_3d,
            bloom_extract,
            bloom_downsample,
            bloom_upsample_add,
            water_reflect,
            grade_tonemap,
            grade_nv12,
        }
    }

    /// Build a `grade_tonemap` render pipeline targeting an arbitrary window Swapchain texture format
    /// (e.g. `Bgra8Unorm` or `Rgba8Unorm`), sharing 100% of the exact export color/LUT shader!
    pub fn create_grade_pipeline_for_format(
        &self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> wgpu::RenderPipeline {
        let post_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vmotion-surface-grade-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/postfx.wgsl").into()),
        });
        let grade_rgba_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("surface-grade-layout"),
            bind_group_layouts: &[Some(&self.bgl_grade_rgba)],
            immediate_size: 0,
        });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("surface-grade-tonemap"),
            layout: Some(&grade_rgba_layout),
            vertex: wgpu::VertexState {
                module: &post_shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &post_shader,
                entry_point: Some("fs_grade_tonemap"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

/// Content-hash cache for user/AI-supplied custom WGSL fragment passes.
///
/// Shaders receive standard bindings:
/// - `@group(0) @binding(0) var<uniform> u: CustomShaderUniforms;`
/// - `@group(0) @binding(1) var input_tex: texture_2d<f32>;`
/// - `@group(0) @binding(2) var input_sampler: sampler;`
/// - `@group(0) @binding(3) var<storage, read> audio: AudioGpuFrame;`
///
/// User shaders only need to define `@fragment fn fs_main(in: FsIn) -> @location(0) vec4<f32>`.
#[derive(Default)]
pub struct CustomShaderCache {
    pipelines: HashMap<[u8; 32], wgpu::RenderPipeline>,
}

const CUSTOM_PREAMBLE: &str = r#"
struct CustomUniforms {
    resolution: vec4<f32>,
    clock: vec4<f32>,
    user: array<vec4<f32>, 16>,
};

struct AudioFrame {
    summary: vec4<f32>,
    bands_lo: vec4<f32>,
    bands_hi: vec4<f32>,
    timing: vec4<f32>,
    spectrum: array<f32, 128>,
    waveform: array<f32, 512>,
};

@group(0) @binding(0) var<uniform> u: CustomUniforms;
@group(0) @binding(1) var input_tex: texture_2d<f32>;
@group(0) @binding(2) var input_sampler: sampler;
@group(0) @binding(3) var<storage, read> audio: AudioFrame;

struct FsIn {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) vid: u32) -> FsIn {
    let x = f32((vid & 1u) << 2u) - 1.0;
    let y = f32((vid & 2u) << 1u) - 1.0;
    var out: FsIn;
    out.clip_pos = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>(x * 0.5 + 0.5, 0.5 - y * 0.5);
    return out;
}
"#;

impl CustomShaderCache {
    /// Compile or fetch a cached custom WGSL render pipeline.
    pub fn get_or_compile(
        &mut self,
        device: &wgpu::Device,
        bgl: &wgpu::BindGroupLayout,
        pass_id: &str,
        user_wgsl: &str,
    ) -> Result<&wgpu::RenderPipeline, GpuError> {
        let mut hasher = Sha256::new();
        hasher.update(user_wgsl.as_bytes());
        let key: [u8; 32] = hasher.finalize().into();

        if !self.pipelines.contains_key(&key) {
            let full_source = format!("{CUSTOM_PREAMBLE}\n{user_wgsl}\n");
            let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(pass_id),
                source: wgpu::ShaderSource::Wgsl(full_source.into()),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(pass_id),
                bind_group_layouts: &[Some(bgl)],
                immediate_size: 0,
            });
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(pass_id),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_fullscreen"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            if let Some(err) = pollster::block_on(guard.pop()) {
                return Err(GpuError::ShaderCompile {
                    pass: pass_id.to_owned(),
                    message: err.to_string(),
                });
            }
            if self.pipelines.len() >= 64 {
                self.pipelines.clear();
            }
            self.pipelines.insert(key, pipeline);
        }

        Ok(self.pipelines.get(&key).expect("just inserted"))
    }
}
