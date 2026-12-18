//! Layer 1 GPU-ready 2D Image, Glyph Atlas, and Text Draw IR.
//!
//! Kept 100% free of decoder/shaper dependencies so `vmotion-core` and `vmotion-gpu` stay lean and
//! fast while `vmotion-assets` (or external TS/Python runtimes) feed decoded textures and shaped
//! glyphs cleanly into the Render Graph.

use crate::color::HdrColor;
use crate::draw::BlendMode;

/// Decoded RGBA8 sRGB image asset cached on the GPU by `(id, version)`.
#[derive(Debug, Clone)]
pub struct ImageAsset {
    /// Stable asset identifier for GPU texture caching across frames.
    pub id: u64,
    /// Bump `version` whenever pixels change (e.g. decoded video frames) to re-upload cleanly.
    pub version: u64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Tightly packed `RGBA8` sRGB bytes (`width * height * 4`).
    pub rgba8: Vec<u8>,
}

/// 2D textured quad rendered into the linear `RGBA16F` HDR pass with analytic rounded corners.
#[derive(Debug, Clone, Copy)]
pub struct ImageQuad2D {
    /// Top-left X in pixels.
    pub x: f32,
    /// Top-left Y in pixels.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
    /// Top-left UV crop coordinate (`[0.0, 0.0]` default).
    pub uv_min: [f32; 2],
    /// Bottom-right UV crop coordinate (`[1.0, 1.0]` default).
    pub uv_max: [f32; 2],
    /// Per-corner border radii `[top_left, top_right, bottom_right, bottom_left]` in pixels.
    pub radii: [f32; 4],
    /// Linear HDR tint multiplier (`HdrColor::WHITE` for faithful sRGB->linear image display).
    pub tint: HdrColor,
    /// References `ImageAsset::id`.
    pub image_id: u64,
    /// Alpha or additive blend mode.
    pub blend: BlendMode,
    /// Render layer order (`< 0` = backdrop/video track drawn below 2D HUD/ribbons,
    /// `>= 0` = foreground PiP/sticker overlay drawn above 2D shapes and below text).
    pub layer: i32,
    /// Optional screen-space clipping mask `[x, y, width, height]` in pixels (`width <= 0` = unclipped).
    pub clip_rect: [f32; 4],
}

impl ImageQuad2D {
    /// Construct a full-UV image quad with optional uniform corner radius (default overlay `layer = 0`).
    #[inline]
    pub fn new(image_id: u64, x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            radii: [0.0; 4],
            tint: HdrColor::WHITE,
            image_id,
            blend: BlendMode::Alpha,
            layer: 0,
            clip_rect: [0.0; 4],
        }
    }

    /// Place this quad on the background video/plate layer (`layer = -10`), below 2D HUD/shapes/ribbons.
    #[inline]
    pub fn as_backdrop(mut self) -> Self {
        self.layer = -10;
        self
    }

    /// Set an explicit render sort layer (`< 0` backdrop, `>= 0` overlay).
    #[inline]
    pub fn with_layer(mut self, layer: i32) -> Self {
        self.layer = layer;
        self
    }

    /// Restrict rendering of this image quad to a screen-space mask rectangle `[x, y, w, h]`.
    #[inline]
    pub fn with_clip_rect(mut self, x: f32, y: f32, width: f32, height: f32) -> Self {
        self.clip_rect = [x, y, width.max(0.0), height.max(0.0)];
        self
    }

    /// Apply uniform rounded corners in pixels.
    #[inline]
    pub fn with_radius(mut self, r: f32) -> Self {
        self.radii = [r, r, r, r];
        self
    }

    /// Apply a linear HDR color/opacity tint.
    #[inline]
    pub fn with_tint(mut self, tint: HdrColor) -> Self {
        self.tint = tint;
        self
    }
}

/// Single rasterized 8-bit antialiased glyph coverage mask uploaded once into the GPU Glyph Atlas.
#[derive(Debug, Clone)]
pub struct GlyphBitmap {
    /// Deterministic hash key for `(font_id, glyph_id, quantized_font_size, subpixel_bin)`.
    pub key: u64,
    /// Mask width in pixels.
    pub width: u32,
    /// Mask height in pixels.
    pub height: u32,
    /// Tightly packed `R8Unorm` coverage bytes (`width * height`).
    pub alpha: Vec<u8>,
}

/// Placed GPU glyph quad referencing a `GlyphBitmap::key` inside the persistent GPU Glyph Atlas.
#[derive(Debug, Clone, Copy)]
pub struct TextGlyphInstance {
    /// Screen-space top-left X in pixels.
    pub x: f32,
    /// Screen-space top-left Y in pixels.
    pub y: f32,
    /// Glyph width in pixels.
    pub width: f32,
    /// Glyph height in pixels.
    pub height: f32,
    /// Key matching a previously uploaded `GlyphBitmap::key`.
    pub glyph_key: u64,
    /// Linear HDR foreground/glow color (values > 1.0 automatically feed Kawase HDR Bloom!).
    pub color: HdrColor,
    /// Alpha, additive, multiply, screen, or difference blend mode.
    pub blend: BlendMode,
    /// Optional screen-space clipping mask `[x, y, width, height]` for redaction wipe reveals
    /// (`width <= 0.0` disables clipping).
    pub clip_rect: [f32; 4],
    /// Optional 2D affine group/glyph transform `[rotation_rad, skew_x, pivot_x_px, pivot_y_px]`
    /// (`[0.0; 4]` = axis-aligned). Enables crisp tilted stamps, skewed kinetic type & rotated glyphs!
    pub xform: [f32; 4],
}
