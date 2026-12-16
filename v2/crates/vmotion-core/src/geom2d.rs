//! Layer 1 Precision 2D Graphic & Geometric Design Primitives:
//! - `Shape2D`: 9 infinite-resolution analytic GPU SDF geometric shapes (rotated/skewed rounded boxes,
//!   circles, segmented rings, sweeping arcs, regular N-gons, Swiss stars `✦`, crosses, capsules, chevrons)
//!   with 2-stop linear/radial HDR gradients, independent crisp stroke, `clip_rect`, and 5 blend modes.
//! - `Path2D`: Arbitrary SVG-compatible vector paths (`M/L/H/V/Q/C/Z`), 2D affine transforms, C++20
//!   arc-length animated `Trim Paths`, and C++20 concave ear-clipping fill triangulation (`FilledMesh2D`).
//! - `MathCurve2D`: Parametric mathematical & editorial curves (sine, Lissajous, rose, heart, spiral).
//! - `Repeater2D`: Cavalry / After Effects geometric shape repeaters (linear, radial, grid, concentric).
//! - `MatteGroup2D`: Sub-pixel anti-aliased After Effects Alpha & Inverted Track Matte compositing
//!   (including Text-as-Mask and Video-inside-Shape/Typography!).

use crate::assets::{ImageQuad2D, TextGlyphInstance};
use crate::color::HdrColor;
use crate::draw::{BlendMode, DrawStream};
use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};
use vmotion_native_cpp::{Vec2 as NativeVec2, triangulate_polygon, trim_polyline};

/// Analytic GPU SDF 2D shape kinds rendered by `shape_2d.wgsl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum Shape2DKind {
    /// Rotated & skewed rounded rectangle / pill / redaction strip.
    #[default]
    RoundedRect = 0,
    /// Circle or ellipse (`half_w`, `half_h`).
    Circle = 1,
    /// Annular ring (`param0 = thickness_px`, `param1 = dash_count` if > 0, `param2 = dash_duty in 0..1`).
    Ring = 2,
    /// Sweeping radial arc gauge (`param0 = thickness_px`, `param1 = start_angle_rad`, `param2 = sweep_angle_rad`).
    Arc = 3,
    /// Regular `N`-sided convex polygon (`param0 = sides` in `3..=16`, `corner_radius` rounds corners).
    Polygon = 4,
    /// Sharp or rounded `N`-point geometric star (`param0 = points` e.g. 4 for Swiss `✦`, `param1 = inner_ratio` in `0.12..0.9`).
    Star = 5,
    /// Precision Swiss `+` / `×` cross (`param0 = arm_thickness_ratio` in `0.05..0.85`).
    Cross = 6,
    /// Capsule / stadium pill aligned horizontally in local space (`half_w`, `half_h`).
    Capsule = 7,
    /// Industrial directional chevron / arrow mark (`param0 = thickness_ratio` in `0.1..0.6`).
    Chevron = 8,
}

/// Gradient fill mode for `Shape2D`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u32)]
pub enum GradientMode2D {
    /// Flat solid fill using `fill_start`.
    #[default]
    Solid = 0,
    /// Linear 2-stop gradient from `fill_start` to `fill_end` along `gradient_angle_rad`.
    Linear = 1,
    /// Radial 2-stop gradient from center (`fill_start`) to perimeter (`fill_end`).
    Radial = 2,
}

/// GPU-ready 128-byte POD analytic SDF 2D graphic primitive (`shape_2d.wgsl`).
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct Shape2D {
    /// `[cx, cy, half_w, half_h]` in screen pixels.
    pub center_size: [f32; 4],
    /// `[rotation_rad, skew_x, corner_radius_px, stroke_width_px]`.
    pub xform: [f32; 4],
    /// `[param0, param1, param2, gradient_angle_rad]`.
    pub params: [f32; 4],
    /// Linear HDR start/solid fill RGBA.
    pub fill_start: [f32; 4],
    /// Linear HDR end gradient fill RGBA.
    pub fill_end: [f32; 4],
    /// Linear HDR independent border stroke RGBA.
    pub stroke_color: [f32; 4],
    /// Optional screen-space clipping mask `[x, y, width, height]` (`width <= 0` = unclipped).
    pub clip_rect: [f32; 4],
    /// `[shape_kind, blend_mode, gradient_mode, reserved]`.
    pub flags: [u32; 4],
}

impl Shape2D {
    /// Construct a centered shape of `kind` at `(cx, cy)` with half-extents `(half_w, half_h)`.
    #[inline]
    pub fn new(kind: Shape2DKind, cx: f32, cy: f32, half_w: f32, half_h: f32, fill: HdrColor) -> Self {
        let f = fill.to_array();
        Self {
            center_size: [cx, cy, half_w.max(0.5), half_h.max(0.5)],
            xform: [0.0, 0.0, 0.0, 0.0],
            params: [0.0, 0.0, 0.0, 0.0],
            fill_start: f,
            fill_end: f,
            stroke_color: [0.0; 4],
            clip_rect: [0.0; 4],
            flags: [kind as u32, BlendMode::Alpha as u32, GradientMode2D::Solid as u32, 0],
        }
    }

    /// Rotated/skewable rounded rectangle centered at `(cx, cy)`.
    #[inline]
    pub fn rounded_rect(cx: f32, cy: f32, width: f32, height: f32, radius: f32, fill: HdrColor) -> Self {
        let mut s = Self::new(Shape2DKind::RoundedRect, cx, cy, width * 0.5, height * 0.5, fill);
        s.xform[2] = radius.max(0.0);
        s
    }

    /// Circle centered at `(cx, cy)` with `radius`.
    #[inline]
    pub fn circle(cx: f32, cy: f32, radius: f32, fill: HdrColor) -> Self {
        Self::new(Shape2DKind::Circle, cx, cy, radius, radius, fill)
    }

    /// Annular ring (optionally dashed into `dash_count` segments when `dash_count > 0`).
    #[inline]
    pub fn ring(
        cx: f32,
        cy: f32,
        radius: f32,
        thickness_px: f32,
        dash_count: u32,
        color: HdrColor,
    ) -> Self {
        let mut s = Self::new(Shape2DKind::Ring, cx, cy, radius, radius, color);
        s.params[0] = thickness_px.max(0.5);
        s.params[1] = dash_count as f32;
        s.params[2] = 0.55;
        s
    }

    /// Sweeping radial arc gauge (`start_angle_rad` .. `start_angle_rad + sweep_angle_rad`).
    #[inline]
    pub fn arc(
        cx: f32,
        cy: f32,
        radius: f32,
        thickness_px: f32,
        start_angle_rad: f32,
        sweep_angle_rad: f32,
        color: HdrColor,
    ) -> Self {
        let mut s = Self::new(Shape2DKind::Arc, cx, cy, radius, radius, color);
        s.params[0] = thickness_px.max(0.5);
        s.params[1] = start_angle_rad;
        s.params[2] = sweep_angle_rad.clamp(-TAU, TAU);
        s
    }

    /// Regular `N`-sided polygon (`sides` in `3..=16`).
    #[inline]
    pub fn polygon(cx: f32, cy: f32, radius: f32, sides: u32, fill: HdrColor) -> Self {
        let mut s = Self::new(Shape2DKind::Polygon, cx, cy, radius, radius, fill);
        s.params[0] = sides.clamp(3, 16) as f32;
        s
    }

    /// Geometric `N`-point star (`inner_ratio` e.g. `0.22` for sharp Swiss `✦`, `0.45` for classic star).
    #[inline]
    pub fn star(
        cx: f32,
        cy: f32,
        radius: f32,
        points: u32,
        inner_ratio: f32,
        fill: HdrColor,
    ) -> Self {
        let mut s = Self::new(Shape2DKind::Star, cx, cy, radius, radius, fill);
        s.params[0] = points.clamp(3, 16) as f32;
        s.params[1] = inner_ratio.clamp(0.10, 0.92);
        s
    }

    /// Iconic Swiss-Tech 4-point star sparkle (`✦`).
    #[inline]
    pub fn swiss_sparkle(cx: f32, cy: f32, radius: f32, fill: HdrColor) -> Self {
        Self::star(cx, cy, radius, 4, 0.20, fill)
    }

    /// Precision Swiss `+` cross.
    #[inline]
    pub fn cross(cx: f32, cy: f32, radius: f32, arm_ratio: f32, fill: HdrColor) -> Self {
        let mut s = Self::new(Shape2DKind::Cross, cx, cy, radius, radius, fill);
        s.params[0] = arm_ratio.clamp(0.04, 0.85);
        s
    }

    /// Industrial directional chevron / arrow head pointing right in local space.
    #[inline]
    pub fn chevron(cx: f32, cy: f32, width: f32, height: f32, thick_ratio: f32, fill: HdrColor) -> Self {
        let mut s = Self::new(Shape2DKind::Chevron, cx, cy, width * 0.5, height * 0.5, fill);
        s.params[0] = thick_ratio.clamp(0.08, 0.60);
        s
    }

    /// Set in-plane rotation in radians.
    #[inline]
    pub fn with_rotation(mut self, rad: f32) -> Self {
        self.xform[0] = rad;
        self
    }

    /// Set horizontal shear / brutalist italic skew (`-1.5..1.5`).
    #[inline]
    pub fn with_skew(mut self, skew_x: f32) -> Self {
        self.xform[1] = skew_x;
        self
    }

    /// Set uniform SDF corner rounding in pixels.
    #[inline]
    pub fn with_corner_radius(mut self, radius_px: f32) -> Self {
        self.xform[2] = radius_px.max(0.0);
        self
    }

    /// Add crisp independent border stroke around the SDF contour.
    #[inline]
    pub fn with_stroke(mut self, width_px: f32, color: HdrColor) -> Self {
        self.xform[3] = width_px.max(0.0);
        self.stroke_color = color.to_array();
        self
    }

    /// Apply a 2-stop linear HDR gradient fill across the shape along `angle_rad`.
    #[inline]
    pub fn with_linear_gradient(mut self, start: HdrColor, end: HdrColor, angle_rad: f32) -> Self {
        self.fill_start = start.to_array();
        self.fill_end = end.to_array();
        self.params[3] = angle_rad;
        self.flags[2] = GradientMode2D::Linear as u32;
        self
    }

    /// Apply a 2-stop radial HDR gradient from center (`inner`) to edge (`outer`).
    #[inline]
    pub fn with_radial_gradient(mut self, inner: HdrColor, outer: HdrColor) -> Self {
        self.fill_start = inner.to_array();
        self.fill_end = outer.to_array();
        self.flags[2] = GradientMode2D::Radial as u32;
        self
    }

    /// Set blend mode (`Alpha`, `Additive`, `Multiply`, `Screen`, `Difference`).
    #[inline]
    pub fn with_blend(mut self, blend: BlendMode) -> Self {
        self.flags[1] = blend as u32;
        self
    }

    /// Restrict rendering to a screen-space clip rectangle `[x, y, w, h]`.
    #[inline]
    pub fn with_clip_rect(mut self, x: f32, y: f32, width: f32, height: f32) -> Self {
        self.clip_rect = [x, y, width.max(0.0), height.max(0.0)];
        self
    }
}

/// GPU-ready 32-byte POD vertex for arbitrary filled 2D vector paths (`fill_2d.wgsl`).
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
#[repr(C)]
pub struct FillVertex2D {
    /// Screen-space pixel position `[x, y]`.
    pub pos: [f32; 2],
    /// Normalized local bounding-box UV `[u, v]`.
    pub uv: [f32; 2],
    /// Per-vertex linear HDR RGBA color.
    pub color: [f32; 4],
}

/// Triangulated arbitrary 2D filled vector mesh produced by `Path2D::to_filled_mesh`.
#[derive(Debug, Clone, Default)]
pub struct FilledMesh2D {
    /// Screen-space vertices.
    pub vertices: Vec<FillVertex2D>,
    /// Triangle index list (`len % 3 == 0`).
    pub indices: Vec<u32>,
    /// Blend mode.
    pub blend: BlendMode,
    /// Optional screen-space clipping mask `[x, y, w, h]`.
    pub clip_rect: [f32; 4],
}

/// Vector command inside `Path2D`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCmd2D {
    /// Start a new subpath at `p`.
    MoveTo(Vec2),
    /// Straight segment to `p`.
    LineTo(Vec2),
    /// Quadratic Bezier with control point `c` and endpoint `p`.
    QuadTo(Vec2, Vec2),
    /// Cubic Bezier with control points `c1`, `c2` and endpoint `p`.
    CubicTo(Vec2, Vec2, Vec2),
    /// Close current subpath back to its `MoveTo` origin.
    Close,
}

/// Arbitrary 2D vector path supporting SVG `d` parsing, affine transforms, C++20 concave fill
/// triangulation, and C++20 arc-length animated `Trim Paths` stroke emission.
#[derive(Debug, Clone, Default)]
pub struct Path2D {
    /// Sequence of drawing commands.
    pub commands: Vec<PathCmd2D>,
}

impl Path2D {
    /// Create an empty `Path2D`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Move pen to `p`.
    pub fn move_to(&mut self, p: Vec2) -> &mut Self {
        self.commands.push(PathCmd2D::MoveTo(p));
        self
    }

    /// Line to `p`.
    pub fn line_to(&mut self, p: Vec2) -> &mut Self {
        self.commands.push(PathCmd2D::LineTo(p));
        self
    }

    /// Quadratic Bezier to `p` via control `c`.
    pub fn quad_to(&mut self, c: Vec2, p: Vec2) -> &mut Self {
        self.commands.push(PathCmd2D::QuadTo(c, p));
        self
    }

    /// Cubic Bezier to `p` via controls `c1`, `c2`.
    pub fn cubic_to(&mut self, c1: Vec2, c2: Vec2, p: Vec2) -> &mut Self {
        self.commands.push(PathCmd2D::CubicTo(c1, c2, p));
        self
    }

    /// Close active subpath.
    pub fn close(&mut self) -> &mut Self {
        self.commands.push(PathCmd2D::Close);
        self
    }

    /// Parse standard SVG path data (`M/m`, `L/l`, `H/h`, `V/v`, `Q/q`, `C/c`, `Z/z`).
    pub fn from_svg_d(d: &str) -> Self {
        let mut path = Self::new();
        let bytes = d.as_bytes();
        let mut i = 0usize;
        let mut cur = Vec2::ZERO;
        let mut start = Vec2::ZERO;
        let mut cmd: u8 = 0;

        let skip_ws_comma = |idx: &mut usize| {
            while *idx < bytes.len()
                && (bytes[*idx].is_ascii_whitespace() || bytes[*idx] == b',')
            {
                *idx += 1;
            }
        };

        let parse_f32 = |idx: &mut usize| -> Option<f32> {
            skip_ws_comma(idx);
            let begin = *idx;
            if *idx < bytes.len() && (bytes[*idx] == b'+' || bytes[*idx] == b'-') {
                *idx += 1;
            }
            let mut has_dot = false;
            while *idx < bytes.len() {
                let b = bytes[*idx];
                if b.is_ascii_digit() {
                    *idx += 1;
                } else if b == b'.' && !has_dot {
                    has_dot = true;
                    *idx += 1;
                } else if (b == b'e' || b == b'E') && *idx > begin {
                    *idx += 1;
                    if *idx < bytes.len() && (bytes[*idx] == b'+' || bytes[*idx] == b'-') {
                        *idx += 1;
                    }
                } else {
                    break;
                }
            }
            if *idx == begin {
                return None;
            }
            d[begin..*idx].parse::<f32>().ok()
        };

        while i < bytes.len() {
            skip_ws_comma(&mut i);
            if i >= bytes.len() {
                break;
            }
            if bytes[i].is_ascii_alphabetic() {
                cmd = bytes[i];
                i += 1;
            }
            match cmd {
                b'M' | b'm' => {
                    let Some(x) = parse_f32(&mut i) else { break };
                    let Some(y) = parse_f32(&mut i) else { break };
                    cur = if cmd == b'm' {
                        cur + Vec2::new(x, y)
                    } else {
                        Vec2::new(x, y)
                    };
                    start = cur;
                    path.move_to(cur);
                    // Subsequent coordinate pairs after M/m are implicit L/l per SVG spec
                    cmd = if cmd == b'm' { b'l' } else { b'L' };
                }
                b'L' | b'l' => {
                    let Some(x) = parse_f32(&mut i) else { break };
                    let Some(y) = parse_f32(&mut i) else { break };
                    cur = if cmd == b'l' {
                        cur + Vec2::new(x, y)
                    } else {
                        Vec2::new(x, y)
                    };
                    path.line_to(cur);
                }
                b'H' | b'h' => {
                    let Some(x) = parse_f32(&mut i) else { break };
                    cur.x = if cmd == b'h' { cur.x + x } else { x };
                    path.line_to(cur);
                }
                b'V' | b'v' => {
                    let Some(y) = parse_f32(&mut i) else { break };
                    cur.y = if cmd == b'v' { cur.y + y } else { y };
                    path.line_to(cur);
                }
                b'Q' | b'q' => {
                    let (Some(cx), Some(cy), Some(x), Some(y)) = (
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                    ) else {
                        break;
                    };
                    let base = if cmd == b'q' { cur } else { Vec2::ZERO };
                    let c = base + Vec2::new(cx, cy);
                    cur = base + Vec2::new(x, y);
                    path.quad_to(c, cur);
                }
                b'C' | b'c' => {
                    let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                        parse_f32(&mut i),
                    ) else {
                        break;
                    };
                    let base = if cmd == b'c' { cur } else { Vec2::ZERO };
                    let c1 = base + Vec2::new(x1, y1);
                    let c2 = base + Vec2::new(x2, y2);
                    cur = base + Vec2::new(x, y);
                    path.cubic_to(c1, c2, cur);
                }
                b'Z' | b'z' => {
                    path.close();
                    cur = start;
                    cmd = 0;
                }
                _ => {
                    i += 1;
                }
            }
        }
        path
    }

    /// Return a new path transformed by scale, rotation, and translation.
    pub fn transformed(&self, offset: Vec2, rotation_rad: f32, scale: Vec2) -> Self {
        let (sr, cr) = rotation_rad.sin_cos();
        let xf = |p: Vec2| -> Vec2 {
            let sp = Vec2::new(p.x * scale.x, p.y * scale.y);
            Vec2::new(sp.x * cr - sp.y * sr, sp.x * sr + sp.y * cr) + offset
        };
        let commands = self
            .commands
            .iter()
            .map(|&c| match c {
                PathCmd2D::MoveTo(p) => PathCmd2D::MoveTo(xf(p)),
                PathCmd2D::LineTo(p) => PathCmd2D::LineTo(xf(p)),
                PathCmd2D::QuadTo(cp, p) => PathCmd2D::QuadTo(xf(cp), xf(p)),
                PathCmd2D::CubicTo(c1, c2, p) => PathCmd2D::CubicTo(xf(c1), xf(c2), xf(p)),
                PathCmd2D::Close => PathCmd2D::Close,
            })
            .collect();
        Self { commands }
    }

    /// Adaptively flatten Bezier curves into `(points, closed)` polylines.
    pub fn flatten(&self, tolerance_px: f32) -> Vec<(Vec<Vec2>, bool)> {
        let tol = tolerance_px.max(0.25);
        let mut subpaths: Vec<(Vec<Vec2>, bool)> = Vec::new();
        let mut cur_pts: Vec<Vec2> = Vec::new();
        let mut cur = Vec2::ZERO;

        for &cmd in &self.commands {
            match cmd {
                PathCmd2D::MoveTo(p) => {
                    if cur_pts.len() >= 2 {
                        subpaths.push((std::mem::take(&mut cur_pts), false));
                    } else {
                        cur_pts.clear();
                    }
                    cur_pts.push(p);
                    cur = p;
                }
                PathCmd2D::LineTo(p) => {
                    if cur_pts.is_empty() {
                        cur_pts.push(cur);
                    }
                    cur_pts.push(p);
                    cur = p;
                }
                PathCmd2D::QuadTo(cp, p) => {
                    // Elevate quadratic Bezier to cubic cleanly
                    let c1 = cur + (cp - cur) * (2.0 / 3.0);
                    let c2 = p + (cp - p) * (2.0 / 3.0);
                    flatten_cubic_into(cur, c1, c2, p, tol, &mut cur_pts);
                    cur = p;
                }
                PathCmd2D::CubicTo(c1, c2, p) => {
                    flatten_cubic_into(cur, c1, c2, p, tol, &mut cur_pts);
                    cur = p;
                }
                PathCmd2D::Close => {
                    if cur_pts.len() >= 2 {
                        subpaths.push((std::mem::take(&mut cur_pts), true));
                    } else {
                        cur_pts.clear();
                    }
                }
            }
        }
        if cur_pts.len() >= 2 {
            subpaths.push((cur_pts, false));
        }
        subpaths
    }

    /// Triangulate all closed subpaths via Layer 0 C++20 concave polygon ear-clipping into a GPU `FilledMesh2D`.
    pub fn to_filled_mesh(
        &self,
        fill_start: HdrColor,
        fill_end: HdrColor,
        gradient_angle_rad: f32,
        blend: BlendMode,
        tolerance_px: f32,
    ) -> FilledMesh2D {
        let subpaths = self.flatten(tolerance_px);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        // Compute global bounding box for smooth gradient interpolation
        let mut bmin = Vec2::splat(f32::INFINITY);
        let mut bmax = Vec2::splat(f32::NEG_INFINITY);
        for (pts, _) in &subpaths {
            for &p in pts {
                bmin = bmin.min(p);
                bmax = bmax.max(p);
            }
        }
        let span = (bmax - bmin).max(Vec2::splat(1.0));
        let (sa, ca) = gradient_angle_rad.sin_cos();

        for (pts, _closed) in subpaths {
            if pts.len() < 3 {
                continue;
            }
            let native_pts: Vec<NativeVec2> =
                pts.iter().map(|p| NativeVec2::new(p.x, p.y)).collect();
            let Ok(tri_idx) = triangulate_polygon(&native_pts) else {
                continue;
            };
            let base = vertices.len() as u32;
            for p in &pts {
                let uv = (*p - bmin) / span;
                let g_t = ((uv.x - 0.5) * ca + (uv.y - 0.5) * sa + 0.5).clamp(0.0, 1.0);
                let col = fill_start.lerp(fill_end, g_t);
                vertices.push(FillVertex2D {
                    pos: [p.x, p.y],
                    uv: [uv.x, uv.y],
                    color: col.to_array(),
                });
            }
            for idx in tri_idx {
                indices.push(base + idx);
            }
        }

        FilledMesh2D {
            vertices,
            indices,
            blend,
            clip_rect: [0.0; 4],
        }
    }

    /// Emit After Effects-style **Trim Paths** animated strokes (`trim_start..trim_end` + wrap `trim_offset`)
    /// via Layer 0 C++20 arc-length trimmer directly into a `DrawStream`!
    #[allow(clippy::too_many_arguments)]
    pub fn emit_trimmed_stroke(
        &self,
        stream: &mut DrawStream,
        width_px: f32,
        feather_px: f32,
        start_color: HdrColor,
        end_color: HdrColor,
        blend: BlendMode,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
        tolerance_px: f32,
    ) {
        let subpaths = self.flatten(tolerance_px);
        let len = (trim_end - trim_start).clamp(0.0, 1.0);
        if len <= 1e-4 {
            return;
        }
        let s0 = (trim_start + trim_offset).rem_euclid(1.0);
        let s1 = s0 + len;

        for (pts, closed) in subpaths {
            if pts.len() < 2 {
                continue;
            }
            let native_pts: Vec<NativeVec2> =
                pts.iter().map(|p| NativeVec2::new(p.x, p.y)).collect();

            let mut emit_range = |a: f32, b: f32| {
                if let Ok(trimmed) = trim_polyline(&native_pts, closed, a, b)
                    && trimmed.len() >= 2
                {
                    let glam_pts: Vec<Vec2> =
                        trimmed.into_iter().map(|v| Vec2::new(v.x, v.y)).collect();
                    let is_full_closed = closed && (b - a) >= 0.999;
                    stream.polyline(
                        &glam_pts,
                        width_px,
                        feather_px,
                        start_color,
                        end_color,
                        blend,
                        is_full_closed,
                    );
                }
            };

            if s1 <= 1.0 {
                emit_range(s0, s1);
            } else {
                emit_range(s0, 1.0);
                emit_range(0.0, s1 - 1.0);
            }
        }
    }
}

fn flatten_cubic_into(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, tol: f32, out: &mut Vec<Vec2>) {
    // Estimate chord flatness to pick clean deterministic subdivision count
    let d1 = ((p1 - p0).perp_dot((p3 - p0).normalize_or_zero())).abs();
    let d2 = ((p2 - p0).perp_dot((p3 - p0).normalize_or_zero())).abs();
    let chord = p3.distance(p0);
    let steps = (((d1.max(d2) + chord * 0.02) / tol).sqrt().ceil() as usize).clamp(4, 48);
    if out.is_empty() {
        out.push(p0);
    }
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let u = 1.0 - t;
        let pt = p0 * (u * u * u)
            + p1 * (3.0 * u * u * t)
            + p2 * (3.0 * u * t * t)
            + p3 * (t * t * t);
        out.push(pt);
    }
}

/// Parametric mathematical & editorial 2D curve generators (`world.execute(me);` & geometric PV staple).
pub struct MathCurve2D;

impl MathCurve2D {
    /// Horizontal sine wave (`x in [origin.x, origin.x + width]`).
    pub fn sine_wave(
        origin: Vec2,
        width: f32,
        amplitude: f32,
        cycles: f32,
        phase_rad: f32,
        samples: usize,
    ) -> Vec<Vec2> {
        let n = samples.clamp(8, 512);
        (0..n)
            .map(|i| {
                let u = i as f32 / (n - 1) as f32;
                let x = origin.x + u * width;
                let y = origin.y + (u * cycles * TAU + phase_rad).sin() * amplitude;
                Vec2::new(x, y)
            })
            .collect()
    }

    /// Closed Lissajous harmonic figure (`sin(fx * t + phase), sin(fy * t)`).
    pub fn lissajous(
        center: Vec2,
        rx: f32,
        ry: f32,
        freq_x: f32,
        freq_y: f32,
        phase_rad: f32,
        samples: usize,
    ) -> Vec<Vec2> {
        let n = samples.clamp(16, 512);
        (0..n)
            .map(|i| {
                let t = (i as f32 / n as f32) * TAU;
                Vec2::new(
                    center.x + (t * freq_x + phase_rad).sin() * rx,
                    center.y + (t * freq_y).sin() * ry,
                )
            })
            .collect()
    }

    /// Polar mathematical rose curve (`r = radius * cos(k * theta)`).
    pub fn rose_curve(
        center: Vec2,
        radius: f32,
        petals_k: f32,
        rotation_rad: f32,
        samples: usize,
    ) -> Vec<Vec2> {
        let n = samples.clamp(24, 512);
        (0..n)
            .map(|i| {
                let a = (i as f32 / n as f32) * TAU;
                let r = radius * (petals_k * a).cos();
                let th = a + rotation_rad;
                Vec2::new(center.x + th.cos() * r, center.y + th.sin() * r)
            })
            .collect()
    }

    /// Iconic mathematical heart curve (matches `(x² + y² - 1)³ - x²y³ = 0` from `world.execute(me);`!).
    pub fn heart_curve(center: Vec2, scale: f32, samples: usize) -> Vec<Vec2> {
        let n = samples.clamp(24, 512);
        (0..n)
            .map(|i| {
                let t = (i as f32 / n as f32) * TAU;
                let st = t.sin();
                let x = 16.0 * st * st * st;
                let y = -(13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos());
                center + Vec2::new(x, y) * (scale / 16.0)
            })
            .collect()
    }

    /// Archimedean spiral sweeping from `start_r` to `end_r` over `turns` revolutions.
    pub fn spiral(
        center: Vec2,
        start_r: f32,
        end_r: f32,
        turns: f32,
        phase_rad: f32,
        samples: usize,
    ) -> Vec<Vec2> {
        let n = samples.clamp(16, 512);
        (0..n)
            .map(|i| {
                let u = i as f32 / (n - 1) as f32;
                let a = u * turns * TAU + phase_rad;
                let r = start_r + (end_r - start_r) * u;
                Vec2::new(center.x + a.cos() * r, center.y + a.sin() * r)
            })
            .collect()
    }

    /// Emit any polyline curve into `stream` sliced by exact C++20 arc-length Trim Paths
    /// (`trim_start..trim_end` + wrap `trim_offset`), returning the leading tip position if emitted.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_trimmed_polyline(
        pts: &[Vec2],
        closed: bool,
        stream: &mut DrawStream,
        width_px: f32,
        feather_px: f32,
        start_color: HdrColor,
        end_color: HdrColor,
        blend: BlendMode,
        trim_start: f32,
        trim_end: f32,
        trim_offset: f32,
    ) -> Option<Vec2> {
        if pts.len() < 2 {
            return None;
        }
        let span = (trim_end - trim_start).clamp(0.0, 1.0);
        if span <= 1e-4 {
            return None;
        }
        let native_pts: Vec<NativeVec2> =
            pts.iter().map(|p| NativeVec2::new(p.x, p.y)).collect();
        let s0 = (trim_start + trim_offset).rem_euclid(1.0);
        let s1 = s0 + span;

        let mut leading: Option<Vec2> = None;
        let mut emit_seg = |a: f32, b: f32| {
            if let Ok(trimmed) = trim_polyline(&native_pts, closed, a, b)
                && trimmed.len() >= 2
            {
                let mut gp: Vec<Vec2> = Vec::with_capacity(trimmed.len());
                for v in trimmed {
                    let pt = Vec2::new(v.x, v.y);
                    if gp.last().is_none_or(|prev| prev.distance_squared(pt) > 1e-4) {
                        gp.push(pt);
                    }
                }
                if gp.len() < 2 {
                    return;
                }
                leading = gp.last().copied();
                let full_closed = closed && (b - a) >= 0.999;
                if full_closed
                    && gp.len() >= 3
                    && gp.first().unwrap().distance_squared(*gp.last().unwrap()) <= 1e-3
                {
                    gp.pop();
                }
                stream.polyline(
                    &gp,
                    width_px,
                    feather_px,
                    start_color,
                    end_color,
                    blend,
                    full_closed,
                );
            }
        };
        if s1 <= 1.0 {
            emit_seg(s0, s1);
        } else {
            emit_seg(s0, 1.0);
            emit_seg(0.0, s1 - 1.0);
        }
        leading
    }
}

/// Cavalry / After Effects procedural 2D geometric shape repeaters.
pub struct Repeater2D;

impl Repeater2D {
    /// Clone `template` `count` times along a linear offset with progressive rotation, scale & color.
    pub fn linear(
        template: Shape2D,
        count: u32,
        delta_pos: Vec2,
        delta_rot: f32,
        scale_step: f32,
        end_color: Option<HdrColor>,
    ) -> Vec<Shape2D> {
        let n = count.clamp(1, 512);
        let start_c = HdrColor::new(
            template.fill_start[0],
            template.fill_start[1],
            template.fill_start[2],
            template.fill_start[3],
        );
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let fi = i as f32;
            let u = if n > 1 { fi / (n - 1) as f32 } else { 0.0 };
            let mut s = template;
            let scl = (1.0 + scale_step * fi).max(0.05);
            s.center_size[0] += delta_pos.x * fi;
            s.center_size[1] += delta_pos.y * fi;
            s.center_size[2] *= scl;
            s.center_size[3] *= scl;
            s.xform[0] += delta_rot * fi;
            if let Some(ec) = end_color {
                let c = start_c.lerp(ec, u).to_array();
                s.fill_start = c;
                if s.flags[2] == GradientMode2D::Solid as u32 {
                    s.fill_end = c;
                }
            }
            out.push(s);
        }
        out
    }

    /// Clone `template` `count` times evenly around a circle/arc (instant mandalas, dials & radial ticks!).
    #[allow(clippy::too_many_arguments)]
    pub fn radial(
        template: Shape2D,
        count: u32,
        center: Vec2,
        radius: f32,
        start_angle_rad: f32,
        sweep_angle_rad: f32,
        align_tangent: bool,
        end_color: Option<HdrColor>,
    ) -> Vec<Shape2D> {
        let n = count.clamp(1, 512);
        let start_c = HdrColor::new(
            template.fill_start[0],
            template.fill_start[1],
            template.fill_start[2],
            template.fill_start[3],
        );
        let denom = if (sweep_angle_rad.abs() - TAU).abs() < 1e-3 {
            n as f32
        } else {
            (n - 1).max(1) as f32
        };
        let mut out = Vec::with_capacity(n as usize);
        for i in 0..n {
            let u = i as f32 / denom;
            let ang = start_angle_rad + u * sweep_angle_rad;
            let mut s = template;
            s.center_size[0] = center.x + ang.cos() * radius;
            s.center_size[1] = center.y + ang.sin() * radius;
            if align_tangent {
                s.xform[0] += ang + PI * 0.5;
            }
            if let Some(ec) = end_color {
                let c = start_c.lerp(ec, u.clamp(0.0, 1.0)).to_array();
                s.fill_start = c;
                if s.flags[2] == GradientMode2D::Solid as u32 {
                    s.fill_end = c;
                }
            }
            out.push(s);
        }
        out
    }

    /// Clone `template` into a `cols × rows` centered Swiss dot/shape matrix with optional wave rotation!
    #[allow(clippy::too_many_arguments)]
    pub fn grid(
        template: Shape2D,
        center: Vec2,
        cols: u32,
        rows: u32,
        spacing_x: f32,
        spacing_y: f32,
        phase_rot: f32,
        end_color: Option<HdrColor>,
    ) -> Vec<Shape2D> {
        let c = cols.clamp(1, 64);
        let r = rows.clamp(1, 64);
        let start_c = HdrColor::new(
            template.fill_start[0],
            template.fill_start[1],
            template.fill_start[2],
            template.fill_start[3],
        );
        let ox = center.x - (c - 1) as f32 * spacing_x * 0.5;
        let oy = center.y - (r - 1) as f32 * spacing_y * 0.5;
        let mut out = Vec::with_capacity((c * r) as usize);
        for row in 0..r {
            for col in 0..c {
                let mut s = template;
                s.center_size[0] = ox + col as f32 * spacing_x;
                s.center_size[1] = oy + row as f32 * spacing_y;
                let diag_u = (col as f32 + row as f32) / ((c + r - 2).max(1) as f32);
                s.xform[0] += phase_rot * diag_u;
                if let Some(ec) = end_color {
                    let col_v = start_c.lerp(ec, diag_u).to_array();
                    s.fill_start = col_v;
                    if s.flags[2] == GradientMode2D::Solid as u32 {
                        s.fill_end = col_v;
                    }
                }
                out.push(s);
            }
        }
        out
    }
}

/// Sub-pixel anti-aliased **2D Track Matte Group** (After Effects Alpha Matte / Inverted Matte / Text-as-Mask!).
///
/// Renders `matte_*` geometry & typography into a pooled `R8Unorm` coverage mask, renders `content_*`
/// into a pooled `RGBA16F` HDR buffer, and composites `content * matte` (or `content * (1 - matte)` when
/// `invert = true`) smoothly onto the active HDR canvas!
#[derive(Debug, Clone, Default)]
pub struct MatteGroup2D {
    /// `false` = Alpha Matte (reveal content inside matte); `true` = Inverted Matte (punch matte hole out of content).
    pub invert: bool,
    /// Analytic SDF 2D shapes defining the matte mask.
    pub matte_shapes: Vec<Shape2D>,
    /// Arbitrary filled `Path2D` meshes defining the matte mask.
    pub matte_meshes: Vec<FilledMesh2D>,
    /// HarfBuzz glyphs defining a **Text-as-Mask** matte!
    pub matte_glyphs: Vec<TextGlyphInstance>,
    /// Analytic SDF 2D shapes rendered inside the masked content layer.
    pub content_shapes: Vec<Shape2D>,
    /// Arbitrary filled `Path2D` meshes rendered inside the masked content layer.
    pub content_meshes: Vec<FilledMesh2D>,
    /// Image / video quads rendered inside the masked content layer (e.g. Video-inside-Text!).
    pub content_images: Vec<ImageQuad2D>,
    /// HarfBuzz text glyphs rendered inside the masked content layer.
    pub content_glyphs: Vec<TextGlyphInstance>,
}
