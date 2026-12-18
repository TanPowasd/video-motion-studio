//! Binary `<Canvas>` opcodes, side-channel text/image records, decode stats, and native encoder.

use glam::Vec2;
use vmotion_core::{BlendMode, HdrColor, Particle3D, WireEdge3D};

/// Binary `<Canvas>` command opcodes (must stay 1:1 with `src/js/canvas_ctx.js`).
pub mod opcodes {
    /// Clear target to linear HDR RGBA `[r, g, b, a]`.
    pub const CLEAR: u32 = 1;
    /// Set active compositing blend mode `[blend_u32]`.
    pub const SET_BLEND: u32 = 2;
    /// Set active 2D affine transform `[a, b, c, d, e, f]`.
    pub const SET_TRANSFORM: u32 = 3;
    /// Axis-aligned or transformed rectangle `[x, y, w, h, fill(4), stroke(4), stroke_w, feather]`.
    pub const RECT: u32 = 4;
    /// Rounded rectangle `[x, y, w, h, radii(4), fill(4), stroke(4), stroke_w, feather]`.
    pub const ROUNDED_RECT: u32 = 5;
    /// Circle/ellipse `[cx, cy, rx, ry, fill(4), stroke(4), stroke_w]`.
    pub const CIRCLE: u32 = 6;
    /// Soft radial glow `[cx, cy, inner_r, outer_r, falloff, r, g, b, a]`.
    pub const GLOW: u32 = 7;
    /// Single 2D polyline `[count, closed, width, feather, start(4), end(4), xy...]`.
    pub const POLYLINE: u32 = 8;
    /// Bulk 2D polylines `[total_pts, line_count, fixed_pts_per_line, closed, width, feather, start(4), end(4), lengths..., xy...]`.
    pub const POLYLINES_BULK: u32 = 9;
    /// Bulk 3D instanced particles `[count, stride, blend, size, color(4), data...]`.
    pub const PARTICLES_3D: u32 = 10;
    /// Bulk 3D glowing wireframes `[count, stride, blend, width, feather, color(4), data...]`.
    pub const WIRES_3D: u32 = 11;
    /// Bulk radial rays `[count, weights_len, blend, cx, cy, inner_r, outer_r, start_a, sweep_a, width, feather, start(4), end(4), weights...]`.
    pub const RADIAL_RAYS: u32 = 12;
    /// Cubic Bezier chain `[count, closed, width, feather, tol, start(4), end(4), xy...]`.
    pub const CUBIC_BEZIER: u32 = 13;
    /// Begin a new vector path.
    pub const PATH_BEGIN: u32 = 14;
    /// Move current path pen `[x, y]`.
    pub const PATH_MOVE: u32 = 15;
    /// Straight segment `[x, y]`.
    pub const PATH_LINE: u32 = 16;
    /// Quadratic Bezier segment `[cpx, cpy, x, y]`.
    pub const PATH_QUAD: u32 = 17;
    /// Cubic Bezier segment `[cp1x, cp1y, cp2x, cp2y, x, y]`.
    pub const PATH_CUBIC: u32 = 18;
    /// Close active subpath.
    pub const PATH_CLOSE: u32 = 19;
    /// Triangulate & fill active path `[r, g, b, a]`.
    pub const PATH_FILL: u32 = 20;
    /// Flatten & stroke active path `[width, feather, r, g, b, a]`.
    pub const PATH_STROKE: u32 = 21;
    /// Precision crosshair `[cx, cy, arm_len, thickness, r, g, b, a]`.
    pub const CROSSHAIR: u32 = 22;
    /// Four corner targeting brackets `[x, y, w, h, arm, thickness, r, g, b, a]`.
    pub const BRACKET_BOX: u32 = 23;
    /// Architectural grid `[x, y, w, h, cols_u32, rows_u32, thickness, r, g, b, a]`.
    pub const GRID: u32 = 24;
}

/// Optional text draw call emitted alongside a `<Canvas>` binary buffer (`fillText` / `strokeText`).
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasTextDraw {
    /// Text content.
    pub text: String,
    /// Top-left / anchor X in pixels.
    pub x: f32,
    /// Baseline / top Y in pixels.
    pub y: f32,
    /// Optional maximum width wrap hint.
    pub max_width: Option<f32>,
    /// Font size in pixels.
    pub font_size: f32,
    /// Font family hint (e.g. `"mono"`, `"sans"`, `"serif"`).
    pub family: String,
    /// Horizontal alignment (`"left"`, `"center"`, `"right"`).
    pub align: String,
    /// Linear HDR color.
    pub color: HdrColor,
    /// `true` for `strokeText`, `false` for `fillText`.
    pub stroke_only: bool,
    /// Active blend mode.
    pub blend: BlendMode,
}

/// Optional image draw call emitted alongside a `<Canvas>` binary buffer (`drawImage`).
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasImageDraw {
    /// Relative asset path.
    pub src: String,
    /// Destination X in pixels.
    pub x: f32,
    /// Destination Y in pixels.
    pub y: f32,
    /// Optional destination width (defaults to natural image width).
    pub width: Option<f32>,
    /// Optional destination height (defaults to natural image height).
    pub height: Option<f32>,
    /// Opacity multiplier `[0, 1]`.
    pub alpha: f32,
    /// Active blend mode.
    pub blend: BlendMode,
}

/// Decoded output statistics for a binary `<Canvas>` command buffer.
#[derive(Debug, Clone, Default)]
pub struct CanvasDecodeStats {
    /// Total binary commands decoded.
    pub command_count: usize,
    /// Total 2D polylines emitted.
    pub polyline_count: usize,
    /// Total 3D particles emitted.
    pub particle_count: usize,
    /// Total 3D wireframe edges emitted.
    pub wire_edge_count: usize,
    /// Total analytic 2D SDF shapes emitted.
    pub shape_count: usize,
    /// Total filled 2D path meshes emitted.
    pub filled_mesh_count: usize,
}

/// Rust-side encoder for the binary `<Canvas>` command format (useful for tests and native producers).
#[derive(Debug, Default)]
pub struct CanvasStreamEncoder {
    words: Vec<u32>,
}

impl CanvasStreamEncoder {
    /// Create a new encoder with an initial byte capacity hint.
    pub fn with_byte_capacity(bytes: usize) -> Self {
        Self {
            words: Vec::with_capacity(bytes.div_ceil(4)),
        }
    }

    /// Borrow the encoded 4-byte-aligned byte slice.
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.words)
    }

    #[inline]
    fn push_f32(&mut self, v: f32) {
        self.words.push(v.to_bits());
    }

    #[inline]
    fn push_color(&mut self, c: HdrColor) {
        self.push_f32(c.r);
        self.push_f32(c.g);
        self.push_f32(c.b);
        self.push_f32(c.a);
    }

    /// Encode `CLEAR`.
    pub fn clear(&mut self, color: HdrColor) -> &mut Self {
        self.words.push(opcodes::CLEAR);
        self.push_color(color);
        self
    }

    /// Encode `SET_BLEND`.
    pub fn set_blend(&mut self, blend: BlendMode) -> &mut Self {
        self.words.push(opcodes::SET_BLEND);
        self.words.push(blend as u32);
        self
    }

    /// Encode bulk `PARTICLES_3D` (stride 8 zero-copy `Particle3D`).
    pub fn particles_3d(&mut self, particles: &[Particle3D], blend: BlendMode) -> &mut Self {
        self.words.push(opcodes::PARTICLES_3D);
        self.words.push(particles.len() as u32);
        self.words.push(8);
        self.words.push(blend as u32);
        self.push_f32(1.0);
        self.push_color(HdrColor::WHITE);
        self.words.extend_from_slice(bytemuck::cast_slice(particles));
        self
    }

    /// Encode bulk `WIRES_3D` (stride 12 zero-copy `WireEdge3D`).
    pub fn wires_3d(&mut self, edges: &[WireEdge3D], blend: BlendMode) -> &mut Self {
        self.words.push(opcodes::WIRES_3D);
        self.words.push(edges.len() as u32);
        self.words.push(12);
        self.words.push(blend as u32);
        self.push_f32(1.5);
        self.push_f32(0.75);
        self.push_color(HdrColor::WHITE);
        self.words.extend_from_slice(bytemuck::cast_slice(edges));
        self
    }

    /// Encode bulk fixed-length 2D polylines (`POLYLINES_BULK`).
    #[allow(clippy::too_many_arguments)]
    pub fn polylines_fixed(
        &mut self,
        points: &[Vec2],
        points_per_line: u32,
        width_px: f32,
        feather_px: f32,
        start_color: HdrColor,
        end_color: HdrColor,
        closed: bool,
    ) -> &mut Self {
        let line_count = (points.len() as u32)
            .checked_div(points_per_line)
            .unwrap_or(0);
        self.words.push(opcodes::POLYLINES_BULK);
        self.words.push(points.len() as u32);
        self.words.push(line_count);
        self.words.push(points_per_line);
        self.words.push(u32::from(closed));
        self.push_f32(width_px);
        self.push_f32(feather_px);
        self.push_color(start_color);
        self.push_color(end_color);
        self.words.extend_from_slice(bytemuck::cast_slice(points));
        self
    }
}
