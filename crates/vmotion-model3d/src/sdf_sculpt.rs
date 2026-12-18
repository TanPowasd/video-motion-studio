//! Sparse Block-Pruned Surface Nets manifold mesher for Smooth SDF Sculpting trees
//! with analytic central-difference gradient normals and feature-preserving smoothing.

use crate::error::{Model3DError, Model3DResult};
use crate::modifiers::{apply_auto_uv, recompute_smooth_normals};
use crate::schema::{AutoUvProjection, SdfNode, SdfVolumeSpec, sanitize_finite};
pub use crate::sdf_eval::{estimate_sdf_bounds, eval_sdf, eval_sdf_normal};
use glam::Vec3;
use rayon::prelude::*;
use std::collections::HashMap;
use vmotion_core::{RtMesh, RtVertex};

/// Extract a watertight outward-CCW triangle mesh from an `SdfVolumeSpec` using
/// sparse-block-pruned Surface Nets with analytic gradient projection and feature-preserving smoothing.
pub fn extract_sdf_surface_nets(id: u64, spec: &SdfVolumeSpec) -> Model3DResult<RtMesh> {
    let res = spec.resolution.clamp(16, 192);
    let (raw_min, raw_max) = match spec.bounds {
        Some([mn, mx]) => {
            let a = Vec3::new(
                sanitize_finite(mn[0], -1.0),
                sanitize_finite(mn[1], -1.0),
                sanitize_finite(mn[2], -1.0),
            );
            let b = Vec3::new(
                sanitize_finite(mx[0], 1.0),
                sanitize_finite(mx[1], 1.0),
                sanitize_finite(mx[2], 1.0),
            );
            (a.min(b), a.max(b))
        }
        None => estimate_sdf_bounds(&spec.tree),
    };

    let span = raw_max - raw_min;
    let max_span = span.max_element();
    if !max_span.is_finite() || max_span < 1e-4 {
        return Err(Model3DError::SdfSculpt(
            "SDF volume bounds have near-zero extent".into(),
        ));
    }

    let h = max_span / res as f32;
    let nx = ((span.x / h).ceil() as usize).clamp(4, 192) + 2;
    let ny = ((span.y / h).ceil() as usize).clamp(4, 192) + 2;
    let nz = ((span.z / h).ceil() as usize).clamp(4, 192) + 2;
    let origin = raw_min - Vec3::splat(h);
    let (gx, gy, gz) = (nx + 1, ny + 1, nz + 1);

    // Sparse 8x8x8 macro-block pruning (deterministic parallel block evaluation)
    const BLK: usize = 8;
    let (bx_n, by_n, bz_n) = (nx.div_ceil(BLK), ny.div_ceil(BLK), nz.div_ceil(BLK));
    let total_blocks = bx_n * by_n * bz_n;
    let prune_margin = 0.5 * 3.0_f32.sqrt() * (BLK as f32 * h) * 2.1 + h * 2.5;

    let active_blocks: Vec<bool> = (0..total_blocks)
        .into_par_iter()
        .map(|bi| {
            let bz = bi / (bx_n * by_n);
            let rem = bi % (bx_n * by_n);
            let by = rem / bx_n;
            let bx = rem % bx_n;
            let (x0, y0, z0) = (bx * BLK, by * BLK, bz * BLK);
            let (x1, y1, z1) = ((x0 + BLK).min(nx), (y0 + BLK).min(ny), (z0 + BLK).min(nz));

            let center = origin
                + Vec3::new(
                    0.5 * (x0 + x1) as f32 * h,
                    0.5 * (y0 + y1) as f32 * h,
                    0.5 * (z0 + z1) as f32 * h,
                );
            let dc = eval_sdf(&spec.tree, center);
            if dc.abs() <= prune_margin {
                return true;
            }
            let (mut has_neg, mut has_pos) = (dc < 0.0, dc >= 0.0);
            for &cx in &[x0, x1] {
                for &cy in &[y0, y1] {
                    for &cz in &[z0, z1] {
                        let d = eval_sdf(
                            &spec.tree,
                            origin + Vec3::new(cx as f32 * h, cy as f32 * h, cz as f32 * h),
                        );
                        if d.abs() <= h * 3.0 {
                            return true;
                        }
                        if d < 0.0 {
                            has_neg = true;
                        } else {
                            has_pos = true;
                        }
                        if has_neg && has_pos {
                            return true;
                        }
                    }
                }
            }
            false
        })
        .collect();

    let corner_idx = |x: usize, y: usize, z: usize| -> usize { (z * gy + y) * gx + x };
    let block_active = |x: usize, y: usize, z: usize| -> bool {
        let bx = (x / BLK).min(bx_n - 1);
        let by = (y / BLK).min(by_n - 1);
        let bz = (z / BLK).min(bz_n - 1);
        active_blocks[(bz * by_n + by) * bx_n + bx]
    };

    let z_slices: Vec<Vec<f32>> = (0..gz)
        .into_par_iter()
        .map(|z| {
            let mut slice = vec![1.0f32; gx * gy];
            let pz = origin.z + z as f32 * h;
            for y in 0..gy {
                let py = origin.y + y as f32 * h;
                for x in 0..gx {
                    let mut needed = false;
                    let (cx_lo, cy_lo, cz_lo) =
                        (x.saturating_sub(1), y.saturating_sub(1), z.saturating_sub(1));
                    let (cx_hi, cy_hi, cz_hi) = (x.min(nx - 1), y.min(ny - 1), z.min(nz - 1));
                    'adj: for cz in cz_lo..=cz_hi {
                        for cy in cy_lo..=cy_hi {
                            for cx in cx_lo..=cx_hi {
                                if block_active(cx, cy, cz) {
                                    needed = true;
                                    break 'adj;
                                }
                            }
                        }
                    }
                    if needed {
                        let px = origin.x + x as f32 * h;
                        slice[y * gx + x] =
                            sanitize_finite(eval_sdf(&spec.tree, Vec3::new(px, py, pz)), 1.0);
                    }
                }
            }
            slice
        })
        .collect();

    let mut field = vec![1.0f32; gx * gy * gz];
    for (z, slice) in z_slices.into_iter().enumerate() {
        let dst = z * gx * gy;
        field[dst..dst + gx * gy].copy_from_slice(&slice);
    }

    const CORNERS: [[usize; 3]; 8] = [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [0, 1, 1],
        [1, 1, 1],
    ];
    const EDGES: [[usize; 2]; 12] = [
        [0, 1],
        [2, 3],
        [4, 5],
        [6, 7],
        [0, 2],
        [1, 3],
        [4, 6],
        [5, 7],
        [0, 4],
        [1, 5],
        [2, 6],
        [3, 7],
    ];

    let mut cell_to_vert: HashMap<(usize, usize, usize), u32> = HashMap::new();
    let mut positions: Vec<Vec3> = Vec::new();
    let grad_eps = (h * 0.25).max(1e-4);

    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                if !block_active(x, y, z) {
                    continue;
                }
                let mut vals = [0.0f32; 8];
                let mut mask = 0u8;
                for (ci, off) in CORNERS.iter().enumerate() {
                    let v = field[corner_idx(x + off[0], y + off[1], z + off[2])];
                    vals[ci] = v;
                    if v < 0.0 {
                        mask |= 1u8 << ci;
                    }
                }
                if mask == 0 || mask == 0xFF {
                    continue;
                }

                let cell_min = origin + Vec3::new(x as f32 * h, y as f32 * h, z as f32 * h);
                let cell_max = cell_min + Vec3::splat(h);
                let mut sum = Vec3::ZERO;
                let mut crossings = 0u32;

                for [e0, e1] in EDGES {
                    let (d0, d1) = (vals[e0], vals[e1]);
                    if (d0 < 0.0) != (d1 < 0.0) {
                        let denom = d0 - d1;
                        let t = if denom.abs() > 1e-8 {
                            (d0 / denom).clamp(0.0, 1.0)
                        } else {
                            0.5
                        };
                        let p0 = Vec3::new(
                            CORNERS[e0][0] as f32,
                            CORNERS[e0][1] as f32,
                            CORNERS[e0][2] as f32,
                        );
                        let p1 = Vec3::new(
                            CORNERS[e1][0] as f32,
                            CORNERS[e1][1] as f32,
                            CORNERS[e1][2] as f32,
                        );
                        sum += cell_min + (p0 + (p1 - p0) * t) * h;
                        crossings += 1;
                    }
                }

                let mut vpos = if crossings > 0 {
                    sum / crossings as f32
                } else {
                    cell_min + Vec3::splat(h * 0.5)
                };

                let d_cur = eval_sdf(&spec.tree, vpos);
                let g = eval_sdf_normal(&spec.tree, vpos, grad_eps);
                vpos = (vpos - g * d_cur.clamp(-0.45 * h, 0.45 * h)).clamp(cell_min, cell_max);

                let vid = positions.len() as u32;
                positions.push(vpos);
                cell_to_vert.insert((x, y, z), vid);
            }
        }
    }

    if positions.is_empty() {
        return Err(Model3DError::SdfSculpt(
            "SDF zero-isosurface did not intersect bounds (check SDF center/bounds)".into(),
        ));
    }

    let mut indices: Vec<u32> = Vec::with_capacity(positions.len() * 6);
    let mut push_quad = |a: u32, b: u32, c: u32, d: u32| {
        let (pa, pb, pc, pd) = (
            positions[a as usize],
            positions[b as usize],
            positions[c as usize],
            positions[d as usize],
        );
        if pa.distance_squared(pc) <= pb.distance_squared(pd) {
            if (pb - pa).cross(pc - pa).length_squared() > 1e-14 {
                indices.extend_from_slice(&[a, b, c]);
            }
            if (pc - pa).cross(pd - pa).length_squared() > 1e-14 {
                indices.extend_from_slice(&[a, c, d]);
            }
        } else {
            if (pb - pa).cross(pd - pa).length_squared() > 1e-14 {
                indices.extend_from_slice(&[a, b, d]);
            }
            if (pc - pb).cross(pd - pb).length_squared() > 1e-14 {
                indices.extend_from_slice(&[b, c, d]);
            }
        }
    };

    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                if !block_active(x, y, z) {
                    continue;
                }
                let inside0 = field[corner_idx(x, y, z)] < 0.0;

                if y > 0 && z > 0 {
                    let inside1 = field[corner_idx(x + 1, y, z)] < 0.0;
                    if inside0 != inside1
                        && let (Some(&c00), Some(&c10), Some(&c11), Some(&c01)) = (
                            cell_to_vert.get(&(x, y - 1, z - 1)),
                            cell_to_vert.get(&(x, y, z - 1)),
                            cell_to_vert.get(&(x, y, z)),
                            cell_to_vert.get(&(x, y - 1, z)),
                        )
                    {
                        if inside0 {
                            push_quad(c00, c10, c11, c01);
                        } else {
                            push_quad(c00, c01, c11, c10);
                        }
                    }
                }

                if x > 0 && z > 0 {
                    let inside1 = field[corner_idx(x, y + 1, z)] < 0.0;
                    if inside0 != inside1
                        && let (Some(&c00), Some(&c01), Some(&c11), Some(&c10)) = (
                            cell_to_vert.get(&(x - 1, y, z - 1)),
                            cell_to_vert.get(&(x - 1, y, z)),
                            cell_to_vert.get(&(x, y, z)),
                            cell_to_vert.get(&(x, y, z - 1)),
                        )
                    {
                        if inside0 {
                            push_quad(c00, c01, c11, c10);
                        } else {
                            push_quad(c00, c10, c11, c01);
                        }
                    }
                }

                if x > 0 && y > 0 {
                    let inside1 = field[corner_idx(x, y, z + 1)] < 0.0;
                    if inside0 != inside1
                        && let (Some(&c00), Some(&c10), Some(&c11), Some(&c01)) = (
                            cell_to_vert.get(&(x - 1, y - 1, z)),
                            cell_to_vert.get(&(x, y - 1, z)),
                            cell_to_vert.get(&(x, y, z)),
                            cell_to_vert.get(&(x - 1, y, z)),
                        )
                    {
                        if inside0 {
                            push_quad(c00, c10, c11, c01);
                        } else {
                            push_quad(c00, c01, c11, c10);
                        }
                    }
                }
            }
        }
    }

    if indices.is_empty() {
        return Err(Model3DError::SdfSculpt(
            "SDF Surface Nets emitted zero triangles".into(),
        ));
    }

    let smooth_iters = spec.smooth_iters.min(6);
    if smooth_iters > 0 {
        feature_preserving_smooth(&mut positions, &indices, &spec.tree, h, smooth_iters);
    }

    let normals: Vec<Vec3> = positions
        .par_iter()
        .map(|&p| eval_sdf_normal(&spec.tree, p, grad_eps))
        .collect();

    let vertices: Vec<RtVertex> = positions
        .into_iter()
        .zip(normals)
        .map(|(p, n)| RtVertex::new(p, n, 0.0, 0.0))
        .collect();

    let mut mesh = RtMesh::new(id, 1, vertices, indices);
    for v in &mut mesh.vertices {
        let n = Vec3::from(v.normal);
        if !n.is_finite() || n.length_squared() < 0.25 {
            recompute_smooth_normals(&mut mesh);
            break;
        }
    }
    apply_auto_uv(&mut mesh, AutoUvProjection::Box, 1.0);
    Ok(mesh)
}

fn feature_preserving_smooth(
    positions: &mut [Vec3],
    indices: &[u32],
    tree: &SdfNode,
    h: f32,
    iters: u32,
) {
    let n = positions.len();
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (tri[0], tri[1], tri[2]);
        for (u, v) in [(a, b), (b, a), (b, c), (c, b), (c, a), (a, c)] {
            let list = &mut adj[u as usize];
            if !list.contains(&v) {
                list.push(v);
            }
        }
    }

    let grad_eps = (h * 0.25).max(1e-4);
    let mut next_pos = vec![Vec3::ZERO; n];

    for _ in 0..iters {
        let cur_normals: Vec<Vec3> = positions
            .par_iter()
            .map(|&p| eval_sdf_normal(tree, p, grad_eps))
            .collect();

        next_pos.par_iter_mut().enumerate().for_each(|(i, out)| {
            let p = positions[i];
            let ni = cur_normals[i];
            let nbrs = &adj[i];
            if nbrs.is_empty() {
                *out = p;
                return;
            }
            let mut w_sum = 0.0f32;
            let mut acc = Vec3::ZERO;
            for &nb in nbrs {
                let align = ni.dot(cur_normals[nb as usize]).clamp(0.0, 1.0);
                let w = align * align;
                acc += positions[nb as usize] * w;
                w_sum += w;
            }
            let smoothed = if w_sum > 1e-4 {
                p.lerp(acc / w_sum, 0.35)
            } else {
                p
            };
            let d = eval_sdf(tree, smoothed);
            let g = eval_sdf_normal(tree, smoothed, grad_eps);
            *out = smoothed - g * d.clamp(-0.5 * h, 0.5 * h);
        });

        positions.copy_from_slice(&next_pos);
    }
}
