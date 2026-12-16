//! Deterministic Skeletal Pose Evaluator, Pre-Baked SpringChain Secondary Physics,
//! Keyframe/Beat Track Evaluation, and `RasterScene3D` GPU Skinning Bridge.

pub use crate::compile::{CompiledMaterial, CompiledModel3D, CompiledPart, compile_model3d};
pub use crate::raster_bridge::{to_raster_scene_3d, to_raster_scene_3d_with_transform};
pub use crate::rig_skin::{
    compute_auto_skin_weights, compute_auto_skin_weights_from_spec, solve_two_bone_ik,
};
use crate::rig_skin::{extract_rotation, safe_rotation_arc, solve_look_at};
use crate::schema::{
    AnimKey3D, AutoSkinSpec, Model3DAnimationSpec, RigConstraintSpec, sanitize_finite,
};
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::f32::consts::TAU;

/// Compiled bone inside topologically sorted `CompiledSkeleton`.
#[derive(Debug, Clone)]
pub struct CompiledBone {
    /// Unique bone identifier.
    pub id: String,
    /// Optional parent bone index (strictly `< self_index`).
    pub parent: Option<usize>,
    /// Model-space rest head position (joint pivot).
    pub rest_head: Vec3,
    /// Model-space rest tail position.
    pub rest_tail: Vec3,
    /// Rest translation relative to parent joint head (`rest_head - parent_rest_head`).
    pub rest_local_translation: Vec3,
    /// Bone rest length (`|rest_tail - rest_head|`).
    pub length: f32,
    /// Capsule influence radius used by auto-skinning.
    pub radius: f32,
    /// Model-space inverse bind matrix (`Mat4::from_translation(-rest_head)`).
    pub inverse_bind_matrix: Mat4,
}

/// Topologically ordered skeletal rig with inverse bind matrices and auto-skin parameters.
#[derive(Debug, Clone)]
pub struct CompiledSkeleton {
    /// Ordered bones (parents always precede children).
    pub bones: Vec<CompiledBone>,
    /// Lookup from bone name to topological index.
    pub name_to_index: BTreeMap<String, usize>,
    /// Auto-skinning kernel settings.
    pub auto_skin: AutoSkinSpec,
}

impl CompiledSkeleton {
    /// Look up bone index by ID.
    #[inline]
    pub fn bone_index(&self, id: &str) -> Option<usize> {
        self.name_to_index.get(id).copied()
    }
}

/// Pre-baked deterministic SpringChain simulation cache for one clip.
#[derive(Debug, Clone)]
pub struct SpringBakeCache {
    /// Sample rate in Hz.
    pub fps: u32,
    /// Clip duration in seconds.
    pub duration_sec: f64,
    /// Whether the clip loops seamlessly.
    pub loop_clip: bool,
    /// Per-bone sampled local rotations indexed by `bone_idx -> frames[frame_idx]`.
    pub bone_rotations: BTreeMap<usize, Vec<Quat>>,
}

/// Local TRS tuple for a single bone or scene node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformTrs {
    /// Local translation.
    pub translation: Vec3,
    /// Local orientation quaternion.
    pub rotation: Quat,
    /// Local scale.
    pub scale: Vec3,
}

impl Default for TransformTrs {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl TransformTrs {
    /// Compose into a column-major `Mat4`.
    #[inline]
    pub fn to_mat4(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}

/// Evaluated deterministic skeletal, node, and morph-target pose at a specific timestamp.
#[derive(Debug, Clone)]
pub struct EvaluatedPose {
    /// Evaluated clip timestamp in seconds (wrapped if looping).
    pub time_sec: f64,
    /// Per-bone local TRS (matching `CompiledSkeleton::bones`).
    pub bone_locals: Vec<TransformTrs>,
    /// Per-bone model-space global matrices.
    pub bone_globals: Vec<Mat4>,
    /// Final GPU skinning palette (`bone_globals[i] * inverse_bind_matrix[i]`).
    pub skin_matrices: Vec<Mat4>,
    /// Per-part local TRS overrides (for unskinned rigid parts).
    pub part_locals: Vec<TransformTrs>,
    /// Per-part model-space global transforms.
    pub part_globals: Vec<Mat4>,
    /// Evaluated morph target weights keyed by morph target name.
    pub morph_weights: BTreeMap<String, f32>,
}

/// Optional runtime overrides (e.g. from `<Model3D ikTargets={...} morphWeights={...} />`).
#[derive(Debug, Clone, Default)]
pub struct PoseOverrides {
    /// Per-IK-constraint world target overrides (`constraint_id -> target`).
    pub ik_targets: BTreeMap<String, Vec3>,
    /// Per-morph-target weight overrides (`morph_name -> weight`).
    pub morph_weights: BTreeMap<String, f32>,
}

/// Evaluate the deterministic pose of a `CompiledModel3D` for `clip_name` at `time_sec`.
pub fn evaluate_pose(
    compiled: &CompiledModel3D,
    clip_name: Option<&str>,
    time_sec: f64,
) -> EvaluatedPose {
    evaluate_pose_with_overrides(compiled, clip_name, time_sec, None)
}

/// Evaluate deterministic pose with optional live IK target / morph weight overrides.
pub fn evaluate_pose_with_overrides(
    compiled: &CompiledModel3D,
    clip_name: Option<&str>,
    time_sec: f64,
    overrides: Option<&PoseOverrides>,
) -> EvaluatedPose {
    let clip = clip_name.and_then(|name| {
        compiled
            .spec
            .animations
            .iter()
            .find(|c| c.name == name)
    });
    let mut pose = evaluate_kinematic_pose(compiled, clip, time_sec, overrides, true);

    if let Some(skel) = &compiled.skeleton {
        let cache_key = clip.map(|c| c.name.as_str()).unwrap_or("");
        if let Some(cache) = compiled.spring_bakes.get(cache_key)
            && !cache.bone_rotations.is_empty()
        {
            apply_spring_bake(
                skel,
                cache,
                pose.time_sec,
                &mut pose.bone_locals,
                &mut pose.bone_globals,
            );
            recompute_skin_palette(skel, &pose.bone_globals, &mut pose.skin_matrices);
        }
    }

    pose
}

fn evaluate_kinematic_pose(
    compiled: &CompiledModel3D,
    clip: Option<&Model3DAnimationSpec>,
    raw_time_sec: f64,
    overrides: Option<&PoseOverrides>,
    solve_constraints: bool,
) -> EvaluatedPose {
    let t_safe = if raw_time_sec.is_finite() {
        raw_time_sec.max(0.0)
    } else {
        0.0
    };
    let time_sec = match clip {
        Some(c) if c.duration_sec > 1e-6 => {
            if c.loop_clip {
                t_safe.rem_euclid(c.duration_sec)
            } else {
                t_safe.clamp(0.0, c.duration_sec)
            }
        }
        _ => t_safe,
    };

    let mut bone_locals: Vec<TransformTrs> = compiled
        .skeleton
        .as_ref()
        .map(|sk| {
            sk.bones
                .iter()
                .map(|b| TransformTrs {
                    translation: b.rest_local_translation,
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                })
                .collect()
        })
        .unwrap_or_default();

    let mut part_locals: Vec<TransformTrs> = compiled
        .parts
        .iter()
        .map(|p| TransformTrs {
            translation: p.rest_translation,
            rotation: p.rest_rotation,
            scale: p.rest_scale,
        })
        .collect();

    let mut morph_weights: BTreeMap<String, f32> = compiled
        .spec
        .morph_targets
        .iter()
        .map(|m| (m.name.clone(), sanitize_finite(m.default_weight, 0.0).clamp(0.0, 1.0)))
        .collect();

    let mut ik_targets: HashMap<String, Vec3> = HashMap::new();
    let mut look_targets: HashMap<String, Vec3> = HashMap::new();
    for c in &compiled.spec.constraints {
        match c {
            RigConstraintSpec::TwoBoneIk { id, target, .. } => {
                ik_targets.insert(id.clone(), Vec3::from(*target));
            }
            RigConstraintSpec::LookAt { id, target, .. } => {
                look_targets.insert(id.clone(), Vec3::from(*target));
            }
            RigConstraintSpec::SpringChain { .. } => {}
        }
    }

    let mut bone_euler_deltas: HashMap<usize, Vec3> = HashMap::new();
    let mut part_euler_deltas: HashMap<usize, Vec3> = HashMap::new();

    if let Some(c) = clip {
        for track in &c.tracks {
            if track.keys.is_empty() {
                continue;
            }
            apply_target_value(
                compiled,
                &track.target,
                sample_track_vec3(&track.keys, time_sec),
                sample_track_scalar(&track.keys, time_sec),
                false,
                &mut bone_locals,
                &mut bone_euler_deltas,
                &mut part_locals,
                &mut part_euler_deltas,
                &mut ik_targets,
                &mut look_targets,
                &mut morph_weights,
            );
        }

        let bpm = c.bpm_sync.unwrap_or(120.0).clamp(20.0, 320.0);
        let beats_per_sec = f64::from(bpm) / 60.0;
        for osc in &c.beat_oscillations {
            let bpc = sanitize_finite(osc.beats_per_cycle, 1.0).abs().max(0.05);
            let phase = sanitize_finite(osc.phase, 0.0);
            let cyc = (time_sec * beats_per_sec / f64::from(bpc) + f64::from(phase)) as f32;
            let s = (cyc * TAU).sin();
            let sharp = sanitize_finite(osc.sharpness, 1.0).clamp(0.5, 4.0);
            let amp = Vec3::from(osc.amplitude) * (s.signum() * s.abs().powf(sharp));
            apply_target_value(
                compiled,
                &osc.target,
                amp,
                amp.x,
                true,
                &mut bone_locals,
                &mut bone_euler_deltas,
                &mut part_locals,
                &mut part_euler_deltas,
                &mut ik_targets,
                &mut look_targets,
                &mut morph_weights,
            );
        }
    }

    if let Some(ov) = overrides {
        for (id, &tgt) in &ov.ik_targets {
            ik_targets.insert(id.clone(), tgt);
        }
        for (name, &w) in &ov.morph_weights {
            morph_weights.insert(name.clone(), sanitize_finite(w, 0.0).clamp(0.0, 1.0));
        }
    }

    for (bi, euler) in bone_euler_deltas {
        bone_locals[bi].rotation = Quat::from_euler(EulerRot::XYZ, euler.x, euler.y, euler.z);
    }
    for (pi, euler) in part_euler_deltas {
        part_locals[pi].rotation =
            compiled.parts[pi].rest_rotation * Quat::from_euler(EulerRot::XYZ, euler.x, euler.y, euler.z);
    }

    let mut bone_globals = vec![Mat4::IDENTITY; bone_locals.len()];
    let mut skin_matrices = vec![Mat4::IDENTITY; bone_locals.len()];
    if let Some(skel) = &compiled.skeleton {
        recompute_fk(skel, &bone_locals, &mut bone_globals);
        if solve_constraints {
            for constraint in &compiled.spec.constraints {
                match constraint {
                    RigConstraintSpec::TwoBoneIk {
                        id,
                        root_bone,
                        mid_bone,
                        end_bone,
                        pole_vector,
                        weight,
                        ..
                    } => {
                        if let (Some(ri), Some(mi), Some(ei), Some(&tgt)) = (
                            skel.bone_index(root_bone),
                            skel.bone_index(mid_bone),
                            skel.bone_index(end_bone),
                            ik_targets.get(id),
                        ) {
                            solve_two_bone_ik(
                                skel,
                                &mut bone_locals,
                                &mut bone_globals,
                                ri,
                                mi,
                                ei,
                                tgt,
                                pole_vector.map(Vec3::from),
                                *weight,
                            );
                        }
                    }
                    RigConstraintSpec::LookAt {
                        id,
                        bone,
                        up_axis,
                        weight,
                        ..
                    } => {
                        if let (Some(bi), Some(&tgt)) =
                            (skel.bone_index(bone), look_targets.get(id))
                        {
                            solve_look_at(
                                skel,
                                &mut bone_locals,
                                &mut bone_globals,
                                bi,
                                tgt,
                                Vec3::from(*up_axis),
                                *weight,
                            );
                        }
                    }
                    RigConstraintSpec::SpringChain { .. } => {}
                }
            }
        }
        recompute_skin_palette(skel, &bone_globals, &mut skin_matrices);
    }

    let mut part_globals = vec![Mat4::IDENTITY; part_locals.len()];
    for (i, dst) in part_globals.iter_mut().enumerate() {
        let mut chain = Vec::new();
        let mut cur = Some(i);
        while let Some(idx) = cur {
            chain.push(idx);
            cur = compiled.parts[idx].parent_index;
        }
        let mut mat = Mat4::IDENTITY;
        for &idx in chain.iter().rev() {
            mat *= part_locals[idx].to_mat4();
        }
        *dst = mat;
    }

    EvaluatedPose {
        time_sec,
        bone_locals,
        bone_globals,
        skin_matrices,
        part_locals,
        part_globals,
        morph_weights,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_target_value(
    compiled: &CompiledModel3D,
    target: &str,
    val_v3: Vec3,
    val_s: f32,
    additive: bool,
    bone_locals: &mut [TransformTrs],
    bone_euler_deltas: &mut HashMap<usize, Vec3>,
    part_locals: &mut [TransformTrs],
    part_euler_deltas: &mut HashMap<usize, Vec3>,
    ik_targets: &mut HashMap<String, Vec3>,
    look_targets: &mut HashMap<String, Vec3>,
    morph_weights: &mut BTreeMap<String, f32>,
) {
    if let Some(rest) = target.strip_prefix("bone:") {
        let Some((bone_id, prop)) = rest.split_once('.') else {
            return;
        };
        let Some(skel) = &compiled.skeleton else {
            return;
        };
        let Some(bi) = skel.bone_index(bone_id) else {
            return;
        };
        match prop {
            "position" | "translation" => {
                if additive {
                    bone_locals[bi].translation += val_v3;
                } else {
                    bone_locals[bi].translation = skel.bones[bi].rest_local_translation + val_v3;
                }
            }
            "rotation" => {
                let entry = bone_euler_deltas.entry(bi).or_insert(Vec3::ZERO);
                if additive { *entry += val_v3; } else { *entry = val_v3; }
            }
            "scale" => {
                if additive {
                    bone_locals[bi].scale += val_v3;
                } else {
                    bone_locals[bi].scale = val_v3.max(Vec3::splat(0.01));
                }
            }
            _ => {}
        }
    } else if let Some(rest) = target.strip_prefix("ik:") {
        let id = rest.strip_suffix(".target").unwrap_or(rest);
        if additive {
            *ik_targets.entry(id.to_owned()).or_insert(Vec3::ZERO) += val_v3;
        } else {
            ik_targets.insert(id.to_owned(), val_v3);
        }
    } else if let Some(rest) = target.strip_prefix("look_at:") {
        let id = rest.strip_suffix(".target").unwrap_or(rest);
        if additive {
            *look_targets.entry(id.to_owned()).or_insert(Vec3::ZERO) += val_v3;
        } else {
            look_targets.insert(id.to_owned(), val_v3);
        }
    } else if let Some(name) = target.strip_prefix("morph:") {
        let entry = morph_weights.entry(name.to_owned()).or_insert(0.0);
        *entry = (if additive { *entry + val_s } else { val_s }).clamp(0.0, 1.0);
    } else if let Some(rest) = target.strip_prefix("node:") {
        let Some((node_id, prop)) = rest.split_once('.') else {
            return;
        };
        let Some(pi) = compiled.part_index(node_id) else {
            return;
        };
        match prop {
            "position" | "translation" => {
                if additive {
                    part_locals[pi].translation += val_v3;
                } else {
                    part_locals[pi].translation = compiled.parts[pi].rest_translation + val_v3;
                }
            }
            "rotation" => {
                let entry = part_euler_deltas.entry(pi).or_insert(Vec3::ZERO);
                if additive { *entry += val_v3; } else { *entry = val_v3; }
            }
            "scale" => {
                if additive {
                    part_locals[pi].scale += val_v3;
                } else {
                    part_locals[pi].scale = val_v3.max(Vec3::splat(0.01));
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn bake_spring_chains(compiled: &CompiledModel3D) -> BTreeMap<String, SpringBakeCache> {
    let mut result = BTreeMap::new();
    let Some(skel) = &compiled.skeleton else {
        return result;
    };
    let chains: Vec<_> = compiled
        .spec
        .constraints
        .iter()
        .filter_map(|c| match c {
            RigConstraintSpec::SpringChain {
                bones,
                stiffness,
                damping,
                gravity,
                prebake_fps,
                ..
            } => Some((bones, *stiffness, *damping, Vec3::from(*gravity), *prebake_fps)),
            _ => None,
        })
        .collect();
    if chains.is_empty() {
        return result;
    }

    let mut targets: Vec<(String, Option<&Model3DAnimationSpec>, f64, bool)> =
        vec![(String::new(), None, 1.0, true)];
    for clip in &compiled.spec.animations {
        targets.push((
            clip.name.clone(),
            Some(clip),
            clip.duration_sec.max(0.05),
            clip.loop_clip,
        ));
    }

    for (key, clip_opt, duration, is_loop) in targets {
        let fps = chains.iter().map(|c| c.4).max().unwrap_or(60).clamp(24, 120);
        let dt = 1.0 / fps as f32;
        let frame_count = ((duration * f64::from(fps)).ceil() as usize).clamp(2, 3600) + 1;
        let warmup_frames = if is_loop { frame_count - 1 } else { 0 };
        let mut bone_rotations: BTreeMap<usize, Vec<Quat>> = BTreeMap::new();

        for &(bone_names, stiffness, damping, gravity, _) in &chains {
            let indices: Vec<usize> = bone_names
                .iter()
                .filter_map(|id| skel.bone_index(id))
                .collect();
            if indices.is_empty() {
                continue;
            }
            let stiff = sanitize_finite(stiffness, 48.0).clamp(1.0, 400.0);
            let damp = sanitize_finite(damping, 7.5).clamp(0.1, 80.0);

            let init_pose = evaluate_kinematic_pose(compiled, clip_opt, 0.0, None, true);
            let mut tip_pos: Vec<Vec3> = indices
                .iter()
                .map(|&bi| {
                    let b = &skel.bones[bi];
                    init_pose.bone_globals[bi].transform_point3(b.rest_tail - b.rest_head)
                })
                .collect();
            let mut tip_vel = vec![Vec3::ZERO; indices.len()];
            let mut recorded: Vec<Vec<Quat>> =
                vec![Vec::with_capacity(frame_count); indices.len()];

            let total_steps = warmup_frames + frame_count;
            for step in 0..total_steps {
                let sample_idx = if is_loop && frame_count > 1 {
                    step % (frame_count - 1)
                } else {
                    step.min(frame_count - 1)
                };
                let t = (sample_idx as f64 / f64::from(fps)).min(duration);
                let kin = evaluate_kinematic_pose(compiled, clip_opt, t, None, true);

                let mut prev_world_rot = skel.bones[indices[0]]
                    .parent
                    .map(|p| extract_rotation(kin.bone_globals[p]))
                    .unwrap_or(Quat::IDENTITY);
                let mut cur_base = kin.bone_globals[indices[0]].w_axis.truncate();

                for (ci, &bi) in indices.iter().enumerate() {
                    let bone = &skel.bones[bi];
                    let rest_vec = bone.rest_tail - bone.rest_head;
                    let len = bone.length;
                    let rest_dir = rest_vec / len;
                    let target_tip = cur_base + prev_world_rot * rest_vec;

                    let acc = (target_tip - tip_pos[ci]) * stiff
                        + gravity * 0.035
                        - tip_vel[ci] * damp;
                    tip_vel[ci] += acc * dt;
                    tip_pos[ci] += tip_vel[ci] * dt;

                    let rel = tip_pos[ci] - cur_base;
                    let dir = if rel.length_squared() > 1e-8 {
                        rel.normalize()
                    } else {
                        (prev_world_rot * rest_dir).normalize()
                    };
                    tip_pos[ci] = cur_base + dir * len;
                    let radial = tip_vel[ci].dot(dir);
                    tip_vel[ci] -= dir * radial;

                    let world_rot = safe_rotation_arc(rest_dir, dir, Vec3::Y);
                    let local_rot = (prev_world_rot.inverse() * world_rot).normalize();
                    if step >= warmup_frames {
                        recorded[ci].push(local_rot);
                    }
                    prev_world_rot = world_rot;
                    cur_base = tip_pos[ci];
                }
            }

            for (ci, &bi) in indices.iter().enumerate() {
                bone_rotations.insert(bi, std::mem::take(&mut recorded[ci]));
            }
        }

        result.insert(
            key,
            SpringBakeCache {
                fps,
                duration_sec: duration,
                loop_clip: is_loop,
                bone_rotations,
            },
        );
    }

    result
}

fn apply_spring_bake(
    skel: &CompiledSkeleton,
    cache: &SpringBakeCache,
    time_sec: f64,
    bone_locals: &mut [TransformTrs],
    bone_globals: &mut [Mat4],
) {
    let f = (time_sec * f64::from(cache.fps)).max(0.0);
    for (&bi, frames) in &cache.bone_rotations {
        if frames.is_empty() || bi >= bone_locals.len() {
            continue;
        }
        let max_idx = frames.len() - 1;
        let i0 = (f.floor() as usize).min(max_idx);
        let i1 = if cache.loop_clip && max_idx > 0 {
            (i0 + 1) % max_idx
        } else {
            (i0 + 1).min(max_idx)
        };
        let frac = (f - f.floor()) as f32;
        bone_locals[bi].rotation = frames[i0].slerp(frames[i1], frac).normalize();
    }
    recompute_fk(skel, bone_locals, bone_globals);
}

pub(crate) fn recompute_fk(skel: &CompiledSkeleton, locals: &[TransformTrs], globals: &mut [Mat4]) {
    for (i, bone) in skel.bones.iter().enumerate() {
        let local_mat = locals[i].to_mat4();
        globals[i] = match bone.parent {
            Some(pi) => globals[pi] * local_mat,
            None => local_mat,
        };
    }
}

fn recompute_skin_palette(skel: &CompiledSkeleton, globals: &[Mat4], out: &mut [Mat4]) {
    for (i, bone) in skel.bones.iter().enumerate() {
        out[i] = globals[i] * bone.inverse_bind_matrix;
    }
}

fn sample_track_scalar(keys: &[AnimKey3D], t: f64) -> f32 {
    if keys.is_empty() {
        return 0.0;
    }
    if keys.len() == 1 || t <= keys[0].t {
        return keys[0].value.as_scalar();
    }
    for w in keys.windows(2) {
        if t <= w[1].t {
            let dt = (w[1].t - w[0].t).max(1e-9);
            let frac = ((t - w[0].t) / dt).clamp(0.0, 1.0) as f32;
            let eased = w[0].ease.to_core().sample(frac);
            let a = w[0].value.as_scalar();
            return a + (w[1].value.as_scalar() - a) * eased;
        }
    }
    keys[keys.len() - 1].value.as_scalar()
}

fn sample_track_vec3(keys: &[AnimKey3D], t: f64) -> Vec3 {
    if keys.is_empty() {
        return Vec3::ZERO;
    }
    if keys.len() == 1 || t <= keys[0].t {
        return keys[0].value.as_vec3();
    }
    for w in keys.windows(2) {
        if t <= w[1].t {
            let dt = (w[1].t - w[0].t).max(1e-9);
            let frac = ((t - w[0].t) / dt).clamp(0.0, 1.0) as f32;
            let eased = w[0].ease.to_core().sample(frac);
            return w[0].value.as_vec3().lerp(w[1].value.as_vec3(), eased);
        }
    }
    keys[keys.len() - 1].value.as_vec3()
}
