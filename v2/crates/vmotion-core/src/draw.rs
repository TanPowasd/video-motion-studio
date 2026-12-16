//! Language-agnostic Binary Immediate Draw Command Stream.
//!
//! Producers (Rust, future JS/V8, Python SHM, WASM) append compact 4-byte-aligned
//! opcodes and bulk POD vertex/particle arrays into a reusable `DrawStream` with
//! zero JSON serialization and zero arbitrary node-count ceiling.

use crate::color::HdrColor;
use crate::error::CoreError;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Blending mode for 2D/3D draw commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum BlendMode {
    /// Standard straight alpha compositing.
    #[default]
    Alpha = 0,
    /// Linear HDR additive glow (`src + dst`).
    Additive = 1,
    /// Darkening multiplicative blend (`src * dst`).
    Multiply = 2,
    /// Optical screen brightening (`src + dst - src * dst`).
    Screen = 3,
    /// High-contrast difference inversion (`|src - dst|`, iconic for Swiss-Tech white/black overlays!).
    Difference = 4,
}

impl BlendMode {
    fn from_u32(v: u32, offset: usize) -> Result<Self, CoreError> {
        match v {
            0 => Ok(Self::Alpha),
            1 => Ok(Self::Additive),
            2 => Ok(Self::Multiply),
            3 => Ok(Self::Screen),
            4 => Ok(Self::Difference),
            _ => Err(CoreError::MalformedDrawStream {
                offset,
                reason: "invalid blend mode",
            }),
        }
    }
}

/// GPU-ready 3D instanced particle record (32 bytes, `#[repr(C)]`, zero-copy upload).
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
#[repr(C)]
pub struct Particle3D {
    /// World-space 3D position `[x, y, z]`.
    pub pos: [f32; 3],
    /// Particle diameter in world units (perspective-scaled on GPU).
    pub size: f32,
    /// Linear HDR RGBA emission color.
    pub color: [f32; 4],
}

impl Particle3D {
    /// Construct a 3D particle.
    #[inline]
    pub const fn new(pos: Vec3, size: f32, color: HdrColor) -> Self {
        Self {
            pos: pos.to_array(),
            size,
            color: color.to_array(),
        }
    }
}

/// GPU-ready 3D glowing wireframe segment record (48 bytes, `#[repr(C)]`, zero-copy upload).
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
#[repr(C)]
pub struct WireEdge3D {
    /// Segment start in world space.
    pub start: [f32; 3],
    /// Line thickness in screen pixels.
    pub width_px: f32,
    /// Segment end in world space.
    pub end: [f32; 3],
    /// Soft AA/glow feather in screen pixels.
    pub feather_px: f32,
    /// Linear HDR RGBA color.
    pub color: [f32; 4],
}

impl WireEdge3D {
    /// Construct a 3D wireframe edge.
    #[inline]
    pub const fn new(
        start: Vec3,
        end: Vec3,
        width_px: f32,
        feather_px: f32,
        color: HdrColor,
    ) -> Self {
        Self {
            start: start.to_array(),
            width_px,
            end: end.to_array(),
            feather_px,
            color: color.to_array(),
        }
    }
}

/// 3D perspective card sampling an offscreen Sub-Scene GPU texture (`Render-to-Texture`).
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct SubSceneCard3D {
    /// World-space 4x4 model matrix for the unit quad `[-0.5, 0.5]^2`.
    pub model: [[f32; 4]; 4],
    /// Index of the sub-scene texture target registered in the current `FramePlan`.
    pub sub_scene_index: u32,
    /// Opacity multiplier `[0, 1]`.
    pub opacity: f32,
    /// Glowing border thickness in normalized UV space.
    pub border_width: f32,
    /// Corner radius in normalized UV space.
    pub corner_radius: f32,
    /// Linear HDR border glow tint.
    pub border_color: [f32; 4],
}

impl SubSceneCard3D {
    /// Create a 3D card referencing `sub_scene_index` with model transform `model`.
    #[inline]
    pub fn new(
        model: Mat4,
        sub_scene_index: u32,
        opacity: f32,
        border_width: f32,
        corner_radius: f32,
        border_color: HdrColor,
    ) -> Self {
        Self {
            model: model.to_cols_array_2d(),
            sub_scene_index,
            opacity,
            border_width,
            corner_radius,
            border_color: border_color.to_array(),
        }
    }
}

/// 2D SDF rounded rectangle primitive supporting independent per-corner radii.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct RoundedRect2D {
    /// Top-left X in pixels.
    pub x: f32,
    /// Top-left Y in pixels.
    pub y: f32,
    /// Width in pixels.
    pub width: f32,
    /// Height in pixels.
    pub height: f32,
    /// Corner radii `[top_left, top_right, bottom_right, bottom_left]` in pixels.
    pub radii: [f32; 4],
    /// Fill color in linear HDR RGBA.
    pub fill: [f32; 4],
    /// Border stroke color in linear HDR RGBA.
    pub stroke: [f32; 4],
    /// Stroke thickness in pixels (`0` = no border).
    pub stroke_width: f32,
    /// Soft AA / glow feather in pixels.
    pub feather_px: f32,
    /// Blend mode (`BlendMode as u32`).
    pub blend: u32,
    /// Alignment padding.
    pub _pad: u32,
}

/// 2D analytic anti-aliased radial glow / halo / moon disc primitive.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct RadialGlow2D {
    /// Center X in pixels.
    pub cx: f32,
    /// Center Y in pixels.
    pub cy: f32,
    /// Inner solid/core radius in pixels.
    pub inner_radius: f32,
    /// Outer falloff radius in pixels.
    pub outer_radius: f32,
    /// Exponential falloff power (`1.0` linear, `2.0..6.0` glowing halo).
    pub falloff_power: f32,
    /// Blend mode (`BlendMode as u32`).
    pub blend: u32,
    /// Alignment padding.
    pub _pad0: f32,
    /// Alignment padding.
    pub _pad1: f32,
    /// Linear HDR center color.
    pub color: [f32; 4],
}

/// Header for variable-length 2D polyline / cubic Bezier stroke commands.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct StrokeHeader2D {
    /// Stroke thickness in pixels.
    pub width_px: f32,
    /// Soft AA / glow feather in pixels.
    pub feather_px: f32,
    /// Flattening tolerance for curves in pixels.
    pub tolerance_px: f32,
    /// Blend mode (`BlendMode as u32`).
    pub blend: u32,
    /// Closed loop flag (`0` open, `1` closed).
    pub closed: u32,
    /// Number of `Vec2` points following this header.
    pub point_count: u32,
    /// Alignment padding.
    pub _pad0: u32,
    /// Alignment padding.
    pub _pad1: u32,
    /// Start linear HDR color (`u = 0`).
    pub start_color: [f32; 4],
    /// End linear HDR color (`u = 1`).
    pub end_color: [f32; 4],
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opcode {
    Clear = 1,
    RoundedRect = 2,
    RadialGlow = 3,
    Polyline = 4,
    CubicBezier = 5,
    PointCloud3D = 6,
    Wireframe3D = 7,
    SubSceneCard3D = 8,
}

impl Opcode {
    fn from_u32(v: u32, offset: usize) -> Result<Self, CoreError> {
        match v {
            1 => Ok(Self::Clear),
            2 => Ok(Self::RoundedRect),
            3 => Ok(Self::RadialGlow),
            4 => Ok(Self::Polyline),
            5 => Ok(Self::CubicBezier),
            6 => Ok(Self::PointCloud3D),
            7 => Ok(Self::Wireframe3D),
            8 => Ok(Self::SubSceneCard3D),
            _ => Err(CoreError::MalformedDrawStream {
                offset,
                reason: "unknown draw opcode",
            }),
        }
    }
}

/// Borrowed view of a decoded command referencing the backing `DrawStream` bytes directly.
#[derive(Debug, Clone, Copy)]
pub enum DrawCommand<'a> {
    /// Clear render target to a linear HDR color.
    Clear(HdrColor),
    /// Draw a 2D SDF rounded rectangle with independent corner radii.
    RoundedRect(RoundedRect2D),
    /// Draw a 2D soft radial glow / halo / star disc.
    RadialGlow(RadialGlow2D),
    /// Draw a 2D polyline ribbon (tessellated by Layer 0 C++20 kernel).
    Polyline {
        /// Stroke metadata.
        header: StrokeHeader2D,
        /// Slice of 2D points (`[f32; 2]`).
        points: &'a [[f32; 2]],
    },
    /// Draw a 2D cubic Bezier chain (`1 + 3 * segments` points).
    CubicBezier {
        /// Stroke metadata.
        header: StrokeHeader2D,
        /// Control points (`[f32; 2]`).
        control_points: &'a [[f32; 2]],
    },
    /// Draw a bulk 3D GPU instanced point cloud.
    PointCloud3D {
        /// Blending mode.
        blend: BlendMode,
        /// Slice of 3D particles.
        particles: &'a [Particle3D],
    },
    /// Draw bulk 3D antialiased glowing wireframe edges.
    Wireframe3D {
        /// Blending mode.
        blend: BlendMode,
        /// Slice of 3D edges.
        edges: &'a [WireEdge3D],
    },
    /// Draw a 3D perspective card sampling an offscreen Sub-Scene texture.
    SubSceneCard3D(SubSceneCard3D),
}

/// Reusable, 4-byte-aligned binary draw command buffer.
#[derive(Debug, Clone, Default)]
pub struct DrawStream {
    words: Vec<u32>,
    command_count: usize,
}

impl DrawStream {
    /// Allocate a draw stream with an initial byte capacity hint.
    pub fn with_byte_capacity(bytes: usize) -> Self {
        Self {
            words: Vec::with_capacity(bytes.div_ceil(4)),
            command_count: 0,
        }
    }

    /// Clear recorded commands while retaining allocated memory across frames.
    #[inline]
    pub fn clear(&mut self) {
        self.words.clear();
        self.command_count = 0;
    }

    /// Number of encoded commands.
    #[inline]
    pub fn command_count(&self) -> usize {
        self.command_count
    }

    /// Byte size of the encoded stream.
    #[inline]
    pub fn byte_len(&self) -> usize {
        self.words.len() * 4
    }

    /// Raw byte view (for hashing, FFI, or shared-memory transport).
    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.words)
    }

    /// Construct a `DrawStream` from raw bytes (validates 4-byte alignment).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CoreError> {
        if !bytes.len().is_multiple_of(4) {
            return Err(CoreError::MalformedDrawStream {
                offset: bytes.len(),
                reason: "stream byte length must be a multiple of 4",
            });
        }
        let mut words = vec![0u32; bytes.len() / 4];
        bytemuck::cast_slice_mut::<u32, u8>(&mut words).copy_from_slice(bytes);
        let mut stream = Self {
            words,
            command_count: 0,
        };
        let mut count = 0usize;
        for item in stream.iter() {
            item?;
            count += 1;
        }
        stream.command_count = count;
        Ok(stream)
    }

    #[inline]
    fn push_pod<T: Pod>(&mut self, value: &T) {
        let bytes = bytemuck::bytes_of(value);
        debug_assert_eq!(bytes.len() % 4, 0);
        self.words.extend_from_slice(bytemuck::cast_slice(bytes));
    }

    #[inline]
    fn push_pod_slice<T: Pod>(&mut self, values: &[T]) {
        let bytes = bytemuck::cast_slice::<T, u8>(values);
        debug_assert_eq!(bytes.len() % 4, 0);
        self.words.extend_from_slice(bytemuck::cast_slice(bytes));
    }

    /// Emit a clear command.
    #[inline]
    pub fn clear_color(&mut self, color: HdrColor) -> &mut Self {
        self.words.push(Opcode::Clear as u32);
        self.push_pod(&color);
        self.command_count += 1;
        self
    }

    /// Emit a 2D SDF rounded rectangle (supports independent per-corner radii).
    #[inline]
    pub fn rounded_rect(&mut self, rect: RoundedRect2D) -> &mut Self {
        self.words.push(Opcode::RoundedRect as u32);
        self.push_pod(&rect);
        self.command_count += 1;
        self
    }

    /// Emit a 2D soft radial glow / halo.
    #[inline]
    pub fn radial_glow(&mut self, glow: RadialGlow2D) -> &mut Self {
        self.words.push(Opcode::RadialGlow as u32);
        self.push_pod(&glow);
        self.command_count += 1;
        self
    }

    /// Emit a 2D polyline ribbon.
    #[allow(clippy::too_many_arguments)]
    pub fn polyline(
        &mut self,
        points: &[Vec2],
        width_px: f32,
        feather_px: f32,
        start_color: HdrColor,
        end_color: HdrColor,
        blend: BlendMode,
        closed: bool,
    ) -> &mut Self {
        if points.len() < 2 {
            return self;
        }
        let header = StrokeHeader2D {
            width_px,
            feather_px,
            tolerance_px: 0.35,
            blend: blend as u32,
            closed: u32::from(closed),
            point_count: points.len() as u32,
            _pad0: 0,
            _pad1: 0,
            start_color: start_color.to_array(),
            end_color: end_color.to_array(),
        };
        self.words.push(Opcode::Polyline as u32);
        self.push_pod(&header);
        self.push_pod_slice(points);
        self.command_count += 1;
        self
    }

    /// Emit a crisp dashed industrial hairline between `a` and `b`.
    #[allow(clippy::too_many_arguments)]
    pub fn dashed_line(
        &mut self,
        a: Vec2,
        b: Vec2,
        dash_len: f32,
        gap_len: f32,
        width_px: f32,
        color: HdrColor,
        blend: BlendMode,
    ) -> &mut Self {
        let delta = b - a;
        let total = delta.length();
        let step = (dash_len.max(1.0) + gap_len.max(1.0)).max(2.0);
        if total < 1e-3 {
            return self;
        }
        let dir = delta / total;
        let mut d = 0.0f32;
        while d < total {
            let d1 = (d + dash_len.max(1.0)).min(total);
            self.polyline(&[a + dir * d, a + dir * d1], width_px, 0.7, color, color, blend, false);
            d += step;
        }
        self
    }

    /// Emit a precision `+` industrial crosshair targeting mark centered at `center`.
    pub fn crosshair(
        &mut self,
        center: Vec2,
        arm_len: f32,
        thickness: f32,
        color: HdrColor,
        blend: BlendMode,
    ) -> &mut Self {
        let a = arm_len.max(2.0);
        let t = thickness.max(0.8);
        self.polyline(
            &[Vec2::new(center.x - a, center.y), Vec2::new(center.x + a, center.y)],
            t,
            0.55,
            color,
            color,
            blend,
            false,
        );
        self.polyline(
            &[Vec2::new(center.x, center.y - a), Vec2::new(center.x, center.y + a)],
            t,
            0.55,
            color,
            color,
            blend,
            false,
        );
        self
    }

    /// Emit 4 precision corner targeting brackets `[  ]` framing `[x, y, width, height]`.
    #[allow(clippy::too_many_arguments)]
    pub fn bracket_box(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        arm: f32,
        thickness: f32,
        color: HdrColor,
        blend: BlendMode,
    ) -> &mut Self {
        let a = arm.clamp(3.0, width.min(height) * 0.45);
        let t = thickness.max(0.8);
        let x2 = x + width;
        let y2 = y + height;
        let corners = [
            [Vec2::new(x, y + a), Vec2::new(x, y), Vec2::new(x + a, y)],
            [Vec2::new(x2 - a, y), Vec2::new(x2, y), Vec2::new(x2, y + a)],
            [Vec2::new(x2, y2 - a), Vec2::new(x2, y2), Vec2::new(x2 - a, y2)],
            [Vec2::new(x + a, y2), Vec2::new(x, y2), Vec2::new(x, y2 - a)],
        ];
        for pts in &corners {
            self.polyline(pts, t, 0.55, color, color, blend, false);
        }
        self
    }

    /// Emit a Swiss-Tech `cols × rows` hairline cartographic/technical grid inside `[x, y, w, h]`.
    #[allow(clippy::too_many_arguments)]
    pub fn grid_lines(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        cols: u32,
        rows: u32,
        thickness: f32,
        color: HdrColor,
        blend: BlendMode,
    ) -> &mut Self {
        let c = cols.max(1);
        let r = rows.max(1);
        let t = thickness.max(0.7);
        for i in 0..=c {
            let gx = x + width * (i as f32 / c as f32);
            self.polyline(
                &[Vec2::new(gx, y), Vec2::new(gx, y + height)],
                t,
                0.45,
                color,
                color,
                blend,
                false,
            );
        }
        for j in 0..=r {
            let gy = y + height * (j as f32 / r as f32);
            self.polyline(
                &[Vec2::new(x, gy), Vec2::new(x + width, gy)],
                t,
                0.45,
                color,
                color,
                blend,
                false,
            );
        }
        self
    }

    /// Emit a 2D cubic Bezier chain (`control_points.len() == 1 + 3 * segments`).
    #[allow(clippy::too_many_arguments)]
    pub fn cubic_bezier(
        &mut self,
        control_points: &[Vec2],
        width_px: f32,
        feather_px: f32,
        tolerance_px: f32,
        start_color: HdrColor,
        end_color: HdrColor,
        blend: BlendMode,
        closed: bool,
    ) -> &mut Self {
        if control_points.len() < 4 || !(control_points.len() - 1).is_multiple_of(3) {
            return self;
        }
        let header = StrokeHeader2D {
            width_px,
            feather_px,
            tolerance_px,
            blend: blend as u32,
            closed: u32::from(closed),
            point_count: control_points.len() as u32,
            _pad0: 0,
            _pad1: 0,
            start_color: start_color.to_array(),
            end_color: end_color.to_array(),
        };
        self.words.push(Opcode::CubicBezier as u32);
        self.push_pod(&header);
        self.push_pod_slice(control_points);
        self.command_count += 1;
        self
    }

    /// Emit a 3D GPU instanced point cloud.
    pub fn point_cloud_3d(&mut self, particles: &[Particle3D], blend: BlendMode) -> &mut Self {
        if particles.is_empty() {
            return self;
        }
        self.words.push(Opcode::PointCloud3D as u32);
        self.words.push(blend as u32);
        self.words.push(particles.len() as u32);
        self.push_pod_slice(particles);
        self.command_count += 1;
        self
    }

    /// Emit bulk 3D glowing wireframe edges.
    pub fn wireframe_3d(&mut self, edges: &[WireEdge3D], blend: BlendMode) -> &mut Self {
        if edges.is_empty() {
            return self;
        }
        self.words.push(Opcode::Wireframe3D as u32);
        self.words.push(blend as u32);
        self.words.push(edges.len() as u32);
        self.push_pod_slice(edges);
        self.command_count += 1;
        self
    }

    /// Emit a 3D perspective card sampling a live Sub-Scene texture.
    #[inline]
    pub fn sub_scene_card_3d(&mut self, card: SubSceneCard3D) -> &mut Self {
        self.words.push(Opcode::SubSceneCard3D as u32);
        self.push_pod(&card);
        self.command_count += 1;
        self
    }

    /// Iterate over all decoded commands with zero allocations.
    #[inline]
    pub fn iter(&self) -> DrawDecoder<'_> {
        DrawDecoder {
            words: &self.words,
            cursor: 0,
        }
    }
}

/// Zero-copy iterator decoding a `DrawStream`.
pub struct DrawDecoder<'a> {
    words: &'a [u32],
    cursor: usize,
}

impl<'a> DrawDecoder<'a> {
    fn take_u32(&mut self) -> Result<u32, CoreError> {
        let val = *self
            .words
            .get(self.cursor)
            .ok_or(CoreError::MalformedDrawStream {
                offset: self.cursor * 4,
                reason: "unexpected end of stream reading u32",
            })?;
        self.cursor += 1;
        Ok(val)
    }

    fn take_pod<T: Pod>(&mut self) -> Result<T, CoreError> {
        let word_count = std::mem::size_of::<T>() / 4;
        let end = self
            .cursor
            .checked_add(word_count)
            .ok_or(CoreError::MalformedDrawStream {
                offset: self.cursor * 4,
                reason: "cursor overflow",
            })?;
        let slice = self
            .words
            .get(self.cursor..end)
            .ok_or(CoreError::MalformedDrawStream {
                offset: self.cursor * 4,
                reason: "unexpected end of stream reading POD struct",
            })?;
        self.cursor = end;
        Ok(*bytemuck::from_bytes::<T>(bytemuck::cast_slice(slice)))
    }

    fn take_pod_slice<T: Pod>(&mut self, count: usize) -> Result<&'a [T], CoreError> {
        let words_per = std::mem::size_of::<T>() / 4;
        let word_count = count
            .checked_mul(words_per)
            .ok_or(CoreError::MalformedDrawStream {
                offset: self.cursor * 4,
                reason: "slice size overflow",
            })?;
        let end = self
            .cursor
            .checked_add(word_count)
            .ok_or(CoreError::MalformedDrawStream {
                offset: self.cursor * 4,
                reason: "cursor overflow",
            })?;
        let slice = self
            .words
            .get(self.cursor..end)
            .ok_or(CoreError::MalformedDrawStream {
                offset: self.cursor * 4,
                reason: "unexpected end of stream reading POD slice",
            })?;
        self.cursor = end;
        Ok(bytemuck::cast_slice(bytemuck::cast_slice::<u32, u8>(slice)))
    }
}

impl<'a> Iterator for DrawDecoder<'a> {
    type Item = Result<DrawCommand<'a>, CoreError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.cursor >= self.words.len() {
            return None;
        }
        let op_offset = self.cursor * 4;
        let op_raw = match self.take_u32() {
            Ok(v) => v,
            Err(e) => return Some(Err(e)),
        };
        let op = match Opcode::from_u32(op_raw, op_offset) {
            Ok(v) => v,
            Err(e) => {
                self.cursor = self.words.len();
                return Some(Err(e));
            }
        };

        let result = match op {
            Opcode::Clear => self.take_pod::<HdrColor>().map(DrawCommand::Clear),
            Opcode::RoundedRect => self.take_pod::<RoundedRect2D>().map(DrawCommand::RoundedRect),
            Opcode::RadialGlow => self.take_pod::<RadialGlow2D>().map(DrawCommand::RadialGlow),
            Opcode::Polyline => self.take_pod::<StrokeHeader2D>().and_then(|header| {
                self.take_pod_slice::<[f32; 2]>(header.point_count as usize)
                    .map(|points| DrawCommand::Polyline { header, points })
            }),
            Opcode::CubicBezier => self.take_pod::<StrokeHeader2D>().and_then(|header| {
                let count = header.point_count as usize;
                if count < 4 || !(count - 1).is_multiple_of(3) {
                    return Err(CoreError::MalformedDrawStream {
                        offset: op_offset,
                        reason: "cubic bezier point count must equal 1 + 3*segments",
                    });
                }
                self.take_pod_slice::<[f32; 2]>(count)
                    .map(|control_points| DrawCommand::CubicBezier {
                        header,
                        control_points,
                    })
            }),
            Opcode::PointCloud3D => self.take_u32().and_then(|blend_raw| {
                let blend = BlendMode::from_u32(blend_raw, op_offset)?;
                let count = self.take_u32()? as usize;
                let particles = self.take_pod_slice::<Particle3D>(count)?;
                Ok(DrawCommand::PointCloud3D { blend, particles })
            }),
            Opcode::Wireframe3D => self.take_u32().and_then(|blend_raw| {
                let blend = BlendMode::from_u32(blend_raw, op_offset)?;
                let count = self.take_u32()? as usize;
                let edges = self.take_pod_slice::<WireEdge3D>(count)?;
                Ok(DrawCommand::Wireframe3D { blend, edges })
            }),
            Opcode::SubSceneCard3D => self
                .take_pod::<SubSceneCard3D>()
                .map(DrawCommand::SubSceneCard3D),
        };

        if result.is_err() {
            self.cursor = self.words.len();
        }
        Some(result)
    }
}
