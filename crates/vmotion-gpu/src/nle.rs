//! GPU NLE Composite Engine (`nle_composite.wgsl`):
//! Chroma Key + Spill Suppression + Analytic Vector Mask + 256-Point RGB/Luma Curves + HSL Qualifier.

use crate::pipelines::HDR_FORMAT;
use crate::pool::{GrowBuffer, UniformSlab};
use crate::text_image::TextAndImageEngine;
use bytemuck::{Pod, Zeroable};
use std::num::NonZeroU64;
use vmotion_core::{NleClipEffect, VectorMaskShape};

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct NleCompositeUniform {
    pub chroma_key: [f32; 4],
    pub chroma_params: [f32; 4],
    pub mask_geom: [f32; 4],
    pub mask_params: [f32; 4],
    pub flags: [f32; 4],
    pub hsl_range0: [f32; 4],
    pub hsl_range1: [f32; 4],
    pub hsl_adjust: [f32; 4],
    pub bg_color: [f32; 4],
    pub meta: [f32; 4],
}

pub(crate) struct PreparedNleEffect {
    pub uniform_off: u32,
    pub source_image_id: Option<u64>,
}

/// Persistent GPU subsystem for NLE chroma keying, vector masking, RGB/Luma curves, and HSL qualifier.
pub(crate) struct NleCompositeEngine {
    pub bgl_nle: wgpu::BindGroupLayout,
    pub pipe_nle: wgpu::RenderPipeline,
    pub curve_buf: GrowBuffer,
}

impl NleCompositeEngine {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nle-composite-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/nle_composite.wgsl").into()),
        });
        let bgl_nle = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-nle-composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<NleCompositeUniform>() as u64,
                        ),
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
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-nle-composite"),
            bind_group_layouts: &[Some(&bgl_nle)],
            immediate_size: 0,
        });
        let pipe_nle = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipe-nle-composite"),
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &sm,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &sm,
                entry_point: Some("fs_nle_composite"),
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

        let mut curve_buf = GrowBuffer::new(
            device,
            256 * 16,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            "nle-curve-luts",
        );
        // Initialize identity 256-entry LUT so buffer is valid immediately
        let identity: Vec<[f32; 4]> = (0..256)
            .map(|i| {
                let v = i as f32 / 255.0;
                [v, v, v, v]
            })
            .collect();
        curve_buf.write(device, queue, bytemuck::cast_slice(&identity));

        Self {
            bgl_nle,
            pipe_nle,
            curve_buf,
        }
    }

    /// Stage all active `NleClipEffect` passes and their 256-entry curve LUTs in ONE GPU buffer upload.
    pub(crate) fn prepare_effects(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniforms: &mut UniformSlab,
        effects: &[NleClipEffect],
        width: u32,
        height: u32,
    ) -> Vec<PreparedNleEffect> {
        let mut prepared = Vec::new();
        let mut curve_data: Vec<[f32; 4]> = Vec::new();
        let aspect = width.max(1) as f32 / height.max(1) as f32;

        for eff in effects {
            if !eff.is_active() {
                continue;
            }
            let curve_base = if eff.curves.enabled {
                let base = curve_data.len() as u32;
                for i in 0..256 {
                    curve_data.push([
                        eff.curves.luma[i],
                        eff.curves.red[i],
                        eff.curves.green[i],
                        eff.curves.blue[i],
                    ]);
                }
                base
            } else {
                0
            };

            let ck = eff.chroma_key;
            let mk = eff.mask;
            let hsl = eff.hsl_qualifier;
            let shape_id = match mk.shape {
                VectorMaskShape::None => 0.0,
                VectorMaskShape::Rect => 1.0,
                VectorMaskShape::Ellipse => 2.0,
            };
            let uniform_off = uniforms.push(&NleCompositeUniform {
                chroma_key: [
                    ck.key_color[0],
                    ck.key_color[1],
                    ck.key_color[2],
                    if ck.enabled { 1.0 } else { 0.0 },
                ],
                chroma_params: [
                    ck.similarity,
                    ck.smoothness,
                    ck.spill_suppress,
                    ck.edge_shrink,
                ],
                mask_geom: [
                    mk.center[0],
                    mk.center[1],
                    mk.size[0].max(0.0) * 0.5,
                    mk.size[1].max(0.0) * 0.5,
                ],
                mask_params: [shape_id, mk.corner_radius, mk.rotation_rad, mk.feather],
                flags: [
                    if mk.invert { 1.0 } else { 0.0 },
                    eff.opacity,
                    if eff.curves.enabled { 1.0 } else { 0.0 },
                    if eff.source_image_id.is_some() {
                        1.0
                    } else {
                        0.0
                    },
                ],
                hsl_range0: [
                    if hsl.enabled { 1.0 } else { 0.0 },
                    hsl.hue_center,
                    hsl.hue_width,
                    hsl.softness,
                ],
                hsl_range1: [hsl.sat_min, hsl.sat_max, hsl.luma_min, hsl.luma_max],
                hsl_adjust: [
                    hsl.hue_shift,
                    hsl.sat_scale,
                    hsl.luma_offset,
                    if hsl.invert { 1.0 } else { 0.0 },
                ],
                bg_color: eff.background_color,
                meta: [width as f32, height as f32, curve_base as f32, aspect],
            });
            prepared.push(PreparedNleEffect {
                uniform_off,
                source_image_id: eff.source_image_id,
            });
        }

        if !curve_data.is_empty() {
            self.curve_buf
                .write(device, queue, bytemuck::cast_slice(&curve_data));
        }

        prepared
    }

    /// Create a bind group for one NLE composite pass reading `scene_view` + optional `source_image_id`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn make_bind_group(
        &self,
        device: &wgpu::Device,
        uniform_buf: &wgpu::Buffer,
        scene_view: &wgpu::TextureView,
        source_image_id: Option<u64>,
        text_image: &TextAndImageEngine,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        let source_view = source_image_id
            .map(|id| text_image.image_view(id))
            .unwrap_or(scene_view);
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bg-nle-composite"),
            layout: &self.bgl_nle,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: uniform_buf,
                        offset: 0,
                        size: NonZeroU64::new(std::mem::size_of::<NleCompositeUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(scene_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: self.curve_buf.buffer().as_entire_binding(),
                },
            ],
        })
    }
}
