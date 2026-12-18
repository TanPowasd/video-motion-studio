//! Non-destructive mesh modifier stack (`Subdivide`, `Mirror`, `LinearArray`, `PolarArray`,
//! `GridArray`, `Taper`, `Bend`, `Twist`, `CreaseNormals`, `AutoUV`) and geometry utilities.

use crate::error::Model3DResult;
use crate::schema::{AutoUvProjection, Axis3D, MeshModifierSpec, sanitize_finite};
pub use crate::subdivide::subdivide_mesh;
use glam::{EulerRot, Mat3, Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use vmotion_core::{RtMesh, RtVertex};

type CreaseVertKey = ([i64; 3], [i32; 3], [i32; 2]);

/// Apply a sequence of `MeshModifierSpec` operations deterministically to an `RtMesh`.
pub fn apply_modifiers(mut mesh: RtMesh, modifiers: &[MeshModifierSpec]) -> Model3DResult<RtMesh> {
    for modifier in modifiers {
        match modifier {
            MeshModifierSpec::Subdivide { algorithm, levels } => {
                mesh = subdivide_mesh(&mesh, *algorithm, *levels);
            }
            MeshModifierSpec::Mirror {
                axis,
                offset,
                merge_threshold,
            } => {
                mesh = mirror_mesh(&mesh, *axis, *offset, *merge_threshold);
            }
            MeshModifierSpec::LinearArray {
                count,
                offset,
                rotation_step,
                scale_step,
            } => {
                mesh = linear_array_mesh(&mesh, *count, *offset, *rotation_step, *scale_step);
            }
            MeshModifierSpec::PolarArray {
                count,
                axis,
                radius,
                sweep_rad,
            } => {
                mesh = polar_array_mesh(&mesh, *count, *axis, *radius, *sweep_rad);
            }
            MeshModifierSpec::GridArray { counts, spacing } => {
                mesh = grid_array_mesh(&mesh, *counts, *spacing);
            }
            MeshModifierSpec::Taper { axis, factor } => {
                taper_mesh(&mut mesh, *axis, *factor);
            }
            MeshModifierSpec::Bend { axis, angle_rad } => {
                bend_mesh(&mut mesh, *axis, *angle_rad);
            }
            MeshModifierSpec::Twist { axis, angle_rad } => {
                twist_mesh(&mut mesh, *axis, *angle_rad);
            }
            MeshModifierSpec::Crease { angle_deg } => {
                apply_crease_normals(&mut mesh, *angle_deg);
            }
            MeshModifierSpec::AutoUv { projection, scale } => {
                apply_auto_uv(&mut mesh, *projection, *scale);
            }
        }
    }
    Ok(mesh)
}

/// Compute signed volume of a closed triangle mesh (`> 0` confirms outward right-handed CCW winding).
pub fn signed_mesh_volume(mesh: &RtMesh) -> f32 {
    let mut sum = 0.0f64;
    for tri in mesh.indices.chunks_exact(3) {
        let a = Vec3::from(mesh.vertices[tri[0] as usize].position);
        let b = Vec3::from(mesh.vertices[tri[1] as usize].position);
        let c = Vec3::from(mesh.vertices[tri[2] as usize].position);
        sum += f64::from(a.dot(b.cross(c)));
    }
    (sum / 6.0) as f32
}

/// Transform all vertices of an `RtMesh` in-place by an affine `Mat4` (preserving unit normals and CCW winding).
pub fn transform_mesh(mesh: &mut RtMesh, mat: Mat4) {
    let det = mat.determinant();
    let m3 = Mat3::from_mat4(mat);
    let normal_mat = if m3.determinant().abs() > 1e-8 {
        m3.inverse().transpose()
    } else {
        Mat3::IDENTITY
    };
    for v in &mut mesh.vertices {
        let p = mat.transform_point3(Vec3::from(v.position));
        let mut n = (normal_mat * Vec3::from(v.normal)).normalize_or_zero();
        if det < 0.0 {
            n = -n;
        }
        if n.length_squared() < 0.25 {
            n = Vec3::Y;
        }
        v.position = p.to_array();
        v.normal = n.to_array();
    }
    if det < 0.0 {
        for tri in mesh.indices.chunks_exact_mut(3) {
            tri.swap(1, 2);
        }
    }
}

/// Recompute area-weighted smooth vertex normals across shared indices.
pub fn recompute_smooth_normals(mesh: &mut RtMesh) {
    let mut acc = vec![Vec3::ZERO; mesh.vertices.len()];
    for tri in mesh.indices.chunks_exact(3) {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let p0 = Vec3::from(mesh.vertices[i0].position);
        let p1 = Vec3::from(mesh.vertices[i1].position);
        let p2 = Vec3::from(mesh.vertices[i2].position);
        let fn_vec = (p1 - p0).cross(p2 - p0);
        acc[i0] += fn_vec;
        acc[i1] += fn_vec;
        acc[i2] += fn_vec;
    }
    for (v, n) in mesh.vertices.iter_mut().zip(acc) {
        let unit = n.normalize_or_zero();
        if unit.length_squared() > 0.25 {
            v.normal = unit.to_array();
        }
    }
}

/// Recompute normals splitting sharp creases above `angle_deg` while smoothing softer edges.
pub fn apply_crease_normals(mesh: &mut RtMesh, angle_deg: f32) {
    if mesh.indices.len() < 3 {
        return;
    }
    let cos_thresh = sanitize_finite(angle_deg, 35.0)
        .clamp(0.0, 180.0)
        .to_radians()
        .cos();
    let tri_count = mesh.indices.len() / 3;
    let mut face_normals = Vec::with_capacity(tri_count);
    let mut pos_to_tris: HashMap<[i64; 3], Vec<usize>> = HashMap::new();

    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let p0 = Vec3::from(mesh.vertices[tri[0] as usize].position);
        let p1 = Vec3::from(mesh.vertices[tri[1] as usize].position);
        let p2 = Vec3::from(mesh.vertices[tri[2] as usize].position);
        let fn_unit = (p1 - p0).cross(p2 - p0).normalize_or_zero();
        face_normals.push(if fn_unit.length_squared() > 0.25 {
            fn_unit
        } else {
            Vec3::Y
        });
        for &vi in tri {
            let k = quantize_pos(Vec3::from(mesh.vertices[vi as usize].position), 1e-4);
            pos_to_tris.entry(k).or_default().push(ti);
        }
    }

    let mut new_verts = Vec::with_capacity(mesh.indices.len());
    let mut new_indices = Vec::with_capacity(mesh.indices.len());
    let mut dedup: HashMap<CreaseVertKey, u32> = HashMap::new();

    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let fn_cur = face_normals[ti];
        for &vi in tri {
            let orig = mesh.vertices[vi as usize];
            let p = Vec3::from(orig.position);
            let pk = quantize_pos(p, 1e-4);
            let mut sum = Vec3::ZERO;
            if let Some(adj) = pos_to_tris.get(&pk) {
                for &oti in adj {
                    let on = face_normals[oti];
                    if fn_cur.dot(on) >= cos_thresh {
                        sum += on;
                    }
                }
            }
            let smooth_n = sum.normalize_or_zero();
            let final_n = if smooth_n.length_squared() > 0.25 {
                smooth_n
            } else {
                fn_cur
            };
            let nk = [
                (final_n.x * 1000.0).round() as i32,
                (final_n.y * 1000.0).round() as i32,
                (final_n.z * 1000.0).round() as i32,
            ];
            let uvk = [
                (orig.u * 1000.0).round() as i32,
                (orig.v * 1000.0).round() as i32,
            ];
            let idx = *dedup.entry((pk, nk, uvk)).or_insert_with(|| {
                let id = new_verts.len() as u32;
                new_verts.push(RtVertex::new(p, final_n, orig.u, orig.v));
                id
            });
            new_indices.push(idx);
        }
    }

    mesh.vertices = new_verts;
    mesh.indices = new_indices;
    mesh.version = mesh.version.wrapping_add(1);
}

/// Automatically project UVs (`Box`, `Cylindrical`, `Spherical`) onto every vertex.
pub fn apply_auto_uv(mesh: &mut RtMesh, projection: AutoUvProjection, scale: f32) {
    let sc = sanitize_finite(scale, 1.0).abs().max(1e-3);
    let (bmin, bmax) = mesh_bounds(mesh);
    let center = (bmin + bmax) * 0.5;
    let span = (bmax - bmin).max(Vec3::splat(1e-4));

    for v in &mut mesh.vertices {
        let p = Vec3::from(v.position);
        let n = Vec3::from(v.normal);
        let (u, vv) = match projection {
            AutoUvProjection::Box => {
                let ax = n.x.abs();
                let ay = n.y.abs();
                let az = n.z.abs();
                if ax >= ay && ax >= az {
                    (p.z * sc, p.y * sc)
                } else if ay >= ax && ay >= az {
                    (p.x * sc, p.z * sc)
                } else {
                    (p.x * sc, p.y * sc)
                }
            }
            AutoUvProjection::Cylindrical => {
                let d = p - center;
                (
                    (d.z.atan2(d.x) / TAU + 0.5) * sc,
                    ((p.y - bmin.y) / span.y) * sc,
                )
            }
            AutoUvProjection::Spherical => {
                let d = (p - center).normalize_or_zero();
                (
                    (d.z.atan2(d.x) / TAU + 0.5) * sc,
                    (d.y.clamp(-1.0, 1.0).acos() / PI) * sc,
                )
            }
        };
        v.u = sanitize_finite(u, 0.0);
        v.v = sanitize_finite(vv, 0.0);
    }
    mesh.version = mesh.version.wrapping_add(1);
}

fn mirror_mesh(mesh: &RtMesh, axis: Axis3D, offset: f32, merge_threshold: f32) -> RtMesh {
    let off = sanitize_finite(offset, 0.0);
    let thr = sanitize_finite(merge_threshold, 1e-4).abs();
    let orig_vcount = mesh.vertices.len() as u32;

    let mut vertices = Vec::with_capacity(mesh.vertices.len() * 2);
    for mut v in mesh.vertices.iter().copied() {
        snap_axis(&mut v.position, axis, off, thr);
        vertices.push(v);
    }
    for mut v in mesh.vertices.iter().copied() {
        snap_axis(&mut v.position, axis, off, thr);
        match axis {
            Axis3D::X => {
                v.position[0] = 2.0 * off - v.position[0];
                v.normal[0] = -v.normal[0];
            }
            Axis3D::Y => {
                v.position[1] = 2.0 * off - v.position[1];
                v.normal[1] = -v.normal[1];
            }
            Axis3D::Z => {
                v.position[2] = 2.0 * off - v.position[2];
                v.normal[2] = -v.normal[2];
            }
        }
        vertices.push(v);
    }

    let mut indices = Vec::with_capacity(mesh.indices.len() * 2);
    indices.extend_from_slice(&mesh.indices);
    for tri in mesh.indices.chunks_exact(3) {
        indices.extend_from_slice(&[
            orig_vcount + tri[0],
            orig_vcount + tri[2],
            orig_vcount + tri[1],
        ]);
    }

    RtMesh::new(mesh.id, mesh.version.wrapping_add(1), vertices, indices)
}

fn snap_axis(pos: &mut [f32; 3], axis: Axis3D, plane: f32, thr: f32) {
    let idx = match axis {
        Axis3D::X => 0,
        Axis3D::Y => 1,
        Axis3D::Z => 2,
    };
    if (pos[idx] - plane).abs() <= thr {
        pos[idx] = plane;
    }
}

fn linear_array_mesh(
    mesh: &RtMesh,
    count: u32,
    offset: [f32; 3],
    rotation_step: Option<[f32; 3]>,
    scale_step: Option<[f32; 3]>,
) -> RtMesh {
    let n = count.clamp(1, 64);
    let off = Vec3::new(
        sanitize_finite(offset[0], 0.0),
        sanitize_finite(offset[1], 0.0),
        sanitize_finite(offset[2], 0.0),
    );
    let rot_step = rotation_step.unwrap_or([0.0; 3]);
    let sc_step = scale_step.unwrap_or([0.0; 3]);

    let mut out_v = Vec::with_capacity(mesh.vertices.len() * n as usize);
    let mut out_i = Vec::with_capacity(mesh.indices.len() * n as usize);

    for k in 0..n {
        let kf = k as f32;
        let t = off * kf;
        let q = Quat::from_euler(
            EulerRot::XYZ,
            sanitize_finite(rot_step[0], 0.0) * kf,
            sanitize_finite(rot_step[1], 0.0) * kf,
            sanitize_finite(rot_step[2], 0.0) * kf,
        );
        let s = Vec3::new(
            (1.0 + sanitize_finite(sc_step[0], 0.0) * kf).max(0.05),
            (1.0 + sanitize_finite(sc_step[1], 0.0) * kf).max(0.05),
            (1.0 + sanitize_finite(sc_step[2], 0.0) * kf).max(0.05),
        );
        append_transformed_copy(
            mesh,
            Mat4::from_scale_rotation_translation(s, q, t),
            &mut out_v,
            &mut out_i,
        );
    }

    RtMesh::new(mesh.id, mesh.version.wrapping_add(1), out_v, out_i)
}

fn polar_array_mesh(mesh: &RtMesh, count: u32, axis: Axis3D, radius: f32, sweep_rad: f32) -> RtMesh {
    let n = count.clamp(1, 64);
    let r = sanitize_finite(radius, 0.0);
    let sweep = sanitize_finite(sweep_rad, TAU);

    let mut out_v = Vec::with_capacity(mesh.vertices.len() * n as usize);
    let mut out_i = Vec::with_capacity(mesh.indices.len() * n as usize);

    for k in 0..n {
        let angle = if (sweep - TAU).abs() < 1e-3 || n == 1 {
            sweep * (k as f32 / n as f32)
        } else {
            sweep * (k as f32 / (n - 1) as f32)
        };
        let (rot, shift) = match axis {
            Axis3D::X => (Quat::from_rotation_x(angle), Vec3::new(0.0, r, 0.0)),
            Axis3D::Y => (Quat::from_rotation_y(angle), Vec3::new(r, 0.0, 0.0)),
            Axis3D::Z => (Quat::from_rotation_z(angle), Vec3::new(r, 0.0, 0.0)),
        };
        append_transformed_copy(
            mesh,
            Mat4::from_quat(rot) * Mat4::from_translation(shift),
            &mut out_v,
            &mut out_i,
        );
    }

    RtMesh::new(mesh.id, mesh.version.wrapping_add(1), out_v, out_i)
}

fn grid_array_mesh(mesh: &RtMesh, counts: [u32; 3], spacing: [f32; 3]) -> RtMesh {
    let nx = counts[0].clamp(1, 16);
    let ny = counts[1].clamp(1, 16);
    let nz = counts[2].clamp(1, 16);
    let dx = sanitize_finite(spacing[0], 1.0);
    let dy = sanitize_finite(spacing[1], 1.0);
    let dz = sanitize_finite(spacing[2], 1.0);

    let mut out_v = Vec::new();
    let mut out_i = Vec::new();
    let mut emitted = 0usize;

    for ix in 0..nx {
        for iy in 0..ny {
            for iz in 0..nz {
                if emitted >= 256 {
                    break;
                }
                let t = Vec3::new(
                    (ix as f32 - (nx - 1) as f32 * 0.5) * dx,
                    (iy as f32 - (ny - 1) as f32 * 0.5) * dy,
                    (iz as f32 - (nz - 1) as f32 * 0.5) * dz,
                );
                append_transformed_copy(mesh, Mat4::from_translation(t), &mut out_v, &mut out_i);
                emitted += 1;
            }
        }
    }

    RtMesh::new(mesh.id, mesh.version.wrapping_add(1), out_v, out_i)
}

fn append_transformed_copy(
    src: &RtMesh,
    mat: Mat4,
    out_v: &mut Vec<RtVertex>,
    out_i: &mut Vec<u32>,
) {
    let base = out_v.len() as u32;
    let m3 = Mat3::from_mat4(mat);
    let nmat = if m3.determinant().abs() > 1e-8 {
        m3.inverse().transpose()
    } else {
        Mat3::IDENTITY
    };
    for v in &src.vertices {
        let p = mat.transform_point3(Vec3::from(v.position));
        let n = (nmat * Vec3::from(v.normal)).normalize_or_zero();
        out_v.push(RtVertex::new(
            p,
            if n.length_squared() > 0.25 { n } else { Vec3::Y },
            v.u,
            v.v,
        ));
    }
    for &idx in &src.indices {
        out_i.push(base + idx);
    }
}

fn taper_mesh(mesh: &mut RtMesh, axis: Axis3D, factor: f32) {
    let f = sanitize_finite(factor, 0.0).clamp(-0.95, 4.0);
    let (bmin, bmax) = mesh_bounds(mesh);
    let (lo, hi) = axis_span(bmin, bmax, axis);
    let span = (hi - lo).max(1e-4);

    for v in &mut mesh.vertices {
        let t = ((axis_coord(v.position, axis) - lo) / span).clamp(0.0, 1.0);
        let s = (1.0 + f * t).max(0.05);
        match axis {
            Axis3D::X => {
                v.position[1] *= s;
                v.position[2] *= s;
            }
            Axis3D::Y => {
                v.position[0] *= s;
                v.position[2] *= s;
            }
            Axis3D::Z => {
                v.position[0] *= s;
                v.position[1] *= s;
            }
        }
    }
    recompute_smooth_normals(mesh);
    mesh.version = mesh.version.wrapping_add(1);
}

fn bend_mesh(mesh: &mut RtMesh, axis: Axis3D, angle_rad: f32) {
    let angle = sanitize_finite(angle_rad, 0.0);
    if angle.abs() < 1e-4 {
        return;
    }
    let (bmin, bmax) = mesh_bounds(mesh);
    let (lo, hi) = axis_span(bmin, bmax, axis);
    let span = (hi - lo).max(1e-4);
    let mid = 0.5 * (lo + hi);
    let r = span / angle;

    for v in &mut mesh.vertices {
        let p = v.position;
        let (along, perp, ortho) = match axis {
            Axis3D::X => (p[0] - mid, p[1], p[2]),
            Axis3D::Y => (p[1] - mid, p[0], p[2]),
            Axis3D::Z => (p[2] - mid, p[0], p[1]),
        };
        let (st, ct) = (along / r).sin_cos();
        let rad = r - perp;
        let new_along = rad * st;
        let new_perp = r - rad * ct;
        v.position = match axis {
            Axis3D::X => [new_along + mid, new_perp, ortho],
            Axis3D::Y => [new_perp, new_along + mid, ortho],
            Axis3D::Z => [new_perp, ortho, new_along + mid],
        };
    }
    recompute_smooth_normals(mesh);
    mesh.version = mesh.version.wrapping_add(1);
}

fn twist_mesh(mesh: &mut RtMesh, axis: Axis3D, angle_rad: f32) {
    let angle = sanitize_finite(angle_rad, 0.0);
    if angle.abs() < 1e-4 {
        return;
    }
    let (bmin, bmax) = mesh_bounds(mesh);
    let (lo, hi) = axis_span(bmin, bmax, axis);
    let span = (hi - lo).max(1e-4);

    for v in &mut mesh.vertices {
        let t = ((axis_coord(v.position, axis) - lo) / span) - 0.5;
        let (s, c) = (t * angle).sin_cos();
        let p = v.position;
        v.position = match axis {
            Axis3D::X => [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c],
            Axis3D::Y => [p[0] * c - p[2] * s, p[1], p[0] * s + p[2] * c],
            Axis3D::Z => [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]],
        };
    }
    recompute_smooth_normals(mesh);
    mesh.version = mesh.version.wrapping_add(1);
}

pub(crate) fn mesh_bounds(mesh: &RtMesh) -> (Vec3, Vec3) {
    let mut bmin = Vec3::splat(f32::INFINITY);
    let mut bmax = Vec3::splat(f32::NEG_INFINITY);
    for v in &mesh.vertices {
        let p = Vec3::from(v.position);
        bmin = bmin.min(p);
        bmax = bmax.max(p);
    }
    if !bmin.is_finite() {
        (Vec3::ZERO, Vec3::ONE)
    } else {
        (bmin, bmax)
    }
}

fn axis_coord(p: [f32; 3], axis: Axis3D) -> f32 {
    match axis {
        Axis3D::X => p[0],
        Axis3D::Y => p[1],
        Axis3D::Z => p[2],
    }
}

fn axis_span(bmin: Vec3, bmax: Vec3, axis: Axis3D) -> (f32, f32) {
    match axis {
        Axis3D::X => (bmin.x, bmax.x),
        Axis3D::Y => (bmin.y, bmax.y),
        Axis3D::Z => (bmin.z, bmax.z),
    }
}

#[inline]
pub(crate) fn quantize_pos(p: Vec3, eps: f32) -> [i64; 3] {
    let inv = 1.0 / eps.max(1e-6);
    [
        (p.x * inv).round() as i64,
        (p.y * inv).round() as i64,
        (p.z * inv).round() as i64,
    ]
}
