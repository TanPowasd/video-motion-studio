//! Pure-Rust lossless glTF 2.0 Binary (`.glb`) exporter for Blender, Unreal, Unity, and web viewers.
//!
//! Produces strictly compliant glTF 2.0 `.glb` payloads:
//! - 12-byte GLB header + 4-byte space-padded JSON chunk + 4-byte zero-padded BIN chunk
//! - Accessors with exact `min`/`max` bounds on `POSITION`, morph `POSITION` deltas, and animation `input`
//! - `POSITION`, `NORMAL`, `TEXCOORD_0`, `JOINTS_0` (`UNSIGNED_SHORT`), `WEIGHTS_0`, and `targets` morphs
//! - PBR MetallicRoughness materials + `KHR_materials_emissive_strength`, `KHR_materials_transmission`,
//!   `KHR_materials_ior`, and embedded procedural PNG textures
//! - Complete `skins` (`joints` + `inverseBindMatrices`), sampled `animations` (bone TRS + morph weights),
//!   and perspective `cameras`

use crate::compile::CompiledModel3D;
use crate::error::{Model3DError, Model3DResult};
use crate::glb_bin::{BinBuilder, TARGET_ARRAY_BUFFER};
use crate::rig_anim::evaluate_pose;
use crate::schema::sanitize_finite;
use crate::textures::bake_procedural_texture_png;
use glam::{Mat3, Quat, Vec3};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::Path;

const GLB_MAGIC: u32 = 0x4654_6C67; // "glTF"
const GLB_VERSION: u32 = 2;
const CHUNK_JSON: u32 = 0x4E4F_534A; // "JSON"
const CHUNK_BIN: u32 = 0x004E_4942; // "BIN\0"

/// Export a `CompiledModel3D` to a `.glb` file on disk.
pub fn export_glb(compiled: &CompiledModel3D, path: impl AsRef<Path>) -> Model3DResult<usize> {
    let bytes = export_glb_bytes(compiled)?;
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, &bytes)?;
    Ok(bytes.len())
}

/// Serialize a `CompiledModel3D` into lossless glTF 2.0 binary (`.glb`) bytes.
pub fn export_glb_bytes(compiled: &CompiledModel3D) -> Model3DResult<Vec<u8>> {
    let mut b = BinBuilder::new();
    let mut extensions_used: BTreeSet<&'static str> = BTreeSet::new();

    // 1. Materials + embedded procedural PNG textures
    let mut samplers_json: Vec<Value> = Vec::new();
    let mut images_json: Vec<Value> = Vec::new();
    let mut textures_json: Vec<Value> = Vec::new();
    let mut materials_json: Vec<Value> = Vec::with_capacity(compiled.materials.len());

    for mat in &compiled.materials {
        let s = &mat.spec;
        let base = s.base_color.to_hdr();
        let base_factor = [
            base.r.clamp(0.0, 1.0),
            base.g.clamp(0.0, 1.0),
            base.b.clamp(0.0, 1.0),
            base.a.clamp(0.0, 1.0),
        ];

        let mut pbr = Map::new();
        pbr.insert("baseColorFactor".into(), json!(base_factor));
        pbr.insert(
            "metallicFactor".into(),
            json!(sanitize_finite(s.metallic, 0.1).clamp(0.0, 1.0)),
        );
        pbr.insert(
            "roughnessFactor".into(),
            json!(sanitize_finite(s.roughness, 0.4).clamp(0.04, 1.0)),
        );

        if let Some(tex_spec) = &s.procedural_texture {
            let png_bytes = bake_procedural_texture_png(s, tex_spec)?;
            let bv = b.push_bytes(&png_bytes, None);
            if samplers_json.is_empty() {
                samplers_json.push(json!({
                    "magFilter": 9729,
                    "minFilter": 9987,
                    "wrapS": 10497,
                    "wrapT": 10497
                }));
            }
            let img_idx = images_json.len();
            images_json.push(json!({
                "name": format!("{}_albedo", mat.name),
                "bufferView": bv,
                "mimeType": "image/png"
            }));
            let tex_idx = textures_json.len();
            textures_json.push(json!({
                "sampler": 0,
                "source": img_idx
            }));
            pbr.insert("baseColorTexture".into(), json!({ "index": tex_idx }));
        }

        let mut mat_obj = Map::new();
        mat_obj.insert("name".into(), json!(mat.name));
        mat_obj.insert("pbrMetallicRoughness".into(), Value::Object(pbr));
        if s.double_sided {
            mat_obj.insert("doubleSided".into(), json!(true));
        }

        let mut mat_ext = Map::new();
        if let Some(em_spec) = &s.emissive {
            let em = em_spec.to_hdr();
            let raw_str = sanitize_finite(s.emissive_strength, 1.0).max(0.0);
            let peak = em.r.max(em.g).max(em.b).max(0.0);
            if peak > 1e-6 && raw_str > 0.0 {
                let scale_norm = peak.max(1.0);
                let em_factor = [
                    (em.r / scale_norm).clamp(0.0, 1.0),
                    (em.g / scale_norm).clamp(0.0, 1.0),
                    (em.b / scale_norm).clamp(0.0, 1.0),
                ];
                let total_strength = raw_str * scale_norm;
                mat_obj.insert("emissiveFactor".into(), json!(em_factor));
                if (total_strength - 1.0).abs() > 1e-3 {
                    extensions_used.insert("KHR_materials_emissive_strength");
                    mat_ext.insert(
                        "KHR_materials_emissive_strength".into(),
                        json!({ "emissiveStrength": total_strength }),
                    );
                }
            }
        }

        let trans = sanitize_finite(s.transmission, 0.0).clamp(0.0, 1.0);
        if trans > 1e-4 {
            extensions_used.insert("KHR_materials_transmission");
            mat_ext.insert(
                "KHR_materials_transmission".into(),
                json!({ "transmissionFactor": trans }),
            );
        }

        let ior = sanitize_finite(s.ior, 1.5).clamp(1.0, 2.5);
        if trans > 1e-4 || (ior - 1.5).abs() > 1e-3 {
            extensions_used.insert("KHR_materials_ior");
            mat_ext.insert("KHR_materials_ior".into(), json!({ "ior": ior }));
        }

        if !mat_ext.is_empty() {
            mat_obj.insert("extensions".into(), Value::Object(mat_ext));
        }
        materials_json.push(Value::Object(mat_obj));
    }

    // 2. Meshes (attributes, indices, skin JOINTS_0/WEIGHTS_0, morph targets)
    let mut meshes_json: Vec<Value> = Vec::new();
    let mut part_mesh_indices: Vec<Option<usize>> = Vec::with_capacity(compiled.parts.len());

    for part in &compiled.parts {
        if part.mesh.vertices.is_empty() || part.mesh.indices.is_empty() {
            part_mesh_indices.push(None);
            continue;
        }
        let vcount = part.mesh.vertices.len();
        let mut pos_data = Vec::with_capacity(vcount * 3);
        let mut norm_data = Vec::with_capacity(vcount * 3);
        let mut uv_data = Vec::with_capacity(vcount * 2);
        let mut pmin = [f32::INFINITY; 3];
        let mut pmax = [f32::NEG_INFINITY; 3];

        for v in &part.mesh.vertices {
            for k in 0..3 {
                let c = sanitize_finite(v.position[k], 0.0);
                pmin[k] = pmin[k].min(c);
                pmax[k] = pmax[k].max(c);
                pos_data.push(c);
            }
            let n = Vec3::from(v.normal).normalize_or_zero();
            let n = if n.length_squared() > 0.25 { n } else { Vec3::Y };
            norm_data.extend_from_slice(&n.to_array());
            uv_data.push(sanitize_finite(v.u, 0.0));
            uv_data.push(sanitize_finite(v.v, 0.0));
        }

        let pos_acc = b.push_f32_vec3(&pos_data, Some(TARGET_ARRAY_BUFFER), Some((pmin, pmax)));
        let norm_acc = b.push_f32_vec3(&norm_data, Some(TARGET_ARRAY_BUFFER), None);
        let uv_acc = b.push_f32_vec2(&uv_data, Some(TARGET_ARRAY_BUFFER));
        let idx_acc = b.push_u32_indices(&part.mesh.indices);

        let mut attrs = Map::new();
        attrs.insert("POSITION".into(), json!(pos_acc));
        attrs.insert("NORMAL".into(), json!(norm_acc));
        attrs.insert("TEXCOORD_0".into(), json!(uv_acc));

        if let Some(skin) = &part.skin
            && skin.vertices.len() == vcount
        {
            let mut joints_u16 = Vec::with_capacity(vcount * 4);
            let mut weights_f32 = Vec::with_capacity(vcount * 4);
            for sv in &skin.vertices {
                for j in sv.joints {
                    joints_u16.push(j.min(u32::from(u16::MAX)) as u16);
                }
                weights_f32.extend_from_slice(&sv.weights);
            }
            let j_acc = b.push_u16_vec4(&joints_u16, TARGET_ARRAY_BUFFER);
            let w_acc = b.push_f32_vec4(&weights_f32, Some(TARGET_ARRAY_BUFFER));
            attrs.insert("JOINTS_0".into(), json!(j_acc));
            attrs.insert("WEIGHTS_0".into(), json!(w_acc));
        }

        let mut prim = Map::new();
        prim.insert("attributes".into(), Value::Object(attrs));
        prim.insert("indices".into(), json!(idx_acc));
        prim.insert("material".into(), json!(part.material_index));
        prim.insert("mode".into(), json!(4)); // TRIANGLES

        let mut target_names: Vec<String> = Vec::new();
        if !part.morph_targets.is_empty() {
            let mut targets_json = Vec::with_capacity(part.morph_targets.len());
            for mt in &part.morph_targets {
                let mut dpos = Vec::with_capacity(vcount * 3);
                let mut dmin = [f32::INFINITY; 3];
                let mut dmax = [f32::NEG_INFINITY; 3];
                for i in 0..vcount {
                    let d = mt.position_deltas.get(i).copied().unwrap_or([0.0; 3]);
                    for k in 0..3 {
                        let c = sanitize_finite(d[k], 0.0);
                        dmin[k] = dmin[k].min(c);
                        dmax[k] = dmax[k].max(c);
                        dpos.push(c);
                    }
                }
                let dp_acc = b.push_f32_vec3(&dpos, Some(TARGET_ARRAY_BUFFER), Some((dmin, dmax)));
                let mut t_obj = Map::new();
                t_obj.insert("POSITION".into(), json!(dp_acc));

                if mt.normal_deltas.len() == vcount {
                    let mut dnorm = Vec::with_capacity(vcount * 3);
                    for d in &mt.normal_deltas {
                        dnorm.push(sanitize_finite(d[0], 0.0));
                        dnorm.push(sanitize_finite(d[1], 0.0));
                        dnorm.push(sanitize_finite(d[2], 0.0));
                    }
                    let dn_acc = b.push_f32_vec3(&dnorm, Some(TARGET_ARRAY_BUFFER), None);
                    t_obj.insert("NORMAL".into(), json!(dn_acc));
                }
                targets_json.push(Value::Object(t_obj));
                target_names.push(mt.name.clone());
            }
            prim.insert("targets".into(), Value::Array(targets_json));
        }

        let mut mesh_obj = Map::new();
        mesh_obj.insert("name".into(), json!(part.id));
        mesh_obj.insert("primitives".into(), json!([Value::Object(prim)]));
        if !part.morph_default_weights.is_empty() {
            mesh_obj.insert("weights".into(), json!(part.morph_default_weights));
            mesh_obj.insert("extras".into(), json!({ "targetNames": target_names }));
        }
        let mesh_idx = meshes_json.len();
        meshes_json.push(Value::Object(mesh_obj));
        part_mesh_indices.push(Some(mesh_idx));
    }

    // 3. Nodes & Skins (Joint nodes first, then Part nodes, then Camera nodes)
    let mut nodes_json: Vec<Value> = Vec::new();
    let mut scene_roots: Vec<usize> = Vec::new();
    let mut skins_json: Vec<Value> = Vec::new();
    let bone_node_base = 0usize;

    if let Some(skel) = &compiled.skeleton {
        let nb = skel.bones.len();
        let mut bone_children: Vec<Vec<usize>> = vec![Vec::new(); nb];
        let mut root_bones = Vec::new();
        for (i, bone) in skel.bones.iter().enumerate() {
            match bone.parent {
                Some(pi) => bone_children[pi].push(bone_node_base + i),
                None => root_bones.push(bone_node_base + i),
            }
        }
        for (i, bone) in skel.bones.iter().enumerate() {
            let mut n = Map::new();
            n.insert("name".into(), json!(bone.id));
            n.insert(
                "translation".into(),
                json!(bone.rest_local_translation.to_array()),
            );
            n.insert("rotation".into(), json!([0.0f32, 0.0, 0.0, 1.0]));
            n.insert("scale".into(), json!([1.0f32, 1.0, 1.0]));
            if !bone_children[i].is_empty() {
                n.insert("children".into(), json!(bone_children[i]));
            }
            nodes_json.push(Value::Object(n));
        }
        scene_roots.extend(root_bones.iter().copied());

        // Inverse Bind Matrices (MAT4 column-major)
        let mut ibm_floats = Vec::with_capacity(nb * 16);
        for bone in &skel.bones {
            ibm_floats.extend_from_slice(&bone.inverse_bind_matrix.to_cols_array());
        }
        let ibm_acc = b.push_f32_mat4(&ibm_floats);
        let joints: Vec<usize> = (0..nb).map(|i| bone_node_base + i).collect();
        let mut skin_obj = Map::new();
        skin_obj.insert("name".into(), json!(format!("{}_armature", compiled.spec.name)));
        skin_obj.insert("inverseBindMatrices".into(), json!(ibm_acc));
        skin_obj.insert("joints".into(), json!(joints));
        if let Some(&first_root) = root_bones.first() {
            skin_obj.insert("skeleton".into(), json!(first_root));
        }
        skins_json.push(Value::Object(skin_obj));
    }

    let part_node_base = nodes_json.len();
    let mut part_children: Vec<Vec<usize>> = vec![Vec::new(); compiled.parts.len()];
    for (pi, part) in compiled.parts.iter().enumerate() {
        if !part.baked_in_model_space
            && let Some(parent_i) = part.parent_index
        {
            part_children[parent_i].push(part_node_base + pi);
        }
    }
    for (pi, part) in compiled.parts.iter().enumerate() {
        let mut n = Map::new();
        n.insert("name".into(), json!(part.id));
        if let Some(m_idx) = part_mesh_indices[pi] {
            n.insert("mesh".into(), json!(m_idx));
            if part.skin.is_some() && !skins_json.is_empty() {
                n.insert("skin".into(), json!(0));
            }
        }
        if !part.baked_in_model_space {
            n.insert("translation".into(), json!(part.rest_translation.to_array()));
            n.insert("rotation".into(), json!(part.rest_rotation.to_array()));
            n.insert("scale".into(), json!(part.rest_scale.to_array()));
            if !part_children[pi].is_empty() {
                n.insert("children".into(), json!(part_children[pi]));
            }
            if part.parent_index.is_none() {
                scene_roots.push(part_node_base + pi);
            }
        } else {
            scene_roots.push(part_node_base + pi);
        }
        nodes_json.push(Value::Object(n));
    }

    // 4. Cameras
    let mut cameras_json: Vec<Value> = Vec::with_capacity(compiled.spec.cameras.len());
    for cam in &compiled.spec.cameras {
        let yfov = sanitize_finite(cam.fov_y_deg, 45.0)
            .clamp(10.0, 130.0)
            .to_radians();
        let znear = sanitize_finite(cam.near, 0.05).max(1e-3);
        let zfar = sanitize_finite(cam.far, 200.0).max(znear + 1.0);
        let cam_idx = cameras_json.len();
        cameras_json.push(json!({
            "name": cam.name,
            "type": "perspective",
            "perspective": {
                "yfov": yfov,
                "znear": znear,
                "zfar": zfar
            }
        }));

        let eye = Vec3::from(cam.eye);
        let target = Vec3::from(cam.target);
        let forward = (target - eye).normalize_or_zero();
        let rot = if forward.length_squared() > 0.25 {
            let up = if forward.dot(Vec3::Y).abs() > 0.98 {
                Vec3::Z
            } else {
                Vec3::Y
            };
            let right = forward.cross(up).normalize();
            let true_up = right.cross(forward).normalize();
            let basis = Mat3::from_cols(right, true_up, -forward);
            Quat::from_mat3(&basis).normalize()
        } else {
            Quat::IDENTITY
        };
        let trans = eye;

        let node_idx = nodes_json.len();
        nodes_json.push(json!({
            "name": format!("{}_node", cam.name),
            "camera": cam_idx,
            "translation": trans.to_array(),
            "rotation": rot.to_array()
        }));
        scene_roots.push(node_idx);
    }

    // 5. Animations (baked at deterministic 30 Hz across clip duration)
    let mut animations_json: Vec<Value> = Vec::with_capacity(compiled.spec.animations.len());
    for clip in &compiled.spec.animations {
        let dur = clip.duration_sec.max(0.05);
        let sample_count = ((dur * 30.0).ceil() as usize).clamp(2, 600) + 1;
        let mut times: Vec<f32> = Vec::with_capacity(sample_count);
        let mut poses = Vec::with_capacity(sample_count);
        for si in 0..sample_count {
            let frac = si as f64 / (sample_count - 1) as f64;
            let t = frac * dur;
            times.push(t as f32);
            // Sample exact time slightly before end if looping so final key matches smoothly
            let eval_t = if clip.loop_clip && si + 1 == sample_count {
                0.0
            } else {
                t
            };
            poses.push(evaluate_pose(compiled, Some(&clip.name), eval_t));
        }

        let t_min = times[0];
        let t_max = times[times.len() - 1];
        let time_acc = b.push_f32_scalar(&times, Some((t_min, t_max)));

        let mut samplers: Vec<Value> = Vec::new();
        let mut channels: Vec<Value> = Vec::new();

        // Bone TRS channels
        if let Some(skel) = &compiled.skeleton {
            for (bi, bone) in skel.bones.iter().enumerate() {
                let node_idx = bone_node_base + bi;
                let mut t_vals = Vec::with_capacity(sample_count * 3);
                let mut r_vals = Vec::with_capacity(sample_count * 4);
                let mut s_vals = Vec::with_capacity(sample_count * 3);

                let mut t_changed = false;
                let mut r_changed = false;
                let mut s_changed = false;
                let mut prev_q: Option<Quat> = None;

                for pose in &poses {
                    let trs = pose.bone_locals[bi];
                    if trs.translation.distance_squared(bone.rest_local_translation) > 1e-8 {
                        t_changed = true;
                    }
                    let mut q = trs.rotation.normalize();
                    if let Some(pq) = prev_q
                        && pq.dot(q) < 0.0
                    {
                        q = -q;
                    }
                    prev_q = Some(q);
                    if q.dot(Quat::IDENTITY).abs() < 0.999_999 {
                        r_changed = true;
                    }
                    if trs.scale.distance_squared(Vec3::ONE) > 1e-8 {
                        s_changed = true;
                    }
                    t_vals.extend_from_slice(&trs.translation.to_array());
                    r_vals.extend_from_slice(&q.to_array());
                    s_vals.extend_from_slice(&trs.scale.to_array());
                }

                if t_changed {
                    let out_acc = b.push_f32_vec3(&t_vals, None, None);
                    let samp_idx = samplers.len();
                    samplers.push(json!({
                        "input": time_acc,
                        "interpolation": "LINEAR",
                        "output": out_acc
                    }));
                    channels.push(json!({
                        "sampler": samp_idx,
                        "target": { "node": node_idx, "path": "translation" }
                    }));
                }
                if r_changed {
                    let out_acc = b.push_f32_vec4(&r_vals, None);
                    let samp_idx = samplers.len();
                    samplers.push(json!({
                        "input": time_acc,
                        "interpolation": "LINEAR",
                        "output": out_acc
                    }));
                    channels.push(json!({
                        "sampler": samp_idx,
                        "target": { "node": node_idx, "path": "rotation" }
                    }));
                }
                if s_changed {
                    let out_acc = b.push_f32_vec3(&s_vals, None, None);
                    let samp_idx = samplers.len();
                    samplers.push(json!({
                        "input": time_acc,
                        "interpolation": "LINEAR",
                        "output": out_acc
                    }));
                    channels.push(json!({
                        "sampler": samp_idx,
                        "target": { "node": node_idx, "path": "scale" }
                    }));
                }
            }
        }

        // Unskinned node TRS & Morph target weight channels
        for (pi, part) in compiled.parts.iter().enumerate() {
            let node_idx = part_node_base + pi;
            if !part.baked_in_model_space {
                let mut t_vals = Vec::with_capacity(sample_count * 3);
                let mut r_vals = Vec::with_capacity(sample_count * 4);
                let mut t_changed = false;
                let mut r_changed = false;
                let mut prev_q: Option<Quat> = None;

                for pose in &poses {
                    let trs = pose.part_locals[pi];
                    if trs.translation.distance_squared(part.rest_translation) > 1e-8 {
                        t_changed = true;
                    }
                    let mut q = trs.rotation.normalize();
                    if let Some(pq) = prev_q
                        && pq.dot(q) < 0.0
                    {
                        q = -q;
                    }
                    prev_q = Some(q);
                    if q.dot(part.rest_rotation).abs() < 0.999_999 {
                        r_changed = true;
                    }
                    t_vals.extend_from_slice(&trs.translation.to_array());
                    r_vals.extend_from_slice(&q.to_array());
                }
                if t_changed {
                    let out_acc = b.push_f32_vec3(&t_vals, None, None);
                    let samp_idx = samplers.len();
                    samplers.push(json!({ "input": time_acc, "interpolation": "LINEAR", "output": out_acc }));
                    channels.push(json!({ "sampler": samp_idx, "target": { "node": node_idx, "path": "translation" } }));
                }
                if r_changed {
                    let out_acc = b.push_f32_vec4(&r_vals, None);
                    let samp_idx = samplers.len();
                    samplers.push(json!({ "input": time_acc, "interpolation": "LINEAR", "output": out_acc }));
                    channels.push(json!({ "sampler": samp_idx, "target": { "node": node_idx, "path": "rotation" } }));
                }
            }

            if !part.morph_targets.is_empty() {
                let mut w_vals = Vec::with_capacity(sample_count * part.morph_targets.len());
                let mut any_varying = false;
                for pose in &poses {
                    for (mi, mt) in part.morph_targets.iter().enumerate() {
                        let def_w = part.morph_default_weights[mi];
                        let w = pose.morph_weights.get(&mt.name).copied().unwrap_or(def_w);
                        if (w - def_w).abs() > 1e-5 || w.abs() > 1e-5 {
                            any_varying = true;
                        }
                        w_vals.push(w);
                    }
                }
                if any_varying {
                    let out_acc = b.push_f32_scalar(&w_vals, None);
                    let samp_idx = samplers.len();
                    samplers.push(json!({
                        "input": time_acc,
                        "interpolation": "LINEAR",
                        "output": out_acc
                    }));
                    channels.push(json!({
                        "sampler": samp_idx,
                        "target": { "node": node_idx, "path": "weights" }
                    }));
                }
            }
        }

        if !channels.is_empty() {
            animations_json.push(json!({
                "name": clip.name,
                "channels": channels,
                "samplers": samplers
            }));
        }
    }

    // 6. Assemble root glTF 2.0 document
    let BinBuilder {
        data: mut bin_bytes,
        buffer_views,
        accessors,
    } = b;
    while !bin_bytes.len().is_multiple_of(4) {
        bin_bytes.push(0);
    }

    let mut root = Map::new();
    root.insert(
        "asset".into(),
        json!({
            "version": "2.0",
            "generator": format!("vmotion-model3d {}", env!("CARGO_PKG_VERSION"))
        }),
    );
    if !extensions_used.is_empty() {
        let exts: Vec<&str> = extensions_used.into_iter().collect();
        root.insert("extensionsUsed".into(), json!(exts));
    }
    root.insert("scene".into(), json!(0));
    root.insert(
        "scenes".into(),
        json!([{ "name": compiled.spec.name, "nodes": scene_roots }]),
    );
    root.insert("nodes".into(), Value::Array(nodes_json));
    if !meshes_json.is_empty() {
        root.insert("meshes".into(), Value::Array(meshes_json));
    }
    if !materials_json.is_empty() {
        root.insert("materials".into(), Value::Array(materials_json));
    }
    if !textures_json.is_empty() {
        root.insert("textures".into(), Value::Array(textures_json));
    }
    if !images_json.is_empty() {
        root.insert("images".into(), Value::Array(images_json));
    }
    if !samplers_json.is_empty() {
        root.insert("samplers".into(), Value::Array(samplers_json));
    }
    if !skins_json.is_empty() {
        root.insert("skins".into(), Value::Array(skins_json));
    }
    if !cameras_json.is_empty() {
        root.insert("cameras".into(), Value::Array(cameras_json));
    }
    if !animations_json.is_empty() {
        root.insert("animations".into(), Value::Array(animations_json));
    }
    root.insert("accessors".into(), Value::Array(accessors));
    root.insert("bufferViews".into(), Value::Array(buffer_views));
    root.insert("buffers".into(), json!([{ "byteLength": bin_bytes.len() }]));

    let mut json_bytes = serde_json::to_vec(&Value::Object(root))?;
    while !json_bytes.len().is_multiple_of(4) {
        json_bytes.push(b' ');
    }

    let total_len = 12 + 8 + json_bytes.len() + 8 + bin_bytes.len();
    let total_u32 = u32::try_from(total_len)
        .map_err(|_| Model3DError::GlbExport("GLB exceeds 4GB u32 limit".into()))?;

    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    glb.extend_from_slice(&GLB_VERSION.to_le_bytes());
    glb.extend_from_slice(&total_u32.to_le_bytes());

    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    glb.extend_from_slice(&json_bytes);

    glb.extend_from_slice(&(bin_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    glb.extend_from_slice(&bin_bytes);

    Ok(glb)
}
