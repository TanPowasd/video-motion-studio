//! Built-in hard-surface parametric 3D primitives (`Box`, `BeveledBox`, `Sphere`, `Cylinder`,
//! `Cone`, `Torus`, `Capsule`, `Geodesic`) with guaranteed outward CCW winding.

use crate::error::Model3DResult;
use crate::modifiers::apply_auto_uv;
use crate::parametric::build_lathe;
use crate::schema::{AutoUvProjection, PrimitiveShape3D, sanitize_finite};
use glam::Vec3;
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use vmotion_core::{RtMesh, RtVertex};

/// Build a hard-surface primitive (`Box`, `BeveledBox`, `Sphere`, `Cylinder`, `Cone`, `Torus`, `Capsule`, `Geodesic`).
#[allow(clippy::too_many_arguments)]
pub fn build_primitive(
    id: u64,
    shape: PrimitiveShape3D,
    size: Option<[f32; 3]>,
    radius: Option<f32>,
    radius_minor: Option<f32>,
    height: Option<f32>,
    bevel: Option<f32>,
    segments: Option<u32>,
) -> Model3DResult<RtMesh> {
    let sz = size.unwrap_or([1.0, 1.0, 1.0]);
    let half = Vec3::new(
        sanitize_finite(sz[0], 1.0).abs().max(1e-3) * 0.5,
        sanitize_finite(sz[1], 1.0).abs().max(1e-3) * 0.5,
        sanitize_finite(sz[2], 1.0).abs().max(1e-3) * 0.5,
    );
    let r = sanitize_finite(radius.unwrap_or(0.5), 0.5).abs().max(1e-3);
    let r_minor = sanitize_finite(radius_minor.unwrap_or(r * 0.3), 0.15)
        .abs()
        .max(1e-3);
    let h = sanitize_finite(height.unwrap_or(1.0), 1.0).abs().max(1e-3);
    let segs = segments.unwrap_or(24).clamp(6, 96);

    let mesh = match shape {
        PrimitiveShape3D::Box => RtMesh::box_mesh(id, half),
        PrimitiveShape3D::BeveledBox => {
            let b = sanitize_finite(bevel.unwrap_or(half.min_element() * 0.15), 0.05).max(0.0);
            RtMesh::beveled_monolith(id, half, b)
        }
        PrimitiveShape3D::Sphere => RtMesh::uv_sphere(id, r, (segs / 2).max(8), segs),
        PrimitiveShape3D::Torus => RtMesh::torus(id, r, r_minor, segs, (segs / 2).max(10)),
        PrimitiveShape3D::Cylinder => build_cylinder(id, r, h, segs),
        PrimitiveShape3D::Cone => build_cone(id, r, h, segs),
        PrimitiveShape3D::Capsule => build_capsule(id, r, h, segs),
        PrimitiveShape3D::Geodesic => build_geodesic(id, r, segments.unwrap_or(2).clamp(0, 4)),
    };
    Ok(mesh)
}

fn build_cylinder(id: u64, radius: f32, height: f32, segs: u32) -> RtMesh {
    let s = segs.clamp(6, 96) as usize;
    let hy = height * 0.5;
    let mut vertices = Vec::with_capacity((s + 1) * 4 + 2);
    let mut indices = Vec::with_capacity(s * 12);

    for row in 0..2 {
        let y = if row == 0 { -hy } else { hy };
        let v_uv = row as f32;
        for i in 0..=s {
            let u = i as f32 / s as f32;
            let a = u * TAU;
            let (sa, ca) = a.sin_cos();
            vertices.push(RtVertex::new(
                Vec3::new(ca * radius, y, sa * radius),
                Vec3::new(ca, 0.0, sa),
                u,
                v_uv,
            ));
        }
    }
    let ring = (s + 1) as u32;
    for i in 0..s as u32 {
        let i00 = i;
        let i10 = i + 1;
        let i01 = ring + i;
        let i11 = ring + i + 1;
        indices.extend_from_slice(&[i00, i01, i11, i00, i11, i10]);
    }

    let top_center = vertices.len() as u32;
    vertices.push(RtVertex::new(Vec3::new(0.0, hy, 0.0), Vec3::Y, 0.5, 0.5));
    let top_ring = vertices.len() as u32;
    for i in 0..=s {
        let a = (i as f32 / s as f32) * TAU;
        let (sa, ca) = a.sin_cos();
        vertices.push(RtVertex::new(
            Vec3::new(ca * radius, hy, sa * radius),
            Vec3::Y,
            ca * 0.5 + 0.5,
            sa * 0.5 + 0.5,
        ));
    }
    for i in 0..s as u32 {
        indices.extend_from_slice(&[top_center, top_ring + i + 1, top_ring + i]);
    }

    let bot_center = vertices.len() as u32;
    vertices.push(RtVertex::new(Vec3::new(0.0, -hy, 0.0), Vec3::NEG_Y, 0.5, 0.5));
    let bot_ring = vertices.len() as u32;
    for i in 0..=s {
        let a = (i as f32 / s as f32) * TAU;
        let (sa, ca) = a.sin_cos();
        vertices.push(RtVertex::new(
            Vec3::new(ca * radius, -hy, sa * radius),
            Vec3::NEG_Y,
            ca * 0.5 + 0.5,
            sa * 0.5 + 0.5,
        ));
    }
    for i in 0..s as u32 {
        indices.extend_from_slice(&[bot_center, bot_ring + i, bot_ring + i + 1]);
    }

    RtMesh::new(id, 1, vertices, indices)
}

fn build_cone(id: u64, radius: f32, height: f32, segs: u32) -> RtMesh {
    let s = segs.clamp(6, 96) as usize;
    let hy = height * 0.5;
    let slope_len = (radius * radius + height * height).sqrt().max(1e-5);
    let ny = radius / slope_len;
    let nr = height / slope_len;

    let mut vertices = Vec::with_capacity(s * 3 + 2);
    let mut indices = Vec::with_capacity(s * 6);

    for i in 0..s {
        let u0 = i as f32 / s as f32;
        let u1 = (i + 1) as f32 / s as f32;
        let a0 = u0 * TAU;
        let a1 = u1 * TAU;
        let am = 0.5 * (a0 + a1);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let (sm, cm) = am.sin_cos();

        let base = vertices.len() as u32;
        vertices.push(RtVertex::new(
            Vec3::new(c0 * radius, -hy, s0 * radius),
            Vec3::new(c0 * nr, ny, s0 * nr),
            u0,
            0.0,
        ));
        vertices.push(RtVertex::new(
            Vec3::new(0.0, hy, 0.0),
            Vec3::new(cm * nr, ny, sm * nr),
            0.5 * (u0 + u1),
            1.0,
        ));
        vertices.push(RtVertex::new(
            Vec3::new(c1 * radius, -hy, s1 * radius),
            Vec3::new(c1 * nr, ny, s1 * nr),
            u1,
            0.0,
        ));
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    let bot_center = vertices.len() as u32;
    vertices.push(RtVertex::new(Vec3::new(0.0, -hy, 0.0), Vec3::NEG_Y, 0.5, 0.5));
    let bot_ring = vertices.len() as u32;
    for i in 0..=s {
        let a = (i as f32 / s as f32) * TAU;
        let (sa, ca) = a.sin_cos();
        vertices.push(RtVertex::new(
            Vec3::new(ca * radius, -hy, sa * radius),
            Vec3::NEG_Y,
            ca * 0.5 + 0.5,
            sa * 0.5 + 0.5,
        ));
    }
    for i in 0..s as u32 {
        indices.extend_from_slice(&[bot_center, bot_ring + i, bot_ring + i + 1]);
    }

    RtMesh::new(id, 1, vertices, indices)
}

fn build_capsule(id: u64, radius: f32, height: f32, segs: u32) -> RtMesh {
    let hemi_rings = (segs / 4).clamp(4, 24) as usize;
    let cyl_half = ((height - 2.0 * radius) * 0.5).max(0.0);
    let mut profile: Vec<[f32; 2]> = Vec::with_capacity(hemi_rings * 2 + 2);

    for i in 0..=hemi_rings {
        let a = -FRAC_PI_2 + (i as f32 / hemi_rings as f32) * FRAC_PI_2;
        profile.push([radius * a.cos().max(0.0), -cyl_half + radius * a.sin()]);
    }
    for i in 0..=hemi_rings {
        let a = (i as f32 / hemi_rings as f32) * FRAC_PI_2;
        profile.push([radius * a.cos().max(0.0), cyl_half + radius * a.sin()]);
    }
    build_lathe(id, &profile, segs, TAU).unwrap_or_else(|_| RtMesh::uv_sphere(id, radius, 12, 24))
}

fn build_geodesic(id: u64, radius: f32, subdiv: u32) -> RtMesh {
    let phi = (1.0 + 5.0_f32.sqrt()) * 0.5;
    let raw_v = [
        Vec3::new(-1.0, phi, 0.0),
        Vec3::new(1.0, phi, 0.0),
        Vec3::new(-1.0, -phi, 0.0),
        Vec3::new(1.0, -phi, 0.0),
        Vec3::new(0.0, -1.0, phi),
        Vec3::new(0.0, 1.0, phi),
        Vec3::new(0.0, -1.0, -phi),
        Vec3::new(0.0, 1.0, -phi),
        Vec3::new(phi, 0.0, -1.0),
        Vec3::new(phi, 0.0, 1.0),
        Vec3::new(-phi, 0.0, -1.0),
        Vec3::new(-phi, 0.0, 1.0),
    ];
    let mut dirs: Vec<Vec3> = raw_v.into_iter().map(Vec3::normalize).collect();
    let mut tris: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];

    for _ in 0..subdiv.min(4) {
        let mut mid_cache: HashMap<(u32, u32), u32> = HashMap::new();
        let mut next_tris = Vec::with_capacity(tris.len() * 4);
        let mut get_mid = |a: u32, b: u32, dirs: &mut Vec<Vec3>| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&idx) = mid_cache.get(&key) {
                return idx;
            }
            let m = (dirs[a as usize] + dirs[b as usize]).normalize();
            let idx = dirs.len() as u32;
            dirs.push(m);
            mid_cache.insert(key, idx);
            idx
        };
        for [a, b, c] in tris {
            let ab = get_mid(a, b, &mut dirs);
            let bc = get_mid(b, c, &mut dirs);
            let ca = get_mid(c, a, &mut dirs);
            next_tris.push([a, ab, ca]);
            next_tris.push([b, bc, ab]);
            next_tris.push([c, ca, bc]);
            next_tris.push([ab, bc, ca]);
        }
        tris = next_tris;
    }

    let vertices: Vec<RtVertex> = dirs
        .iter()
        .map(|&n| {
            let u = n.z.atan2(n.x) / TAU + 0.5;
            let v = n.y.clamp(-1.0, 1.0).acos() / PI;
            RtVertex::new(n * radius, n, u, v)
        })
        .collect();
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        let pa = Vec3::from(vertices[a as usize].position);
        let pb = Vec3::from(vertices[b as usize].position);
        let pc = Vec3::from(vertices[c as usize].position);
        let centroid = (pa + pb + pc) / 3.0;
        if (pb - pa).cross(pc - pa).dot(centroid) >= 0.0 {
            indices.extend_from_slice(&[a, b, c]);
        } else {
            indices.extend_from_slice(&[a, c, b]);
        }
    }
    let mut mesh = RtMesh::new(id, 1, vertices, indices);
    apply_auto_uv(&mut mesh, AutoUvProjection::Spherical, 1.0);
    mesh
}
