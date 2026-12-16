//! Hard-surface parametric 3D geometry builders with guaranteed outward CCW winding.
//!
//! Provides:
//! - `Extrude2D`: SVG `d` / polyline contour extrusion with multi-segment smooth bevels and concave ear-clipping caps.
//! - `Lathe`: 2D `[radius, y]` profile revolution around `+Y` with pole/seam handling.
//! - `LoftSweep`: 2D profile swept along 3D Catmull-Rom spline using rotation-minimizing Bishop frames with twist & scale curves.
//! - Hard-surface primitives via [`build_primitive`] and non-destructive modifiers via [`apply_modifiers`].

use crate::error::{Model3DError, Model3DResult};
pub use crate::modifiers::{
    apply_auto_uv, apply_crease_normals, apply_modifiers, recompute_smooth_normals,
    signed_mesh_volume, subdivide_mesh, transform_mesh,
};
pub use crate::primitives::build_primitive;
use crate::schema::{ParametricGeometrySpec, sanitize_finite};
use glam::{Vec2, Vec3};
use std::f32::consts::{FRAC_PI_2, TAU};
use vmotion_core::{Path2D, RtMesh, RtVertex};

/// Build a parametric 3D mesh from a declarative `ParametricGeometrySpec`.
pub fn build_parametric(id: u64, spec: &ParametricGeometrySpec) -> Model3DResult<RtMesh> {
    match spec {
        ParametricGeometrySpec::Extrude2d {
            svg_d,
            contour,
            depth,
            bevel_size,
            bevel_segments,
            center_z,
        } => build_extrude_2d(
            id,
            svg_d.as_deref(),
            contour.as_deref(),
            *depth,
            *bevel_size,
            *bevel_segments,
            *center_z,
        ),
        ParametricGeometrySpec::Lathe {
            profile,
            segments,
            angle_rad,
        } => build_lathe(id, profile, *segments, *angle_rad),
        ParametricGeometrySpec::LoftSweep {
            spine,
            profile,
            steps,
            twist_rad,
            scale_start,
            scale_end,
            scale_curve,
            twist_curve,
            closed_spine,
            cap_ends,
        } => build_loft_sweep(
            id,
            spine,
            profile,
            *steps,
            *twist_rad,
            *scale_start,
            *scale_end,
            scale_curve.as_deref(),
            twist_curve.as_deref(),
            *closed_spine,
            *cap_ends,
        ),
        ParametricGeometrySpec::Primitive {
            shape,
            size,
            radius,
            radius_minor,
            height,
            bevel,
            segments,
        } => build_primitive(
            id,
            *shape,
            *size,
            *radius,
            *radius_minor,
            *height,
            *bevel,
            *segments,
        ),
    }
}

/// Extrude a 2D SVG `d` path or polyline contour along `Z` with optional multi-segment chamfer bevels.
pub fn build_extrude_2d(
    id: u64,
    svg_d: Option<&str>,
    contour: Option<&[[f32; 2]]>,
    depth: f32,
    bevel_size: f32,
    bevel_segments: u32,
    center_z: bool,
) -> Model3DResult<RtMesh> {
    let raw_pts: Vec<Vec2> = if let Some(d) = svg_d {
        let path = Path2D::from_svg_d(d).transformed(Vec2::ZERO, 0.0, Vec2::splat(1000.0));
        path.flatten(0.5)
            .into_iter()
            .max_by_key(|(pts, _)| pts.len())
            .map(|(pts, _)| pts.into_iter().map(|p| p * 0.001).collect())
            .unwrap_or_default()
    } else if let Some(pts) = contour {
        pts.iter()
            .map(|p| Vec2::new(sanitize_finite(p[0], 0.0), sanitize_finite(p[1], 0.0)))
            .collect()
    } else {
        return Err(Model3DError::Parametric(
            "extrude_2d requires either 'svg_d' or 'contour'".into(),
        ));
    };

    let mut poly = clean_polygon_2d(&raw_pts);
    if poly.len() < 3 {
        return Err(Model3DError::Parametric(
            "extrude_2d contour must have at least 3 distinct vertices".into(),
        ));
    }

    let area = polygon_signed_area_2d(&poly);
    if area.abs() < 1e-8 {
        return Err(Model3DError::Parametric(
            "extrude_2d contour has near-zero area".into(),
        ));
    }
    if area < 0.0 {
        poly.reverse();
    }

    let depth = sanitize_finite(depth, 0.2).abs().max(1e-4);
    let (min2, max2) = bounds_2d(&poly);
    let span2 = (max2 - min2).max(Vec2::splat(1e-4));
    let max_bevel = (span2.x.min(span2.y) * 0.28).min(depth * 0.42);
    let bevel = sanitize_finite(bevel_size, 0.0).clamp(0.0, max_bevel);
    let bsegs = if bevel > 1e-5 {
        bevel_segments.clamp(1, 8) as usize
    } else {
        0
    };

    let z_back = if center_z { -depth * 0.5 } else { 0.0 };
    let z_front = z_back + depth;
    let inward_dirs = compute_inward_miter_2d(&poly);

    let mut ring_specs: Vec<(f32, f32)> = Vec::new();
    if bsegs == 0 {
        ring_specs.push((z_back, 0.0));
        ring_specs.push((z_front, 0.0));
    } else {
        for s in 0..=bsegs {
            let a = (s as f32 / bsegs as f32) * FRAC_PI_2;
            ring_specs.push((z_back + bevel * (1.0 - a.cos()), bevel * (1.0 - a.sin())));
        }
        for s in 0..=bsegs {
            let a = (s as f32 / bsegs as f32) * FRAC_PI_2;
            ring_specs.push(((z_front - bevel) + bevel * a.sin(), bevel * (1.0 - a.cos())));
        }
    }

    let rings: Vec<Vec<Vec3>> = ring_specs
        .iter()
        .map(|&(z, inset)| {
            poly.iter()
                .zip(inward_dirs.iter())
                .map(|(&p, &in_dir)| {
                    let q = p + in_dir * inset;
                    Vec3::new(q.x, q.y, z)
                })
                .collect()
        })
        .collect();

    let n = poly.len();
    let mut vertices: Vec<RtVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    for r_idx in 0..(rings.len() - 1) {
        let r0 = &rings[r_idx];
        let r1 = &rings[r_idx + 1];
        let v0_uv = r_idx as f32 / (rings.len() - 1) as f32;
        let v1_uv = (r_idx + 1) as f32 / (rings.len() - 1) as f32;
        for i in 0..n {
            let j = (i + 1) % n;
            let (p00, p10, p11, p01) = (r0[i], r0[j], r1[j], r1[i]);
            let face_n = (p10 - p00).cross(p11 - p00).normalize_or_zero();
            let face_n = if face_n.length_squared() < 0.25 {
                (p10 - p00).cross(p01 - p00).normalize_or_zero()
            } else {
                face_n
            };
            if face_n.length_squared() < 1e-6 {
                continue;
            }
            let u0 = i as f32 / n as f32;
            let u1 = (i + 1) as f32 / n as f32;
            let base = vertices.len() as u32;
            vertices.push(RtVertex::new(p00, face_n, u0, v0_uv));
            vertices.push(RtVertex::new(p10, face_n, u1, v0_uv));
            vertices.push(RtVertex::new(p11, face_n, u1, v1_uv));
            vertices.push(RtVertex::new(p01, face_n, u0, v1_uv));
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    let back_2d: Vec<Vec2> = rings[0].iter().map(|p| Vec2::new(p.x, p.y)).collect();
    let front_2d: Vec<Vec2> = rings[rings.len() - 1]
        .iter()
        .map(|p| Vec2::new(p.x, p.y))
        .collect();
    let cap_tris = ear_clip_ccw(&front_2d);
    if cap_tris.is_empty() {
        return Err(Model3DError::Parametric(
            "extrude_2d failed to triangulate cap polygon".into(),
        ));
    }

    let front_base = vertices.len() as u32;
    for p in &rings[rings.len() - 1] {
        let uv = (Vec2::new(p.x, p.y) - min2) / span2;
        vertices.push(RtVertex::new(*p, Vec3::Z, uv.x, uv.y));
    }
    for tri in cap_tris.chunks_exact(3) {
        indices.extend_from_slice(&[
            front_base + tri[0],
            front_base + tri[1],
            front_base + tri[2],
        ]);
    }

    let back_tris = ear_clip_ccw(&back_2d);
    let back_base = vertices.len() as u32;
    for p in &rings[0] {
        let uv = (Vec2::new(p.x, p.y) - min2) / span2;
        vertices.push(RtVertex::new(*p, Vec3::NEG_Z, 1.0 - uv.x, uv.y));
    }
    for tri in back_tris.chunks_exact(3) {
        indices.extend_from_slice(&[
            back_base + tri[0],
            back_base + tri[2],
            back_base + tri[1],
        ]);
    }

    let mut mesh = RtMesh::new(id, 1, vertices, indices);
    apply_crease_normals(&mut mesh, 38.0);
    Ok(mesh)
}

/// Revolve a 2D `[radius, y]` profile around the `+Y` axis with outward CCW winding.
pub fn build_lathe(
    id: u64,
    profile: &[[f32; 2]],
    segments: u32,
    angle_rad: f32,
) -> Model3DResult<RtMesh> {
    if profile.len() < 2 {
        return Err(Model3DError::Parametric(
            "lathe profile requires at least 2 [radius, y] points".into(),
        ));
    }
    let segs = segments.clamp(6, 128) as usize;
    let sweep = sanitize_finite(angle_rad, TAU).clamp(0.1, TAU);
    let mut pts: Vec<(f32, f32)> = profile
        .iter()
        .map(|p| (sanitize_finite(p[0], 0.1).abs(), sanitize_finite(p[1], 0.0)))
        .collect();

    if pts.last().map(|p| p.1).unwrap_or(0.0) < pts.first().map(|p| p.1).unwrap_or(0.0) {
        pts.reverse();
    }

    let y_min = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
    let y_max = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
    let y_span = (y_max - y_min).max(1e-4);

    let mut vertices = Vec::with_capacity(pts.len() * (segs + 1));
    let mut indices = Vec::with_capacity((pts.len() - 1) * segs * 6);

    for (pi, &(rad, y)) in pts.iter().enumerate() {
        let prev = pts[pi.saturating_sub(1)];
        let next = pts[(pi + 1).min(pts.len() - 1)];
        let dr = next.0 - prev.0;
        let dy = next.1 - prev.1;
        let (mut nr, mut ny) = (dy, -dr);
        let nlen = (nr * nr + ny * ny).sqrt();
        if nlen > 1e-6 {
            nr /= nlen;
            ny /= nlen;
        } else {
            nr = 1.0;
            ny = 0.0;
        }
        let v_uv = (y - y_min) / y_span;

        for si in 0..=segs {
            let u = si as f32 / segs as f32;
            let a = u * sweep;
            let (sa, ca) = a.sin_cos();
            let pos = Vec3::new(ca * rad, y, sa * rad);
            let mut normal = Vec3::new(ca * nr, ny, sa * nr).normalize_or_zero();
            if pi == 0 && rad < 1e-4 {
                normal = Vec3::NEG_Y;
            } else if pi + 1 == pts.len() && rad < 1e-4 {
                normal = Vec3::Y;
            } else if normal.length_squared() < 0.25 {
                normal = Vec3::new(ca, 0.0, sa);
            }
            vertices.push(RtVertex::new(pos, normal, u, v_uv));
        }
    }

    let ring = (segs + 1) as u32;
    for pi in 0..(pts.len() - 1) {
        let r0 = pts[pi].0;
        let r1 = pts[pi + 1].0;
        for si in 0..segs {
            let i00 = (pi as u32) * ring + (si as u32);
            let i10 = i00 + 1;
            let i01 = ((pi + 1) as u32) * ring + (si as u32);
            let i11 = i01 + 1;

            if r1 > 1e-5 {
                let p0 = Vec3::from(vertices[i00 as usize].position);
                let p1 = Vec3::from(vertices[i01 as usize].position);
                let p2 = Vec3::from(vertices[i11 as usize].position);
                if (p1 - p0).cross(p2 - p0).length_squared() > 1e-12 {
                    indices.extend_from_slice(&[i00, i01, i11]);
                }
            }
            if r0 > 1e-5 {
                let p0 = Vec3::from(vertices[i00 as usize].position);
                let p1 = Vec3::from(vertices[i11 as usize].position);
                let p2 = Vec3::from(vertices[i10 as usize].position);
                if (p1 - p0).cross(p2 - p0).length_squared() > 1e-12 {
                    indices.extend_from_slice(&[i00, i11, i10]);
                }
            }
        }
    }

    if indices.is_empty() {
        return Err(Model3DError::Parametric(
            "lathe produced empty triangle list (check non-zero radii)".into(),
        ));
    }

    Ok(RtMesh::new(id, 1, vertices, indices))
}

/// Sweep a 2D closed profile along a 3D Catmull-Rom spline using rotation-minimizing Bishop frames.
#[allow(clippy::too_many_arguments)]
pub fn build_loft_sweep(
    id: u64,
    spine: &[[f32; 3]],
    profile: &[[f32; 2]],
    steps: u32,
    twist_rad: f32,
    scale_start: f32,
    scale_end: f32,
    scale_curve: Option<&[[f32; 2]]>,
    twist_curve: Option<&[[f32; 2]]>,
    closed_spine: bool,
    cap_ends: bool,
) -> Model3DResult<RtMesh> {
    if spine.len() < 2 {
        return Err(Model3DError::Parametric(
            "loft_sweep spine requires at least 2 control points".into(),
        ));
    }
    let raw_prof: Vec<Vec2> = profile
        .iter()
        .map(|p| Vec2::new(sanitize_finite(p[0], 0.0), sanitize_finite(p[1], 0.0)))
        .collect();
    let mut prof = clean_polygon_2d(&raw_prof);
    if prof.len() < 3 {
        return Err(Model3DError::Parametric(
            "loft_sweep profile requires at least 3 distinct 2D points".into(),
        ));
    }
    if polygon_signed_area_2d(&prof) < 0.0 {
        prof.reverse();
    }

    let ctrl: Vec<Vec3> = spine
        .iter()
        .map(|p| {
            Vec3::new(
                sanitize_finite(p[0], 0.0),
                sanitize_finite(p[1], 0.0),
                sanitize_finite(p[2], 0.0),
            )
        })
        .collect();
    let step_count = steps.clamp(4, 256) as usize;
    let ring_count = if closed_spine { step_count } else { step_count + 1 };

    let centers: Vec<Vec3> = (0..ring_count)
        .map(|i| sample_catmull_rom(&ctrl, i as f32 / step_count as f32, closed_spine))
        .collect();

    let mut tangents = Vec::with_capacity(ring_count);
    for i in 0..ring_count {
        let prev = if i == 0 {
            if closed_spine { centers[ring_count - 1] } else { centers[0] }
        } else {
            centers[i - 1]
        };
        let next = if i + 1 == ring_count {
            if closed_spine { centers[0] } else { centers[ring_count - 1] }
        } else {
            centers[i + 1]
        };
        let t = (next - prev).normalize_or_zero();
        tangents.push(if t.length_squared() < 1e-6 { Vec3::Y } else { t });
    }

    let t0 = tangents[0];
    let ref_up = if t0.dot(Vec3::Y).abs() < 0.92 { Vec3::Y } else { Vec3::X };
    let mut cur_n = ref_up.cross(t0).normalize_or_zero();
    if cur_n.length_squared() < 1e-6 {
        cur_n = Vec3::Z;
    }

    let mut frames: Vec<(Vec3, Vec3, Vec3)> = Vec::with_capacity(ring_count);
    for i in 0..ring_count {
        let ti = tangents[i];
        if i > 0 {
            let t_prev = tangents[i - 1];
            let axis = t_prev.cross(ti);
            let axis_len = axis.length();
            if axis_len > 1e-5 {
                let angle = t_prev.dot(ti).clamp(-1.0, 1.0).acos();
                cur_n = (glam::Quat::from_axis_angle(axis / axis_len, angle) * cur_n).normalize();
            }
            cur_n = (cur_n - ti * cur_n.dot(ti)).normalize_or_zero();
            if cur_n.length_squared() < 1e-6 {
                cur_n = Vec3::X;
            }
        }
        let b = ti.cross(cur_n).normalize();
        frames.push((ti, cur_n, b));
    }

    let s0 = sanitize_finite(scale_start, 1.0).max(0.01);
    let s1 = sanitize_finite(scale_end, 1.0).max(0.01);
    let tw_total = sanitize_finite(twist_rad, 0.0);

    let p_len = prof.len();
    let mut ring_verts: Vec<Vec<Vec3>> = Vec::with_capacity(ring_count);
    for (i, (&c, &(_ti, n_vec, b_vec))) in centers.iter().zip(frames.iter()).enumerate() {
        let u = i as f32 / step_count as f32;
        let sc = scale_curve
            .map(|curve| sample_curve_1d(curve, u, s0))
            .unwrap_or_else(|| s0 + (s1 - s0) * u)
            .max(0.01);
        let tw = twist_curve
            .map(|curve| sample_curve_1d(curve, u, 0.0))
            .unwrap_or_else(|| tw_total * u);
        let (st, ct) = tw.sin_cos();

        let mut ring = Vec::with_capacity(p_len);
        for &p2 in &prof {
            let rx = (p2.x * ct - p2.y * st) * sc;
            let ry = (p2.x * st + p2.y * ct) * sc;
            ring.push(c + n_vec * rx + b_vec * ry);
        }
        ring_verts.push(ring);
    }

    let mut vertices: Vec<RtVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();

    let cols = p_len + 1;
    let total_rings = if closed_spine { ring_count + 1 } else { ring_count };
    for ri in 0..total_rings {
        let src_r = ri % ring_count;
        let v_uv = ri as f32 / (total_rings - 1).max(1) as f32;
        let c = centers[src_r];
        for ci in 0..cols {
            let pi = ci % p_len;
            let pos = ring_verts[src_r][pi];
            let n = (pos - c).normalize_or_zero();
            vertices.push(RtVertex::new(pos, n, ci as f32 / p_len as f32, v_uv));
        }
    }
    for ri in 0..(total_rings - 1) {
        for ci in 0..p_len {
            let i00 = (ri * cols + ci) as u32;
            let i10 = i00 + 1;
            let i01 = ((ri + 1) * cols + ci) as u32;
            let i11 = i01 + 1;
            indices.extend_from_slice(&[i00, i10, i11, i00, i11, i01]);
        }
    }

    let mut mesh = RtMesh::new(id, 1, vertices, indices);
    recompute_smooth_normals(&mut mesh);

    if cap_ends && !closed_spine {
        let cap_tris = ear_clip_ccw(&prof);
        let (min2, max2) = bounds_2d(&prof);
        let span2 = (max2 - min2).max(Vec2::splat(1e-4));

        let start_n = -frames[0].0;
        let start_base = mesh.vertices.len() as u32;
        for (pi, &p) in ring_verts[0].iter().enumerate() {
            let uv = (prof[pi] - min2) / span2;
            mesh.vertices.push(RtVertex::new(p, start_n, uv.x, uv.y));
        }
        for tri in cap_tris.chunks_exact(3) {
            mesh.indices.extend_from_slice(&[
                start_base + tri[0],
                start_base + tri[2],
                start_base + tri[1],
            ]);
        }

        let last = ring_count - 1;
        let end_n = frames[last].0;
        let end_base = mesh.vertices.len() as u32;
        for (pi, &p) in ring_verts[last].iter().enumerate() {
            let uv = (prof[pi] - min2) / span2;
            mesh.vertices.push(RtVertex::new(p, end_n, uv.x, uv.y));
        }
        for tri in cap_tris.chunks_exact(3) {
            mesh.indices.extend_from_slice(&[
                end_base + tri[0],
                end_base + tri[1],
                end_base + tri[2],
            ]);
        }
    }

    Ok(mesh)
}

fn clean_polygon_2d(raw: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::with_capacity(raw.len());
    for &p in raw {
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        if out.last().is_none_or(|prev| prev.distance_squared(p) > 1e-10) {
            out.push(p);
        }
    }
    if out.len() >= 2 && out[0].distance_squared(*out.last().unwrap_or(&out[0])) <= 1e-10 {
        out.pop();
    }
    out
}

fn polygon_signed_area_2d(pts: &[Vec2]) -> f32 {
    let n = pts.len();
    let mut acc = 0.0f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        acc += a.x * b.y - b.x * a.y;
    }
    acc * 0.5
}

fn bounds_2d(pts: &[Vec2]) -> (Vec2, Vec2) {
    let mut bmin = Vec2::splat(f32::INFINITY);
    let mut bmax = Vec2::splat(f32::NEG_INFINITY);
    for &p in pts {
        bmin = bmin.min(p);
        bmax = bmax.max(p);
    }
    (bmin, bmax)
}

fn compute_inward_miter_2d(ccw_poly: &[Vec2]) -> Vec<Vec2> {
    let n = ccw_poly.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = ccw_poly[(i + n - 1) % n];
        let curr = ccw_poly[i];
        let next = ccw_poly[(i + 1) % n];
        let e0 = (curr - prev).normalize_or_zero();
        let e1 = (next - curr).normalize_or_zero();
        let n0 = Vec2::new(-e0.y, e0.x);
        let n1 = Vec2::new(-e1.y, e1.x);
        let miter = n0 + n1;
        let mlen = miter.length();
        if mlen < 1e-4 {
            out.push(n0);
        } else {
            let dir = miter / mlen;
            let cos_half = dir.dot(n0).clamp(0.45, 1.0);
            out.push(dir / cos_half);
        }
    }
    out
}

fn ear_clip_ccw(poly: &[Vec2]) -> Vec<u32> {
    let n = poly.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![0, 1, 2];
    }
    let mut rem: Vec<usize> = (0..n).collect();
    let mut tris = Vec::with_capacity((n - 2) * 3);

    let cross2 = |a: Vec2, b: Vec2, c: Vec2| -> f32 { (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) };
    let point_in_tri = |p: Vec2, a: Vec2, b: Vec2, c: Vec2| -> bool {
        cross2(a, b, p) >= -1e-6 && cross2(b, c, p) >= -1e-6 && cross2(c, a, p) >= -1e-6
    };

    let mut guard = n * n + 8;
    while rem.len() > 3 && guard > 0 {
        guard -= 1;
        let m = rem.len();
        let mut clipped = false;
        for i in 0..m {
            let ia = rem[(i + m - 1) % m];
            let ib = rem[i];
            let ic = rem[(i + 1) % m];
            let (a, b, c) = (poly[ia], poly[ib], poly[ic]);
            if cross2(a, b, c) <= 1e-8 {
                continue;
            }
            let any_inside = rem
                .iter()
                .any(|&idx| idx != ia && idx != ib && idx != ic && point_in_tri(poly[idx], a, b, c));
            if !any_inside {
                tris.extend_from_slice(&[ia as u32, ib as u32, ic as u32]);
                rem.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            let mut best: Option<(usize, f32)> = None;
            for i in 0..m {
                let ia = rem[(i + m - 1) % m];
                let ib = rem[i];
                let ic = rem[(i + 1) % m];
                let area = cross2(poly[ia], poly[ib], poly[ic]);
                if best.is_none_or(|(_, ba)| area > ba) {
                    best = Some((i, area));
                }
            }
            if let Some((bi, _)) = best {
                let ia = rem[(bi + m - 1) % m];
                let ib = rem[bi];
                let ic = rem[(bi + 1) % m];
                tris.extend_from_slice(&[ia as u32, ib as u32, ic as u32]);
                rem.remove(bi);
            } else {
                break;
            }
        }
    }
    if rem.len() == 3 {
        tris.extend_from_slice(&[rem[0] as u32, rem[1] as u32, rem[2] as u32]);
    }
    tris
}

fn sample_catmull_rom(ctrl: &[Vec3], u: f32, closed: bool) -> Vec3 {
    let n = ctrl.len();
    if n == 2 {
        return ctrl[0].lerp(ctrl[1], u.clamp(0.0, 1.0));
    }
    let segs = if closed { n } else { n - 1 };
    let scaled = if closed {
        u.rem_euclid(1.0) * segs as f32
    } else {
        u.clamp(0.0, 1.0) * segs as f32
    };
    let idx = (scaled.floor() as usize).min(segs - 1);
    let t = (scaled - idx as f32).clamp(0.0, 1.0);

    let get = |k: isize| -> Vec3 {
        if closed {
            ctrl[k.rem_euclid(n as isize) as usize]
        } else {
            ctrl[k.clamp(0, (n - 1) as isize) as usize]
        }
    };
    let (p0, p1, p2, p3) = (
        get(idx as isize - 1),
        get(idx as isize),
        get(idx as isize + 1),
        get(idx as isize + 2),
    );
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn sample_curve_1d(curve: &[[f32; 2]], u: f32, fallback: f32) -> f32 {
    if curve.is_empty() {
        return fallback;
    }
    if curve.len() == 1 || u <= curve[0][0] {
        return sanitize_finite(curve[0][1], fallback);
    }
    for w in curve.windows(2) {
        if u <= w[1][0] {
            let span = (w[1][0] - w[0][0]).max(1e-6);
            let t = ((u - w[0][0]) / span).clamp(0.0, 1.0);
            let a = sanitize_finite(w[0][1], fallback);
            let b = sanitize_finite(w[1][1], fallback);
            return a + (b - a) * t;
        }
    }
    sanitize_finite(curve[curve.len() - 1][1], fallback)
}
