//! Bridge from compiled & posed `CompiledModel3D` to `vmotion_core::RasterScene3D`
//! for 4x MSAA + 2048² PCF shadow + GPU linear-blend skinning rendering in `vmotion-gpu`.

use crate::compile::CompiledModel3D;
use crate::rig_anim::{PoseOverrides, evaluate_pose_with_overrides};
use glam::Mat4;
use vmotion_core::{MeshBatch3D, MeshInstance3D, RasterScene3D, apply_morph_targets};

/// Bridge helper converting a compiled & posed `Model3DSpec` straight into `vmotion_core::RasterScene3D`
/// ready for `vmotion-gpu` 4x MSAA + 2048² PCF shadow + GPU linear-blend skinning rendering.
pub fn to_raster_scene_3d(
    compiled: &CompiledModel3D,
    clip_name: Option<&str>,
    time_sec: f64,
) -> RasterScene3D {
    to_raster_scene_3d_with_transform(compiled, clip_name, time_sec, Mat4::IDENTITY, None)
}

/// Extended `RasterScene3D` bridge placing the model at `world_transform` with optional pose overrides.
pub fn to_raster_scene_3d_with_transform(
    compiled: &CompiledModel3D,
    clip_name: Option<&str>,
    time_sec: f64,
    world_transform: Mat4,
    overrides: Option<&PoseOverrides>,
) -> RasterScene3D {
    let pose = evaluate_pose_with_overrides(compiled, clip_name, time_sec, overrides);
    let materials = compiled
        .materials
        .iter()
        .map(|m| m.spec.to_raster_material())
        .collect();
    let mut scene = RasterScene3D {
        materials,
        ..Default::default()
    };

    if !compiled.spec.lights.is_empty() {
        scene.lights = compiled
            .spec
            .lights
            .iter()
            .take(4)
            .map(|l| l.to_scene_light())
            .collect();
    }

    let has_skin = !pose.skin_matrices.is_empty();
    if has_skin {
        scene.bone_matrices = pose
            .skin_matrices
            .iter()
            .map(Mat4::to_cols_array_2d)
            .collect();
    }

    let morph_ver_salt = (pose.time_sec * 1000.0).round() as u64;

    for (pi, part) in compiled.parts.iter().enumerate() {
        if part.mesh.vertices.is_empty() || part.mesh.indices.is_empty() {
            continue;
        }

        let active_mesh = if !part.morph_targets.is_empty() {
            let weights: Vec<f32> = part
                .morph_targets
                .iter()
                .zip(part.morph_default_weights.iter())
                .map(|(mt, &def_w)| pose.morph_weights.get(&mt.name).copied().unwrap_or(def_w))
                .collect();
            if weights.iter().any(|w| w.abs() > 1e-5) {
                apply_morph_targets(
                    &part.mesh,
                    &part.morph_targets,
                    &weights,
                    part.mesh.version.wrapping_add(1).wrapping_add(morph_ver_salt),
                )
            } else {
                part.mesh.clone()
            }
        } else {
            part.mesh.clone()
        };

        let mesh_id = active_mesh.id;
        let mesh_version = active_mesh.version;
        scene.meshes.push(active_mesh);

        let mut inst = if part.baked_in_model_space && has_skin {
            MeshInstance3D::new(world_transform, part.material_index as u32).with_skin_palette(0)
        } else {
            MeshInstance3D::new(world_transform * pose.part_globals[pi], part.material_index as u32)
        };

        if let Some(skin) = &part.skin
            && part.baked_in_model_space
            && has_skin
        {
            let mut skin_copy = skin.clone();
            skin_copy.mesh_version = mesh_version;
            scene.skin_meshes.push(skin_copy);
        } else {
            inst.skin_palette_offset = None;
        }

        scene.batches.push(MeshBatch3D {
            mesh_id,
            mesh_version,
            instances: vec![inst],
        });
    }

    scene
}
