//! Model compiler turning declarative `Model3DSpec` into GPU- and GLB-ready `CompiledModel3D`
//! (baked parametric/SDF meshes, morph targets, topologically ordered skeleton, auto-skin weights,
//! and pre-baked deterministic SpringChain physics caches).

use crate::error::{Model3DError, Model3DResult};
use crate::modifiers::{apply_modifiers, mesh_bounds, recompute_smooth_normals, transform_mesh};
use crate::parametric::build_parametric;
use crate::rig_anim::{
    CompiledBone, CompiledSkeleton, SpringBakeCache, bake_spring_chains, compute_auto_skin_weights,
};
use crate::schema::{
    Axis3D, Model3DMaterialSpec, Model3DSpec, MorphTargetMode, MorphTargetSpec, sanitize_finite,
};
use crate::sdf_sculpt::{eval_sdf, eval_sdf_normal, extract_sdf_surface_nets};
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::collections::{BTreeMap, HashMap};
use vmotion_core::{MeshSkinData, MorphTarget3D, RtMesh};

/// Compiled geometry part inside `CompiledModel3D`.
#[derive(Debug, Clone)]
pub struct CompiledPart {
    /// Stable node identifier matching `Model3DNodeSpec::id`.
    pub id: String,
    /// Optional parent part index in `CompiledModel3D::parts`.
    pub parent_index: Option<usize>,
    /// Material index into `CompiledModel3D::materials`.
    pub material_index: usize,
    /// Rest local TRS transform (when unskinned; skinned parts have rest transform baked into model space).
    pub rest_translation: Vec3,
    /// Rest local rotation quaternion.
    pub rest_rotation: Quat,
    /// Rest local scale vector.
    pub rest_scale: Vec3,
    /// Compiled rest-pose triangle mesh (`RtMesh`).
    pub mesh: RtMesh,
    /// Optional per-vertex Top-4 skinning data matching `mesh.vertices.len()`.
    pub skin: Option<MeshSkinData>,
    /// Compiled per-vertex morph targets attached to this part.
    pub morph_targets: Vec<MorphTarget3D>,
    /// Default morph target weights matching `morph_targets.len()`.
    pub morph_default_weights: Vec<f32>,
    /// True if rest transform has already been baked into `mesh` (for skinned meshes).
    pub baked_in_model_space: bool,
}

/// Named material entry in deterministic compiled order.
#[derive(Debug, Clone)]
pub struct CompiledMaterial {
    /// Material key name.
    pub name: String,
    /// Original declarative PBR spec.
    pub spec: Model3DMaterialSpec,
}

/// Fully compiled 3D model ready for real-time pose evaluation, `RasterScene3D` bridging,
/// and lossless glTF 2.0 `.glb` export.
#[derive(Debug, Clone)]
pub struct CompiledModel3D {
    /// Original validated specification.
    pub spec: Model3DSpec,
    /// Deterministic ordered material palette.
    pub materials: Vec<CompiledMaterial>,
    /// Compiled geometry parts in stable order.
    pub parts: Vec<CompiledPart>,
    /// Optional compiled topologically ordered skeleton with inverse bind matrices.
    pub skeleton: Option<CompiledSkeleton>,
    /// Pre-baked deterministic SpringChain rotations per clip (`""` for default rest pose).
    pub spring_bakes: BTreeMap<String, SpringBakeCache>,
}

impl CompiledModel3D {
    /// Find part index by node ID.
    pub fn part_index(&self, id: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.id == id)
    }

    /// Total triangle count across all compiled parts.
    pub fn total_triangles(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.indices.len() / 3).sum()
    }

    /// Total vertex count across all compiled parts.
    pub fn total_vertices(&self) -> usize {
        self.parts.iter().map(|p| p.mesh.vertices.len()).sum()
    }
}

/// Compile a declarative `Model3DSpec` into a validated, skinned, morph-baked, spring-prebaked
/// `CompiledModel3D`.
pub fn compile_model3d(spec: &Model3DSpec) -> Model3DResult<CompiledModel3D> {
    spec.validate()?;

    // 1. Build deterministic material palette (ensure at least 1 default material)
    let mut materials: Vec<CompiledMaterial> = spec
        .materials
        .iter()
        .map(|(k, v)| CompiledMaterial {
            name: k.clone(),
            spec: v.clone(),
        })
        .collect();
    if materials.is_empty() {
        materials.push(CompiledMaterial {
            name: "default".to_owned(),
            spec: Model3DMaterialSpec::default(),
        });
    }
    let mat_lookup: HashMap<&str, usize> = materials
        .iter()
        .enumerate()
        .map(|(i, m)| (m.name.as_str(), i))
        .collect();

    // 2. Compile skeleton topologically if present
    let skeleton = match &spec.skeleton {
        Some(sk) if !sk.bones.is_empty() => Some(compile_skeleton(sk)?),
        _ => None,
    };

    // 3. Precompute node rest local & global matrices
    let node_lookup: HashMap<&str, usize> = spec
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut local_trs: Vec<(Vec3, Quat, Vec3)> = Vec::with_capacity(spec.nodes.len());
    let mut local_mats: Vec<Mat4> = Vec::with_capacity(spec.nodes.len());
    for node in &spec.nodes {
        let t = Vec3::new(
            sanitize_finite(node.position[0], 0.0),
            sanitize_finite(node.position[1], 0.0),
            sanitize_finite(node.position[2], 0.0),
        );
        let r = Quat::from_euler(
            EulerRot::XYZ,
            sanitize_finite(node.rotation[0], 0.0),
            sanitize_finite(node.rotation[1], 0.0),
            sanitize_finite(node.rotation[2], 0.0),
        );
        let s = Vec3::new(
            sanitize_finite(node.scale[0], 1.0),
            sanitize_finite(node.scale[1], 1.0),
            sanitize_finite(node.scale[2], 1.0),
        );
        local_trs.push((t, r, s));
        local_mats.push(Mat4::from_scale_rotation_translation(s, r, t));
    }

    let mut global_mats = vec![Mat4::IDENTITY; spec.nodes.len()];
    for (i, dst) in global_mats.iter_mut().enumerate() {
        let mut chain = Vec::new();
        let mut cur = Some(i);
        let mut hops = 0;
        while let Some(idx) = cur {
            chain.push(idx);
            hops += 1;
            if hops > spec.nodes.len() {
                return Err(Model3DError::InvalidSpec(format!(
                    "node hierarchy cycle involving '{}'",
                    spec.nodes[i].id
                )));
            }
            cur = spec.nodes[idx]
                .parent
                .as_deref()
                .and_then(|pid| node_lookup.get(pid).copied());
        }
        let mut mat = Mat4::IDENTITY;
        for &idx in chain.iter().rev() {
            mat *= local_mats[idx];
        }
        *dst = mat;
    }

    // 4. Build geometry for every node
    let mut parts = Vec::with_capacity(spec.nodes.len());
    for (idx, node) in spec.nodes.iter().enumerate() {
        let mesh_id = stable_mesh_id(&spec.name, &node.id, idx as u64);
        let mut mesh = match (&node.parametric, &node.sdf) {
            (Some(param), _) => build_parametric(mesh_id, param)?,
            (None, Some(sdf)) => extract_sdf_surface_nets(mesh_id, sdf)?,
            (None, None) => {
                // Empty transform group node gets a tiny placeholder only if needed; skip empty geometry cleanly
                RtMesh::new(mesh_id, 1, Vec::new(), Vec::new())
            }
        };

        if !node.modifiers.is_empty() && !mesh.vertices.is_empty() {
            mesh = apply_modifiers(mesh, &node.modifiers)?;
        }

        let has_skin = skeleton.is_some() && !mesh.vertices.is_empty();
        let bake_mat = if has_skin {
            transform_mesh(&mut mesh, global_mats[idx]);
            global_mats[idx]
        } else {
            Mat4::IDENTITY
        };

        let skin = if let Some(skel) = &skeleton {
            if !mesh.vertices.is_empty() {
                let verts =
                    compute_auto_skin_weights(&mesh, skel, node.attach_bone.as_deref())?;
                Some(MeshSkinData {
                    mesh_id: mesh.id,
                    mesh_version: mesh.version,
                    vertices: verts,
                })
            } else {
                None
            }
        } else {
            None
        };

        // Compile any morph targets targeting this node
        let mut morph_targets = Vec::new();
        let mut morph_default_weights = Vec::new();
        for mt in &spec.morph_targets {
            if mt.node_id == node.id && !mesh.vertices.is_empty() {
                morph_targets.push(compile_morph_target(&mesh, mt, bake_mat));
                morph_default_weights
                    .push(sanitize_finite(mt.default_weight, 0.0).clamp(0.0, 1.0));
            }
        }

        let mat_idx = node
            .material
            .as_deref()
            .and_then(|m| mat_lookup.get(m).copied())
            .unwrap_or(0);
        let parent_index = node
            .parent
            .as_deref()
            .and_then(|p| node_lookup.get(p).copied());
        let (t, r, s) = local_trs[idx];

        parts.push(CompiledPart {
            id: node.id.clone(),
            parent_index,
            material_index: mat_idx,
            rest_translation: if has_skin { Vec3::ZERO } else { t },
            rest_rotation: if has_skin { Quat::IDENTITY } else { r },
            rest_scale: if has_skin { Vec3::ONE } else { s },
            mesh,
            skin,
            morph_targets,
            morph_default_weights,
            baked_in_model_space: has_skin,
        });
    }

    // 5. Pre-bake deterministic SpringChain caches for every animation clip (plus rest pose)
    let mut compiled = CompiledModel3D {
        spec: spec.clone(),
        materials,
        parts,
        skeleton,
        spring_bakes: BTreeMap::new(),
    };
    compiled.spring_bakes = bake_spring_chains(&compiled);
    Ok(compiled)
}

fn compile_skeleton(spec: &crate::schema::SkeletonSpec) -> Model3DResult<CompiledSkeleton> {
    // Topological sort (parents always precede children) preserving stable input order
    let mut remaining: Vec<usize> = (0..spec.bones.len()).collect();
    let mut ordered_indices: Vec<usize> = Vec::with_capacity(spec.bones.len());
    let mut resolved_ids: HashMap<&str, usize> = HashMap::new();

    while !remaining.is_empty() {
        let mut progressed = false;
        let mut next_rem = Vec::new();
        for orig_idx in remaining {
            let b = &spec.bones[orig_idx];
            let ready = match b.parent.as_deref() {
                None => true,
                Some(p) => resolved_ids.contains_key(p),
            };
            if ready {
                let new_idx = ordered_indices.len();
                ordered_indices.push(orig_idx);
                resolved_ids.insert(b.id.as_str(), new_idx);
                progressed = true;
            } else {
                next_rem.push(orig_idx);
            }
        }
        if !progressed {
            return Err(Model3DError::InvalidSkeleton(
                "could not topologically order skeleton bones (cycle or missing parent)".into(),
            ));
        }
        remaining = next_rem;
    }

    let mut bones: Vec<CompiledBone> = Vec::with_capacity(ordered_indices.len());
    let mut name_to_index = BTreeMap::new();
    for (new_idx, orig_idx) in ordered_indices.into_iter().enumerate() {
        let b = &spec.bones[orig_idx];
        let head = Vec3::new(
            sanitize_finite(b.head[0], 0.0),
            sanitize_finite(b.head[1], 0.0),
            sanitize_finite(b.head[2], 0.0),
        );
        let tail = Vec3::new(
            sanitize_finite(b.tail[0], 0.0),
            sanitize_finite(b.tail[1], 0.1),
            sanitize_finite(b.tail[2], 0.0),
        );
        let parent = b
            .parent
            .as_deref()
            .and_then(|p| resolved_ids.get(p).copied());
        let parent_head = parent.map(|pi| bones[pi].rest_head).unwrap_or(Vec3::ZERO);
        let rest_local_translation = head - parent_head;
        let length = (tail - head).length().max(1e-4);
        let radius = b
            .radius
            .map(|r| sanitize_finite(r, length * 0.35).abs().max(1e-3))
            .unwrap_or_else(|| (length * 0.35).clamp(0.06, 0.35));

        name_to_index.insert(b.id.clone(), new_idx);
        bones.push(CompiledBone {
            id: b.id.clone(),
            parent,
            rest_head: head,
            rest_tail: tail,
            rest_local_translation,
            length,
            radius,
            inverse_bind_matrix: Mat4::from_translation(-head),
        });
    }

    Ok(CompiledSkeleton {
        bones,
        name_to_index,
        auto_skin: spec.auto_skin.clone(),
    })
}

fn compile_morph_target(
    base_mesh: &RtMesh,
    spec: &MorphTargetSpec,
    bake_mat: Mat4,
) -> MorphTarget3D {
    let vcount = base_mesh.vertices.len();
    let mut pos_deltas = vec![[0.0f32; 3]; vcount];
    let (bmin, bmax) = mesh_bounds(base_mesh);
    let centroid = (bmin + bmax) * 0.5;

    match &spec.mode {
        MorphTargetMode::RadialBulge {
            center,
            radius,
            strength,
        } => {
            let c = bake_mat.transform_point3(Vec3::from(*center));
            let r = sanitize_finite(*radius, 0.25).abs().max(1e-4);
            let st = sanitize_finite(*strength, 0.05);
            for (i, v) in base_mesh.vertices.iter().enumerate() {
                let p = Vec3::from(v.position);
                let diff = p - c;
                let dist = diff.length();
                if dist < r {
                    let t = 1.0 - dist / r;
                    let falloff = t * t * (3.0 - 2.0 * t);
                    let dir = if dist > 1e-5 {
                        diff / dist
                    } else {
                        Vec3::from(v.normal).normalize_or_zero()
                    };
                    pos_deltas[i] = (dir * (st * falloff)).to_array();
                }
            }
        }
        MorphTargetMode::ScaleAxis {
            axis,
            factor,
            center,
            radius,
        } => {
            let ax = bake_mat
                .transform_vector3(Vec3::from(*axis))
                .normalize_or_zero();
            let ax = if ax.length_squared() > 0.25 {
                ax
            } else {
                Vec3::Y
            };
            let f = sanitize_finite(*factor, 0.2);
            let origin = center
                .map(|c| bake_mat.transform_point3(Vec3::from(c)))
                .unwrap_or(centroid);
            let rad = radius.map(|r| sanitize_finite(r, 1.0).abs().max(1e-4));
            for (i, v) in base_mesh.vertices.iter().enumerate() {
                let p = Vec3::from(v.position);
                let rel = p - origin;
                let w = match rad {
                    Some(r) => {
                        let d = rel.length();
                        if d >= r {
                            0.0
                        } else {
                            let t = 1.0 - d / r;
                            t * t * (3.0 - 2.0 * t)
                        }
                    }
                    None => 1.0,
                };
                if w > 0.0 {
                    let proj = rel.dot(ax);
                    pos_deltas[i] = (ax * (proj * f * w)).to_array();
                }
            }
        }
        MorphTargetMode::OffsetRegion {
            center,
            radius,
            offset,
        } => {
            let c = bake_mat.transform_point3(Vec3::from(*center));
            let r = sanitize_finite(*radius, 0.25).abs().max(1e-4);
            let off = bake_mat.transform_vector3(Vec3::from(*offset));
            for (i, v) in base_mesh.vertices.iter().enumerate() {
                let p = Vec3::from(v.position);
                let d = (p - c).length();
                if d < r {
                    let t = 1.0 - d / r;
                    let w = t * t * (3.0 - 2.0 * t);
                    pos_deltas[i] = (off * w).to_array();
                }
            }
        }
        MorphTargetMode::BendRegion {
            axis,
            angle_rad,
            center,
            radius,
        } => {
            let c = bake_mat.transform_point3(Vec3::from(*center));
            let r = sanitize_finite(*radius, 0.0).abs();
            let ang = sanitize_finite(*angle_rad, 0.25);
            let span = (bmax - bmin).max_element().max(1e-4);
            for (i, v) in base_mesh.vertices.iter().enumerate() {
                let p = Vec3::from(v.position);
                let rel = p - c;
                let w = if r > 1e-4 {
                    let d = rel.length();
                    if d >= r {
                        0.0
                    } else {
                        let t = 1.0 - d / r;
                        t * t * (3.0 - 2.0 * t)
                    }
                } else {
                    1.0
                };
                if w > 0.0 {
                    let q = match axis {
                        Axis3D::X => Quat::from_rotation_z(ang * (rel.x / span) * w),
                        Axis3D::Y => Quat::from_rotation_x(ang * (rel.y / span) * w),
                        Axis3D::Z => Quat::from_rotation_y(ang * (rel.z / span) * w),
                    };
                    let moved = c + q * rel;
                    pos_deltas[i] = (moved - p).to_array();
                }
            }
        }
        MorphTargetMode::SdfTarget { tree } => {
            let inv_bake = bake_mat.inverse();
            for (i, v) in base_mesh.vertices.iter().enumerate() {
                let p_world = Vec3::from(v.position);
                let mut q = inv_bake.transform_point3(p_world);
                let orig_q = q;
                for _ in 0..4 {
                    let d = eval_sdf(tree, q);
                    let g = eval_sdf_normal(tree, q, 2e-3);
                    q -= g * d.clamp(-0.15, 0.15);
                }
                let target_world = bake_mat.transform_point3(q);
                let _ = orig_q;
                pos_deltas[i] = (target_world - p_world).to_array();
            }
        }
        MorphTargetMode::VertexDeltas { deltas } => {
            for (i, d) in deltas.iter().take(vcount).enumerate() {
                let dv = bake_mat.transform_vector3(Vec3::new(
                    sanitize_finite(d[0], 0.0),
                    sanitize_finite(d[1], 0.0),
                    sanitize_finite(d[2], 0.0),
                ));
                pos_deltas[i] = dv.to_array();
            }
        }
    }

    // Derive clean per-vertex normal deltas from the deformed mesh
    let mut deformed = base_mesh.clone();
    for (v, d) in deformed.vertices.iter_mut().zip(pos_deltas.iter()) {
        v.position[0] += d[0];
        v.position[1] += d[1];
        v.position[2] += d[2];
    }
    recompute_smooth_normals(&mut deformed);
    let normal_deltas: Vec<[f32; 3]> = deformed
        .vertices
        .iter()
        .zip(base_mesh.vertices.iter())
        .map(|(dv, bv)| {
            [
                dv.normal[0] - bv.normal[0],
                dv.normal[1] - bv.normal[1],
                dv.normal[2] - bv.normal[2],
            ]
        })
        .collect();

    MorphTarget3D {
        name: spec.name.clone(),
        position_deltas: pos_deltas,
        normal_deltas,
    }
}

fn stable_mesh_id(model_name: &str, node_id: &str, idx: u64) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in model_name.as_bytes().iter().chain(b":").chain(node_id.as_bytes()) {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash ^ idx.wrapping_mul(0x9e37_79b9_7f4a_7c15)
}
