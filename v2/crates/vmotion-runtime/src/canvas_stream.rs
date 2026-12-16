//! Zero-limit 4-byte-aligned binary immediate `<Canvas>` zero-copy decoder.
//!
//! Decodes compact 32-bit-word `ArrayBuffer` streams written by JS `<Canvas draw={...} />`
//! directly into `vmotion_core::{DrawStream, Shape2D, FilledMesh2D, Particle3D, WireEdge3D}`.

pub use crate::canvas_types::{
    CanvasDecodeStats, CanvasImageDraw, CanvasStreamEncoder, CanvasTextDraw, opcodes,
};
use crate::error::RuntimeError;
use glam::{Vec2, Vec3};
use std::borrow::Cow;
use vmotion_core::{
    BlendMode, DrawStream, FilledMesh2D, HdrColor, Particle3D, Path2D, RadialGlow2D,
    RoundedRect2D, Shape2D, WireEdge3D,
};

#[derive(Debug, Clone, Copy, PartialEq)]
struct Affine2D {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Affine2D {
    const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    #[inline]
    fn is_identity(self) -> bool {
        (self.a - 1.0).abs() < 1e-6
            && self.b.abs() < 1e-6
            && self.c.abs() < 1e-6
            && (self.d - 1.0).abs() < 1e-6
            && self.e.abs() < 1e-6
            && self.f.abs() < 1e-6
    }

    #[inline]
    fn is_axis_aligned_scale_translate(self) -> bool {
        self.b.abs() < 1e-6 && self.c.abs() < 1e-6 && self.a > 0.0 && self.d > 0.0
    }

    #[inline]
    fn apply(self, p: Vec2) -> Vec2 {
        Vec2::new(
            self.a * p.x + self.c * p.y + self.e,
            self.b * p.x + self.d * p.y + self.f,
        )
    }

    #[inline]
    fn uniform_scale(self) -> f32 {
        let sx = (self.a * self.a + self.b * self.b).sqrt();
        let sy = (self.c * self.c + self.d * self.d).sqrt();
        ((sx + sy) * 0.5).max(1e-4)
    }

    #[inline]
    fn rotation_rad(self) -> f32 {
        self.b.atan2(self.a)
    }
}

fn decode_blend(raw: u32) -> BlendMode {
    match raw {
        1 => BlendMode::Additive,
        2 => BlendMode::Multiply,
        3 => BlendMode::Screen,
        4 => BlendMode::Difference,
        _ => BlendMode::Alpha,
    }
}

struct WordReader<'a> {
    words: &'a [u32],
    pos: usize,
}

impl<'a> WordReader<'a> {
    fn new(words: &'a [u32]) -> Self {
        Self { words, pos: 0 }
    }

    #[inline]
    fn remaining(&self) -> usize {
        self.words.len().saturating_sub(self.pos)
    }

    #[inline]
    fn read_u32(&mut self) -> Result<u32, RuntimeError> {
        let val = *self.words.get(self.pos).ok_or_else(|| {
            RuntimeError::InvalidCanvasStream(format!(
                "unexpected EOF reading u32 at byte offset {}",
                self.pos * 4
            ))
        })?;
        self.pos += 1;
        Ok(val)
    }

    #[inline]
    fn read_f32(&mut self) -> Result<f32, RuntimeError> {
        Ok(f32::from_bits(self.read_u32()?))
    }

    #[inline]
    fn read_color(&mut self) -> Result<HdrColor, RuntimeError> {
        Ok(HdrColor::new(
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ))
    }

    #[inline]
    fn read_words(&mut self, count: usize) -> Result<&'a [u32], RuntimeError> {
        let end = self.pos.checked_add(count).ok_or_else(|| {
            RuntimeError::InvalidCanvasStream(format!(
                "length overflow ({count} words) at byte offset {}",
                self.pos * 4
            ))
        })?;
        let slice = self.words.get(self.pos..end).ok_or_else(|| {
            RuntimeError::InvalidCanvasStream(format!(
                "truncated payload: needed {count} words at byte offset {}, have {}",
                self.pos * 4,
                self.remaining()
            ))
        })?;
        self.pos = end;
        Ok(slice)
    }
}

/// Decode a 4-byte-aligned binary `<Canvas>` buffer zero-copy into `DrawStream`, `Shape2D`, and
/// `FilledMesh2D` targets. Guarantees zero panics on malformed or truncated inputs.
pub fn decode_canvas_buffer(
    bytes: &[u8],
    draw_stream: &mut DrawStream,
    shapes_2d: &mut Vec<Shape2D>,
    filled_meshes_2d: &mut Vec<FilledMesh2D>,
) -> Result<CanvasDecodeStats, RuntimeError> {
    if !bytes.len().is_multiple_of(4) {
        return Err(RuntimeError::InvalidCanvasStream(format!(
            "buffer length {} is not 4-byte aligned",
            bytes.len()
        )));
    }
    if bytes.is_empty() {
        return Ok(CanvasDecodeStats::default());
    }

    let words_cow: Cow<'_, [u32]> = match bytemuck::try_cast_slice::<u8, u32>(bytes) {
        Ok(slice) => Cow::Borrowed(slice),
        Err(_) => {
            let mut owned = vec![0u32; bytes.len() / 4];
            bytemuck::cast_slice_mut::<u32, u8>(&mut owned).copy_from_slice(bytes);
            Cow::Owned(owned)
        }
    };

    let mut r = WordReader::new(&words_cow);
    let mut blend = BlendMode::Alpha;
    let mut xform = Affine2D::IDENTITY;
    let mut path = Path2D::new();
    let mut stats = CanvasDecodeStats::default();
    let mut scratch_pts: Vec<Vec2> = Vec::new();
    let mut scratch_particles: Vec<Particle3D> = Vec::new();
    let mut scratch_wires: Vec<WireEdge3D> = Vec::new();

    while r.remaining() > 0 {
        let op_offset = r.pos * 4;
        let op = r.read_u32()?;
        stats.command_count += 1;

        match op {
            opcodes::CLEAR => {
                draw_stream.clear_color(r.read_color()?);
            }
            opcodes::SET_BLEND => {
                blend = decode_blend(r.read_u32()?);
            }
            opcodes::SET_TRANSFORM => {
                xform = Affine2D {
                    a: r.read_f32()?,
                    b: r.read_f32()?,
                    c: r.read_f32()?,
                    d: r.read_f32()?,
                    e: r.read_f32()?,
                    f: r.read_f32()?,
                };
            }
            opcodes::RECT => {
                let (x, y, w, h) = (r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?);
                let (fill, stroke) = (r.read_color()?, r.read_color()?);
                let (stroke_w, feather) = (r.read_f32()?, r.read_f32()?);
                emit_rect(xform, blend, x, y, w, h, [0.0; 4], fill, stroke, stroke_w, feather, draw_stream, shapes_2d, &mut stats);
            }
            opcodes::ROUNDED_RECT => {
                let (x, y, w, h) = (r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?);
                let radii = [r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?];
                let (fill, stroke) = (r.read_color()?, r.read_color()?);
                let (stroke_w, feather) = (r.read_f32()?, r.read_f32()?);
                emit_rect(xform, blend, x, y, w, h, radii, fill, stroke, stroke_w, feather, draw_stream, shapes_2d, &mut stats);
            }
            opcodes::CIRCLE => {
                let (cx, cy, rx, ry) = (r.read_f32()?, r.read_f32()?, r.read_f32()?.abs(), r.read_f32()?.abs());
                let (fill, stroke, stroke_w) = (r.read_color()?, r.read_color()?, r.read_f32()?);
                let center = xform.apply(Vec2::new(cx, cy));
                let sx = (xform.a * xform.a + xform.b * xform.b).sqrt();
                let sy = (xform.c * xform.c + xform.d * xform.d).sqrt();
                let mut shape = Shape2D::new(
                    vmotion_core::Shape2DKind::Circle,
                    center.x,
                    center.y,
                    rx * sx,
                    ry * sy,
                    fill,
                )
                .with_rotation(xform.rotation_rad())
                .with_blend(blend);
                if stroke_w > 0.0 && stroke.a > 0.0 {
                    shape = shape.with_stroke(stroke_w * xform.uniform_scale(), stroke);
                }
                shapes_2d.push(shape);
                stats.shape_count += 1;
            }
            opcodes::GLOW => {
                let (cx, cy, inner_r, outer_r, falloff) = (
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                );
                let color = r.read_color()?;
                let center = xform.apply(Vec2::new(cx, cy));
                let scl = xform.uniform_scale();
                draw_stream.radial_glow(RadialGlow2D {
                    cx: center.x,
                    cy: center.y,
                    inner_radius: inner_r * scl,
                    outer_radius: outer_r * scl,
                    falloff_power: falloff.max(0.1),
                    blend: blend as u32,
                    _pad0: 0.0,
                    _pad1: 0.0,
                    color: color.to_array(),
                });
            }
            opcodes::POLYLINE => {
                let count = r.read_u32()? as usize;
                let closed = r.read_u32()? != 0;
                let (width_px, feather_px) = (r.read_f32()?, r.read_f32()?);
                let (start_c, end_c) = (r.read_color()?, r.read_color()?);
                let raw_pts = r.read_words(count.checked_mul(2).ok_or_else(|| {
                    RuntimeError::InvalidCanvasStream("polyline point count overflow".to_owned())
                })?)?;
                emit_polyline_words(raw_pts, xform, width_px, feather_px, start_c, end_c, blend, closed, draw_stream, &mut scratch_pts);
                if count >= 2 {
                    stats.polyline_count += 1;
                }
            }
            opcodes::POLYLINES_BULK => {
                decode_polylines_bulk(&mut r, xform, blend, draw_stream, &mut scratch_pts, &mut stats)?;
            }
            opcodes::PARTICLES_3D => {
                decode_particles_3d(&mut r, draw_stream, &mut scratch_particles, &mut stats)?;
            }
            opcodes::WIRES_3D => {
                decode_wires_3d(&mut r, draw_stream, &mut scratch_wires, &mut stats)?;
            }
            opcodes::RADIAL_RAYS => {
                decode_radial_rays(&mut r, xform, draw_stream, &mut stats)?;
            }
            opcodes::CUBIC_BEZIER => {
                let count = r.read_u32()? as usize;
                let closed = r.read_u32()? != 0;
                let (width_px, feather_px, tol) = (r.read_f32()?, r.read_f32()?, r.read_f32()?);
                let (start_c, end_c) = (r.read_color()?, r.read_color()?);
                let raw_pts = r.read_words(count.checked_mul(2).ok_or_else(|| {
                    RuntimeError::InvalidCanvasStream("cubic bezier count overflow".to_owned())
                })?)?;
                let floats: &[f32] = bytemuck::cast_slice(raw_pts);
                scratch_pts.clear();
                scratch_pts.reserve(count);
                for pair in floats.chunks_exact(2) {
                    scratch_pts.push(xform.apply(Vec2::new(pair[0], pair[1])));
                }
                let scl = xform.uniform_scale();
                draw_stream.cubic_bezier(&scratch_pts, width_px * scl, feather_px * scl, tol.max(0.15), start_c, end_c, blend, closed);
                if count >= 4 && (count - 1).is_multiple_of(3) {
                    stats.polyline_count += 1;
                }
            }
            opcodes::PATH_BEGIN => path.commands.clear(),
            opcodes::PATH_MOVE => {
                path.move_to(xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?)));
            }
            opcodes::PATH_LINE => {
                path.line_to(xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?)));
            }
            opcodes::PATH_QUAD => {
                let c = xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?));
                let p = xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?));
                path.quad_to(c, p);
            }
            opcodes::PATH_CUBIC => {
                let c1 = xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?));
                let c2 = xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?));
                let p = xform.apply(Vec2::new(r.read_f32()?, r.read_f32()?));
                path.cubic_to(c1, c2, p);
            }
            opcodes::PATH_CLOSE => {
                path.close();
            }
            opcodes::PATH_FILL => {
                let color = r.read_color()?;
                let mesh = path.to_filled_mesh(color, color, 0.0, blend, 0.5);
                if !mesh.indices.is_empty() {
                    filled_meshes_2d.push(mesh);
                    stats.filled_mesh_count += 1;
                }
            }
            opcodes::PATH_STROKE => {
                let (width_px, feather_px, color) = (r.read_f32()?, r.read_f32()?, r.read_color()?);
                let scl = xform.uniform_scale();
                for (pts, closed) in path.flatten(0.5) {
                    if pts.len() >= 2 {
                        draw_stream.polyline(&pts, width_px * scl, feather_px * scl, color, color, blend, closed);
                        stats.polyline_count += 1;
                    }
                }
            }
            opcodes::CROSSHAIR => {
                let (cx, cy, arm, thickness, color) = (
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_color()?,
                );
                let scl = xform.uniform_scale();
                draw_stream.crosshair(xform.apply(Vec2::new(cx, cy)), arm * scl, thickness * scl, color, blend);
                stats.polyline_count += 2;
            }
            opcodes::BRACKET_BOX => {
                let (x, y, w, h, arm, thickness, color) = (
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_f32()?,
                    r.read_color()?,
                );
                let tl = xform.apply(Vec2::new(x, y));
                let scl = xform.uniform_scale();
                draw_stream.bracket_box(tl.x, tl.y, w * scl, h * scl, arm * scl, thickness * scl, color, blend);
                stats.polyline_count += 4;
            }
            opcodes::GRID => {
                let (x, y, w, h) = (r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?);
                let (cols, rows, thickness, color) = (r.read_u32()?, r.read_u32()?, r.read_f32()?, r.read_color()?);
                let tl = xform.apply(Vec2::new(x, y));
                let scl = xform.uniform_scale();
                draw_stream.grid_lines(tl.x, tl.y, w * scl, h * scl, cols, rows, thickness * scl, color, blend);
                stats.polyline_count += (cols.max(1) + rows.max(1) + 2) as usize;
            }
            other => {
                return Err(RuntimeError::InvalidCanvasStream(format!(
                    "unknown canvas opcode {other} at byte offset {op_offset}"
                )));
            }
        }
    }

    Ok(stats)
}

fn decode_polylines_bulk(
    r: &mut WordReader<'_>,
    xform: Affine2D,
    blend: BlendMode,
    draw_stream: &mut DrawStream,
    scratch_pts: &mut Vec<Vec2>,
    stats: &mut CanvasDecodeStats,
) -> Result<(), RuntimeError> {
    let total_pts = r.read_u32()? as usize;
    let line_count = r.read_u32()? as usize;
    let fixed_per_line = r.read_u32()? as usize;
    let closed = r.read_u32()? != 0;
    let (width_px, feather_px) = (r.read_f32()?, r.read_f32()?);
    let (start_c, end_c) = (r.read_color()?, r.read_color()?);

    let lengths: &[u32] = if fixed_per_line == 0 && line_count > 0 {
        r.read_words(line_count)?
    } else {
        &[]
    };
    let all_xy = r.read_words(total_pts.checked_mul(2).ok_or_else(|| {
        RuntimeError::InvalidCanvasStream("bulk polyline count overflow".to_owned())
    })?)?;

    if !lengths.is_empty() {
        let mut pt_cursor = 0usize;
        for &len_u32 in lengths {
            let len = len_u32 as usize;
            if pt_cursor.saturating_add(len) > total_pts {
                return Err(RuntimeError::InvalidCanvasStream(
                    "bulk polyline lengths exceed total point count".to_owned(),
                ));
            }
            let seg = &all_xy[pt_cursor * 2..(pt_cursor + len) * 2];
            emit_polyline_words(seg, xform, width_px, feather_px, start_c, end_c, blend, closed, draw_stream, scratch_pts);
            if len >= 2 {
                stats.polyline_count += 1;
            }
            pt_cursor += len;
        }
    } else if fixed_per_line >= 2 {
        let mut pt_cursor = 0usize;
        while pt_cursor + fixed_per_line <= total_pts {
            let seg = &all_xy[pt_cursor * 2..(pt_cursor + fixed_per_line) * 2];
            emit_polyline_words(seg, xform, width_px, feather_px, start_c, end_c, blend, closed, draw_stream, scratch_pts);
            stats.polyline_count += 1;
            pt_cursor += fixed_per_line;
        }
    } else if total_pts >= 2 {
        emit_polyline_words(all_xy, xform, width_px, feather_px, start_c, end_c, blend, closed, draw_stream, scratch_pts);
        stats.polyline_count += 1;
    }
    Ok(())
}

fn decode_particles_3d(
    r: &mut WordReader<'_>,
    draw_stream: &mut DrawStream,
    scratch: &mut Vec<Particle3D>,
    stats: &mut CanvasDecodeStats,
) -> Result<(), RuntimeError> {
    let count = r.read_u32()? as usize;
    let stride = r.read_u32()? as usize;
    let p_blend = decode_blend(r.read_u32()?);
    let fb_size = r.read_f32()?;
    let fb_color = r.read_color()?;
    if stride != 3 && stride != 4 && stride != 8 {
        return Err(RuntimeError::InvalidCanvasStream(format!(
            "invalid Particle3D stride {stride} (expected 3, 4, or 8)"
        )));
    }
    let raw = r.read_words(count.checked_mul(stride).ok_or_else(|| {
        RuntimeError::InvalidCanvasStream("particle count overflow".to_owned())
    })?)?;
    if count > 0 {
        if stride == 8 {
            let particles: &[Particle3D] = bytemuck::cast_slice(raw);
            draw_stream.point_cloud_3d(particles, p_blend);
        } else {
            let floats: &[f32] = bytemuck::cast_slice(raw);
            scratch.clear();
            scratch.reserve(count);
            for chunk in floats.chunks_exact(stride) {
                let size = if stride == 4 { chunk[3] } else { fb_size };
                scratch.push(Particle3D::new(Vec3::new(chunk[0], chunk[1], chunk[2]), size, fb_color));
            }
            draw_stream.point_cloud_3d(scratch, p_blend);
        }
        stats.particle_count += count;
    }
    Ok(())
}

fn decode_wires_3d(
    r: &mut WordReader<'_>,
    draw_stream: &mut DrawStream,
    scratch: &mut Vec<WireEdge3D>,
    stats: &mut CanvasDecodeStats,
) -> Result<(), RuntimeError> {
    let count = r.read_u32()? as usize;
    let stride = r.read_u32()? as usize;
    let w_blend = decode_blend(r.read_u32()?);
    let (fb_width, fb_feather, fb_color) = (r.read_f32()?, r.read_f32()?, r.read_color()?);
    if stride != 6 && stride != 12 {
        return Err(RuntimeError::InvalidCanvasStream(format!(
            "invalid WireEdge3D stride {stride} (expected 6 or 12)"
        )));
    }
    let raw = r.read_words(count.checked_mul(stride).ok_or_else(|| {
        RuntimeError::InvalidCanvasStream("wire edge count overflow".to_owned())
    })?)?;
    if count > 0 {
        if stride == 12 {
            let edges: &[WireEdge3D] = bytemuck::cast_slice(raw);
            draw_stream.wireframe_3d(edges, w_blend);
        } else {
            let floats: &[f32] = bytemuck::cast_slice(raw);
            scratch.clear();
            scratch.reserve(count);
            for chunk in floats.chunks_exact(6) {
                scratch.push(WireEdge3D::new(
                    Vec3::new(chunk[0], chunk[1], chunk[2]),
                    Vec3::new(chunk[3], chunk[4], chunk[5]),
                    fb_width,
                    fb_feather,
                    fb_color,
                ));
            }
            draw_stream.wireframe_3d(scratch, w_blend);
        }
        stats.wire_edge_count += count;
    }
    Ok(())
}

fn decode_radial_rays(
    r: &mut WordReader<'_>,
    xform: Affine2D,
    draw_stream: &mut DrawStream,
    stats: &mut CanvasDecodeStats,
) -> Result<(), RuntimeError> {
    let count = r.read_u32()? as usize;
    let weights_len = r.read_u32()? as usize;
    let ray_blend = decode_blend(r.read_u32()?);
    let (cx, cy, inner_r, outer_r) = (r.read_f32()?, r.read_f32()?, r.read_f32()?, r.read_f32()?);
    let (start_angle, sweep_angle) = (r.read_f32()?, r.read_f32()?);
    let (width_px, feather_px) = (r.read_f32()?, r.read_f32()?);
    let (start_c, end_c) = (r.read_color()?, r.read_color()?);
    let weights: &[f32] = bytemuck::cast_slice(r.read_words(weights_len)?);

    if count > 0 {
        let denom = if (sweep_angle.abs() - std::f32::consts::TAU).abs() < 1e-3 {
            count as f32
        } else {
            (count.saturating_sub(1)).max(1) as f32
        };
        let scl = xform.uniform_scale();
        for i in 0..count {
            let angle = start_angle + (i as f32 / denom) * sweep_angle;
            let weight = if !weights.is_empty() {
                weights[i % weights.len()].max(0.0)
            } else {
                1.0
            };
            let r_end = inner_r + (outer_r - inner_r) * weight;
            let (sa, ca) = angle.sin_cos();
            let p0 = xform.apply(Vec2::new(cx + ca * inner_r, cy + sa * inner_r));
            let p1 = xform.apply(Vec2::new(cx + ca * r_end, cy + sa * r_end));
            draw_stream.polyline(&[p0, p1], width_px * scl, feather_px * scl, start_c, end_c, ray_blend, false);
            stats.polyline_count += 1;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_rect(
    xform: Affine2D,
    blend: BlendMode,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radii: [f32; 4],
    fill: HdrColor,
    stroke: HdrColor,
    stroke_w: f32,
    feather: f32,
    draw_stream: &mut DrawStream,
    shapes_2d: &mut Vec<Shape2D>,
    stats: &mut CanvasDecodeStats,
) {
    if xform.is_axis_aligned_scale_translate() {
        let tl = xform.apply(Vec2::new(x, y));
        let scl = xform.uniform_scale();
        draw_stream.rounded_rect(RoundedRect2D {
            x: tl.x,
            y: tl.y,
            width: w * xform.a,
            height: h * xform.d,
            radii: [radii[0] * scl, radii[1] * scl, radii[2] * scl, radii[3] * scl],
            fill: fill.to_array(),
            stroke: stroke.to_array(),
            stroke_width: stroke_w * scl,
            feather_px: feather.max(0.5),
            blend: blend as u32,
            _pad: 0,
        });
    } else {
        let center = xform.apply(Vec2::new(x + w * 0.5, y + h * 0.5));
        let sx = (xform.a * xform.a + xform.b * xform.b).sqrt();
        let sy = (xform.c * xform.c + xform.d * xform.d).sqrt();
        let avg_r = (radii[0] + radii[1] + radii[2] + radii[3]) * 0.25 * xform.uniform_scale();
        let mut shape = Shape2D::rounded_rect(center.x, center.y, w * sx, h * sy, avg_r, fill)
            .with_rotation(xform.rotation_rad())
            .with_blend(blend);
        if stroke_w > 0.0 && stroke.a > 0.0 {
            shape = shape.with_stroke(stroke_w * xform.uniform_scale(), stroke);
        }
        shapes_2d.push(shape);
        stats.shape_count += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_polyline_words(
    raw_xy_words: &[u32],
    xform: Affine2D,
    width_px: f32,
    feather_px: f32,
    start_c: HdrColor,
    end_c: HdrColor,
    blend: BlendMode,
    closed: bool,
    draw_stream: &mut DrawStream,
    scratch: &mut Vec<Vec2>,
) {
    let pt_count = raw_xy_words.len() / 2;
    if pt_count < 2 {
        return;
    }
    if xform.is_identity() {
        let pts: &[Vec2] = bytemuck::cast_slice(raw_xy_words);
        draw_stream.polyline(pts, width_px, feather_px, start_c, end_c, blend, closed);
    } else {
        let floats: &[f32] = bytemuck::cast_slice(raw_xy_words);
        scratch.clear();
        scratch.reserve(pt_count);
        for pair in floats.chunks_exact(2) {
            scratch.push(xform.apply(Vec2::new(pair[0], pair[1])));
        }
        let scl = xform.uniform_scale();
        draw_stream.polyline(scratch, width_px * scl, feather_px * scl, start_c, end_c, blend, closed);
    }
}
