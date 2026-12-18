//! True multi-frame pipelined GPU->CPU readback rings (`RGBA8` and compact GPU-packed `NV12`).
//!
//! Uses per-frame `wgpu::SubmissionIndex` so waiting for oldest frame `N-k` NEVER stalls newer
//! frames `N-k+1 .. N` executing simultaneously on the GPU!

use crate::error::GpuError;
use std::collections::VecDeque;
use std::sync::mpsc;
use vmotion_core::{FrameProfile, RenderedFrame, RenderedNv12Frame};

struct StagingSlot {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
}

struct InFlightRgba {
    slot_index: usize,
    submission: Option<wgpu::SubmissionIndex>,
    frame: u64,
    width: u32,
    height: u32,
    padded_bytes_per_row: u32,
    profile: FrameProfile,
    rx: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

/// Multi-slot staging ring for `RGBA8` frames (PNGs, contact sheets, pixel-diff tests).
pub struct ReadbackRing {
    slots: Vec<StagingSlot>,
    free_slots: VecDeque<usize>,
    in_flight: VecDeque<InFlightRgba>,
}

impl ReadbackRing {
    /// Allocate an `RGBA8` readback ring with `slot_count` staging buffers.
    pub fn new(device: &wgpu::Device, width: u32, height: u32, slot_count: usize) -> Self {
        let count = slot_count.max(1);
        let padded = padded_bytes_per_row(width);
        let size = u64::from(padded) * u64::from(height);
        let mut slots = Vec::with_capacity(count);
        let mut free_slots = VecDeque::with_capacity(count);
        for i in 0..count {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vmotion-rgba-readback"),
                size: size.max(256),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            slots.push(StagingSlot {
                buffer,
                width,
                height,
                padded_bytes_per_row: padded,
            });
            free_slots.push_back(i);
        }
        Self {
            slots,
            free_slots,
            in_flight: VecDeque::with_capacity(count),
        }
    }

    /// Number of frames currently in flight on the GPU.
    #[inline]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Whether all staging slots are occupied.
    #[inline]
    pub fn is_full(&self) -> bool {
        self.free_slots.is_empty()
    }

    /// Encode `texture -> staging buffer` copy.
    pub fn encode_copy(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        src_texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<usize, GpuError> {
        let slot_index = self
            .free_slots
            .pop_front()
            .ok_or_else(|| GpuError::Readback("RGBA readback ring exhausted".into()))?;

        let padded = padded_bytes_per_row(width);
        let needed = u64::from(padded) * u64::from(height);
        let slot = &mut self.slots[slot_index];
        if slot.width != width || slot.height != height || slot.buffer.size() < needed {
            slot.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("vmotion-rgba-readback"),
                size: needed.max(256),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            slot.width = width;
            slot.height = height;
            slot.padded_bytes_per_row = padded;
        }

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: src_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &slot.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(slot_index)
    }

    /// Register async map callback with the exact `SubmissionIndex` from `queue.submit`.
    pub fn mark_submitted(
        &mut self,
        slot_index: usize,
        submission: Option<wgpu::SubmissionIndex>,
        frame: u64,
        profile: FrameProfile,
    ) {
        let slot = &self.slots[slot_index];
        let (tx, rx) = mpsc::channel();
        slot.buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
        self.in_flight.push_back(InFlightRgba {
            slot_index,
            submission,
            frame,
            width: slot.width,
            height: slot.height,
            padded_bytes_per_row: slot.padded_bytes_per_row,
            profile,
            rx,
        });
    }

    /// Wait ONLY for the oldest in-flight frame's `SubmissionIndex` and return tightly packed `RGBA8`.
    pub fn pop_oldest(&mut self, device: &wgpu::Device) -> Result<Option<RenderedFrame>, GpuError> {
        let Some(job) = self.in_flight.pop_front() else {
            return Ok(None);
        };
        let slot = &self.slots[job.slot_index];
        wait_for_map(device, &job.rx, job.submission).inspect_err(|_| {
            self.free_slots.push_back(job.slot_index);
        })?;

        let mapped = slot
            .buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| GpuError::Readback(e.to_string()))?;
        let unpadded_row = (job.width * 4) as usize;
        let padded_row = job.padded_bytes_per_row as usize;
        let total_bytes = unpadded_row * job.height as usize;
        let mut rgba8 = vec![0u8; total_bytes];
        if padded_row == unpadded_row {
            rgba8.copy_from_slice(&mapped[..total_bytes]);
        } else {
            for y in 0..job.height as usize {
                let src_off = y * padded_row;
                let dst_off = y * unpadded_row;
                rgba8[dst_off..dst_off + unpadded_row]
                    .copy_from_slice(&mapped[src_off..src_off + unpadded_row]);
            }
        }
        drop(mapped);
        slot.buffer.unmap();
        self.free_slots.push_back(job.slot_index);

        Ok(Some(RenderedFrame {
            frame: job.frame,
            width: job.width,
            height: job.height,
            rgba8,
            profile: job.profile,
        }))
    }
}

struct Nv12Slot {
    gpu_storage: wgpu::Buffer,
    staging: wgpu::Buffer,
    byte_len: u64,
    width: u32,
    height: u32,
}

struct InFlightNv12 {
    slot_index: usize,
    submission: Option<wgpu::SubmissionIndex>,
    frame: u64,
    width: u32,
    height: u32,
    byte_len: usize,
    profile: FrameProfile,
    rx: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
}

/// High-throughput 4-slot GPU NV12 staging ring (`3.11 MB` @ 1080p vs `8.29 MB` RGBA8).
///
/// Each slot owns its own GPU storage target + CPU staging buffer so up to 4 frames execute
/// compute + DMA readback concurrently without touching each other!
pub struct Nv12ReadbackRing {
    slots: Vec<Nv12Slot>,
    free_slots: VecDeque<usize>,
    in_flight: VecDeque<InFlightNv12>,
}

impl Nv12ReadbackRing {
    /// Allocate an NV12 ring with `slot_count` independent GPU+staging pairs.
    pub fn new(device: &wgpu::Device, width: u32, height: u32, slot_count: usize) -> Self {
        let count = slot_count.max(2);
        let byte_len = nv12_byte_len(width, height);
        let mut slots = Vec::with_capacity(count);
        let mut free_slots = VecDeque::with_capacity(count);
        for i in 0..count {
            slots.push(alloc_nv12_slot(device, width, height, byte_len));
            free_slots.push_back(i);
        }
        Self {
            slots,
            free_slots,
            in_flight: VecDeque::with_capacity(count),
        }
    }

    /// Whether all NV12 staging slots are currently in flight.
    #[inline]
    pub fn is_full(&self) -> bool {
        self.free_slots.is_empty()
    }

    /// Number of in-flight NV12 frames.
    #[inline]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Acquire a free slot, resize if dimensions changed, and return `(slot_index, &gpu_storage)`.
    pub fn acquire_slot(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Result<(usize, &wgpu::Buffer), GpuError> {
        let slot_index = self
            .free_slots
            .pop_front()
            .ok_or_else(|| GpuError::Readback("NV12 readback ring exhausted".into()))?;
        let needed = nv12_byte_len(width, height);
        let slot = &mut self.slots[slot_index];
        if slot.width != width || slot.height != height || slot.byte_len < needed {
            *slot = alloc_nv12_slot(device, width, height, needed);
        }
        Ok((slot_index, &self.slots[slot_index].gpu_storage))
    }

    /// Encode GPU storage -> CPU staging DMA copy for `slot_index`.
    pub fn encode_copy(&self, encoder: &mut wgpu::CommandEncoder, slot_index: usize) {
        let slot = &self.slots[slot_index];
        encoder.copy_buffer_to_buffer(&slot.gpu_storage, 0, &slot.staging, 0, slot.byte_len);
    }

    /// Map staging buffer asynchronously immediately after `queue.submit`.
    pub fn mark_submitted(
        &mut self,
        slot_index: usize,
        submission: Option<wgpu::SubmissionIndex>,
        frame: u64,
        profile: FrameProfile,
    ) {
        let slot = &self.slots[slot_index];
        let (tx, rx) = mpsc::channel();
        slot.staging
            .slice(..slot.byte_len)
            .map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
        self.in_flight.push_back(InFlightNv12 {
            slot_index,
            submission,
            frame,
            width: slot.width,
            height: slot.height,
            byte_len: slot.byte_len as usize,
            profile,
            rx,
        });
    }

    /// Wait ONLY for the oldest frame's `SubmissionIndex` and copy directly into a recycled `Vec<u8>`.
    pub fn pop_oldest_into(
        &mut self,
        device: &wgpu::Device,
        mut reusable_buf: Vec<u8>,
    ) -> Result<Option<RenderedNv12Frame>, GpuError> {
        let Some(job) = self.in_flight.pop_front() else {
            return Ok(None);
        };
        let slot = &self.slots[job.slot_index];
        wait_for_map(device, &job.rx, job.submission).inspect_err(|_| {
            self.free_slots.push_back(job.slot_index);
        })?;

        let mapped = slot
            .staging
            .slice(..job.byte_len as u64)
            .get_mapped_range()
            .map_err(|e| GpuError::Readback(e.to_string()))?;
        reusable_buf.resize(job.byte_len, 0);
        reusable_buf.copy_from_slice(&mapped);
        drop(mapped);
        slot.staging.unmap();
        self.free_slots.push_back(job.slot_index);

        Ok(Some(RenderedNv12Frame {
            frame: job.frame,
            width: job.width,
            height: job.height,
            nv12: reusable_buf,
            profile: job.profile,
        }))
    }
}

fn wait_for_map(
    device: &wgpu::Device,
    rx: &mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    submission: Option<wgpu::SubmissionIndex>,
) -> Result<(), GpuError> {
    if let Ok(res) = rx.try_recv() {
        return res.map_err(|e| GpuError::Readback(e.to_string()));
    }
    // Poll ONLY up to this specific oldest submission so newer frames stay running on the GPU!
    device
        .poll(wgpu::PollType::Wait {
            submission_index: submission,
            timeout: None,
        })
        .map_err(|e| GpuError::Readback(e.to_string()))?;

    loop {
        match rx.try_recv() {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(e)) => return Err(GpuError::Readback(e.to_string())),
            Err(mpsc::TryRecvError::Disconnected) => {
                return Err(GpuError::Readback("map callback channel disconnected".into()));
            }
            Err(mpsc::TryRecvError::Empty) => {
                device
                    .poll(wgpu::PollType::Wait {
                        submission_index: None,
                        timeout: None,
                    })
                    .map_err(|e| GpuError::Readback(e.to_string()))?;
            }
        }
    }
}

fn alloc_nv12_slot(device: &wgpu::Device, width: u32, height: u32, byte_len: u64) -> Nv12Slot {
    let size = byte_len.max(256);
    let gpu_storage = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("vmotion-nv12-gpu-out"),
        size,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("vmotion-nv12-staging"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    Nv12Slot {
        gpu_storage,
        staging,
        byte_len,
        width,
        height,
    }
}

/// Exact packed byte length of a BT.709 NV12 frame (`width * height * 3 / 2`).
#[inline]
pub const fn nv12_byte_len(width: u32, height: u32) -> u64 {
    (width as u64 * height as u64 * 3) / 2
}

/// Align row stride to `wgpu::COPY_BYTES_PER_ROW_ALIGNMENT` (256 bytes).
#[inline]
pub const fn padded_bytes_per_row(width: u32) -> u32 {
    let unpadded = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    unpadded.div_ceil(align) * align
}
