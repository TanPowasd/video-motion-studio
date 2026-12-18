//! Comprehensive verification suite for `vmotion-model3d`:
//! - Parametric builders & modifier stack (valid finite CCW meshes, positive volume, unit normals)
//! - Smooth SDF sculpting & Surface Nets manifold verification (watertight, unit normals, zero NaN)
//! - Auto-skinning weight normalization, analytic 2-Bone IK precision, deterministic SpringChain seeks
//! - `RasterScene3D` bridge verification
//! - Strict glTF 2.0 `.glb` roundtrip validation via `gltf::Gltf::from_slice` & `gltf::import_slice`
//! - Blender 4.x import script generation & negative input zero-panic validation

use glam::Vec3;
use std::collections::HashMap;
use std::f32::consts::TAU;
use vmotion_core::RtMesh;
use vmotion_model3d::{
    AutoSkinMethod, AutoSkinSpec, AutoUvProjection, Axis3D, BoneSpec, MeshModifierSpec,
    Model3DError, Model3DSpec, ParametricGeometrySpec, PrimitiveShape3D, SdfNode, SdfVolumeSpec,
    SkeletonSpec, SubdivideAlgorithm, apply_auto_uv, apply_modifiers, build_extrude_2d,
    build_lathe, build_loft_sweep, build_parametric, build_primitive,
    compact_model3d_schema_guide, compile_model3d, compute_auto_skin_weights,
    compute_auto_skin_weights_from_spec, evaluate_pose, export_glb_bytes,
    extract_sdf_surface_nets, generate_blender_import_script, signed_mesh_volume,
    solve_two_bone_ik, starter_mecha_bot_model, subdivide_mesh, to_raster_scene_3d,
};

fn assert_valid_mesh(mesh: &RtMesh, label: &str, expect_positive_volume: bool) {
    assert!(!mesh.vertices.is_empty(), "{label}: empty vertices");
    assert!(!mesh.indices.is_empty(), "{label}: empty indices");
    assert_eq!(mesh.indices.len() % 3, 0, "{label}: indices not multiple of 3");

    for (i, v) in mesh.vertices.iter().enumerate() {
        let p = Vec3::from(v.position);
        let n = Vec3::from(v.normal);
        assert!(p.is_finite(), "{label}: non-finite pos at vert {i}");
        assert!(n.is_finite(), "{label}: non-finite normal at vert {i}");
        assert!(
            v.u.is_finite() && v.v.is_finite(),
            "{label}: non-finite UV at vert {i}"
        );
        let nlen = n.length();
        assert!(
            (nlen - 1.0).abs() < 1e-2,
            "{label}: non-unit normal len={nlen} at vert {i}"
        );
    }

    let mut non_degen = 0usize;
    for tri in mesh.indices.chunks_exact(3) {
        let i0 = tri[0] as usize;
        let i1 = tri[1] as usize;
        let i2 = tri[2] as usize;
        assert!(i0 < mesh.vertices.len() && i1 < mesh.vertices.len() && i2 < mesh.vertices.len());
        let p0 = Vec3::from(mesh.vertices[i0].position);
        let p1 = Vec3::from(mesh.vertices[i1].position);
        let p2 = Vec3::from(mesh.vertices[i2].position);
        let cross = (p1 - p0).cross(p2 - p0);
        if cross.length_squared() > 1e-12 {
            non_degen += 1;
        }
    }
    assert!(non_degen > 0, "{label}: all triangles degenerate");

    if expect_positive_volume {
        let vol = signed_mesh_volume(mesh);
        assert!(
            vol > 1e-5,
            "{label}: expected positive outward CCW volume, got {vol}"
        );
    }
}

#[test]
fn parametric_builders_and_modifiers_produce_valid_outward_ccw_meshes() {
    // 1. Extrude2D (SVG d + multi-segment bevel)
    let svg_ext = build_extrude_2d(
        1,
        Some("M -0.4 -0.3 L 0.4 -0.3 L 0.5 0.1 L 0.0 0.45 L -0.5 0.1 Z"),
        None,
        0.3,
        0.04,
        3,
        true,
    )
    .expect("svg extrude");
    assert_valid_mesh(&svg_ext, "extrude_2d_svg", true);

    // Concave L-shape contour extrusion
    let concave = build_extrude_2d(
        2,
        None,
        Some(&[
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 0.3],
            [0.3, 0.3],
            [0.3, 1.0],
            [0.0, 1.0],
        ]),
        0.25,
        0.02,
        2,
        true,
    )
    .expect("concave extrude");
    assert_valid_mesh(&concave, "extrude_2d_concave", true);

    // 2. Lathe
    let lathe = build_lathe(
        3,
        &[
            [0.0, -0.5],
            [0.35, -0.5],
            [0.42, -0.2],
            [0.25, 0.25],
            [0.30, 0.5],
            [0.0, 0.5],
        ],
        28,
        TAU,
    )
    .expect("lathe");
    assert_valid_mesh(&lathe, "lathe", true);

    // 3. LoftSweep (3D Catmull-Rom spine + twist & scale curves)
    let loft = build_loft_sweep(
        4,
        &[
            [0.0, 0.0, 0.0],
            [0.3, 0.5, 0.2],
            [0.1, 1.0, 0.6],
            [-0.2, 1.5, 0.4],
        ],
        &[[-0.12, -0.08], [0.12, -0.08], [0.12, 0.08], [-0.12, 0.08]],
        24,
        1.2,
        1.0,
        0.5,
        Some(&[[0.0, 1.0], [0.5, 1.3], [1.0, 0.45]]),
        Some(&[[0.0, 0.0], [1.0, 1.4]]),
        false,
        true,
    )
    .expect("loft_sweep");
    assert_valid_mesh(&loft, "loft_sweep", true);

    // 4. All built-in primitives
    for (idx, shape) in [
        PrimitiveShape3D::Box,
        PrimitiveShape3D::BeveledBox,
        PrimitiveShape3D::Sphere,
        PrimitiveShape3D::Cylinder,
        PrimitiveShape3D::Cone,
        PrimitiveShape3D::Torus,
        PrimitiveShape3D::Capsule,
        PrimitiveShape3D::Geodesic,
    ]
    .into_iter()
    .enumerate()
    {
        let m = build_primitive(10 + idx as u64, shape, None, None, None, None, None, None)
            .expect("primitive");
        assert_valid_mesh(&m, &format!("primitive_{shape:?}"), true);
    }

    // 5. Subdivision (Loop + CatmullClark)
    let base_box = build_parametric(
        20,
        &ParametricGeometrySpec::Primitive {
            shape: PrimitiveShape3D::Box,
            size: Some([1.0, 1.0, 1.0]),
            radius: None,
            radius_minor: None,
            height: None,
            bevel: None,
            segments: None,
        },
    )
    .unwrap();
    let loop_sub = subdivide_mesh(&base_box, SubdivideAlgorithm::Loop, 2);
    assert!(loop_sub.indices.len() > base_box.indices.len() * 8);
    assert_valid_mesh(&loop_sub, "subdivide_loop", true);

    let cc_sub = subdivide_mesh(&base_box, SubdivideAlgorithm::CatmullClark, 1);
    assert!(cc_sub.indices.len() > base_box.indices.len() * 4);
    assert_valid_mesh(&cc_sub, "subdivide_catmull_clark", true);

    // 6. Full modifier stack (Mirror, LinearArray, PolarArray, Taper, Bend, Twist, Crease, AutoUV)
    let modified = apply_modifiers(
        base_box.clone(),
        &[
            MeshModifierSpec::Taper {
                axis: Axis3D::Y,
                factor: -0.35,
            },
            MeshModifierSpec::Twist {
                axis: Axis3D::Y,
                angle_rad: 0.65,
            },
            MeshModifierSpec::Bend {
                axis: Axis3D::Y,
                angle_rad: 0.45,
            },
            MeshModifierSpec::Mirror {
                axis: Axis3D::X,
                offset: 0.8,
                merge_threshold: 1e-4,
            },
            MeshModifierSpec::Crease { angle_deg: 40.0 },
            MeshModifierSpec::AutoUv {
                projection: AutoUvProjection::Cylindrical,
                scale: 1.5,
            },
        ],
    )
    .expect("modifier stack");
    assert_valid_mesh(&modified, "modifier_stack", true);

    let mut sph_uv = base_box.clone();
    apply_auto_uv(&mut sph_uv, AutoUvProjection::Spherical, 1.0);
    assert_valid_mesh(&sph_uv, "auto_uv_spherical", true);

    let arr = apply_modifiers(
        base_box,
        &[
            MeshModifierSpec::LinearArray {
                count: 3,
                offset: [1.5, 0.0, 0.0],
                rotation_step: Some([0.0, 0.2, 0.0]),
                scale_step: Some([0.0, 0.1, 0.0]),
            },
            MeshModifierSpec::PolarArray {
                count: 4,
                axis: Axis3D::Y,
                radius: 2.0,
                sweep_rad: TAU,
            },
        ],
    )
    .expect("arrays");
    assert_valid_mesh(&arr, "linear_polar_array", true);
}

#[test]
fn sdf_sculpt_smooth_union_and_subtract_extracts_clean_watertight_manifold() {
    let sculpt = SdfVolumeSpec {
        tree: SdfNode::SmoothSubtract {
            k: 0.04,
            children: vec![
                SdfNode::SmoothUnion {
                    k: 0.10,
                    children: vec![
                        SdfNode::RoundBox {
                            half: [0.42, 0.42, 0.42],
                            radius: 0.10,
                            center: [0.0, 0.0, 0.0],
                        },
                        SdfNode::Sphere {
                            radius: 0.32,
                            center: [0.0, 0.46, 0.0],
                        },
                    ],
                },
                SdfNode::Cylinder {
                    radius: 0.18,
                    height: 1.2,
                    center: [0.0, 0.0, 0.42],
                },
            ],
        },
        resolution: 48,
        bounds: None,
        smooth_iters: 2,
    };

    let mesh = extract_sdf_surface_nets(99, &sculpt).expect("surface nets extraction");
    assert_valid_mesh(&mesh, "sdf_smooth_bool", true);

    // Verify watertight 2-manifold property: every undirected edge is shared by exactly 2 triangles!
    let mut edge_counts: HashMap<(u32, u32), u32> = HashMap::new();
    for tri in mesh.indices.chunks_exact(3) {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let key = if a < b { (a, b) } else { (b, a) };
            *edge_counts.entry(key).or_insert(0) += 1;
        }
    }
    let non_manifold = edge_counts.values().filter(|&&c| c != 2).count();
    assert_eq!(
        non_manifold, 0,
        "SDF Surface Nets mesh should be a watertight closed 2-manifold (found {non_manifold} non-manifold/boundary edges)"
    );
}

#[test]
fn auto_skinning_normalizes_weights_and_two_bone_ik_reaches_target_precisely() {
    let skeleton_spec = SkeletonSpec {
        bones: vec![
            BoneSpec {
                id: "shoulder".into(),
                parent: None,
                head: [0.0, 1.0, 0.0],
                tail: [0.2, 1.0, 0.0],
                roll_rad: 0.0,
                radius: Some(0.15),
            },
            BoneSpec {
                id: "upper".into(),
                parent: Some("shoulder".into()),
                head: [0.2, 1.0, 0.0],
                tail: [0.2, 0.5, 0.0],
                roll_rad: 0.0,
                radius: Some(0.15),
            },
            BoneSpec {
                id: "lower".into(),
                parent: Some("upper".into()),
                head: [0.2, 0.5, 0.0],
                tail: [0.2, 0.0, 0.0],
                roll_rad: 0.0,
                radius: Some(0.14),
            },
            BoneSpec {
                id: "hand".into(),
                parent: Some("lower".into()),
                head: [0.2, 0.0, 0.0],
                tail: [0.2, -0.1, 0.0],
                roll_rad: 0.0,
                radius: Some(0.10),
            },
        ],
        auto_skin: AutoSkinSpec {
            method: AutoSkinMethod::CapsuleHeat,
            falloff: 3.5,
            max_influences: 4,
        },
    };

    // 1. Auto-skinning weight normalization across mesh vertices
    let cyl = build_primitive(1, PrimitiveShape3D::Cylinder, None, Some(0.18), None, Some(1.2), None, Some(16)).unwrap();
    let weights = compute_auto_skin_weights_from_spec(&cyl, &skeleton_spec, None).expect("auto skin");
    assert_eq!(weights.len(), cyl.vertices.len());
    for (vi, sw) in weights.iter().enumerate() {
        let sum: f32 = sw.weights.iter().sum();
        assert!(
            (sum - 1.0).abs() < 1e-4,
            "vertex {vi} weight sum={sum} != 1.0"
        );
        for (&j, &w) in sw.joints.iter().zip(sw.weights.iter()) {
            assert!(w.is_finite() && w >= 0.0, "invalid weight {w}");
            assert!((j as usize) < skeleton_spec.bones.len(), "invalid joint {j}");
        }
    }

    // 2. Analytic 2-Bone IK precision (< 1e-3 error across reachable targets)
    let compiled = compile_model3d(&starter_mecha_bot_model()).expect("compile starter");
    let skel = compiled.skeleton.as_ref().expect("starter skeleton");
    let ri = skel.bone_index("upper_arm_r").unwrap();
    let mi = skel.bone_index("forearm_r").unwrap();
    let ei = skel.bone_index("hand_r").unwrap();

    for target in [
        Vec3::new(0.62, 1.48, 0.25),
        Vec3::new(0.48, 1.15, 0.42),
        Vec3::new(0.75, 1.32, -0.10),
    ] {
        let mut pose = evaluate_pose(&compiled, None, 0.0);
        solve_two_bone_ik(
            skel,
            &mut pose.bone_locals,
            &mut pose.bone_globals,
            ri,
            mi,
            ei,
            target,
            Some(Vec3::new(0.65, 1.05, -0.45)),
            1.0,
        );
        let reached = pose.bone_globals[ei].w_axis.truncate();
        let err = reached.distance(target);
        assert!(
            err < 1e-3,
            "2-Bone IK missed reachable target {target:?}: reached={reached:?}, err={err}"
        );
    }
}

#[test]
fn spring_chain_and_pose_evaluation_are_deterministic_across_random_seeks() {
    let compiled = compile_model3d(&starter_mecha_bot_model()).expect("compile starter");
    let skel = compiled.skeleton.as_ref().unwrap();
    let ant2 = skel.bone_index("antenna_2").unwrap();

    let p_a = evaluate_pose(&compiled, Some("walk_and_wave"), 0.73);
    let _p_mid = evaluate_pose(&compiled, Some("walk_and_wave"), 1.62);
    let _p_start = evaluate_pose(&compiled, Some("walk_and_wave"), 0.05);
    let p_b = evaluate_pose(&compiled, Some("walk_and_wave"), 0.73);

    // Exact bit-identical matrices across out-of-order random seeks
    assert_eq!(p_a.skin_matrices.len(), skel.bones.len());
    for (ma, mb) in p_a.skin_matrices.iter().zip(p_b.skin_matrices.iter()) {
        assert_eq!(ma.to_cols_array(), mb.to_cols_array());
    }

    // Verify spring chain actually deflects relative to rest pose during walk animation
    let p_other = evaluate_pose(&compiled, Some("walk_and_wave"), 1.25);
    let q_a = p_a.bone_locals[ant2].rotation;
    let q_o = p_other.bone_locals[ant2].rotation;
    assert!(
        q_a.dot(q_o).abs() < 0.99999 || q_a.dot(glam::Quat::IDENTITY).abs() < 0.99999,
        "SpringChain antenna should exhibit dynamic secondary motion"
    );

    // Verify RasterScene3D bridge output
    let raster = to_raster_scene_3d(&compiled, Some("walk_and_wave"), 0.5);
    assert!(!raster.meshes.is_empty());
    assert_eq!(raster.materials.len(), compiled.materials.len());
    assert_eq!(raster.bone_matrices.len(), skel.bones.len());
    assert_eq!(raster.skin_meshes.len(), raster.meshes.len());
    for (mesh, skin) in raster.meshes.iter().zip(raster.skin_meshes.iter()) {
        assert_eq!(mesh.vertices.len(), skin.vertices.len());
        let skin_check = compute_auto_skin_weights(mesh, skel, None).unwrap();
        assert_eq!(skin_check.len(), mesh.vertices.len());
    }
}

#[test]
fn starter_mecha_glb_passes_strict_gltf2_roundtrip_verification() {
    let spec = starter_mecha_bot_model();
    let compiled = compile_model3d(&spec).expect("compile starter mecha");

    // Verify deterministic byte-identical GLB output
    let bytes_a = export_glb_bytes(&compiled).expect("export glb A");
    let bytes_b = export_glb_bytes(&compiled).expect("export glb B");
    assert_eq!(bytes_a, bytes_b, "GLB export must be 100% byte-deterministic");
    assert!(bytes_a.len() > 4096);
    assert_eq!(&bytes_a[0..4], b"glTF");

    // Strict glTF 2.0 validation via `gltf::Gltf::from_slice` AND `gltf::import_slice`
    let doc = gltf::Gltf::from_slice(&bytes_a).expect("gltf::Gltf::from_slice must succeed with 0 errors");
    let (imported_doc, buffers, images) =
        gltf::import_slice(&bytes_a).expect("gltf::import_slice must decode all buffers & PNG images");

    assert_eq!(buffers.len(), 1);
    assert!(!buffers[0].0.is_empty());

    // Materials + embedded procedural PNG textures + PBR extensions
    assert_eq!(imported_doc.materials().len(), 5);
    assert_eq!(images.len(), 2, "expected 2 baked procedural PNG textures");
    for img in &images {
        assert_eq!(img.width, 64);
        assert_eq!(img.height, 64);
    }
    let has_transmission = imported_doc
        .materials()
        .any(|m| m.transmission().is_some_and(|t| t.transmission_factor() > 0.5));
    let has_ior = imported_doc
        .materials()
        .any(|m| m.ior().is_some_and(|i| (i - 1.52).abs() < 1e-3));
    let has_emissive_str = imported_doc
        .materials()
        .any(|m| m.emissive_strength().is_some_and(|s| s > 2.0));
    assert!(has_transmission, "visor_glass transmission extension missing");
    assert!(has_ior, "visor_glass ior extension missing");
    assert!(has_emissive_str, "emissive_strength extension missing");

    // Meshes, attributes, skinning weights & morph targets
    assert_eq!(imported_doc.meshes().len(), compiled.parts.len());
    let mut morph_target_total = 0usize;
    for mesh in imported_doc.meshes() {
        for prim in mesh.primitives() {
            let reader = prim.reader(|buf| Some(&buffers[buf.index()].0));
            let positions: Vec<[f32; 3]> = reader.read_positions().expect("POSITION").collect();
            let normals: Vec<[f32; 3]> = reader.read_normals().expect("NORMAL").collect();
            let uvs: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .expect("TEXCOORD_0")
                .into_f32()
                .collect();
            let joints: Vec<[u16; 4]> = reader
                .read_joints(0)
                .expect("JOINTS_0")
                .into_u16()
                .collect();
            let weights: Vec<[f32; 4]> = reader
                .read_weights(0)
                .expect("WEIGHTS_0")
                .into_f32()
                .collect();
            let indices: Vec<u32> = reader.read_indices().expect("indices").into_u32().collect();

            assert!(!positions.is_empty());
            assert_eq!(normals.len(), positions.len());
            assert_eq!(uvs.len(), positions.len());
            assert_eq!(joints.len(), positions.len());
            assert_eq!(weights.len(), positions.len());
            assert_eq!(indices.len() % 3, 0);

            for w in &weights {
                let s: f32 = w.iter().sum();
                assert!((s - 1.0).abs() < 1e-3, "glTF weight sum={s}");
            }
            for mt in reader.read_morph_targets() {
                morph_target_total += 1;
                let (dpos, dnorm, _) = mt;
                assert_eq!(dpos.expect("morph POSITION").count(), positions.len());
                assert_eq!(dnorm.expect("morph NORMAL").count(), positions.len());
            }
        }
    }
    assert_eq!(morph_target_total, 2, "expected visor_flare + chest_pulse morph targets");

    // Skeleton skin + inverse bind matrices + joint hierarchy
    assert_eq!(imported_doc.skins().len(), 1);
    let skin = imported_doc.skins().next().unwrap();
    let expected_bones = compiled.skeleton.as_ref().unwrap().bones.len();
    assert_eq!(skin.joints().len(), expected_bones);
    let ibms: Vec<[[f32; 4]; 4]> = skin
        .reader(|buf| Some(&buffers[buf.index()].0))
        .read_inverse_bind_matrices()
        .expect("IBM")
        .collect();
    assert_eq!(ibms.len(), expected_bones);

    // Animations (bone TRS + morph weight channels)
    assert_eq!(imported_doc.animations().len(), 2);
    let walk = imported_doc
        .animations()
        .find(|a| a.name() == Some("walk_and_wave"))
        .expect("walk_and_wave animation");
    let mut has_rot = false;
    let mut has_trans = false;
    let mut has_weights = false;
    for ch in walk.channels() {
        match ch.target().property() {
            gltf::animation::Property::Rotation => has_rot = true,
            gltf::animation::Property::Translation => has_trans = true,
            gltf::animation::Property::MorphTargetWeights => has_weights = true,
            gltf::animation::Property::Scale => {}
        }
        let reader = ch.reader(|buf| Some(&buffers[buf.index()].0));
        let inputs: Vec<f32> = reader.read_inputs().expect("anim inputs").collect();
        assert!(inputs.len() >= 2);
        for w in inputs.windows(2) {
            assert!(w[1] > w[0], "animation timestamps must be strictly increasing");
        }
    }
    assert!(has_rot && has_trans && has_weights);

    // Cameras
    assert_eq!(doc.cameras().count(), 2);
    assert_eq!(imported_doc.cameras().len(), 2);

    // Blender 4.x Python bridge script sanity
    let py = generate_blender_import_script("sentinel_mecha.glb", &spec);
    assert!(py.contains("bpy.ops.import_scene.gltf"));
    assert!(py.contains("sentinel_mecha.glb"));
    assert!(py.contains("CYCLES"));
    assert!(py.contains("scene.frame_end"));
}

#[test]
fn skill_json_example_and_negative_validation_behave_cleanly() {
    // Exact example shape from v2/skills/vmotion/SKILL.md
    let skill_json = r##"{
      "version": 1, "name": "SentinelBot",
      "materials": {
        "chassis": { "base_color": "#E2E8F0", "metallic": 0.25, "roughness": 0.35 },
        "visor": { "base_color": "#E11D48", "emissive": "#E11D48", "emissive_strength": 3.5 }
      },
      "nodes": [
        {
          "id": "body", "material": "chassis",
          "sdf": { "resolution": 32, "tree": {
            "op": "smooth_union", "k": 0.1,
            "children": [
              { "op": "round_box", "half": [0.38, 0.48, 0.24], "radius": 0.07 },
              { "op": "sphere", "radius": 0.26, "center": [0, 0.68, 0] }
            ]
          } }
        },
        {
          "id": "fin", "material": "visor",
          "parametric": { "kind": "extrude_2d", "svg_d": "M -0.15 0 L 0 0.28 L 0.15 0 Z", "depth": 0.06, "bevel_size": 0.01 },
          "modifiers": [{ "kind": "mirror", "axis": "x" }, { "kind": "auto_uv", "projection": "triplanar" }]
        }
      ],
      "skeleton": {
        "bones": [
          { "id": "root", "head": [0, 0, 0], "tail": [0, 0.5, 0] },
          { "id": "head", "parent": "root", "head": [0, 0.5, 0], "tail": [0, 0.9, 0] }
        ],
        "auto_skin": { "method": "capsule_heat", "max_influences": 4 }
      },
      "animations": [{ "name": "idle_nod", "duration_sec": 2.0, "loop": true, "tracks": [
        { "target": "bone:head.rotation", "keys": [{ "t": 0, "value": [0,0,0] }, { "t": 1, "value": [0.18,0,0], "ease": "ease_in_out_cubic" }, { "t": 2, "value": [0,0,0] }] }
      ] }]
    }"##;

    let parsed: Model3DSpec = serde_json::from_str(skill_json).expect("SKILL.md JSON parses");
    let compiled = compile_model3d(&parsed).expect("SKILL.md model compiles");
    let glb = export_glb_bytes(&compiled).expect("SKILL.md GLB exports");
    let _ = gltf::import_slice(&glb).expect("SKILL.md GLB roundtrips cleanly");

    // Compact guide budget
    let guide_bytes = serde_json::to_string(&compact_model3d_schema_guide()).unwrap().len();
    assert!(guide_bytes < 2500, "guide was {guide_bytes} bytes");

    // Negative validation tests (zero panics!)
    let mut bad_mat = parsed.clone();
    bad_mat.nodes[0].material = Some("nonexistent".into());
    assert!(matches!(
        compile_model3d(&bad_mat),
        Err(Model3DError::UnknownMaterial(_))
    ));

    let mut cycle_skel = parsed.clone();
    cycle_skel.skeleton.as_mut().unwrap().bones[0].parent = Some("head".into());
    assert!(matches!(
        compile_model3d(&cycle_skel),
        Err(Model3DError::InvalidSkeleton(_))
    ));
}

#[test]
fn advanced_sdf_ops_and_file_glb_export_work_cleanly() {
    let advanced = SdfVolumeSpec {
        tree: SdfNode::FbmDisplace {
            amplitude: 0.015,
            frequency: 3.5,
            octaves: 2,
            seed: 42,
            child: Box::new(SdfNode::Union {
                children: vec![
                    SdfNode::Twist {
                        strength: 0.45,
                        axis: Axis3D::Y,
                        child: Box::new(SdfNode::Prism {
                            sides: 6,
                            radius: 0.35,
                            height: 0.8,
                            center: [0.0, 0.0, 0.0],
                        }),
                    },
                    SdfNode::PolarRepeat {
                        count: 4,
                        axis: Axis3D::Y,
                        child: Box::new(SdfNode::Translate {
                            offset: [0.36, 0.0, 0.0],
                            child: Box::new(SdfNode::Torus {
                                major: 0.14,
                                minor: 0.05,
                                center: [0.0, 0.0, 0.0],
                            }),
                        }),
                    },
                    SdfNode::Cone {
                        radius: 0.25,
                        height: 0.45,
                        center: [0.0, 0.55, 0.0],
                    },
                ],
            }),
        },
        resolution: 40,
        bounds: None,
        smooth_iters: 1,
    };
    let mesh = extract_sdf_surface_nets(777, &advanced).expect("advanced SDF extracts");
    assert_valid_mesh(&mesh, "advanced_sdf_ops", true);

    // Verify list-style materials + "parts" alias deserialization
    let list_json = r##"{
      "name": "AliasProbe",
      "materials": [{ "name": "steel", "base_color": "#94A3B8", "metallic": 0.9, "roughness": 0.2 }],
      "parts": [{
        "id": "hub", "material": "steel",
        "parametric": { "kind": "primitive", "shape": "geodesic", "radius": 0.4, "segments": 1 }
      }]
    }"##;
    let spec: Model3DSpec = serde_json::from_str(list_json).expect("alias JSON parses");
    let compiled = compile_model3d(&spec).expect("alias model compiles");
    let tmp = std::env::temp_dir().join("vmotion_model3d_alias_probe.glb");
    let written = vmotion_model3d::export_glb(&compiled, &tmp).expect("export_glb to file");
    let disk_bytes = std::fs::read(&tmp).expect("read back exported glb");
    let _ = std::fs::remove_file(&tmp);
    assert_eq!(written, disk_bytes.len());
    let _ = gltf::import_slice(&disk_bytes).expect("disk glb roundtrips");
}
