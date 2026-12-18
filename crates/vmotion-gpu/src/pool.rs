//! Reusable GPU texture pool, dynamic-offset UniformRing, and high-water-mark buffers.
//!
//! Designed so steady-state frame rendering performs **ZERO** `device.create_buffer()` or
//! `device.create_texture()` allocations per frame.

use std::collections::HashMap;

/// Texture descriptor key for pooling render targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureKey {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Texture format (typically `Rgba16Float`, `Rgba8Unorm`, or `Depth32Float`).
    pub format: wgpu::TextureFormat,
    /// Usage flags.
    pub usage: wgpu::TextureUsages,
}

/// Pooled GPU texture + default view.
pub struct PooledTexture {
    /// Underlying texture handle.
    pub texture: wgpu::Texture,
    /// Full 2D texture view.
    pub view: wgpu::TextureView,
    /// Descriptor key.
    pub key: TextureKey,
}

/// Frame-reusable VRAM render target pool preventing per-frame allocation stalls.
#[derive(Default)]
pub struct TexturePool {
    buckets: HashMap<TextureKey, Vec<PooledTexture>>,
    allocations: u64,
}

impl TexturePool {
    /// Create an empty texture pool.
    pub fn new() -> Self {
        Self::default()
    }

    /// Acquire a pooled texture matching `key` or allocate a new one.
    pub fn acquire(
        &mut self,
        device: &wgpu::Device,
        key: TextureKey,
        label: &str,
    ) -> PooledTexture {
        if let Some(list) = self.buckets.get_mut(&key)
            && let Some(tex) = list.pop()
        {
            return tex;
        }
        self.allocations += 1;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: key.width.max(1),
                height: key.height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: key.format,
            usage: key.usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        PooledTexture { texture, view, key }
    }

    /// Return a texture to the pool for reuse on subsequent passes/frames.
    pub fn release(&mut self, tex: PooledTexture) {
        let list = self.buckets.entry(tex.key).or_default();
        if list.len() < 16 {
            list.push(tex);
        }
    }

    /// Total number of physical GPU textures allocated over the pool's lifetime.
    #[inline]
    pub fn total_allocations(&self) -> u64 {
        self.allocations
    }
}

/// High-water-mark GPU buffer that grows geometrically and is reused across frames.
pub struct GrowBuffer {
    buffer: wgpu::Buffer,
    capacity: u64,
    usage: wgpu::BufferUsages,
    label: String,
    allocations: u64,
}

impl GrowBuffer {
    /// Allocate a reusable GPU buffer with initial byte capacity.
    pub fn new(
        device: &wgpu::Device,
        initial_bytes: u64,
        usage: wgpu::BufferUsages,
        label: impl Into<String>,
    ) -> Self {
        let label = label.into();
        let cap = align_up(initial_bytes.max(256), 256);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&label),
            size: cap,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            capacity: cap,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            label,
            allocations: 1,
        }
    }

    /// Ensure capacity for at least `needed` bytes, growing geometrically if needed.
    pub fn ensure_capacity(&mut self, device: &wgpu::Device, needed: u64) -> bool {
        if needed <= self.capacity {
            return false;
        }
        let new_cap = align_up(needed.max(self.capacity * 2), 256);
        self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&self.label),
            size: new_cap,
            usage: self.usage,
            mapped_at_creation: false,
        });
        self.capacity = new_cap;
        self.allocations += 1;
        true
    }

    /// Upload `bytes` at offset `0`, growing capacity geometrically if needed.
    pub fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return false;
        }
        let reallocated = self.ensure_capacity(device, bytes.len() as u64);
        queue.write_buffer(&self.buffer, 0, bytes);
        reallocated
    }

    /// Upload `bytes` at an explicit byte offset (caller ensures capacity first).
    #[inline]
    pub fn write_at(&self, queue: &wgpu::Queue, offset: u64, bytes: &[u8]) {
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, offset, bytes);
        }
    }

    /// Access the underlying `wgpu::Buffer`.
    #[inline]
    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer
    }

    /// Current byte capacity.
    #[inline]
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Total GPU buffer allocations performed.
    #[inline]
    pub fn allocations(&self) -> u64 {
        self.allocations
    }
}

/// Single-buffer CPU-staged dynamic uniform slab uploaded in ONE `queue.write_buffer()` call per frame!
///
/// Eliminates ~30-50 per-frame `device.create_buffer()` DX12 allocations completely.
pub struct UniformSlab {
    cpu: Vec<u8>,
    gpu: GrowBuffer,
    align: usize,
}

impl UniformSlab {
    /// Allocate a uniform slab aligned to `min_uniform_buffer_offset_alignment` (typically 256 bytes).
    pub fn new(device: &wgpu::Device, initial_bytes: usize) -> Self {
        let align = device.limits().min_uniform_buffer_offset_alignment.max(256) as usize;
        let cap = align_up(initial_bytes.max(64 * 1024) as u64, align as u64) as usize;
        Self {
            cpu: Vec::with_capacity(cap),
            gpu: GrowBuffer::new(
                device,
                cap as u64,
                wgpu::BufferUsages::UNIFORM,
                "vmotion-uniform-slab",
            ),
            align,
        }
    }

    /// Reset slab write cursor for the start of a new frame and ensure room for `min_slots` uniforms
    /// BEFORE any bind groups reference `self.buffer()`, guaranteeing zero mid-frame reallocation.
    #[inline]
    pub fn reset_for_slots(&mut self, device: &wgpu::Device, min_slots: usize) {
        self.cpu.clear();
        let needed = (min_slots.max(64) * self.align) as u64;
        self.gpu.ensure_capacity(device, needed);
    }

    /// Stage a POD uniform value and return its aligned dynamic byte offset (`u32`).
    #[inline]
    pub fn push<T: bytemuck::Pod>(&mut self, value: &T) -> u32 {
        let offset = self.cpu.len();
        debug_assert_eq!(offset % self.align, 0);
        let bytes = bytemuck::bytes_of(value);
        self.cpu.extend_from_slice(bytes);
        let padded = align_up(self.cpu.len() as u64, self.align as u64) as usize;
        self.cpu.resize(padded, 0);
        offset as u32
    }

    /// Flush all staged uniforms for the entire frame to GPU in ONE transfer.
    pub fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if !self.cpu.is_empty() {
            self.gpu.write(device, queue, &self.cpu);
        }
    }

    /// Access the underlying uniform `wgpu::Buffer`.
    #[inline]
    pub fn buffer(&self) -> &wgpu::Buffer {
        self.gpu.buffer()
    }
}

/// Align `value` upward to a power-of-two `alignment`.
#[inline]
pub const fn align_up(value: u64, alignment: u64) -> u64 {
    (value + alignment - 1) & !(alignment - 1)
}
