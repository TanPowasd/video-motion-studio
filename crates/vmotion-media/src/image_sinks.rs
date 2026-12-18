//! PNG writer, multi-frame visual contact-sheet generator, and SHA-256 determinism sink.

use crate::error::MediaError;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use vmotion_core::{FrameSink, RenderedFrame};

/// Write tightly packed sRGB `RGBA8` pixels to a PNG file.
pub fn write_png(
    path: impl AsRef<Path>,
    width: u32,
    height: u32,
    rgba8: &[u8],
) -> Result<(), MediaError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = File::create(path)?;
    let w = BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder
        .write_header()
        .map_err(|e| MediaError::Png(e.to_string()))?;
    writer
        .write_image_data(rgba8)
        .map_err(|e| MediaError::Png(e.to_string()))?;
    Ok(())
}

/// Bilinearly downsample an RGBA8 frame into `(dst_w, dst_h)` for crisp contact sheets.
pub fn resize_rgba8_bilinear(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    let mut out = vec![0u8; (dst_w * dst_h * 4) as usize];
    let sx_scale = src_w as f32 / dst_w.max(1) as f32;
    let sy_scale = src_h as f32 / dst_h.max(1) as f32;

    for dy in 0..dst_h {
        let fy = ((dy as f32 + 0.5) * sy_scale - 0.5).clamp(0.0, (src_h - 1) as f32);
        let y0 = fy.floor() as u32;
        let y1 = (y0 + 1).min(src_h - 1);
        let wy = fy - y0 as f32;

        for dx in 0..dst_w {
            let fx = ((dx as f32 + 0.5) * sx_scale - 0.5).clamp(0.0, (src_w - 1) as f32);
            let x0 = fx.floor() as u32;
            let x1 = (x0 + 1).min(src_w - 1);
            let wx = fx - x0 as f32;

            let i00 = ((y0 * src_w + x0) * 4) as usize;
            let i10 = ((y0 * src_w + x1) * 4) as usize;
            let i01 = ((y1 * src_w + x0) * 4) as usize;
            let i11 = ((y1 * src_w + x1) * 4) as usize;
            let dst_i = ((dy * dst_w + dx) * 4) as usize;

            for c in 0..4 {
                let top = f32::from(src[i00 + c]) * (1.0 - wx) + f32::from(src[i10 + c]) * wx;
                let bot = f32::from(src[i01 + c]) * (1.0 - wx) + f32::from(src[i11 + c]) * wx;
                let v = top * (1.0 - wy) + bot * wy;
                out[dst_i + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Multi-frame visual inspection contact sheet (`sample` grid) for AI agents and humans.
pub struct ContactSheetSink {
    output_path: PathBuf,
    cols: u32,
    tile_width: u32,
    tile_height: u32,
    padding: u32,
    tiles: Vec<Vec<u8>>,
}

impl ContactSheetSink {
    /// Create a contact sheet sink laying tiles out in `cols` columns.
    pub fn new(
        output_path: impl Into<PathBuf>,
        cols: u32,
        tile_width: u32,
        tile_height: u32,
    ) -> Self {
        Self {
            output_path: output_path.into(),
            cols: cols.max(1),
            tile_width: tile_width.max(16),
            tile_height: tile_height.max(16),
            padding: 8,
            tiles: Vec::new(),
        }
    }
}

impl FrameSink for ContactSheetSink {
    type Error = MediaError;

    fn push_frame(&mut self, frame: RenderedFrame) -> Result<(), Self::Error> {
        let thumb = resize_rgba8_bilinear(
            &frame.rgba8,
            frame.width,
            frame.height,
            self.tile_width,
            self.tile_height,
        );
        self.tiles.push(thumb);
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), Self::Error> {
        if self.tiles.is_empty() {
            return Ok(());
        }
        let rows = (self.tiles.len() as u32).div_ceil(self.cols);
        let sheet_w = self.cols * self.tile_width + (self.cols + 1) * self.padding;
        let sheet_h = rows * self.tile_height + (rows + 1) * self.padding;
        let mut sheet = vec![0u8; (sheet_w * sheet_h * 4) as usize];
        // Fill dark neutral background (#090b12)
        for px in sheet.chunks_exact_mut(4) {
            px.copy_from_slice(&[9, 11, 18, 255]);
        }

        for (idx, tile) in self.tiles.iter().enumerate() {
            let col = (idx as u32) % self.cols;
            let row = (idx as u32) / self.cols;
            let ox = self.padding + col * (self.tile_width + self.padding);
            let oy = self.padding + row * (self.tile_height + self.padding);
            let row_bytes = (self.tile_width * 4) as usize;
            for ty in 0..self.tile_height {
                let src_off = (ty as usize) * row_bytes;
                let dst_off = (((oy + ty) * sheet_w + ox) * 4) as usize;
                sheet[dst_off..dst_off + row_bytes]
                    .copy_from_slice(&tile[src_off..src_off + row_bytes]);
            }
        }

        write_png(&self.output_path, sheet_w, sheet_h, &sheet)
    }
}

/// Sink that computes SHA-256 digests of every frame for deterministic regression verification.
#[derive(Default)]
pub struct DeterminismSink {
    digests: Vec<(u64, [u8; 32])>,
}

impl DeterminismSink {
    /// Collected `(frame_index, sha256)` hashes.
    #[inline]
    pub fn digests(&self) -> &[(u64, [u8; 32])] {
        &self.digests
    }
}

impl FrameSink for DeterminismSink {
    type Error = MediaError;

    fn push_frame(&mut self, frame: RenderedFrame) -> Result<(), Self::Error> {
        let digest: [u8; 32] = Sha256::digest(&frame.rgba8).into();
        self.digests.push((frame.frame, digest));
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), Self::Error> {
        Ok(())
    }
}
