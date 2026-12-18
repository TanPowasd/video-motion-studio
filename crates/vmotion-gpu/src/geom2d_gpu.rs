//! Precision 2D Graphic & Geometric Design GPU Engine:
//! - Analytic GPU SDF 2D Shapes (`shape_2d.wgsl`, 9 shape kinds, gradients, strokes, all 5 blends)
//! - Arbitrary Triangulated Filled Vector Paths (`fill_2d.wgsl`, C++20 ear-clipping meshes)
//! - Sub-pixel Anti-Aliased Track Matte Compositing (`matte_composite.wgsl`, Alpha & Inverted Matte)
//!
//! Uses single-upload per-frame storage/vertex/index packing across main pass AND all `MatteGroup2D`
//! passes, guaranteeing zero GPU buffer-overwrite hazards and preserving exact painter's order!

use crate::pipelines::{
    BLEND_ADDITIVE, BLEND_DIFFERENCE, BLEND_MULTIPLY, BLEND_PREMUL_ALPHA, BLEND_SCREEN, HDR_FORMAT,
};
use crate::pool::{GrowBuffer, UniformSlab};
use crate::text_image::{GpuGlyphInstance, ImageQuadUniform, TextAndImageEngine};
use bytemuck::{Pod, Zeroable};
use std::num::NonZeroU64;
use std::ops::Range;
use vmotion_core::{BlendMode, FillVertex2D, FilledMesh2D, MatteGroup2D, Shape2D};

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct FillMeshUniform {
    pub clip_rect: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct MatteCompositeUniform {
    pub params: [f32; 4],
}

pub(crate) struct ShapeRun {
    pub blend: BlendMode,
    pub range: Range<u32>,
}

pub(crate) struct FillDrawCall {
    pub blend: BlendMode,
    pub index_range: Range<u32>,
    pub clip_uniform_off: u32,
}

pub(crate) struct GlyphRun {
    pub blend: BlendMode,
    pub range: Range<u32>,
}

pub(crate) struct PreparedMatteGroup {
    pub invert_uniform_off: u32,
    pub matte_shapes: Vec<ShapeRun>,
    pub matte_fills: Vec<FillDrawCall>,
    pub matte_glyphs: Vec<GlyphRun>,
    pub content_images: Vec<(wgpu::BindGroup, u32, BlendMode)>,
    pub content_shapes: Vec<ShapeRun>,
    pub content_fills: Vec<FillDrawCall>,
    pub content_glyphs: Vec<GlyphRun>,
}

pub(crate) struct PreparedGeom2DFrame {
    pub has_shapes: bool,
    pub has_fills: bool,
    pub has_matte_glyphs: bool,
    pub main_shapes: Vec<ShapeRun>,
    pub main_fills: Vec<FillDrawCall>,
    pub matte_groups: Vec<PreparedMatteGroup>,
}

/// Persistent GPU subsystem for analytic 2D SDF shapes, arbitrary filled paths, and Track Mattes.
pub(crate) struct Geom2DEngine {
    pub bgl_shapes: wgpu::BindGroupLayout,
    pub pipe_shape: [wgpu::RenderPipeline; 5],

    pub bgl_fill: wgpu::BindGroupLayout,
    pub pipe_fill: [wgpu::RenderPipeline; 5],

    pub bgl_matte: wgpu::BindGroupLayout,
    pub pipe_matte: wgpu::RenderPipeline,

    pub shape_buf: GrowBuffer,
    pub fill_vb: GrowBuffer,
    pub fill_ib: GrowBuffer,
    pub matte_glyph_buf: GrowBuffer,
}

impl Geom2DEngine {
    pub(crate) fn new(device: &wgpu::Device, bgl_globals_2d: &wgpu::BindGroupLayout) -> Self {
        let blends = [
            ("alpha", BLEND_PREMUL_ALPHA),
            ("additive", BLEND_ADDITIVE),
            ("multiply", BLEND_MULTIPLY),
            ("screen", BLEND_SCREEN),
            ("difference", BLEND_DIFFERENCE),
        ];

        // 1. Analytic GPU SDF 2D Shapes (`shape_2d.wgsl`)
        let shape_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shape-2d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/shape_2d.wgsl").into()),
        });
        let bgl_shapes = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-shape-2d"),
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
        let shape_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-shape-2d"),
            bind_group_layouts: &[Some(bgl_globals_2d), Some(&bgl_shapes)],
            immediate_size: 0,
        });
        let pipe_shape = std::array::from_fn(|i| {
            let (name, blend) = blends[i];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("pipe-shape-2d-{name}")),
                layout: Some(&shape_pl),
                vertex: wgpu::VertexState {
                    module: &shape_sm,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shape_sm,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        });

        // 2. Arbitrary Triangulated Filled Vector Paths (`fill_2d.wgsl`)
        let fill_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fill-2d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/fill_2d.wgsl").into()),
        });
        let bgl_fill = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-fill-2d"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(
                        std::mem::size_of::<FillMeshUniform>() as u64,
                    ),
                },
                count: None,
            }],
        });
        let fill_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-fill-2d"),
            bind_group_layouts: &[Some(bgl_globals_2d), Some(&bgl_fill)],
            immediate_size: 0,
        });
        let fill_vbuf_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<FillVertex2D>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 0,
                    shader_location: 0,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x2,
                    offset: 8,
                    shader_location: 1,
                },
                wgpu::VertexAttribute {
                    format: wgpu::VertexFormat::Float32x4,
                    offset: 16,
                    shader_location: 2,
                },
            ],
        };
        let pipe_fill = std::array::from_fn(|i| {
            let (name, blend) = blends[i];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(&format!("pipe-fill-2d-{name}")),
                layout: Some(&fill_pl),
                vertex: wgpu::VertexState {
                    module: &fill_sm,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(fill_vbuf_layout.clone())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &fill_sm,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR_FORMAT,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        });

        // 3. Sub-pixel Anti-Aliased Track Matte Compositor (`matte_composite.wgsl`)
        let matte_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("matte-composite-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/matte_composite.wgsl").into()),
        });
        let bgl_matte = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-matte-composite"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<MatteCompositeUniform>() as u64,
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
            ],
        });
        let matte_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-matte-composite"),
            bind_group_layouts: &[Some(&bgl_matte)],
            immediate_size: 0,
        });
        let pipe_matte = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipe-matte-composite"),
            layout: Some(&matte_pl),
            vertex: wgpu::VertexState {
                module: &matte_sm,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &matte_sm,
                entry_point: Some("fs_main"),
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

        let shape_buf = GrowBuffer::new(
            device,
            64 * 1024,
            wgpu::BufferUsages::STORAGE,
            "geom2d-shapes",
        );
        let fill_vb = GrowBuffer::new(
            device,
            64 * 1024,
            wgpu::BufferUsages::VERTEX,
            "geom2d-fill-vb",
        );
        let fill_ib = GrowBuffer::new(
            device,
            32 * 1024,
            wgpu::BufferUsages::INDEX,
            "geom2d-fill-ib",
        );
        let matte_glyph_buf = GrowBuffer::new(
            device,
            32 * 1024,
            wgpu::BufferUsages::STORAGE,
            "geom2d-matte-glyphs",
        );

        Self {
            bgl_shapes,
            pipe_shape,
            bgl_fill,
            pipe_fill,
            bgl_matte,
            pipe_matte,
            shape_buf,
            fill_vb,
            fill_ib,
            matte_glyph_buf,
        }
    }

    /// Pack and upload all 2D shapes, filled vector meshes, and matte group content/mask geometry
    /// for the entire frame in one contiguous batch (zero buffer-overwrite hazards!).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniforms: &mut UniformSlab,
        text_image: &TextAndImageEngine,
        linear_sampler: &wgpu::Sampler,
        main_shapes: &[Shape2D],
        main_fills: &[FilledMesh2D],
        matte_groups: &[MatteGroup2D],
    ) -> PreparedGeom2DFrame {
        let mut all_shapes: Vec<Shape2D> = Vec::new();
        let mut all_verts: Vec<FillVertex2D> = Vec::new();
        let mut all_indices: Vec<u32> = Vec::new();
        let mut all_matte_glyphs: Vec<GpuGlyphInstance> = Vec::new();

        let main_shape_runs = pack_shapes(main_shapes, &mut all_shapes);
        let main_fill_calls = pack_fills(main_fills, &mut all_verts, &mut all_indices, uniforms);

        let mut prepared_groups = Vec::with_capacity(matte_groups.len());
        for grp in matte_groups {
            let invert_uniform_off = uniforms.push(&MatteCompositeUniform {
                params: [if grp.invert { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            });
            let matte_shapes = pack_shapes(&grp.matte_shapes, &mut all_shapes);
            let matte_fills =
                pack_fills(&grp.matte_meshes, &mut all_verts, &mut all_indices, uniforms);
            let matte_glyphs =
                text_image.pack_glyphs_into(&grp.matte_glyphs, &mut all_matte_glyphs);

            let content_images = grp
                .content_images
                .iter()
                .map(|q| {
                    let off = uniforms.push(&ImageQuadUniform {
                        rect: [q.x, q.y, q.width, q.height],
                        uv_rect: [q.uv_min[0], q.uv_min[1], q.uv_max[0], q.uv_max[1]],
                        radii: q.radii,
                        tint: q.tint.to_array(),
                        clip_rect: q.clip_rect,
                    });
                    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("bg-matte-content-image"),
                        layout: &text_image.bgl_image,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: uniforms.buffer(),
                                    offset: 0,
                                    size: NonZeroU64::new(
                                        std::mem::size_of::<ImageQuadUniform>() as u64,
                                    ),
                                }),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(
                                    text_image.image_view(q.image_id),
                                ),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(linear_sampler),
                            },
                        ],
                    });
                    (bg, off, q.blend)
                })
                .collect();

            let content_shapes = pack_shapes(&grp.content_shapes, &mut all_shapes);
            let content_fills =
                pack_fills(&grp.content_meshes, &mut all_verts, &mut all_indices, uniforms);
            let content_glyphs =
                text_image.pack_glyphs_into(&grp.content_glyphs, &mut all_matte_glyphs);

            prepared_groups.push(PreparedMatteGroup {
                invert_uniform_off,
                matte_shapes,
                matte_fills,
                matte_glyphs,
                content_images,
                content_shapes,
                content_fills,
                content_glyphs,
            });
        }

        let has_shapes = !all_shapes.is_empty();
        if has_shapes {
            self.shape_buf
                .write(device, queue, bytemuck::cast_slice(&all_shapes));
        }
        let has_fills = !all_indices.is_empty();
        if has_fills {
            self.fill_vb
                .write(device, queue, bytemuck::cast_slice(&all_verts));
            self.fill_ib
                .write(device, queue, bytemuck::cast_slice(&all_indices));
        }
        let has_matte_glyphs = !all_matte_glyphs.is_empty();
        if has_matte_glyphs {
            self.matte_glyph_buf
                .write(device, queue, bytemuck::cast_slice(&all_matte_glyphs));
        }

        PreparedGeom2DFrame {
            has_shapes,
            has_fills,
            has_matte_glyphs,
            main_shapes: main_shape_runs,
            main_fills: main_fill_calls,
            matte_groups: prepared_groups,
        }
    }

    pub(crate) fn draw_shapes<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        bg_globals_2d: &'a wgpu::BindGroup,
        u2d_off: u32,
        bg_shapes: &'a wgpu::BindGroup,
        runs: &[ShapeRun],
    ) {
        if runs.is_empty() {
            return;
        }
        for run in runs {
            let pipe = &self.pipe_shape[(run.blend as usize).min(4)];
            rpass.set_pipeline(pipe);
            rpass.set_bind_group(0, bg_globals_2d, &[u2d_off]);
            rpass.set_bind_group(1, bg_shapes, &[]);
            rpass.draw(0..6, run.range.clone());
        }
    }

    pub(crate) fn draw_fills<'a>(
        &'a self,
        rpass: &mut wgpu::RenderPass<'a>,
        bg_globals_2d: &'a wgpu::BindGroup,
        u2d_off: u32,
        bg_fill: &'a wgpu::BindGroup,
        calls: &[FillDrawCall],
    ) {
        if calls.is_empty() {
            return;
        }
        rpass.set_vertex_buffer(0, self.fill_vb.buffer().slice(..));
        rpass.set_index_buffer(self.fill_ib.buffer().slice(..), wgpu::IndexFormat::Uint32);
        for call in calls {
            let pipe = &self.pipe_fill[(call.blend as usize).min(4)];
            rpass.set_pipeline(pipe);
            rpass.set_bind_group(0, bg_globals_2d, &[u2d_off]);
            rpass.set_bind_group(1, bg_fill, &[call.clip_uniform_off]);
            rpass.draw_indexed(call.index_range.clone(), 0, 0..1);
        }
    }
}

fn blend_from_u32(v: u32) -> BlendMode {
    match v {
        1 => BlendMode::Additive,
        2 => BlendMode::Multiply,
        3 => BlendMode::Screen,
        4 => BlendMode::Difference,
        _ => BlendMode::Alpha,
    }
}

fn pack_shapes(shapes: &[Shape2D], out: &mut Vec<Shape2D>) -> Vec<ShapeRun> {
    let mut runs: Vec<ShapeRun> = Vec::new();
    for &s in shapes {
        let idx = out.len() as u32;
        let blend = blend_from_u32(s.flags[1]);
        out.push(s);
        if let Some(last) = runs.last_mut()
            && last.blend == blend
            && last.range.end == idx
        {
            last.range.end = idx + 1;
        } else {
            runs.push(ShapeRun {
                blend,
                range: idx..(idx + 1),
            });
        }
    }
    runs
}

fn pack_fills(
    meshes: &[FilledMesh2D],
    out_verts: &mut Vec<FillVertex2D>,
    out_indices: &mut Vec<u32>,
    uniforms: &mut UniformSlab,
) -> Vec<FillDrawCall> {
    let mut calls = Vec::new();
    for m in meshes {
        if m.vertices.is_empty() || m.indices.len() < 3 {
            continue;
        }
        let base_vert = out_verts.len() as u32;
        let first_idx = out_indices.len() as u32;
        out_verts.extend_from_slice(&m.vertices);
        out_indices.extend(m.indices.iter().map(|&idx| base_vert + idx));
        let end_idx = out_indices.len() as u32;
        let clip_uniform_off = uniforms.push(&FillMeshUniform {
            clip_rect: m.clip_rect,
        });
        calls.push(FillDrawCall {
            blend: m.blend,
            index_range: first_idx..end_idx,
            clip_uniform_off,
        });
    }
    calls
}
