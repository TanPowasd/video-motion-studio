//! GPU Dynamic Glyph Atlas (`2048×2048 R8Unorm` shelf packer) + Cached `Rgba8UnormSrgb` Image Registry
//! + Instanced Linear-HDR Text & Analytic Rounded-Corner Image Quad pipelines.

use crate::pipelines::{
    BLEND_ADDITIVE, BLEND_DIFFERENCE, BLEND_MULTIPLY, BLEND_PREMUL_ALPHA, BLEND_SCREEN, HDR_FORMAT,
};
use crate::pool::GrowBuffer;
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::num::NonZeroU64;
use vmotion_core::{GlyphBitmap, ImageAsset, Lut3D, TextGlyphInstance};

const ATLAS_DIM: u32 = 2048;

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct TransitionUniform {
    pub params: [f32; 4],
    pub resolution: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct GpuGlyphInstance {
    pub rect: [f32; 4],
    pub uv_rect: [f32; 4],
    pub color: [f32; 4],
    pub clip_rect: [f32; 4],
    pub xform: [f32; 4],
}

#[derive(Debug, Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(crate) struct ImageQuadUniform {
    pub rect: [f32; 4],
    pub uv_rect: [f32; 4],
    pub radii: [f32; 4],
    pub tint: [f32; 4],
    pub clip_rect: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
struct AtlasRect {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
}

struct CachedImage {
    version: u64,
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// Persistent GPU subsystem managing the `2048×2048` Glyph Atlas and cached 2D Image textures.
pub(crate) struct TextAndImageEngine {
    pub bgl_text: wgpu::BindGroupLayout,
    pub pipe_text: [wgpu::RenderPipeline; 5],

    pub bgl_image: wgpu::BindGroupLayout,
    pub pipe_image: [wgpu::RenderPipeline; 5],

    pub bgl_transition: wgpu::BindGroupLayout,
    pub pipe_transition: wgpu::RenderPipeline,

    atlas_tex: wgpu::Texture,
    pub atlas_view: wgpu::TextureView,
    slots: HashMap<u64, AtlasRect>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    atlas_uploads: u64,

    pub glyph_bufs: [GrowBuffer; 5],

    images: HashMap<u64, CachedImage>,
    dummy_white_view: wgpu::TextureView,

    lut_dummy_view: wgpu::TextureView,
    lut_cached_key: Option<(u64, u64)>,
    lut_cached_view: Option<wgpu::TextureView>,
    lut_cached_size: u32,
}

impl TextAndImageEngine {
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl_globals_2d: &wgpu::BindGroupLayout,
    ) -> Self {
        let text_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("text-2d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/text_2d.wgsl").into()),
        });
        let bgl_text = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-text-2d"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
        });
        let text_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-text-2d"),
            bind_group_layouts: &[Some(bgl_globals_2d), Some(&bgl_text)],
            immediate_size: 0,
        });
        let make_text_pipe = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&text_layout),
                vertex: wgpu::VertexState {
                    module: &text_sm,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &text_sm,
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
        };
        let pipe_text = [
            make_text_pipe("pipe-text-alpha", BLEND_PREMUL_ALPHA),
            make_text_pipe("pipe-text-additive", BLEND_ADDITIVE),
            make_text_pipe("pipe-text-multiply", BLEND_MULTIPLY),
            make_text_pipe("pipe-text-screen", BLEND_SCREEN),
            make_text_pipe("pipe-text-difference", BLEND_DIFFERENCE),
        ];

        let image_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image-2d-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/image_2d.wgsl").into()),
        });
        let bgl_image = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-image-2d"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<ImageQuadUniform>() as u64,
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let image_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-image-2d"),
            bind_group_layouts: &[Some(bgl_globals_2d), Some(&bgl_image)],
            immediate_size: 0,
        });
        let make_image_pipe = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&image_layout),
                vertex: wgpu::VertexState {
                    module: &image_sm,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &image_sm,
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
        };
        let pipe_image = [
            make_image_pipe("pipe-image-alpha", BLEND_PREMUL_ALPHA),
            make_image_pipe("pipe-image-additive", BLEND_ADDITIVE),
            make_image_pipe("pipe-image-multiply", BLEND_MULTIPLY),
            make_image_pipe("pipe-image-screen", BLEND_SCREEN),
            make_image_pipe("pipe-image-difference", BLEND_DIFFERENCE),
        ];

        // Linear-HDR GPU PV/NLE Transition Pipeline (`transition.wgsl`)
        let tr_sm = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("transition-wgsl"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/transition.wgsl").into()),
        });
        let bgl_transition = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl-transition"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<TransitionUniform>() as u64,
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
        let tr_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pl-transition"),
            bind_group_layouts: &[Some(&bgl_transition)],
            immediate_size: 0,
        });
        let pipe_transition = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pipe-transition"),
            layout: Some(&tr_layout),
            vertex: wgpu::VertexState {
                module: &tr_sm,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &tr_sm,
                entry_point: Some("fs_main"),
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

        // 2x2x2 identity dummy 3D LUT texture
        let lut_dummy_view = upload_lut3d_rgba16f(
            device,
            queue,
            2,
            &[
                0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0,
                0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
            ],
        );

        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vmotion-glyph-atlas-r8"),
            size: wgpu::Extent3d {
                width: ATLAS_DIM,
                height: ATLAS_DIM,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let atlas_view = atlas_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let dummy_white = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vmotion-white-1x1-srgb"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &dummy_white,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255u8, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let dummy_white_view = dummy_white.create_view(&wgpu::TextureViewDescriptor::default());

        Self {
            bgl_text,
            pipe_text,
            bgl_image,
            pipe_image,
            bgl_transition,
            pipe_transition,
            atlas_tex,
            atlas_view,
            slots: HashMap::with_capacity(512),
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            atlas_uploads: 0,
            glyph_bufs: [
                GrowBuffer::new(
                    device,
                    32 * 1024,
                    wgpu::BufferUsages::STORAGE,
                    "text-glyphs-alpha",
                ),
                GrowBuffer::new(
                    device,
                    32 * 1024,
                    wgpu::BufferUsages::STORAGE,
                    "text-glyphs-add",
                ),
                GrowBuffer::new(
                    device,
                    8 * 1024,
                    wgpu::BufferUsages::STORAGE,
                    "text-glyphs-mul",
                ),
                GrowBuffer::new(
                    device,
                    8 * 1024,
                    wgpu::BufferUsages::STORAGE,
                    "text-glyphs-screen",
                ),
                GrowBuffer::new(
                    device,
                    16 * 1024,
                    wgpu::BufferUsages::STORAGE,
                    "text-glyphs-diff",
                ),
            ],
            images: HashMap::new(),
            dummy_white_view,
            lut_dummy_view,
            lut_cached_key: None,
            lut_cached_view: None,
            lut_cached_size: 2,
        }
    }

    /// Upload newly seen glyph coverage masks into the `2048×2048 R8Unorm` GPU Glyph Atlas.
    pub(crate) fn sync_glyphs(&mut self, queue: &wgpu::Queue, bitmaps: &[GlyphBitmap]) {
        for bmp in bitmaps {
            if self.slots.contains_key(&bmp.key)
                || bmp.width == 0
                || bmp.height == 0
                || bmp.width > ATLAS_DIM - 2
                || bmp.height > ATLAS_DIM - 2
                || bmp.alpha.len() < (bmp.width as usize) * (bmp.height as usize)
            {
                continue;
            }

            if self.cursor_x + bmp.width + 1 >= ATLAS_DIM {
                self.cursor_x = 1;
                self.cursor_y += self.row_height + 1;
                self.row_height = 0;
            }
            if self.cursor_y + bmp.height + 1 >= ATLAS_DIM {
                // Atlas full: cleanly reset shelf allocator
                self.slots.clear();
                self.cursor_x = 1;
                self.cursor_y = 1;
                self.row_height = 0;
            }

            let x = self.cursor_x;
            let y = self.cursor_y;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.atlas_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &bmp.alpha[..(bmp.width as usize) * (bmp.height as usize)],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bmp.width),
                    rows_per_image: Some(bmp.height),
                },
                wgpu::Extent3d {
                    width: bmp.width,
                    height: bmp.height,
                    depth_or_array_layers: 1,
                },
            );

            let inv = 1.0 / ATLAS_DIM as f32;
            self.slots.insert(
                bmp.key,
                AtlasRect {
                    uv_min: [x as f32 * inv, y as f32 * inv],
                    uv_max: [(x + bmp.width) as f32 * inv, (y + bmp.height) as f32 * inv],
                },
            );
            self.cursor_x += bmp.width + 1;
            self.row_height = self.row_height.max(bmp.height);
            self.atlas_uploads += 1;
        }
    }

    /// Pack placed `TextGlyphInstance`s into per-blend GPU instance buffers, returning counts `[u32; 5]`.
    pub(crate) fn upload_glyph_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[TextGlyphInstance],
    ) -> [u32; 5] {
        if instances.is_empty() {
            return [0; 5];
        }
        let mut buckets: [Vec<GpuGlyphInstance>; 5] = Default::default();

        for g in instances {
            let Some(slot) = self.slots.get(&g.glyph_key) else {
                continue;
            };
            let gpu_inst = GpuGlyphInstance {
                rect: [g.x, g.y, g.width, g.height],
                uv_rect: [
                    slot.uv_min[0],
                    slot.uv_min[1],
                    slot.uv_max[0],
                    slot.uv_max[1],
                ],
                color: g.color.to_array(),
                clip_rect: g.clip_rect,
                xform: g.xform,
            };
            let idx = (g.blend as usize).min(4);
            buckets[idx].push(gpu_inst);
        }

        let mut counts = [0u32; 5];
        for i in 0..5 {
            if !buckets[i].is_empty() {
                self.glyph_bufs[i].write(device, queue, bytemuck::cast_slice(&buckets[i]));
                counts[i] = buckets[i].len() as u32;
            }
        }
        counts
    }

    /// Pack placed `TextGlyphInstance`s into a caller-supplied contiguous buffer (preserving
    /// painter's order in blend-mode runs) so `MatteGroup2D` offscreen passes never clobber main text!
    pub(crate) fn pack_glyphs_into(
        &self,
        instances: &[TextGlyphInstance],
        out: &mut Vec<GpuGlyphInstance>,
    ) -> Vec<crate::geom2d_gpu::GlyphRun> {
        let mut runs: Vec<crate::geom2d_gpu::GlyphRun> = Vec::new();
        for g in instances {
            let Some(slot) = self.slots.get(&g.glyph_key) else {
                continue;
            };
            let idx = out.len() as u32;
            out.push(GpuGlyphInstance {
                rect: [g.x, g.y, g.width, g.height],
                uv_rect: [
                    slot.uv_min[0],
                    slot.uv_min[1],
                    slot.uv_max[0],
                    slot.uv_max[1],
                ],
                color: g.color.to_array(),
                clip_rect: g.clip_rect,
                xform: g.xform,
            });
            if let Some(last) = runs.last_mut()
                && last.blend == g.blend
                && last.range.end == idx
            {
                last.range.end = idx + 1;
            } else {
                runs.push(crate::geom2d_gpu::GlyphRun {
                    blend: g.blend,
                    range: idx..(idx + 1),
                });
            }
        }
        runs
    }

    /// Sync decoded `ImageAsset`s into cached `Rgba8UnormSrgb` GPU textures (uploaded once per `(id, version)`).
    pub(crate) fn sync_images(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        assets: &[ImageAsset],
    ) {
        for img in assets {
            if img.width == 0
                || img.height == 0
                || img.rgba8.len() < (img.width as usize) * (img.height as usize) * 4
            {
                continue;
            }
            let needs_upload = match self.images.get(&img.id) {
                Some(existing) => existing.version != img.version,
                None => true,
            };
            if !needs_upload {
                continue;
            }
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("vmotion-image-asset-srgb"),
                size: wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &img.rgba8[..(img.width as usize) * (img.height as usize) * 4],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(img.width * 4),
                    rows_per_image: Some(img.height),
                },
                wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            self.images.insert(
                img.id,
                CachedImage {
                    version: img.version,
                    _texture: texture,
                    view,
                },
            );
        }
    }

    /// Resolve a cached image texture view (falls back to `1x1` white sRGB if id not yet registered).
    #[inline]
    pub(crate) fn image_view(&self, id: u64) -> &wgpu::TextureView {
        self.images
            .get(&id)
            .map(|c| &c.view)
            .unwrap_or(&self.dummy_white_view)
    }

    /// Sync optional `.cube` 3D LUT into a cached `TextureDimension::D3` (`Rgba16Float`) GPU texture.
    /// Returns `(lut_view, effective_strength, lut_size_f32)`.
    pub(crate) fn sync_lut_3d(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        lut_opt: Option<&Lut3D>,
    ) -> (&wgpu::TextureView, f32, f32) {
        let Some(lut) = lut_opt else {
            return (&self.lut_dummy_view, 0.0, 2.0);
        };
        let n = lut.size;
        let expected = (n as usize).saturating_pow(3).saturating_mul(4);
        if !(2..=65).contains(&n) || lut.rgba32f.len() < expected || lut.strength <= 0.0001 {
            return (&self.lut_dummy_view, 0.0, 2.0);
        }
        let key = (lut.id, lut.version);
        if self.lut_cached_key != Some(key) {
            let view = upload_lut3d_rgba16f(device, queue, n, &lut.rgba32f[..expected]);
            self.lut_cached_view = Some(view);
            self.lut_cached_key = Some(key);
            self.lut_cached_size = n;
        }
        (
            self.lut_cached_view.as_ref().unwrap_or(&self.lut_dummy_view),
            lut.strength.clamp(0.0, 1.0),
            self.lut_cached_size as f32,
        )
    }

    /// Total unique glyphs uploaded into the GPU Glyph Atlas over the renderer's lifetime.
    #[inline]
    pub(crate) fn atlas_uploads(&self) -> u64 {
        self.atlas_uploads
    }
}

fn upload_lut3d_rgba16f(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: u32,
    rgba32f: &[f32],
) -> wgpu::TextureView {
    let mut f16_data = Vec::with_capacity(rgba32f.len());
    for &v in rgba32f {
        f16_data.push(f32_to_f16_bits(v));
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vmotion-lut-3d-rgba16f"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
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
            bytes_per_row: Some(size * 8),
            rows_per_image: Some(size),
        },
        wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: size,
        },
    );
    tex.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D3),
        ..Default::default()
    })
}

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
        return sign | 0x7BFF;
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
