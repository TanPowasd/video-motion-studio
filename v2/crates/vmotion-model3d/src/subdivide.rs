//! Surface subdivision algorithms (`Loop` and `CatmullClark`) operating on welded triangle meshes.

use crate::modifiers::{quantize_pos, recompute_smooth_normals};
use crate::schema::SubdivideAlgorithm;
use glam::Vec3;
use std::collections::{BTreeMap, HashMap};
use vmotion_core::{RtMesh, RtVertex};

/// Subdivide a triangle mesh using `Loop` or `CatmullClark` surface smoothing (`1..=3` levels).
pub fn subdivide_mesh(mesh: &RtMesh, algorithm: SubdivideAlgorithm, levels: u32) -> RtMesh {
    let levels = levels.clamp(1, 3);
    let (mut pos, mut uvs, mut tris) = weld_topology(mesh, 1e-4);
    if tris.is_empty() {
        return mesh.clone();
    }

    for _ in 0..levels {
        let (np, nu, nt) = match algorithm {
            SubdivideAlgorithm::Loop => loop_subdivide_step(&pos, &uvs, &tris),
            SubdivideAlgorithm::CatmullClark => catmull_clark_step(&pos, &uvs, &tris),
        };
        pos = np;
        uvs = nu;
        tris = nt;
    }

    let vertices: Vec<RtVertex> = pos
        .into_iter()
        .zip(uvs)
        .map(|(p, uv)| RtVertex::new(p, Vec3::Y, uv[0], uv[1]))
        .collect();
    let mut indices = Vec::with_capacity(tris.len() * 3);
    for [a, b, c] in tris {
        indices.extend_from_slice(&[a, b, c]);
    }
    let mut out = RtMesh::new(mesh.id, mesh.version.wrapping_add(1), vertices, indices);
    recompute_smooth_normals(&mut out);
    out
}

fn weld_topology(mesh: &RtMesh, eps: f32) -> (Vec<Vec3>, Vec<[f32; 2]>, Vec<[u32; 3]>) {
    let mut map: HashMap<[i64; 3], u32> = HashMap::new();
    let mut remap = vec![0u32; mesh.vertices.len()];
    let mut pos = Vec::new();
    let mut uvs = Vec::new();

    for (i, v) in mesh.vertices.iter().enumerate() {
        let p = Vec3::from(v.position);
        let key = quantize_pos(p, eps);
        let id = *map.entry(key).or_insert_with(|| {
            let next = pos.len() as u32;
            pos.push(p);
            uvs.push([v.u, v.v]);
            next
        });
        remap[i] = id;
    }

    let mut tris = Vec::with_capacity(mesh.indices.len() / 3);
    for tri in mesh.indices.chunks_exact(3) {
        let a = remap[tri[0] as usize];
        let b = remap[tri[1] as usize];
        let c = remap[tri[2] as usize];
        if a != b && b != c && c != a {
            tris.push([a, b, c]);
        }
    }
    (pos, uvs, tris)
}

fn loop_subdivide_step(
    pos: &[Vec3],
    uvs: &[[f32; 2]],
    tris: &[[u32; 3]],
) -> (Vec<Vec3>, Vec<[f32; 2]>, Vec<[u32; 3]>) {
    let n_orig = pos.len();
    let mut edges: BTreeMap<(u32, u32), Vec<u32>> = BTreeMap::new();
    let mut neighbors: Vec<Vec<u32>> = vec![Vec::new(); n_orig];

    for &[a, b, c] in tris {
        for (u, v, opp) in [(a, b, c), (b, c, a), (c, a, b)] {
            let key = if u < v { (u, v) } else { (v, u) };
            edges.entry(key).or_default().push(opp);
            if !neighbors[u as usize].contains(&v) {
                neighbors[u as usize].push(v);
            }
            if !neighbors[v as usize].contains(&u) {
                neighbors[v as usize].push(u);
            }
        }
    }

    let mut new_pos = Vec::with_capacity(n_orig + edges.len());
    let mut new_uvs = Vec::with_capacity(n_orig + edges.len());
    for i in 0..n_orig {
        let vi = i as u32;
        let boundary_nbrs: Vec<u32> = neighbors[i]
            .iter()
            .copied()
            .filter(|&nb| {
                let key = if vi < nb { (vi, nb) } else { (nb, vi) };
                edges.get(&key).is_some_and(|opps| opps.len() == 1)
            })
            .collect();
        if boundary_nbrs.len() == 2 {
            new_pos.push(
                pos[i] * 0.75
                    + (pos[boundary_nbrs[0] as usize] + pos[boundary_nbrs[1] as usize]) * 0.125,
            );
        } else {
            let k = neighbors[i].len();
            if k == 0 {
                new_pos.push(pos[i]);
            } else {
                let beta = if k == 3 {
                    3.0 / 16.0
                } else {
                    3.0 / (8.0 * k as f32)
                };
                let sum: Vec3 = neighbors[i].iter().map(|&nb| pos[nb as usize]).sum();
                new_pos.push(pos[i] * (1.0 - k as f32 * beta) + sum * beta);
            }
        }
        new_uvs.push(uvs[i]);
    }

    let mut edge_vert: HashMap<(u32, u32), u32> = HashMap::with_capacity(edges.len());
    for ((u, v), opps) in &edges {
        let p = if opps.len() == 2 {
            (pos[*u as usize] + pos[*v as usize]) * 0.375
                + (pos[opps[0] as usize] + pos[opps[1] as usize]) * 0.125
        } else {
            (pos[*u as usize] + pos[*v as usize]) * 0.5
        };
        let uv = [
            0.5 * (uvs[*u as usize][0] + uvs[*v as usize][0]),
            0.5 * (uvs[*u as usize][1] + uvs[*v as usize][1]),
        ];
        let idx = new_pos.len() as u32;
        new_pos.push(p);
        new_uvs.push(uv);
        edge_vert.insert((*u, *v), idx);
    }

    let mut new_tris = Vec::with_capacity(tris.len() * 4);
    let get_e = |a: u32, b: u32| -> u32 {
        let key = if a < b { (a, b) } else { (b, a) };
        edge_vert[&key]
    };
    for &[a, b, c] in tris {
        let ab = get_e(a, b);
        let bc = get_e(b, c);
        let ca = get_e(c, a);
        new_tris.push([a, ab, ca]);
        new_tris.push([ab, b, bc]);
        new_tris.push([ca, bc, c]);
        new_tris.push([ab, bc, ca]);
    }

    (new_pos, new_uvs, new_tris)
}

fn catmull_clark_step(
    pos: &[Vec3],
    uvs: &[[f32; 2]],
    tris: &[[u32; 3]],
) -> (Vec<Vec3>, Vec<[f32; 2]>, Vec<[u32; 3]>) {
    let n_orig = pos.len();
    let n_faces = tris.len();

    let mut face_pts = Vec::with_capacity(n_faces);
    let mut face_uvs = Vec::with_capacity(n_faces);
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); n_orig];

    for (fi, &[a, b, c]) in tris.iter().enumerate() {
        face_pts.push((pos[a as usize] + pos[b as usize] + pos[c as usize]) / 3.0);
        face_uvs.push([
            (uvs[a as usize][0] + uvs[b as usize][0] + uvs[c as usize][0]) / 3.0,
            (uvs[a as usize][1] + uvs[b as usize][1] + uvs[c as usize][1]) / 3.0,
        ]);
        for vi in [a, b, c] {
            vert_faces[vi as usize].push(fi);
        }
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let key = if u < v { (u, v) } else { (v, u) };
            edges.entry(key).or_default().push(fi);
        }
    }

    let mut vert_edges: Vec<Vec<(u32, u32)>> = vec![Vec::new(); n_orig];
    for &key in edges.keys() {
        vert_edges[key.0 as usize].push(key);
        vert_edges[key.1 as usize].push(key);
    }

    let mut new_pos = Vec::with_capacity(n_orig + n_faces + edges.len());
    let mut new_uvs = Vec::with_capacity(n_orig + n_faces + edges.len());

    for i in 0..n_orig {
        let nf = vert_faces[i].len();
        let ne = vert_edges[i].len();
        if nf >= 3 && nf == ne {
            let avg_f: Vec3 =
                vert_faces[i].iter().map(|&fi| face_pts[fi]).sum::<Vec3>() / nf as f32;
            let avg_e: Vec3 = vert_edges[i]
                .iter()
                .map(|&(u, v)| (pos[u as usize] + pos[v as usize]) * 0.5)
                .sum::<Vec3>()
                / ne as f32;
            let n = nf as f32;
            new_pos.push((avg_f + 2.0 * avg_e + (n - 3.0) * pos[i]) / n);
        } else {
            new_pos.push(pos[i]);
        }
        new_uvs.push(uvs[i]);
    }

    let face_base = new_pos.len() as u32;
    new_pos.extend_from_slice(&face_pts);
    new_uvs.extend_from_slice(&face_uvs);

    let mut edge_vert: HashMap<(u32, u32), u32> = HashMap::with_capacity(edges.len());
    for (&(u, v), adj_faces) in &edges {
        let ep = if adj_faces.len() == 2 {
            (pos[u as usize] + pos[v as usize] + face_pts[adj_faces[0]] + face_pts[adj_faces[1]])
                * 0.25
        } else {
            (pos[u as usize] + pos[v as usize]) * 0.5
        };
        let uv = [
            0.5 * (uvs[u as usize][0] + uvs[v as usize][0]),
            0.5 * (uvs[u as usize][1] + uvs[v as usize][1]),
        ];
        let idx = new_pos.len() as u32;
        new_pos.push(ep);
        new_uvs.push(uv);
        edge_vert.insert((u, v), idx);
    }

    let get_e = |a: u32, b: u32| -> u32 {
        let key = if a < b { (a, b) } else { (b, a) };
        edge_vert[&key]
    };
    let mut new_tris = Vec::with_capacity(n_faces * 6);
    for (fi, &[a, b, c]) in tris.iter().enumerate() {
        let f = face_base + fi as u32;
        let ab = get_e(a, b);
        let bc = get_e(b, c);
        let ca = get_e(c, a);
        new_tris.push([a, ab, f]);
        new_tris.push([a, f, ca]);
        new_tris.push([b, bc, f]);
        new_tris.push([b, f, ab]);
        new_tris.push([c, ca, f]);
        new_tris.push([c, f, bc]);
    }

    (new_pos, new_uvs, new_tris)
}
