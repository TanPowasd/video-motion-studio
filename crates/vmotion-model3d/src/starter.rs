//! Built-in hero starter 3D asset: articulated sci-fi mecha sentinel (`starter_mecha_bot_model`).
//!
//! Combines Smooth SDF sculpting (torso carapace & sentinel helmet), parametric hard-surface
//! armor (`Extrude2D`, `Lathe`, `LoftSweep`, `BeveledBox`, `Taper`, `Mirror`, `AutoUV`),
//! PBR metallic+emissive+transmissive glass materials with baked procedural PNGs, full bipedal
//! skeleton with auto-skinning, 2-Bone IK arms/legs, Look-At head aim, SpringChain antenna,
//! morph targets, and looping `walk_and_wave` animation.

use crate::schema::{
    AnimKey3D, AnimValue3D, AutoSkinMethod, AutoSkinSpec, AutoUvProjection, Axis3D,
    BeatOscillationSpec, BoneSpec, Color3DSpec, Easing3D, MeshModifierSpec, Model3DAnimTrackSpec,
    Model3DAnimationSpec, Model3DCameraSpec, Model3DMaterialSpec, Model3DNodeSpec, Model3DSpec,
    ModelLightSpec, MorphTargetMode, MorphTargetSpec, ParametricGeometrySpec, PrimitiveShape3D,
    ProceduralTextureKind, ProceduralTextureSpec, RigConstraintSpec, SdfNode, SdfVolumeSpec,
    SkeletonSpec,
};
use std::collections::BTreeMap;
use vmotion_core::MeshShadingMode;

/// Build the signature articulated sci-fi mecha / robotic sentinel showcasing hybrid SDF + parametric
/// modeling, PBR + glass + emissive materials, bipedal rig + 2-Bone IK + spring antenna, morph targets,
/// and looping `walk_and_wave` animation.
pub fn starter_mecha_bot_model() -> Model3DSpec {
    Model3DSpec {
        version: 1,
        name: "ValkyrieSentinelMecha".to_owned(),
        materials: build_materials(),
        nodes: build_nodes(),
        skeleton: Some(build_skeleton()),
        constraints: build_constraints(),
        morph_targets: build_morphs(),
        animations: build_animations(),
        cameras: vec![
            Model3DCameraSpec {
                name: "hero_cam".into(),
                eye: [1.65, 1.45, 3.15],
                target: [0.0, 1.10, 0.0],
                fov_y_deg: 42.0,
                near: 0.05,
                far: 120.0,
            },
            Model3DCameraSpec {
                name: "portrait_cam".into(),
                eye: [0.65, 1.68, 1.35],
                target: [0.0, 1.55, 0.05],
                fov_y_deg: 36.0,
                near: 0.05,
                far: 80.0,
            },
        ],
        lights: vec![
            ModelLightSpec {
                vector: [0.6, 0.9, 0.7],
                color: Color3DSpec::hex("#FFF8EE"),
                intensity: 2.6,
                is_point: false,
            },
            ModelLightSpec {
                vector: [-0.75, 0.45, -0.65],
                color: Color3DSpec::hex("#67E8F9"),
                intensity: 1.35,
                is_point: false,
            },
            ModelLightSpec {
                vector: [0.0, 1.35, 0.75],
                color: Color3DSpec::hex("#38BDF8"),
                intensity: 0.9,
                is_point: true,
            },
        ],
    }
}

fn build_materials() -> BTreeMap<String, Model3DMaterialSpec> {
    let mut m = BTreeMap::new();
    m.insert(
        "chassis_armor".into(),
        Model3DMaterialSpec {
            name: Some("chassis_armor".into()),
            base_color: Color3DSpec::hex("#E2E8F0"),
            metallic: 0.35,
            roughness: 0.30,
            procedural_texture: Some(ProceduralTextureSpec {
                kind: ProceduralTextureKind::PanelSeams,
                scale: 4.0,
                color_a: Some(Color3DSpec::hex("#E2E8F0")),
                color_b: Some(Color3DSpec::hex("#94A3B8")),
                resolution: 64,
            }),
            ..Default::default()
        },
    );
    m.insert(
        "dark_frame".into(),
        Model3DMaterialSpec {
            name: Some("dark_frame".into()),
            base_color: Color3DSpec::hex("#252D3A"),
            metallic: 0.80,
            roughness: 0.38,
            procedural_texture: Some(ProceduralTextureSpec {
                kind: ProceduralTextureKind::BrushedMetal,
                scale: 6.0,
                color_a: Some(Color3DSpec::hex("#2B3442")),
                color_b: Some(Color3DSpec::hex("#1B222D")),
                resolution: 64,
            }),
            ..Default::default()
        },
    );
    m.insert(
        "crimson_trim".into(),
        Model3DMaterialSpec {
            name: Some("crimson_trim".into()),
            base_color: Color3DSpec::hex("#E11D48"),
            metallic: 0.45,
            roughness: 0.24,
            emissive: Some(Color3DSpec::hex("#E11D48")),
            emissive_strength: 0.6,
            ..Default::default()
        },
    );
    m.insert(
        "visor_glass".into(),
        Model3DMaterialSpec {
            name: Some("visor_glass".into()),
            base_color: Color3DSpec::hex("#22D3EE"),
            metallic: 0.05,
            roughness: 0.08,
            emissive: Some(Color3DSpec::hex("#22D3EE")),
            emissive_strength: 2.4,
            transmission: 0.72,
            ior: 1.52,
            double_sided: true,
            ..Default::default()
        },
    );
    m.insert(
        "reactor_core".into(),
        Model3DMaterialSpec {
            name: Some("reactor_core".into()),
            base_color: Color3DSpec::hex("#38BDF8"),
            metallic: 0.0,
            roughness: 0.15,
            emissive: Some(Color3DSpec::hex("#38BDF8")),
            emissive_strength: 4.2,
            shading: MeshShadingMode::UnlitEmissive,
            ..Default::default()
        },
    );
    m
}

fn build_nodes() -> Vec<Model3DNodeSpec> {
    vec![
        sdf_node(
            "torso_sculpt",
            "chassis_armor",
            None,
            SdfVolumeSpec {
                tree: SdfNode::SmoothSubtract {
                    k: 0.03,
                    children: vec![
                        SdfNode::SmoothUnion {
                            k: 0.08,
                            children: vec![
                                SdfNode::RoundBox {
                                    half: [0.27, 0.25, 0.17],
                                    radius: 0.06,
                                    center: [0.0, 1.24, 0.0],
                                },
                                SdfNode::RoundBox {
                                    half: [0.18, 0.14, 0.13],
                                    radius: 0.04,
                                    center: [0.0, 0.96, 0.0],
                                },
                                SdfNode::Mirror {
                                    axis: Axis3D::X,
                                    child: Box::new(SdfNode::Capsule {
                                        a: [0.18, 1.38, 0.0],
                                        b: [0.36, 1.41, -0.02],
                                        radius: 0.085,
                                    }),
                                },
                            ],
                        },
                        SdfNode::Cylinder {
                            radius: 0.095,
                            height: 0.14,
                            center: [0.0, 1.26, 0.17],
                        },
                    ],
                },
                resolution: 40,
                bounds: Some([[-0.52, 0.78, -0.28], [0.52, 1.56, 0.28]]),
                smooth_iters: 2,
            },
            vec![MeshModifierSpec::AutoUv {
                projection: AutoUvProjection::Box,
                scale: 1.5,
            }],
        ),
        sdf_node(
            "head_sculpt",
            "chassis_armor",
            Some("head"),
            SdfVolumeSpec {
                tree: SdfNode::SmoothSubtract {
                    k: 0.02,
                    children: vec![
                        SdfNode::SmoothUnion {
                            k: 0.05,
                            children: vec![
                                SdfNode::Ellipsoid {
                                    radii: [0.16, 0.18, 0.19],
                                    center: [0.0, 1.69, 0.0],
                                },
                                SdfNode::Mirror {
                                    axis: Axis3D::X,
                                    child: Box::new(SdfNode::RoundBox {
                                        half: [0.045, 0.09, 0.09],
                                        radius: 0.02,
                                        center: [0.14, 1.66, 0.02],
                                    }),
                                },
                            ],
                        },
                        SdfNode::RoundBox {
                            half: [0.13, 0.042, 0.09],
                            radius: 0.015,
                            center: [0.0, 1.70, 0.16],
                        },
                    ],
                },
                resolution: 36,
                bounds: Some([[-0.24, 1.48, -0.24], [0.24, 1.92, 0.24]]),
                smooth_iters: 2,
            },
            vec![MeshModifierSpec::AutoUv {
                projection: AutoUvProjection::Spherical,
                scale: 1.0,
            }],
        ),
        param_node(
            "visor_plate",
            "visor_glass",
            [0.0, 1.70, 0.145],
            [0.0; 3],
            Some("head"),
            ParametricGeometrySpec::Extrude2d {
                svg_d: Some("M -0.125 -0.022 L -0.05 -0.036 L 0.05 -0.036 L 0.125 -0.022 L 0.115 0.032 L 0.0 0.042 L -0.115 0.032 Z".into()),
                contour: None,
                depth: 0.05,
                bevel_size: 0.008,
                bevel_segments: 2,
                center_z: true,
            },
            vec![MeshModifierSpec::AutoUv { projection: AutoUvProjection::Box, scale: 2.0 }],
        ),
        param_node(
            "chest_reactor",
            "reactor_core",
            [0.0, 1.26, 0.175],
            [std::f32::consts::FRAC_PI_2, 0.0, 0.0],
            Some("chest"),
            ParametricGeometrySpec::Lathe {
                profile: vec![
                    [0.002, -0.035],
                    [0.088, -0.035],
                    [0.095, -0.012],
                    [0.072, 0.018],
                    [0.048, 0.038],
                    [0.002, 0.042],
                ],
                segments: 20,
                angle_rad: std::f32::consts::TAU,
            },
            vec![],
        ),
        pauldron("shoulder_pauldron_l", [-0.43, 1.40, 0.0], [0.0, 0.0, 0.15], "upper_arm_l"),
        pauldron("shoulder_pauldron_r", [0.43, 1.40, 0.0], [0.0, 0.0, -0.15], "upper_arm_r"),
        param_node(
            "back_wings",
            "crimson_trim",
            [0.0, 1.32, -0.19],
            [0.0; 3],
            Some("chest"),
            ParametricGeometrySpec::LoftSweep {
                spine: vec![[0.08, 0.0, 0.0], [0.24, 0.09, -0.07], [0.44, 0.24, -0.15], [0.58, 0.42, -0.20]],
                profile: vec![[-0.018, -0.055], [0.022, -0.035], [0.018, 0.055], [-0.022, 0.035]],
                steps: 14,
                twist_rad: 0.28,
                scale_start: 1.0,
                scale_end: 0.35,
                scale_curve: None,
                twist_curve: None,
                closed_spine: false,
                cap_ends: true,
            },
            vec![
                MeshModifierSpec::Mirror { axis: Axis3D::X, offset: 0.0, merge_threshold: 1e-4 },
                MeshModifierSpec::AutoUv { projection: AutoUvProjection::Box, scale: 2.0 },
            ],
        ),
        param_node(
            "antenna_mast",
            "crimson_trim",
            [0.0; 3],
            [0.0; 3],
            None,
            ParametricGeometrySpec::LoftSweep {
                spine: vec![[0.08, 1.84, -0.04], [0.10, 2.02, -0.07], [0.12, 2.20, -0.11], [0.14, 2.38, -0.15]],
                profile: vec![[0.018, 0.0], [0.0, 0.018], [-0.018, 0.0], [0.0, -0.018]],
                steps: 16,
                twist_rad: 0.0,
                scale_start: 1.0,
                scale_end: 0.35,
                scale_curve: None,
                twist_curve: None,
                closed_spine: false,
                cap_ends: true,
            },
            vec![],
        ),
        limb_box("pelvis_frame", "dark_frame", [0.0, 0.84, 0.0], [0.36, 0.16, 0.22], "root"),
        limb_box("arm_upper_l", "dark_frame", [-0.43, 1.24, 0.0], [0.11, 0.32, 0.11], "upper_arm_l"),
        limb_box("arm_lower_l", "chassis_armor", [-0.43, 0.92, 0.02], [0.12, 0.32, 0.13], "forearm_l"),
        limb_box("arm_upper_r", "dark_frame", [0.43, 1.24, 0.0], [0.11, 0.32, 0.11], "upper_arm_r"),
        limb_box("arm_lower_r", "chassis_armor", [0.43, 0.92, 0.02], [0.12, 0.32, 0.13], "forearm_r"),
        limb_box("leg_thigh_l", "chassis_armor", [-0.16, 0.62, 0.0], [0.15, 0.38, 0.16], "thigh_l"),
        limb_box("leg_shin_l", "dark_frame", [-0.16, 0.26, -0.01], [0.14, 0.38, 0.15], "shin_l"),
        limb_box("foot_l", "crimson_trim", [-0.16, 0.05, 0.05], [0.16, 0.10, 0.26], "foot_l"),
        limb_box("leg_thigh_r", "chassis_armor", [0.16, 0.62, 0.0], [0.15, 0.38, 0.16], "thigh_r"),
        limb_box("leg_shin_r", "dark_frame", [0.16, 0.26, -0.01], [0.14, 0.38, 0.15], "shin_r"),
        limb_box("foot_r", "crimson_trim", [0.16, 0.05, 0.05], [0.16, 0.10, 0.26], "foot_r"),
    ]
}

fn build_skeleton() -> SkeletonSpec {
    SkeletonSpec {
        bones: vec![
            bone("root", None, [0.0, 0.84, 0.0], [0.0, 1.00, 0.0], 0.24),
            bone("spine", Some("root"), [0.0, 1.00, 0.0], [0.0, 1.20, 0.0], 0.24),
            bone("chest", Some("spine"), [0.0, 1.20, 0.0], [0.0, 1.48, 0.0], 0.28),
            bone("neck", Some("chest"), [0.0, 1.48, 0.0], [0.0, 1.58, 0.0], 0.10),
            bone("head", Some("neck"), [0.0, 1.58, 0.0], [0.0, 1.84, 0.0], 0.18),
            bone("antenna_0", Some("head"), [0.08, 1.84, -0.04], [0.10, 2.02, -0.07], 0.05),
            bone("antenna_1", Some("antenna_0"), [0.10, 2.02, -0.07], [0.12, 2.20, -0.11], 0.05),
            bone("antenna_2", Some("antenna_1"), [0.12, 2.20, -0.11], [0.14, 2.38, -0.15], 0.05),
            bone("shoulder_l", Some("chest"), [-0.22, 1.38, 0.0], [-0.43, 1.40, 0.0], 0.14),
            bone("upper_arm_l", Some("shoulder_l"), [-0.43, 1.40, 0.0], [-0.43, 1.08, 0.0], 0.12),
            bone("forearm_l", Some("upper_arm_l"), [-0.43, 1.08, 0.0], [-0.43, 0.76, 0.02], 0.11),
            bone("hand_l", Some("forearm_l"), [-0.43, 0.76, 0.02], [-0.43, 0.66, 0.04], 0.08),
            bone("shoulder_r", Some("chest"), [0.22, 1.38, 0.0], [0.43, 1.40, 0.0], 0.14),
            bone("upper_arm_r", Some("shoulder_r"), [0.43, 1.40, 0.0], [0.43, 1.08, 0.0], 0.12),
            bone("forearm_r", Some("upper_arm_r"), [0.43, 1.08, 0.0], [0.43, 0.76, 0.02], 0.11),
            bone("hand_r", Some("forearm_r"), [0.43, 0.76, 0.02], [0.43, 0.66, 0.04], 0.08),
            bone("thigh_l", Some("root"), [-0.16, 0.80, 0.0], [-0.16, 0.44, 0.0], 0.14),
            bone("shin_l", Some("thigh_l"), [-0.16, 0.44, 0.0], [-0.16, 0.08, 0.0], 0.13),
            bone("foot_l", Some("shin_l"), [-0.16, 0.08, 0.0], [-0.16, 0.04, 0.16], 0.12),
            bone("thigh_r", Some("root"), [0.16, 0.80, 0.0], [0.16, 0.44, 0.0], 0.14),
            bone("shin_r", Some("thigh_r"), [0.16, 0.44, 0.0], [0.16, 0.08, 0.0], 0.13),
            bone("foot_r", Some("shin_r"), [0.16, 0.08, 0.0], [0.16, 0.04, 0.16], 0.12),
        ],
        auto_skin: AutoSkinSpec {
            method: AutoSkinMethod::CapsuleHeat,
            falloff: 4.0,
            max_influences: 4,
        },
    }
}

fn build_constraints() -> Vec<RigConstraintSpec> {
    vec![
        RigConstraintSpec::TwoBoneIk {
            id: "arm_r".into(),
            root_bone: "upper_arm_r".into(),
            mid_bone: "forearm_r".into(),
            end_bone: "hand_r".into(),
            target: [0.58, 1.56, 0.24],
            pole_vector: Some([0.65, 1.05, -0.35]),
            weight: 1.0,
        },
        RigConstraintSpec::TwoBoneIk {
            id: "leg_l".into(),
            root_bone: "thigh_l".into(),
            mid_bone: "shin_l".into(),
            end_bone: "foot_l".into(),
            target: [-0.16, 0.08, 0.0],
            pole_vector: Some([-0.16, 0.45, 0.65]),
            weight: 1.0,
        },
        RigConstraintSpec::TwoBoneIk {
            id: "leg_r".into(),
            root_bone: "thigh_r".into(),
            mid_bone: "shin_r".into(),
            end_bone: "foot_r".into(),
            target: [0.16, 0.08, 0.0],
            pole_vector: Some([0.16, 0.45, 0.65]),
            weight: 1.0,
        },
        RigConstraintSpec::LookAt {
            id: "head_aim".into(),
            bone: "head".into(),
            target: [0.0, 1.72, 2.8],
            up_axis: [0.0, 1.0, 0.0],
            weight: 0.45,
        },
        RigConstraintSpec::SpringChain {
            id: "antenna_spring".into(),
            bones: vec!["antenna_0".into(), "antenna_1".into(), "antenna_2".into()],
            stiffness: 52.0,
            damping: 6.5,
            gravity: [0.0, -9.81, 0.0],
            prebake_fps: 60,
        },
    ]
}

fn build_morphs() -> Vec<MorphTargetSpec> {
    vec![
        MorphTargetSpec {
            name: "visor_flare".into(),
            node_id: "visor_plate".into(),
            default_weight: 0.0,
            mode: MorphTargetMode::RadialBulge {
                center: [0.0, 0.0, 0.02],
                radius: 0.16,
                strength: 0.028,
            },
        },
        MorphTargetSpec {
            name: "chest_pulse".into(),
            node_id: "chest_reactor".into(),
            default_weight: 0.0,
            mode: MorphTargetMode::ScaleAxis {
                axis: [0.0, 1.0, 0.0],
                factor: 0.35,
                center: None,
                radius: None,
            },
        },
    ]
}

fn build_animations() -> Vec<Model3DAnimationSpec> {
    vec![
        Model3DAnimationSpec {
            name: "walk_and_wave".into(),
            duration_sec: 2.0,
            loop_clip: true,
            bpm_sync: Some(120.0),
            tracks: vec![
                track("bone:root.position", vec![
                    kv(0.0, [0.0, 0.0, 0.0]), kv(0.5, [0.0, 0.045, 0.0]),
                    kv(1.0, [0.0, -0.01, 0.0]), kv(1.5, [0.0, 0.045, 0.0]), kv(2.0, [0.0, 0.0, 0.0]),
                ]),
                track("bone:spine.rotation", vec![
                    kv(0.0, [0.0, -0.12, 0.0]), kv(1.0, [0.0, 0.12, 0.0]), kv(2.0, [0.0, -0.12, 0.0]),
                ]),
                track("bone:upper_arm_l.rotation", vec![
                    kv(0.0, [0.35, 0.0, 0.08]), kv(1.0, [-0.35, 0.0, 0.08]), kv(2.0, [0.35, 0.0, 0.08]),
                ]),
                track("ik:arm_r.target", vec![
                    kv(0.0, [0.56, 1.56, 0.24]), kv(0.5, [0.70, 1.64, 0.26]),
                    kv(1.0, [0.50, 1.58, 0.28]), kv(1.5, [0.70, 1.64, 0.26]), kv(2.0, [0.56, 1.56, 0.24]),
                ]),
                track("ik:leg_l.target", vec![
                    kv(0.0, [-0.16, 0.08, 0.18]), kv(0.5, [-0.16, 0.16, 0.0]),
                    kv(1.0, [-0.16, 0.08, -0.18]), kv(1.5, [-0.16, 0.08, 0.0]), kv(2.0, [-0.16, 0.08, 0.18]),
                ]),
                track("ik:leg_r.target", vec![
                    kv(0.0, [0.16, 0.08, -0.18]), kv(0.5, [0.16, 0.08, 0.0]),
                    kv(1.0, [0.16, 0.08, 0.18]), kv(1.5, [0.16, 0.16, 0.0]), kv(2.0, [0.16, 0.08, -0.18]),
                ]),
                track("morph:visor_flare", vec![
                    ks(0.0, 0.0), ks(0.5, 0.85), ks(1.0, 0.15), ks(1.5, 0.95), ks(2.0, 0.0),
                ]),
                track("morph:chest_pulse", vec![ks(0.0, 0.1), ks(1.0, 0.8), ks(2.0, 0.1)]),
            ],
            beat_oscillations: vec![BeatOscillationSpec {
                target: "bone:chest.rotation".into(),
                beats_per_cycle: 1.0,
                phase: 0.0,
                amplitude: [0.04, 0.0, 0.0],
                sharpness: 1.5,
            }],
        },
        Model3DAnimationSpec {
            name: "idle_sentinel".into(),
            duration_sec: 2.0,
            loop_clip: true,
            bpm_sync: Some(120.0),
            tracks: vec![
                track("bone:head.rotation", vec![
                    kv(0.0, [0.0, -0.18, 0.0]), kv(1.0, [0.05, 0.18, 0.0]), kv(2.0, [0.0, -0.18, 0.0]),
                ]),
                track("morph:visor_flare", vec![ks(0.0, 0.0), ks(1.0, 0.65), ks(2.0, 0.0)]),
            ],
            beat_oscillations: vec![],
        },
    ]
}

fn sdf_node(id: &str, mat: &str, attach: Option<&str>, sdf: SdfVolumeSpec, mods: Vec<MeshModifierSpec>) -> Model3DNodeSpec {
    Model3DNodeSpec {
        id: id.into(),
        parent: None,
        material: Some(mat.into()),
        position: [0.0; 3],
        rotation: [0.0; 3],
        scale: [1.0; 3],
        parametric: None,
        modifiers: mods,
        sdf: Some(sdf),
        attach_bone: attach.map(str::to_owned),
    }
}

fn param_node(
    id: &str,
    mat: &str,
    pos: [f32; 3],
    rot: [f32; 3],
    attach: Option<&str>,
    param: ParametricGeometrySpec,
    mods: Vec<MeshModifierSpec>,
) -> Model3DNodeSpec {
    Model3DNodeSpec {
        id: id.into(),
        parent: None,
        material: Some(mat.into()),
        position: pos,
        rotation: rot,
        scale: [1.0; 3],
        parametric: Some(param),
        modifiers: mods,
        sdf: None,
        attach_bone: attach.map(str::to_owned),
    }
}

fn pauldron(id: &str, pos: [f32; 3], rot: [f32; 3], attach: &str) -> Model3DNodeSpec {
    param_node(
        id,
        "crimson_trim",
        pos,
        rot,
        Some(attach),
        ParametricGeometrySpec::Primitive {
            shape: PrimitiveShape3D::BeveledBox,
            size: Some([0.20, 0.18, 0.24]),
            radius: None,
            radius_minor: None,
            height: None,
            bevel: Some(0.028),
            segments: None,
        },
        vec![
            MeshModifierSpec::Taper { axis: Axis3D::Y, factor: -0.22 },
            MeshModifierSpec::AutoUv { projection: AutoUvProjection::Box, scale: 2.0 },
        ],
    )
}

fn limb_box(id: &str, mat: &str, pos: [f32; 3], size: [f32; 3], attach: &str) -> Model3DNodeSpec {
    param_node(
        id,
        mat,
        pos,
        [0.0; 3],
        Some(attach),
        ParametricGeometrySpec::Primitive {
            shape: PrimitiveShape3D::BeveledBox,
            size: Some(size),
            radius: None,
            radius_minor: None,
            height: None,
            bevel: Some(0.018),
            segments: None,
        },
        vec![MeshModifierSpec::AutoUv { projection: AutoUvProjection::Box, scale: 2.0 }],
    )
}

fn bone(id: &str, parent: Option<&str>, head: [f32; 3], tail: [f32; 3], radius: f32) -> BoneSpec {
    BoneSpec {
        id: id.into(),
        parent: parent.map(str::to_owned),
        head,
        tail,
        roll_rad: 0.0,
        radius: Some(radius),
    }
}

fn track(target: &str, keys: Vec<AnimKey3D>) -> Model3DAnimTrackSpec {
    Model3DAnimTrackSpec {
        target: target.into(),
        keys,
    }
}

fn kv(t: f64, v: [f32; 3]) -> AnimKey3D {
    AnimKey3D { t, value: AnimValue3D::Vec3(v), ease: Easing3D::EaseInOutCubic }
}

fn ks(t: f64, v: f32) -> AnimKey3D {
    AnimKey3D { t, value: AnimValue3D::Scalar(v), ease: Easing3D::EaseInOutCubic }
}
