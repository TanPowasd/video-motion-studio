//! Hardware Ray Tracing & Path Tracing scene IR:
//! - Physically-based materials including Diffuse GI, GGX Metal, Clearcoat, Audio-Reactive Emissives,
//!   and full Optical Dielectric Glass (VNDF GGX transmission, Cauchy spectral chromatic dispersion,
//!   Beer-Lambert volume absorption, and colored refractive caustic shadows).
//! - Deterministic procedural 3D meshes including optical glassware (thick-walled crystal chalice,
//!   triangular dispersion prism, cut diamond gem, optical biconvex lens, Gothic arches, spheres, tori).
//! - All procedural meshes guarantee right-handed counter-clockwise (CCW) outward winding.

use crate::color::HdrColor;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

/// Packed 32-byte ray-traced vertex (`Float32x3` position at offset 0 for direct hardware BLAS input).
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
#[repr(C)]
pub struct RtVertex {
    /// Object-space vertex position (used directly by hardware BLAS `VertexFormat::Float32x3`).
    pub position: [f32; 3],
    /// Texture coordinate U.
    pub u: f32,
    /// Object-space unit normal (smoothly interpolated via barycentrics on hit).
    pub normal: [f32; 3],
    /// Texture coordinate V.
    pub v: f32,
}

impl RtVertex {
    /// Construct a packed ray-traced vertex with normalized normal.
    #[inline]
    pub fn new(position: Vec3, normal: Vec3, u: f32, v: f32) -> Self {
        let n = normal.normalize_or_zero();
        Self {
            position: position.to_array(),
            u,
            normal: n.to_array(),
            v,
        }
    }
}

/// Reusable 3D triangle mesh asset cached as a hardware BLAS by `(id, version)`.
#[derive(Debug, Clone)]
pub struct RtMesh {
    /// Stable asset identifier for BLAS caching across frames.
    pub id: u64,
    /// Bump `version` whenever vertex/index topology changes to trigger a clean BLAS rebuild.
    pub version: u64,
    /// Packed vertices (CCW outward winding).
    pub vertices: Vec<RtVertex>,
    /// Triangle index list (`indices.len() % 3 == 0`).
    pub indices: Vec<u32>,
}

impl RtMesh {
    /// Build a custom indexed triangle mesh with explicit `(id, version)`.
    pub fn new(id: u64, version: u64, vertices: Vec<RtVertex>, indices: Vec<u32>) -> Self {
        Self {
            id,
            version,
            vertices,
            indices,
        }
    }

    /// Flat horizontal XZ ground / mirror floor plane centered at origin with `+Y` normal.
    pub fn plane_xz(id: u64, half_x: f32, half_z: f32) -> Self {
        let n = Vec3::Y;
        let vertices = vec![
            RtVertex::new(Vec3::new(-half_x, 0.0, half_z), n, 0.0, 0.0),
            RtVertex::new(Vec3::new(half_x, 0.0, half_z), n, 1.0, 0.0),
            RtVertex::new(Vec3::new(half_x, 0.0, -half_z), n, 1.0, 1.0),
            RtVertex::new(Vec3::new(-half_x, 0.0, -half_z), n, 0.0, 1.0),
        ];
        let indices = vec![0, 1, 2, 0, 2, 3];
        Self::new(id, 1, vertices, indices)
    }

    /// Axis-aligned box centered at origin with sharp per-face normals.
    pub fn box_mesh(id: u64, half_extents: Vec3) -> Self {
        let hx = half_extents.x.abs().max(1e-4);
        let hy = half_extents.y.abs().max(1e-4);
        let hz = half_extents.z.abs().max(1e-4);

        let faces: [([Vec3; 4], Vec3); 6] = [
            (
                [
                    Vec3::new(-hx, -hy, hz),
                    Vec3::new(hx, -hy, hz),
                    Vec3::new(hx, hy, hz),
                    Vec3::new(-hx, hy, hz),
                ],
                Vec3::Z,
            ),
            (
                [
                    Vec3::new(hx, -hy, -hz),
                    Vec3::new(-hx, -hy, -hz),
                    Vec3::new(-hx, hy, -hz),
                    Vec3::new(hx, hy, -hz),
                ],
                Vec3::NEG_Z,
            ),
            (
                [
                    Vec3::new(hx, -hy, hz),
                    Vec3::new(hx, -hy, -hz),
                    Vec3::new(hx, hy, -hz),
                    Vec3::new(hx, hy, hz),
                ],
                Vec3::X,
            ),
            (
                [
                    Vec3::new(-hx, -hy, -hz),
                    Vec3::new(-hx, -hy, hz),
                    Vec3::new(-hx, hy, hz),
                    Vec3::new(-hx, hy, -hz),
                ],
                Vec3::NEG_X,
            ),
            (
                [
                    Vec3::new(-hx, hy, hz),
                    Vec3::new(hx, hy, hz),
                    Vec3::new(hx, hy, -hz),
                    Vec3::new(-hx, hy, -hz),
                ],
                Vec3::Y,
            ),
            (
                [
                    Vec3::new(-hx, -hy, -hz),
                    Vec3::new(hx, -hy, -hz),
                    Vec3::new(hx, -hy, hz),
                    Vec3::new(-hx, -hy, hz),
                ],
                Vec3::NEG_Y,
            ),
        ];

        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        let uvs = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];

        for (corners, n) in faces {
            let base = vertices.len() as u32;
            for (c, (u, v)) in corners.iter().zip(uvs) {
                vertices.push(RtVertex::new(*c, n, u, v));
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Smooth UV sphere centered at origin with outward CCW winding.
    pub fn uv_sphere(id: u64, radius: f32, stacks: u32, slices: u32) -> Self {
        let stacks = stacks.max(6);
        let slices = slices.max(12);
        let r = radius.abs().max(1e-4);

        let mut vertices = Vec::with_capacity(((stacks + 1) * (slices + 1)) as usize);
        let mut indices = Vec::with_capacity((stacks * slices * 6) as usize);

        for i in 0..=stacks {
            let v = i as f32 / stacks as f32;
            let phi = v * PI;
            let sin_phi = phi.sin();
            let cos_phi = phi.cos();

            for j in 0..=slices {
                let u = j as f32 / slices as f32;
                let theta = u * TAU;
                let n = Vec3::new(sin_phi * theta.cos(), cos_phi, -sin_phi * theta.sin());
                vertices.push(RtVertex::new(n * r, n, u, v));
            }
        }

        let stride = slices + 1;
        for i in 0..stacks {
            for j in 0..slices {
                let a = i * stride + j;
                let b = (i + 1) * stride + j;
                let c = (i + 1) * stride + (j + 1);
                let d = i * stride + (j + 1);
                if i > 0 {
                    indices.extend_from_slice(&[a, b, d]);
                }
                if i + 1 < stacks {
                    indices.extend_from_slice(&[b, c, d]);
                }
            }
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Smooth torus centered at origin lying in the XZ plane (hole along Y axis).
    pub fn torus(id: u64, major_radius: f32, minor_radius: f32, seg_u: u32, seg_v: u32) -> Self {
        let seg_u = seg_u.max(12);
        let seg_v = seg_v.max(8);
        let maj = major_radius.abs().max(0.05);
        let min = minor_radius.abs().max(0.01);

        let mut vertices = Vec::with_capacity(((seg_u + 1) * (seg_v + 1)) as usize);
        let mut indices = Vec::with_capacity((seg_u * seg_v * 6) as usize);

        for i in 0..=seg_u {
            let u = i as f32 / seg_u as f32;
            let theta = u * TAU;
            let radial = Vec3::new(theta.cos(), 0.0, -theta.sin());

            for j in 0..=seg_v {
                let v = j as f32 / seg_v as f32;
                let phi = v * TAU;
                let n = radial * phi.cos() + Vec3::Y * phi.sin();
                let pos = radial * maj + n * min;
                vertices.push(RtVertex::new(pos, n, u, v));
            }
        }

        let stride = seg_v + 1;
        for i in 0..seg_u {
            for j in 0..seg_v {
                let a = i * stride + j;
                let b = (i + 1) * stride + j;
                let c = (i + 1) * stride + (j + 1);
                let d = i * stride + (j + 1);
                indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Faceted regular octahedron crystal prism with crisp per-face flat normals.
    pub fn crystal_octahedron(id: u64, radius: f32, stretch_y: f32) -> Self {
        let r = radius.abs().max(1e-4);
        let sy = stretch_y.abs().max(0.1);
        let top = Vec3::new(0.0, r * sy, 0.0);
        let bot = Vec3::new(0.0, -r * sy, 0.0);
        let ring = [
            Vec3::new(r, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -r),
            Vec3::new(-r, 0.0, 0.0),
            Vec3::new(0.0, 0.0, r),
        ];

        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(24);

        for i in 0..4 {
            let p0 = ring[i];
            let p1 = ring[(i + 1) % 4];
            let n_up = (p1 - p0).cross(top - p0).normalize();
            let b0 = vertices.len() as u32;
            vertices.push(RtVertex::new(p0, n_up, 0.0, 0.0));
            vertices.push(RtVertex::new(p1, n_up, 1.0, 0.0));
            vertices.push(RtVertex::new(top, n_up, 0.5, 1.0));
            indices.extend_from_slice(&[b0, b0 + 1, b0 + 2]);

            let n_dn = (p0 - p1).cross(bot - p1).normalize();
            let b1 = vertices.len() as u32;
            vertices.push(RtVertex::new(p1, n_dn, 0.0, 0.0));
            vertices.push(RtVertex::new(p0, n_dn, 1.0, 0.0));
            vertices.push(RtVertex::new(bot, n_dn, 0.5, 1.0));
            indices.extend_from_slice(&[b1, b1 + 1, b1 + 2]);
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Equilateral triangular optical dispersion prism (extruded along Z) with sharp flat faces.
    pub fn triangular_prism(id: u64, base_radius: f32, half_length_z: f32) -> Self {
        let r = base_radius.abs().max(0.05);
        let hz = half_length_z.abs().max(0.05);
        // Equilateral triangle in XY plane (CCW viewed from +Z): bottom-left, bottom-right, apex
        let c0 = Vec2::new(-r * 0.866_025_4, -r * 0.5);
        let c1 = Vec2::new(r * 0.866_025_4, -r * 0.5);
        let c2 = Vec2::new(0.0, r);
        let tri2 = [c0, c1, c2];

        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(24);

        let mut push_tri = |a: Vec3, b: Vec3, c: Vec3| {
            let n = (b - a).cross(c - a).normalize();
            let base = vertices.len() as u32;
            vertices.push(RtVertex::new(a, n, 0.0, 0.0));
            vertices.push(RtVertex::new(b, n, 1.0, 0.0));
            vertices.push(RtVertex::new(c, n, 0.5, 1.0));
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        };

        // Front (+Z) and Back (-Z) end caps
        push_tri(
            Vec3::new(c0.x, c0.y, hz),
            Vec3::new(c1.x, c1.y, hz),
            Vec3::new(c2.x, c2.y, hz),
        );
        push_tri(
            Vec3::new(c1.x, c1.y, -hz),
            Vec3::new(c0.x, c0.y, -hz),
            Vec3::new(c2.x, c2.y, -hz),
        );

        let mut push_quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| {
            let n = (b - a).cross(c - a).normalize();
            let base = vertices.len() as u32;
            vertices.push(RtVertex::new(a, n, 0.0, 0.0));
            vertices.push(RtVertex::new(b, n, 1.0, 0.0));
            vertices.push(RtVertex::new(c, n, 1.0, 1.0));
            vertices.push(RtVertex::new(d, n, 0.0, 1.0));
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };

        // 3 rectangular side faces (outward CCW)
        for i in 0..3 {
            let a2 = tri2[i];
            let b2 = tri2[(i + 1) % 3];
            push_quad(
                Vec3::new(a2.x, a2.y, -hz),
                Vec3::new(b2.x, b2.y, -hz),
                Vec3::new(b2.x, b2.y, hz),
                Vec3::new(a2.x, a2.y, hz),
            );
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Brilliant-cut faceted diamond gemstone (table, crown facets, girdle, and pavilion culet).
    pub fn cut_diamond(id: u64, radius: f32, facets: u32) -> Self {
        let r = radius.abs().max(0.05);
        let n = facets.max(8) as usize;
        let table_r = r * 0.56;
        let table_y = r * 0.34;
        let girdle_y = 0.0;
        let culet = Vec3::new(0.0, -r * 0.88, 0.0);
        let table_center = Vec3::new(0.0, table_y, 0.0);

        let mut vertices = Vec::with_capacity(n * 18);
        let mut indices = Vec::with_capacity(n * 18);

        let mut push_tri = |a: Vec3, b: Vec3, c: Vec3| {
            let normal = (b - a).cross(c - a).normalize();
            let base = vertices.len() as u32;
            vertices.push(RtVertex::new(a, normal, 0.0, 0.0));
            vertices.push(RtVertex::new(b, normal, 1.0, 0.0));
            vertices.push(RtVertex::new(c, normal, 0.5, 1.0));
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        };

        for i in 0..n {
            let a0 = (i as f32 / n as f32) * TAU;
            let a1 = ((i + 1) as f32 / n as f32) * TAU;
            let am = ((i as f32 + 0.5) / n as f32) * TAU;

            // Right-handed CCW around +Y: angle increases from +X toward -Z
            let g0 = Vec3::new(a0.cos() * r, girdle_y, -a0.sin() * r);
            let g1 = Vec3::new(a1.cos() * r, girdle_y, -a1.sin() * r);
            let t0 = Vec3::new(a0.cos() * table_r, table_y, -a0.sin() * table_r);
            let t1 = Vec3::new(a1.cos() * table_r, table_y, -a1.sin() * table_r);
            let mid_r = r * 0.82;
            let mid_y = table_y * 0.52;
            let m = Vec3::new(am.cos() * mid_r, mid_y, -am.sin() * mid_r);

            // Top flat table (+Y normal)
            push_tri(table_center, t0, t1);
            // Crown star + bezel + upper-girdle facets (outward +Y/radial)
            push_tri(t0, m, t1);
            push_tri(t0, g0, m);
            push_tri(m, g0, g1);
            push_tri(m, g1, t1);
            // Pavilion main facet down to culet (outward -Y/radial)
            push_tri(g1, g0, culet);
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Surface of revolution (lathe) around the `+Y` axis from a 2D `(radius, y)` profile.
    ///
    /// Profile points must be ordered so the outward normal lies to the **right** of the segment
    /// `p[i] -> p[i+1]` (i.e. bottom-to-top along an outer wall, and top-to-bottom along an inner wall!).
    pub fn lathe(id: u64, profile: &[(f32, f32)], slices: u32) -> Self {
        let slices = slices.max(16);
        let n_pts = profile.len();
        assert!(n_pts >= 2, "lathe profile needs at least 2 points");

        let mut vertices = Vec::with_capacity((n_pts * (slices as usize + 1)) * 2);
        let mut indices = Vec::with_capacity(n_pts * slices as usize * 6);

        // Compute smooth 2D outward profile normals (right-hand perpendicular to tangent `(dr, dy)` is `(dy, -dr)`)
        let mut prof_n = Vec::with_capacity(n_pts);
        for i in 0..n_pts {
            let prev = profile[i.saturating_sub(1)];
            let next = profile[(i + 1).min(n_pts - 1)];
            let dr = next.0 - prev.0;
            let dy = next.1 - prev.1;
            let n2 = Vec2::new(dy, -dr).normalize_or_zero();
            prof_n.push(if n2.length_squared() < 1e-8 {
                Vec2::X
            } else {
                n2
            });
        }

        let stride = slices + 1;
        for i in 0..n_pts {
            let (r_raw, y) = profile[i];
            let r = r_raw.max(0.0);
            let n2 = prof_n[i];
            let v = i as f32 / (n_pts - 1) as f32;

            for j in 0..=slices {
                let u = j as f32 / slices as f32;
                let theta = u * TAU;
                let radial = Vec3::new(theta.cos(), 0.0, -theta.sin());
                let pos = radial * r + Vec3::Y * y;
                let normal = (radial * n2.x + Vec3::Y * n2.y).normalize_or_zero();
                vertices.push(RtVertex::new(pos, normal, u, v));
            }
        }

        for i in 0..(n_pts - 1) {
            let r0 = profile[i].0;
            let r1 = profile[i + 1].0;
            if (r0 - r1).abs() < 1e-6 && (profile[i].1 - profile[i + 1].1).abs() < 1e-6 {
                continue;
            }
            for j in 0..slices {
                let a = (i as u32) * stride + j;
                let b = (i as u32) * stride + (j + 1);
                let c = ((i + 1) as u32) * stride + (j + 1);
                let d = ((i + 1) as u32) * stride + j;
                // Outward CCW check: tangent_theta = (-sin, 0, -cos) along +j, tangent_profile along +i
                // (d - a) x (b - a) points in +profile x +theta = (dr*R + dy*Y) x (-sin,0,-cos)
                // wait: R x T = +Y, Y x T = -R, so (+theta) x (+profile) = T x (dr*R + dy*Y) = -dr*Y + dy*R = outward normal (dy, -dr)!
                // Therefore (b - a) x (d - a) points OUTWARD -> CCW winding is (a, b, c) & (a, c, d)!
                if r0 > 1e-4 {
                    indices.extend_from_slice(&[a, b, c]);
                }
                if r1 > 1e-4 {
                    indices.extend_from_slice(&[a, c, d]);
                }
            }
        }

        Self::new(id, 1, vertices, indices)
    }

    /// Thick-walled crystal wine goblet / chalice with real inner and outer glass walls for true double-refraction!
    pub fn glass_chalice(id: u64, scale: f32, slices: u32) -> Self {
        let s = scale.abs().max(0.1);
        // Closed watertight thick-glass profile: bottom center -> foot -> stem -> outer bowl -> rim -> inner bowl -> inner floor center
        let raw: &[(f32, f32)] = &[
            (0.0, 0.0),
            (0.46, 0.0),
            (0.46, 0.045),
            (0.30, 0.08),
            (0.09, 0.14),
            (0.068, 0.42),
            (0.072, 0.72),
            (0.16, 0.84),
            (0.36, 0.96),
            (0.50, 1.18),
            (0.54, 1.44),
            (0.51, 1.72),
            (0.47, 1.94),
            // Rounded polished rim
            (0.455, 1.965),
            (0.435, 1.945),
            // Inner glass wall descending back down
            (0.465, 1.72),
            (0.49, 1.44),
            (0.45, 1.20),
            (0.32, 1.00),
            (0.16, 0.92),
            (0.0, 0.90),
        ];
        let scaled: Vec<(f32, f32)> = raw.iter().map(|&(r, y)| (r * s, y * s)).collect();
        Self::lathe(id, &scaled, slices)
    }

    /// Biconvex optical magnifying glass lens oriented vertically in the XY plane (optical axis along Z).
    pub fn glass_lens(id: u64, radius: f32, thickness: f32, slices: u32) -> Self {
        let r = radius.abs().max(0.05);
        let ht = (thickness * 0.5).max(0.04);
        let steps = 10usize;
        let mut profile = Vec::with_capacity(steps * 2 + 3);
        // Build along Y axis via lathe, then rotate +90deg around X so optical axis is Z
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let rad = r * t;
            let y = -ht * (1.0 - t * t * 0.85);
            profile.push((rad, y));
        }
        for i in (0..=steps).rev() {
            let t = i as f32 / steps as f32;
            let rad = r * t;
            let y = ht * (1.0 - t * t * 0.85);
            profile.push((rad, y));
        }
        let mut mesh = Self::lathe(id, &profile, slices);
        let rot = Mat4::from_rotation_x(PI * 0.5);
        for v in &mut mesh.vertices {
            v.position = rot.transform_point3(Vec3::from(v.position)).to_array();
            v.normal = rot
                .transform_vector3(Vec3::from(v.normal))
                .normalize()
                .to_array();
        }
        mesh
    }

    /// Extruded pointed Gothic cathedral arch lying in the XY plane with thickness along Z.
    pub fn gothic_arch(
        id: u64,
        half_span: f32,
        pillar_height: f32,
        arch_height: f32,
        thickness_xy: f32,
        depth_z: f32,
        segments: u32,
    ) -> Self {
        let segs = segments.max(8) as usize;
        let hz = (depth_z * 0.5).max(0.02);
        let mut inner_pts = Vec::with_capacity(segs * 2 + 3);
        let mut outer_pts = Vec::with_capacity(segs * 2 + 3);

        inner_pts.push(Vec3::new(-half_span, 0.0, 0.0));
        outer_pts.push(Vec3::new(-half_span - thickness_xy, 0.0, 0.0));

        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let x_in = -half_span * (1.0 - t).powf(1.25);
            let y_in = pillar_height + arch_height * t.powf(0.75);
            let x_out = -(half_span + thickness_xy) * (1.0 - t).powf(1.22);
            let y_out = pillar_height + (arch_height + thickness_xy * 1.15) * t.powf(0.75);
            inner_pts.push(Vec3::new(x_in, y_in, 0.0));
            outer_pts.push(Vec3::new(x_out, y_out, 0.0));
        }
        for i in 1..=segs {
            let t = 1.0 - (i as f32 / segs as f32);
            let x_in = half_span * (1.0 - t).powf(1.25);
            let y_in = pillar_height + arch_height * t.powf(0.75);
            let x_out = (half_span + thickness_xy) * (1.0 - t).powf(1.22);
            let y_out = pillar_height + (arch_height + thickness_xy * 1.15) * t.powf(0.75);
            inner_pts.push(Vec3::new(x_in, y_in, 0.0));
            outer_pts.push(Vec3::new(x_out, y_out, 0.0));
        }

        inner_pts.push(Vec3::new(half_span, 0.0, 0.0));
        outer_pts.push(Vec3::new(half_span + thickness_xy, 0.0, 0.0));

        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        let mut push_quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| {
            let n = (b - a).cross(c - a).normalize_or_zero();
            if n.length_squared() < 1e-8 {
                return;
            }
            let base = vertices.len() as u32;
            vertices.push(RtVertex::new(a, n, 0.0, 0.0));
            vertices.push(RtVertex::new(b, n, 1.0, 0.0));
            vertices.push(RtVertex::new(c, n, 1.0, 1.0));
            vertices.push(RtVertex::new(d, n, 0.0, 1.0));
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        };

        for k in 0..(inner_pts.len() - 1) {
            let i0 = inner_pts[k];
            let i1 = inner_pts[k + 1];
            let o0 = outer_pts[k];
            let o1 = outer_pts[k + 1];

            let i0f = i0 + Vec3::Z * hz;
            let i1f = i1 + Vec3::Z * hz;
            let o0f = o0 + Vec3::Z * hz;
            let o1f = o1 + Vec3::Z * hz;

            let i0b = i0 - Vec3::Z * hz;
            let i1b = i1 - Vec3::Z * hz;
            let o0b = o0 - Vec3::Z * hz;
            let o1b = o1 - Vec3::Z * hz;

            push_quad(o0f, i0f, i1f, o1f);
            push_quad(i0b, o0b, o1b, i1b);
            push_quad(i0f, i0b, i1b, i1f);
            push_quad(o0b, o0f, o1f, o1b);
        }

        Self::new(id, 1, vertices, indices)
    }
}

/// Physically-based path-tracing material (80 bytes, 16-byte aligned) supporting:
/// - Diffuse GI, Mirror/Brushed GGX Metal, Clearcoat
/// - Full Optical Dielectric Glass (VNDF GGX transmission, Cauchy spectral dispersion,
///   Beer-Lambert volume absorption, colored caustic shadow transmission)
/// - Procedural Reflective Grids & Audio-Reactive HDR Emissive Area-Light Meshes
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
#[repr(C)]
pub struct RtMaterial {
    /// Linear base albedo / glass volume transmittance tint `[r, g, b, opacity]`.
    pub albedo: [f32; 4],
    /// Linear HDR emission `[r, g, b, strength]` (automatically importance-sampled via MIS & triggers Bloom!).
    pub emission: [f32; 4],
    /// `[metallic, roughness, ior, transmission]`.
    pub params0: [f32; 4],
    /// `[checker_scale, audio_band_index_or_neg1, clearcoat, dispersion]`.
    pub params1: [f32; 4],
    /// `[absorption_density, caustic_boost, thin_walled_flag, reserved]`.
    pub params2: [f32; 4],
}

impl RtMaterial {
    /// Matte architectural diffuse material.
    pub fn diffuse(albedo: HdrColor, roughness: f32) -> Self {
        Self {
            albedo: [albedo.r, albedo.g, albedo.b, 1.0],
            emission: [0.0; 4],
            params0: [0.0, roughness.clamp(0.04, 1.0), 1.5, 0.0],
            params1: [0.0, -1.0, 0.0, 0.0],
            params2: [0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Reflective metallic material (`roughness = 0.0` for perfect chrome mirror).
    pub fn metal(albedo: HdrColor, roughness: f32) -> Self {
        Self {
            albedo: [albedo.r, albedo.g, albedo.b, 1.0],
            emission: [0.0; 4],
            params0: [1.0, roughness.clamp(0.0, 1.0), 1.5, 0.0],
            params1: [0.0, -1.0, 0.0, 0.0],
            params2: [0.0, 0.0, 0.0, 0.0],
        }
    }

    /// Physically refractive dielectric glass (`ior ~ 1.45..1.75`, Beer-Lambert tint & refractive caustics).
    pub fn glass(tint: HdrColor, ior: f32, roughness: f32) -> Self {
        Self {
            albedo: [tint.r, tint.g, tint.b, 1.0],
            emission: [0.0; 4],
            params0: [0.0, roughness.clamp(0.0, 0.65), ior.clamp(1.01, 3.0), 1.0],
            params1: [0.0, -1.0, 0.0, 0.015],
            params2: [1.1, 1.35, 0.0, 0.0],
        }
    }

    /// Optical dispersion crystal / flint prism glass (splits light into spectral RGB rainbows!).
    pub fn prism_glass(tint: HdrColor, ior: f32, dispersion: f32) -> Self {
        Self {
            albedo: [tint.r, tint.g, tint.b, 1.0],
            emission: [0.0; 4],
            params0: [0.0, 0.004, ior.clamp(1.3, 2.8), 1.0],
            params1: [0.0, -1.0, 0.0, dispersion.clamp(0.0, 0.35)],
            params2: [0.65, 1.85, 0.0, 0.0],
        }
    }

    /// Cut diamond material (`ior = 2.417`, strong spectral fire dispersion, crisp internal reflections).
    pub fn diamond(tint: HdrColor) -> Self {
        Self {
            albedo: [tint.r, tint.g, tint.b, 1.0],
            emission: [0.0; 4],
            params0: [0.0, 0.002, 2.417, 1.0],
            params1: [0.0, -1.0, 0.0, 0.14],
            params2: [0.45, 2.0, 0.0, 0.0],
        }
    }

    /// Frosted / sandblasted architectural glass using true VNDF GGX microfacet transmission.
    pub fn frosted_glass(tint: HdrColor, ior: f32, roughness: f32) -> Self {
        Self {
            albedo: [tint.r, tint.g, tint.b, 1.0],
            emission: [0.0; 4],
            params0: [0.0, roughness.clamp(0.06, 0.6), ior.clamp(1.1, 2.2), 1.0],
            params1: [0.0, -1.0, 0.0, 0.01],
            params2: [0.9, 1.0, 0.0, 0.0],
        }
    }

    /// HDR emissive neon / softbox area-light material (importance-sampled via MIS & optionally FFT-reactive).
    pub fn emissive(color: HdrColor, strength: f32, audio_band: Option<u32>) -> Self {
        Self {
            albedo: [color.r * 0.25, color.g * 0.25, color.b * 0.25, 1.0],
            emission: [color.r, color.g, color.b, strength.max(0.0)],
            params0: [0.0, 0.2, 1.5, 0.0],
            params1: [0.0, audio_band.map(|b| b as f32).unwrap_or(-1.0), 0.0, 0.0],
            params2: [0.0; 4],
        }
    }

    /// Attach a procedural reflective architectural grid/checker pattern.
    #[inline]
    pub fn with_checker(mut self, scale: f32, clearcoat: f32) -> Self {
        self.params1[0] = scale.max(0.0);
        self.params1[2] = clearcoat.clamp(0.0, 1.0);
        self
    }

    /// Customize Beer-Lambert optical absorption density & chromatic dispersion.
    #[inline]
    pub fn with_optical(mut self, dispersion: f32, absorption_density: f32, caustic_boost: f32) -> Self {
        self.params1[3] = dispersion.clamp(0.0, 0.35);
        self.params2[0] = absorption_density.clamp(0.0, 8.0);
        self.params2[1] = caustic_boost.clamp(0.0, 3.0);
        self
    }

    /// Attach audio-reactive emission boost on a specific FFT spectrum bin (`0..127`).
    #[inline]
    pub fn with_audio_emission(mut self, color: HdrColor, strength: f32, band: u32) -> Self {
        self.emission = [color.r, color.g, color.b, strength.max(0.0)];
        self.params1[1] = band.min(127) as f32;
        self
    }
}

/// Placed 3D instance inside the hardware TLAS.
#[derive(Debug, Clone, Copy)]
pub struct RtInstance {
    /// References `RtMesh::id`.
    pub mesh_id: u64,
    /// Object-to-world affine transform matrix.
    pub transform: Mat4,
    /// Index into `RayTraceScene::materials`.
    pub material_index: u32,
    /// 8-bit visibility mask (`0xFF` hits all rays).
    pub mask: u8,
}

impl RtInstance {
    /// Construct a standard visible TLAS instance.
    #[inline]
    pub fn new(mesh_id: u64, transform: Mat4, material_index: u32) -> Self {
        Self {
            mesh_id,
            transform,
            material_index,
            mask: 0xFF,
        }
    }
}

/// Spherical area light evaluated with Next Event Estimation + refractive glass shadow caustics.
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable, Serialize, Deserialize)]
#[repr(C)]
pub struct RtAreaLight {
    /// `[x, y, z, radius]` — larger `radius` creates softer physically accurate penumbras.
    pub pos_radius: [f32; 4],
    /// `[r, g, b, intensity]` linear HDR light radiance.
    pub color_intensity: [f32; 4],
}

impl RtAreaLight {
    /// Create a spherical area light.
    #[inline]
    pub fn new(position: Vec3, radius: f32, color: HdrColor, intensity: f32) -> Self {
        Self {
            pos_radius: [position.x, position.y, position.z, radius.max(0.02)],
            color_intensity: [color.r, color.g, color.b, intensity.max(0.0)],
        }
    }
}

/// Participating media / volumetric fog & god-ray scattering settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RtAtmosphere {
    /// Enable ray-marched volumetric scattering along primary camera rays.
    pub enabled: bool,
    /// Scattering density / extinction coefficient (typically `0.015..0.08`).
    pub density: f32,
    /// Henyey-Greenstein phase anisotropy `g in [-0.85, 0.85]` (`+0.6` creates crisp forward god rays!).
    pub anisotropy: f32,
    /// Linear HDR scattering tint color.
    pub scattering_color: HdrColor,
    /// Maximum volumetric ray-march distance in world units.
    pub max_distance: f32,
    /// Exponential height falloff above `base_height` (`0.0` = uniform volume, `> 0.0` = ground mist).
    pub height_falloff: f32,
    /// World Y height where volumetric density is maximal.
    pub base_height: f32,
    /// Number of jittered ray-march steps per sample (`8..=32`, default `16`).
    pub steps: u32,
}

impl Default for RtAtmosphere {
    fn default() -> Self {
        Self {
            enabled: false,
            density: 0.032,
            anisotropy: 0.62,
            scattering_color: HdrColor::new(0.75, 0.88, 1.0, 1.0),
            max_distance: 22.0,
            height_falloff: 0.14,
            base_height: -1.0,
            steps: 16,
        }
    }
}

/// Equirectangular 360° linear HDRI environment map for physically accurate IBL lighting & reflections.
#[derive(Debug, Clone)]
pub struct RtHdriMap {
    /// Stable cache id so the GPU uploads the HDRI texture only once across frames.
    pub id: u64,
    /// Bump `version` whenever pixels change to re-upload to GPU.
    pub version: u64,
    /// Equirectangular image width in pixels.
    pub width: u32,
    /// Equirectangular image height in pixels.
    pub height: u32,
    /// Linear RGBA floating-point pixels (`width * height * 4` floats).
    pub rgba32f: Vec<f32>,
    /// Linear radiance intensity multiplier.
    pub intensity: f32,
    /// Azimuth rotation around `+Y` in radians.
    pub rotation_y_rad: f32,
}

/// Procedural sky dome, optional 360° HDRI IBL map, volumetric god-ray atmosphere, directional key, and area lights.
#[derive(Debug, Clone)]
pub struct RtEnvironment {
    /// Linear sky zenith radiance (fallback when `hdri` is `None`).
    pub sky_zenith: HdrColor,
    /// Linear sky horizon radiance (fallback when `hdri` is `None`).
    pub sky_horizon: HdrColor,
    /// Linear lower-hemisphere ground bounce radiance (fallback when `hdri` is `None`).
    pub sky_ground: HdrColor,
    /// Unit direction TOWARD the directional key light.
    pub sun_direction: Vec3,
    /// Angular cone radius in radians for physically soft sun shadows.
    pub sun_angular_radius: f32,
    /// Linear HDR directional light color * intensity.
    pub sun_radiance: HdrColor,
    /// Up to 8 spherical area lights sampled every bounce with colored glass shadow transmittance.
    pub area_lights: Vec<RtAreaLight>,
    /// Firefly clamp threshold on single-sample bounce radiance (default `24.0`).
    pub max_radiance_clamp: f32,
    /// Optional volumetric god-ray & participating media fog configuration.
    pub atmosphere: RtAtmosphere,
    /// Optional 360° equirectangular HDRI environment map for IBL lighting & mirror/glass reflections.
    pub hdri: Option<RtHdriMap>,
}

impl Default for RtEnvironment {
    fn default() -> Self {
        Self {
            sky_zenith: HdrColor::new(0.012, 0.025, 0.065, 1.0),
            sky_horizon: HdrColor::new(0.05, 0.08, 0.16, 1.0),
            sky_ground: HdrColor::new(0.008, 0.010, 0.018, 1.0),
            sun_direction: Vec3::new(0.45, 0.72, 0.52).normalize(),
            sun_angular_radius: 0.045,
            sun_radiance: HdrColor::new(2.2, 2.5, 3.2, 1.0),
            area_lights: Vec::new(),
            max_radiance_clamp: 24.0,
            atmosphere: RtAtmosphere::default(),
            hdri: None,
        }
    }
}

/// How the ray-traced HDR buffer combines with the main raster HDR pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RtCompositeMode {
    /// Ray-traced HDR image forms the base canvas, then raster particles/wireframes/HUD composite over it.
    #[default]
    Backdrop,
    /// Ray-traced HDR image is additively blended over the clear color before raster passes.
    Additive,
}

/// Post-trace denoiser configuration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum RtDenoiseMode {
    /// Disable spatial & temporal denoising (pure unbiased Monte Carlo path-tracing output).
    Off,
    /// Stateless single-frame edge-aware A-Trous wavelet filter (100% random-seek invariant).
    ATrous {
        /// Number of A-Trous iterations (`1..=5`, step sizes `1, 2, 4, 8, 16`).
        passes: u32,
        /// Luminance edge-stopping sensitivity (`0.2..4.0`).
        phi_color: f32,
        /// Normal edge-stopping exponent (`16.0..128.0`).
        phi_normal: f32,
        /// Depth edge-stopping sensitivity (`0.2..4.0`).
        phi_depth: f32,
    },
    /// Spatiotemporal SVGF (camera-reprojected temporal accumulation with 3x3 variance clamp + A-Trous).
    /// Auto-resets history cleanly on non-consecutive frames / random seek.
    Svgf {
        /// Temporal blend weight for new frame (`0.08..0.35`, smaller = smoother accumulation).
        temporal_alpha: f32,
        /// Number of spatial A-Trous iterations (`1..=5`).
        passes: u32,
        /// Luminance edge-stopping sensitivity.
        phi_color: f32,
        /// Normal edge-stopping exponent.
        phi_normal: f32,
        /// Depth edge-stopping sensitivity.
        phi_depth: f32,
    },
}

impl Default for RtDenoiseMode {
    fn default() -> Self {
        Self::ATrous {
            passes: 4,
            phi_color: 1.6,
            phi_normal: 64.0,
            phi_depth: 1.2,
        }
    }
}

/// Complete declarative hardware path-tracing scene attached to `FramePlan::ray_trace`.
#[derive(Debug, Clone)]
pub struct RayTraceScene {
    /// Path-tracing samples per pixel (`1..=256`; automatically chunked into TDR-safe `RGBA32F` batches!).
    pub spp: u32,
    /// Maximum ray bounce depth (`1..=12`; use `8..12` for multi-walled optical glass & diamonds).
    pub max_bounces: u32,
    /// Explicit render resolution scale (`0.5..=1.0`, default `1.0` full native resolution).
    pub render_scale: f32,
    /// Hybrid compositing mode with 3D particles/wireframes/2D ribbons.
    pub composite: RtCompositeMode,
    /// Edge-aware spatial or spatiotemporal SVGF denoiser settings.
    pub denoise: RtDenoiseMode,
    /// Reusable triangle meshes (cached by `(id, version)` as hardware BLAS).
    pub meshes: Vec<RtMesh>,
    /// Material palette indexed by `RtInstance::material_index`.
    pub materials: Vec<RtMaterial>,
    /// Per-frame animated TLAS instances.
    pub instances: Vec<RtInstance>,
    /// Sky dome + directional key + area lights.
    pub env: RtEnvironment,
}

impl Default for RayTraceScene {
    fn default() -> Self {
        Self {
            spp: 2,
            max_bounces: 6,
            render_scale: 1.0,
            composite: RtCompositeMode::Backdrop,
            denoise: RtDenoiseMode::default(),
            meshes: Vec::new(),
            materials: Vec::new(),
            instances: Vec::new(),
            env: RtEnvironment::default(),
        }
    }
}
