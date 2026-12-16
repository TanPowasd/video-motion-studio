//! Automatic capsule-distance skinning weights, analytic 2-Bone IK, and Look-At constraint solvers.

use crate::error::{Model3DError, Model3DResult};
use crate::rig_anim::{CompiledSkeleton, TransformTrs, recompute_fk};
use crate::schema::{AutoSkinMethod, SkeletonSpec, sanitize_finite};
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use vmotion_core::{RtMesh, SkinnedVertexExt};

/// Automatically compute normalized Top-4 capsule-distance / heat skinning weights for every
/// vertex of `mesh` against a `CompiledSkeleton`.
///
/// Guarantees:
/// - Every vertex has `sum(weights) == 1.0` within `1e-5`,
/// - Zero NaN/Inf/negative weights,
/// - Valid bone indices `< skeleton.bones.len()`.
pub fn compute_auto_skin_weights(
    mesh: &RtMesh,
    skeleton: &CompiledSkeleton,
    attach_bone: Option<&str>,
) -> Model3DResult<Vec<SkinnedVertexExt>> {
    if skeleton.bones.is_empty() {
        return Err(Model3DError::InvalidSkeleton(
            "cannot compute auto-skin weights for empty skeleton".into(),
        ));
    }
    if let Some(name) = attach_bone {
        let Some(bi) = skeleton.bone_index(name) else {
            return Err(Model3DError::UnknownBone(name.to_owned()));
        };
        return Ok(vec![SkinnedVertexExt::rigid(bi as u16); mesh.vertices.len()]);
    }

    let max_inf = skeleton.auto_skin.max_influences.clamp(1, 4) as usize;
    let falloff = sanitize_finite(skeleton.auto_skin.falloff, 3.5).clamp(0.5, 16.0);
    let method = skeleton.auto_skin.method;

    let mut out = Vec::with_capacity(mesh.vertices.len());
    let mut scores: Vec<(f32, u16)> = Vec::with_capacity(skeleton.bones.len());

    for v in &mesh.vertices {
        let p = Vec3::from(v.position);
        scores.clear();
        let mut closest_bone: u16 = 0;
        let mut closest_dist = f32::INFINITY;

        for (bi, bone) in skeleton.bones.iter().enumerate() {
            let ab = bone.rest_tail - bone.rest_head;
            let ab_sq = ab.length_squared();
            let t = if ab_sq > 1e-8 {
                ((p - bone.rest_head).dot(ab) / ab_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let closest = bone.rest_head + ab * t;
            let dist = (p - closest).length();
            if dist < closest_dist {
                closest_dist = dist;
                closest_bone = bi as u16;
            }
            let r = bone.radius.max(1e-3);
            let w = match method {
                AutoSkinMethod::CapsuleHeat => (-(falloff * (dist / r)).min(45.0)).exp(),
                AutoSkinMethod::DistanceFalloff => {
                    let denom = (dist + 0.05 * r).powf(falloff.clamp(1.0, 8.0));
                    if denom > 1e-12 { 1.0 / denom } else { 1e6 }
                }
            };
            if w.is_finite() && w > 0.0 {
                scores.push((w, bi as u16));
            }
        }

        scores.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));

        let mut joints = [0u16; 4];
        let mut weights = [0.0f32; 4];
        let mut sum = 0.0f32;
        for (slot, &(w, bi)) in scores.iter().take(max_inf).enumerate() {
            joints[slot] = bi;
            weights[slot] = w;
            sum += w;
        }

        if sum > 1e-10 && sum.is_finite() {
            let inv = 1.0 / sum;
            for w in &mut weights {
                *w *= inv;
            }
            out.push(SkinnedVertexExt::from_u16(joints, weights));
        } else {
            out.push(SkinnedVertexExt::rigid(closest_bone));
        }
    }

    Ok(out)
}

/// Convenience wrapper computing auto-skin weights directly from a raw `SkeletonSpec`.
pub fn compute_auto_skin_weights_from_spec(
    mesh: &RtMesh,
    spec: &SkeletonSpec,
    attach_bone: Option<&str>,
) -> Model3DResult<Vec<SkinnedVertexExt>> {
    let dummy = crate::schema::Model3DSpec {
        version: 1,
        name: "skin_helper".into(),
        materials: BTreeMap::new(),
        nodes: vec![crate::schema::Model3DNodeSpec {
            id: "dummy".into(),
            parent: None,
            material: None,
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
            parametric: None,
            modifiers: Vec::new(),
            sdf: None,
            attach_bone: None,
        }],
        skeleton: Some(spec.clone()),
        constraints: Vec::new(),
        morph_targets: Vec::new(),
        animations: Vec::new(),
        cameras: Vec::new(),
        lights: Vec::new(),
    };
    let compiled = crate::compile::compile_model3d(&dummy)?;
    let skel = compiled
        .skeleton
        .as_ref()
        .ok_or_else(|| Model3DError::InvalidSkeleton("empty skeleton".into()))?;
    compute_auto_skin_weights(mesh, skel, attach_bone)
}

/// Analytic Law-of-Cosines 2-Bone Inverse Kinematics solver.
#[allow(clippy::too_many_arguments)]
pub fn solve_two_bone_ik(
    skeleton: &CompiledSkeleton,
    bone_locals: &mut [TransformTrs],
    bone_globals: &mut [Mat4],
    root_idx: usize,
    mid_idx: usize,
    end_idx: usize,
    target: Vec3,
    pole_vector: Option<Vec3>,
    weight: f32,
) {
    let w = sanitize_finite(weight, 1.0).clamp(0.0, 1.0);
    if w <= 1e-5 {
        return;
    }

    let p_root = bone_globals[root_idx].w_axis.truncate();
    let p_mid = bone_globals[mid_idx].w_axis.truncate();
    let p_end = bone_globals[end_idx].w_axis.truncate();

    let l1 = (p_mid - p_root).length();
    let l2 = (p_end - p_mid).length();
    if l1 < 1e-5 || l2 < 1e-5 {
        return;
    }

    let to_target = target - p_root;
    let raw_dist = to_target.length();
    if raw_dist < 1e-6 {
        return;
    }

    let dist = raw_dist.clamp((l1 - l2).abs() + 1e-4, (l1 + l2) - 1e-4);
    let dir = to_target / raw_dist;
    let clamped_target = p_root + dir * dist;

    let cos_alpha = ((l1 * l1 + dist * dist - l2 * l2) / (2.0 * l1 * dist)).clamp(-1.0, 1.0);
    let sin_alpha = (1.0 - cos_alpha * cos_alpha).max(0.0).sqrt();

    let pole_hint = pole_vector
        .map(|pv| pv - p_root)
        .unwrap_or_else(|| p_mid - p_root);
    let mut bend_dir = pole_hint - dir * pole_hint.dot(dir);
    if bend_dir.length_squared() < 1e-8 {
        let fallback_cur = (p_mid - p_root) - dir * (p_mid - p_root).dot(dir);
        bend_dir = if fallback_cur.length_squared() > 1e-8 {
            fallback_cur
        } else if dir.dot(Vec3::Z).abs() < 0.9 {
            dir.cross(Vec3::Z)
        } else {
            dir.cross(Vec3::X)
        };
    }
    bend_dir = bend_dir.normalize();

    let desired_mid = p_root + dir * (l1 * cos_alpha) + bend_dir * (l1 * sin_alpha);

    let cur_upper = (p_mid - p_root).normalize_or_zero();
    let want_upper = (desired_mid - p_root).normalize_or_zero();
    if cur_upper.length_squared() > 0.5 && want_upper.length_squared() > 0.5 {
        let delta_world = safe_rotation_arc(cur_upper, want_upper, bend_dir);
        let parent_rot = parent_global_rot(skeleton, bone_globals, root_idx);
        let cur_world_rot = extract_rotation(bone_globals[root_idx]);
        let want_local = (parent_rot.inverse() * (delta_world * cur_world_rot)).normalize();
        bone_locals[root_idx].rotation = bone_locals[root_idx]
            .rotation
            .slerp(want_local, w)
            .normalize();
        recompute_fk(skeleton, bone_locals, bone_globals);
    }

    let new_mid = bone_globals[mid_idx].w_axis.truncate();
    let new_end = bone_globals[end_idx].w_axis.truncate();
    let cur_lower = (new_end - new_mid).normalize_or_zero();
    let want_lower = (clamped_target - new_mid).normalize_or_zero();
    if cur_lower.length_squared() > 0.5 && want_lower.length_squared() > 0.5 {
        let delta_world = safe_rotation_arc(cur_lower, want_lower, bend_dir);
        let parent_rot = parent_global_rot(skeleton, bone_globals, mid_idx);
        let cur_world_rot = extract_rotation(bone_globals[mid_idx]);
        let want_local = (parent_rot.inverse() * (delta_world * cur_world_rot)).normalize();
        bone_locals[mid_idx].rotation = bone_locals[mid_idx]
            .rotation
            .slerp(want_local, w)
            .normalize();
        recompute_fk(skeleton, bone_locals, bone_globals);
    }
}

pub(crate) fn solve_look_at(
    skeleton: &CompiledSkeleton,
    bone_locals: &mut [TransformTrs],
    bone_globals: &mut [Mat4],
    bone_idx: usize,
    target: Vec3,
    up_axis: Vec3,
    weight: f32,
) {
    let w = sanitize_finite(weight, 1.0).clamp(0.0, 1.0);
    if w <= 1e-5 {
        return;
    }
    let pos = bone_globals[bone_idx].w_axis.truncate();
    let to_tgt = (target - pos).normalize_or_zero();
    if to_tgt.length_squared() < 0.25 {
        return;
    }
    let up = up_axis.normalize_or_zero();
    let up = if up.length_squared() > 0.25 { up } else { Vec3::Y };

    let rest_dir = (skeleton.bones[bone_idx].rest_tail - skeleton.bones[bone_idx].rest_head)
        .normalize_or_zero();
    let local_aim = if rest_dir.dot(up).abs() > 0.92 || rest_dir.length_squared() < 0.25 {
        Vec3::Z
    } else {
        rest_dir
    };

    let cur_world_rot = extract_rotation(bone_globals[bone_idx]);
    let cur_aim = (cur_world_rot * local_aim).normalize();
    let delta_world = safe_rotation_arc(cur_aim, to_tgt, up);
    let parent_rot = parent_global_rot(skeleton, bone_globals, bone_idx);
    let want_local = (parent_rot.inverse() * (delta_world * cur_world_rot)).normalize();
    bone_locals[bone_idx].rotation = bone_locals[bone_idx]
        .rotation
        .slerp(want_local, w)
        .normalize();
    recompute_fk(skeleton, bone_locals, bone_globals);
}

pub(crate) fn parent_global_rot(skel: &CompiledSkeleton, globals: &[Mat4], bone_idx: usize) -> Quat {
    match skel.bones[bone_idx].parent {
        Some(pi) => extract_rotation(globals[pi]),
        None => Quat::IDENTITY,
    }
}

pub(crate) fn extract_rotation(m: Mat4) -> Quat {
    let (_, r, _) = m.to_scale_rotation_translation();
    if r.is_finite() && r.length_squared() > 0.25 {
        r.normalize()
    } else {
        Quat::IDENTITY
    }
}

pub(crate) fn safe_rotation_arc(from: Vec3, to: Vec3, fallback_axis: Vec3) -> Quat {
    let d = from.dot(to).clamp(-1.0, 1.0);
    if d < -0.9995 {
        let ax = if fallback_axis.length_squared() > 0.25
            && fallback_axis.cross(from).length_squared() > 1e-4
        {
            fallback_axis.normalize()
        } else if from.dot(Vec3::X).abs() < 0.9 {
            from.cross(Vec3::X).normalize()
        } else {
            from.cross(Vec3::Y).normalize()
        };
        Quat::from_axis_angle(ax, std::f32::consts::PI)
    } else {
        Quat::from_rotation_arc(from, to)
    }
}
