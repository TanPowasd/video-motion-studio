//! 3D JSX lowering helpers (`<PointCloud>`, `<Wireframe>`, `<Mesh3D>`, `<CardRing>`, `<CardTexture>`).

use crate::canvas_stream::decode_canvas_buffer;
use crate::error::RuntimeError;
use crate::ir_helpers::{
    deterministic_u64_id, lower_math_curve_2d, lower_path_2d, parse_blend, prop_bool, prop_f32,
    prop_f32_any,
};
use crate::ir_scene_helpers::{
    build_procedural_mesh, build_transform_3d, parse_camera_3d, parse_raster_material,
};
use crate::js_engine::{JsxElement, JsxNode, TypedBuffer, parse_color_json};
use glam::{Mat4, Vec3};
use serde_json::{Map, Value as JsonValue};
use std::f32::consts::TAU;
use vmotion_core::{
    BlendMode, DrawStream, FramePlan, HdrColor, MeshBatch3D, MeshInstance3D, Particle3D,
    RasterScene3D, SubSceneCard3D, SubScenePlan, WireEdge3D,
};

pub(crate) fn lower_point_cloud(
    plan: &mut FramePlan,
    elem: &JsxElement,
    props: &Map<String, JsonValue>,
    opacity: f32,
) {
    let Some(TypedBuffer::F32(data)) = elem.buffers.get("data") else {
        return;
    };
    let stride = props.get("stride").and_then(JsonValue::as_u64).unwrap_or(8) as usize;
    if stride != 3 && stride != 4 && stride != 8 {
        return;
    }
    let blend = if prop_bool(props, "additive", false) {
        BlendMode::Additive
    } else {
        parse_blend(props.get("blend"))
    };
    let size = prop_f32(props, "size", 0.08);
    let fb_color = props
        .get("color")
        .map(|v| parse_color_json(v, HdrColor::WHITE))
        .unwrap_or(HdrColor::WHITE)
        .with_alpha(opacity);
    let xform = build_transform_3d(props);
    let has_xf = xform != Mat4::IDENTITY;

    let count = data.len() / stride;
    let mut particles = Vec::with_capacity(count);
    for chunk in data.chunks_exact(stride) {
        let p_raw = Vec3::new(chunk[0], chunk[1], chunk[2]);
        let p = if has_xf { xform.transform_point3(p_raw) } else { p_raw };
        let (sz, col) = match stride {
            8 => (chunk[3], HdrColor::new(chunk[4], chunk[5], chunk[6], chunk[7] * opacity)),
            4 => (chunk[3], fb_color),
            _ => (size, fb_color),
        };
        particles.push(Particle3D::new(p, sz, col));
    }
    plan.main_commands.point_cloud_3d(&particles, blend);
}

pub(crate) fn lower_wireframe(
    plan: &mut FramePlan,
    elem: &JsxElement,
    props: &Map<String, JsonValue>,
    opacity: f32,
) {
    let blend = if props.contains_key("blend") {
        parse_blend(props.get("blend"))
    } else {
        BlendMode::Additive
    };
    let width_px = prop_f32_any(props, &["widthPx", "width_px"], 1.5);
    let feather_px = prop_f32_any(props, &["featherPx", "feather_px"], 0.8);
    let glow = prop_f32(props, "glow", 1.0).max(0.0);
    let color = props
        .get("color")
        .map(|v| parse_color_json(v, HdrColor::WHITE))
        .unwrap_or(HdrColor::WHITE)
        .emission(glow)
        .with_alpha(opacity);
    let xform = build_transform_3d(props);

    let mut edges = Vec::new();
    if let Some(TypedBuffer::F32(raw)) = elem.buffers.get("edges") {
        if raw.len().is_multiple_of(12) && !props.get("stride").is_some_and(|v| v.as_u64() == Some(6)) {
            for c in raw.chunks_exact(12) {
                let a = xform.transform_point3(Vec3::new(c[0], c[1], c[2]));
                let b = xform.transform_point3(Vec3::new(c[4], c[5], c[6]));
                edges.push(WireEdge3D::new(
                    a,
                    b,
                    c[3],
                    c[7],
                    HdrColor::new(c[8], c[9], c[10], c[11] * opacity),
                ));
            }
        } else {
            for c in raw.chunks_exact(6) {
                let a = xform.transform_point3(Vec3::new(c[0], c[1], c[2]));
                let b = xform.transform_point3(Vec3::new(c[3], c[4], c[5]));
                edges.push(WireEdge3D::new(a, b, width_px, feather_px, color));
            }
        }
    } else if let (Some(TypedBuffer::F32(verts)), Some(TypedBuffer::U32(indices))) =
        (elem.buffers.get("vertices"), elem.buffers.get("indices"))
    {
        let vtx = |idx: u32| -> Option<Vec3> {
            let base = (idx as usize) * 3;
            Some(xform.transform_point3(Vec3::new(
                *verts.get(base)?,
                *verts.get(base + 1)?,
                *verts.get(base + 2)?,
            )))
        };
        for tri in indices.chunks_exact(3) {
            if let (Some(p0), Some(p1), Some(p2)) = (vtx(tri[0]), vtx(tri[1]), vtx(tri[2])) {
                edges.push(WireEdge3D::new(p0, p1, width_px, feather_px, color));
                edges.push(WireEdge3D::new(p1, p2, width_px, feather_px, color));
                edges.push(WireEdge3D::new(p2, p0, width_px, feather_px, color));
            }
        }
    }

    if !edges.is_empty() {
        plan.main_commands.wireframe_3d(&edges, blend);
    }
}

/// Returns `Some(gltf_path)` if `<Mesh3D mesh="assets/foo.glb" />` referenced an external asset.
pub(crate) fn lower_mesh_3d(
    plan: &mut FramePlan,
    id: &str,
    props: &Map<String, JsonValue>,
) -> Option<String> {
    let mesh_val = props.get("mesh")?;
    if let Some(gltf_path) = mesh_val.as_str() {
        return Some(gltf_path.to_owned());
    }
    let mesh_spec = mesh_val.as_object()?;
    let mesh_id = deterministic_u64_id("mesh3d", id);
    let mesh = build_procedural_mesh(mesh_id, mesh_spec);
    let material = parse_raster_material(props.get("material"));
    let model = build_transform_3d(props);

    let scene = plan.raster_3d.get_or_insert_with(RasterScene3D::default);
    let mat_idx = scene.materials.len() as u32;
    scene.materials.push(material);
    scene.meshes.push(mesh);
    let mut inst = MeshInstance3D::new(model, mat_idx);
    if prop_bool(props, "matteBreakout", false) {
        inst = inst.as_matte_breakout();
    }
    scene.batches.push(MeshBatch3D {
        mesh_id,
        mesh_version: 1,
        instances: vec![inst],
    });
    None
}

pub(crate) fn lower_card_ring<F>(
    plan: &mut FramePlan,
    ring_id: &str,
    elem: &JsxElement,
    props: &Map<String, JsonValue>,
    path: &str,
    opacity: f32,
    resolve_id_and_props: F,
) -> Result<(), RuntimeError>
where
    F: Fn(&JsxElement, &str) -> (String, Map<String, JsonValue>),
{
    let radius = prop_f32(props, "radius", 4.0);
    let card_w = prop_f32_any(props, &["cardWidth", "card_width"], 1.6);
    let card_h = prop_f32_any(props, &["cardHeight", "card_height"], 0.9);
    let rot_y = prop_f32_any(props, &["rotationY", "rotation_y"], 0.0);
    let tilt_x = prop_f32_any(props, &["tiltX", "tilt_x"], 0.0);
    let y_offset = prop_f32_any(props, &["yOffset", "y_offset"], 0.0);
    let default_bw = prop_f32_any(props, &["borderWidth", "border_width"], 0.02);
    let default_cr = prop_f32_any(props, &["cornerRadius", "corner_radius"], 0.05);
    let default_bc = props
        .get("borderColor")
        .or_else(|| props.get("border_color"))
        .map(|v| parse_color_json(v, HdrColor::new(0.2, 1.4, 2.0, 1.0)))
        .unwrap_or(HdrColor::new(0.2, 1.4, 2.0, 1.0));

    let card_elems: Vec<&JsxElement> = elem
        .children
        .iter()
        .filter_map(|n| match n {
            JsxNode::Element(e) if e.tag == "CardTexture" => Some(e.as_ref()),
            _ => None,
        })
        .collect();
    let n = card_elems.len();
    if n == 0 {
        return Ok(());
    }

    for (i, card) in card_elems.iter().enumerate() {
        let child_path = format!("{path}.{i}");
        let (card_id, mut card_props) = resolve_id_and_props(card, &child_path);
        if !card_props.contains_key("borderWidth") {
            card_props.insert("borderWidth".to_owned(), JsonValue::from(default_bw));
        }
        if !card_props.contains_key("cornerRadius") {
            card_props.insert("cornerRadius".to_owned(), JsonValue::from(default_cr));
        }
        if !card_props.contains_key("borderColor") {
            card_props.insert(
                "borderColor".to_owned(),
                serde_json::json!([default_bc.r, default_bc.g, default_bc.b, default_bc.a]),
            );
        }

        let angle = rot_y + (i as f32 / n as f32) * TAU;
        let pos = Vec3::new(angle.sin() * radius, y_offset, angle.cos() * radius);
        let model = Mat4::from_translation(pos)
            * Mat4::from_rotation_x(tilt_x)
            * Mat4::from_rotation_y(angle)
            * Mat4::from_scale(Vec3::new(card_w, card_h, 1.0));

        lower_single_card_texture(plan, &format!("{ring_id}:{card_id}"), card, &card_props, model, opacity)?;
    }
    Ok(())
}

pub(crate) fn lower_single_card_texture(
    plan: &mut FramePlan,
    name: &str,
    elem: &JsxElement,
    props: &Map<String, JsonValue>,
    model: Mat4,
    opacity: f32,
) -> Result<(), RuntimeError> {
    let width = props
        .get("width")
        .and_then(JsonValue::as_u64)
        .map(|v| (v as u32).clamp(64, 4096))
        .unwrap_or(640);
    let height = props
        .get("height")
        .and_then(JsonValue::as_u64)
        .map(|v| (v as u32).clamp(64, 4096))
        .unwrap_or(360);
    let clear_color = props
        .get("clearColor")
        .or_else(|| props.get("clear_color"))
        .map(|v| parse_color_json(v, HdrColor::new(0.01, 0.015, 0.025, 1.0)))
        .unwrap_or(HdrColor::new(0.01, 0.015, 0.025, 1.0));
    let camera = props.get("camera").map(parse_camera_3d).unwrap_or_default();

    let mut sub_commands = DrawStream::with_byte_capacity(4096);
    let mut sub_shapes = Vec::new();
    let mut sub_meshes = Vec::new();
    for ch in &elem.children {
        compile_subscene_node(ch, &mut sub_commands, &mut sub_shapes, &mut sub_meshes)?;
    }

    let sub_index = plan.sub_scenes.len() as u32;
    plan.sub_scenes.push(SubScenePlan {
        name: name.to_owned(),
        width,
        height,
        camera,
        clear_color,
        commands: sub_commands,
    });

    let border_width = prop_f32_any(props, &["borderWidth", "border_width"], 0.02);
    let corner_radius = prop_f32_any(props, &["cornerRadius", "corner_radius"], 0.05);
    let border_color = props
        .get("borderColor")
        .or_else(|| props.get("border_color"))
        .map(|v| parse_color_json(v, HdrColor::new(0.2, 1.6, 2.2, 1.0)))
        .unwrap_or(HdrColor::new(0.2, 1.6, 2.2, 1.0));
    let card_opacity = (opacity * prop_f32(props, "opacity", 1.0)).clamp(0.0, 1.0);

    plan.main_commands.sub_scene_card_3d(SubSceneCard3D::new(
        model,
        sub_index,
        card_opacity,
        border_width,
        corner_radius,
        border_color,
    ));
    Ok(())
}

fn compile_subscene_node(
    node: &JsxNode,
    stream: &mut DrawStream,
    shapes: &mut Vec<vmotion_core::Shape2D>,
    meshes: &mut Vec<vmotion_core::FilledMesh2D>,
) -> Result<(), RuntimeError> {
    let JsxNode::Element(elem) = node else {
        return Ok(());
    };
    match elem.tag.as_str() {
        "Canvas" => {
            if let Some(payload) = &elem.canvas
                && !payload.bytes.is_empty()
            {
                let _ = decode_canvas_buffer(&payload.bytes, stream, shapes, meshes)?;
            }
        }
        "Path2D" => {
            let _ = lower_path_2d(&elem.props, 1.0, stream, meshes);
        }
        "MathCurve2D" => {
            let _ = lower_math_curve_2d(&elem.props, 1.0, stream, shapes);
        }
        "PointCloud" => {
            if let Some(TypedBuffer::F32(data)) = elem.buffers.get("data") {
                let stride = elem
                    .props
                    .get("stride")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(8) as usize;
                let size = prop_f32(&elem.props, "size", 0.08);
                let col = elem
                    .props
                    .get("color")
                    .map(|v| parse_color_json(v, HdrColor::WHITE))
                    .unwrap_or(HdrColor::WHITE);
                let mut pts = Vec::new();
                if stride == 8 {
                    for c in data.chunks_exact(8) {
                        pts.push(Particle3D::new(
                            Vec3::new(c[0], c[1], c[2]),
                            c[3],
                            HdrColor::new(c[4], c[5], c[6], c[7]),
                        ));
                    }
                } else if stride == 3 || stride == 4 {
                    for c in data.chunks_exact(stride) {
                        pts.push(Particle3D::new(
                            Vec3::new(c[0], c[1], c[2]),
                            if stride == 4 { c[3] } else { size },
                            col,
                        ));
                    }
                }
                stream.point_cloud_3d(&pts, BlendMode::Additive);
            }
        }
        _ => {
            for ch in &elem.children {
                compile_subscene_node(ch, stream, shapes, meshes)?;
            }
        }
    }
    Ok(())
}
