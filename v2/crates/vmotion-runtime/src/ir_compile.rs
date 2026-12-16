//! Retained JSX-to-`FramePlan` IR compiler with deterministic Overrides, zero-registration asset
//! discovery, timeline `<Audio>` collection, `<CardRing>`/`<CardTexture>` `SubScenePlan` lowering,
//! and declarative domain attachments (`<Music>`, `<Model3D>`, `<NleSequence>`).

use crate::canvas_stream::{CanvasDecodeStats, decode_canvas_buffer};
use crate::error::{CompileDiagnostic, DiagnosticSeverity, RuntimeError, SourceLocation};
use crate::ir_helpers::{
    build_shape_2d, collect_text_children, deterministic_u64_id, expand_repeater_2d,
    lower_into_matte_side, lower_math_curve_2d, lower_path_2d, parse_blend, parse_vec3, prop_bool,
    prop_f32, prop_f32_any, prop_str, shape_text_node,
};
use crate::ir_lower_3d::{
    lower_card_ring, lower_mesh_3d, lower_point_cloud, lower_single_card_texture, lower_wireframe,
};
use crate::ir_scene_helpers::{
    apply_postfx_props, build_transform_3d, parse_camera_3d, parse_lights, parse_nle_clip_effect,
    parse_shader_uniforms,
};
pub use crate::ir_types::{
    CollectedAudioClip, CompiledFrame, DiscoveredAsset, EvaluatedNodeMeta, OverridesMap,
    PythonLayerRequest, WebLayerRequest,
};
use crate::js_engine::{
    EvaluatedJsxTree, JsxElement, JsxNode, VideoConfig, parse_color_json, parse_timecode_value,
};
use glam::Vec3;
use serde_json::{Map, Value as JsonValue};
use std::path::Path;
use vmotion_assets::{FontFamily, TextAlign, TextEngine, TextStyle, load_image_file};
use vmotion_core::{
    BackdropGlassRect2D, BlendMode, CustomShaderPass, FramePlan, HdrColor, ImageQuad2D,
    MatteGroup2D, RasterScene3D,
};

/// Compile an [`EvaluatedJsxTree`] into a GPU-ready [`CompiledFrame`] with optional non-destructive
/// [`OverridesMap`] applied deterministically to matching node IDs.
pub fn compile_jsx_to_frame(
    tree: &EvaluatedJsxTree,
    config: &VideoConfig,
    project_dir: &Path,
    text_engine: &TextEngine,
    overrides: Option<&OverridesMap>,
) -> Result<CompiledFrame, RuntimeError> {
    let mut compiler = IrCompiler {
        config,
        project_dir,
        text_engine,
        overrides,
        plan: FramePlan {
            clear_color: config.background,
            ..FramePlan::default()
        },
        nodes: Vec::new(),
        audio_clips: Vec::new(),
        asset_paths: Vec::new(),
        embedded_music_specs: Vec::new(),
        embedded_model3d_specs: Vec::new(),
        embedded_nle_specs: Vec::new(),
        python_layers: Vec::new(),
        web_layers: Vec::new(),
        canvas_stats: CanvasDecodeStats::default(),
        diagnostics: Vec::new(),
        canvas_w: config.width as f32,
        canvas_h: config.height as f32,
    };

    for (idx, root) in tree.roots.iter().enumerate() {
        compiler.lower_node(root, &format!("{idx}"), 1.0, [0.0, 0.0], 0.0)?;
    }

    Ok(CompiledFrame {
        plan: compiler.plan,
        nodes: compiler.nodes,
        audio_clips: compiler.audio_clips,
        asset_paths: compiler.asset_paths,
        embedded_music_specs: compiler.embedded_music_specs,
        embedded_model3d_specs: compiler.embedded_model3d_specs,
        embedded_nle_specs: compiler.embedded_nle_specs,
        python_layers: compiler.python_layers,
        web_layers: compiler.web_layers,
        canvas_stats: compiler.canvas_stats,
        diagnostics: compiler.diagnostics,
    })
}

struct IrCompiler<'a> {
    config: &'a VideoConfig,
    project_dir: &'a Path,
    text_engine: &'a TextEngine,
    overrides: Option<&'a OverridesMap>,
    plan: FramePlan,
    nodes: Vec<EvaluatedNodeMeta>,
    audio_clips: Vec<CollectedAudioClip>,
    asset_paths: Vec<DiscoveredAsset>,
    embedded_music_specs: Vec<JsonValue>,
    embedded_model3d_specs: Vec<JsonValue>,
    embedded_nle_specs: Vec<JsonValue>,
    python_layers: Vec<PythonLayerRequest>,
    web_layers: Vec<WebLayerRequest>,
    canvas_stats: CanvasDecodeStats,
    diagnostics: Vec<CompileDiagnostic>,
    canvas_w: f32,
    canvas_h: f32,
}

impl<'a> IrCompiler<'a> {
    fn register_asset(&mut self, kind: &str, path: &str) {
        if path.is_empty() || path.starts_with("builtin:") {
            return;
        }
        let item = DiscoveredAsset {
            kind: kind.to_owned(),
            path: path.to_owned(),
        };
        if !self.asset_paths.contains(&item) {
            self.asset_paths.push(item);
        }
    }

    fn resolve_id_and_props(
        overrides: Option<&OverridesMap>,
        elem: &JsxElement,
        structural_path: &str,
    ) -> (String, Map<String, JsonValue>) {
        let stable_id = elem
            .props
            .get("id")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if let Some(key) = &elem.key {
                    format!("{}:{}:{}", elem.tag.to_ascii_lowercase(), structural_path, key)
                } else {
                    format!("{}:{}", elem.tag.to_ascii_lowercase(), structural_path)
                }
            });

        let mut merged = elem.props.clone();
        if let Some(ov_map) = overrides
            && let Some(ov_val) = ov_map.get(&stable_id)
            && let Some(ov_obj) = ov_val.as_object()
        {
            for (k, v) in ov_obj {
                merged.insert(k.clone(), v.clone());
            }
        }
        (stable_id, merged)
    }

    fn record_meta(
        &mut self,
        id: String,
        tag: &str,
        bbox: [f32; 4],
        source: Option<SourceLocation>,
        props: Map<String, JsonValue>,
    ) {
        self.nodes.push(EvaluatedNodeMeta {
            id,
            tag: tag.to_owned(),
            bbox,
            source,
            props,
        });
    }

    fn lower_node(
        &mut self,
        node: &JsxNode,
        path: &str,
        parent_opacity: f32,
        offset_xy: [f32; 2],
        section_start_sec: f64,
    ) -> Result<(), RuntimeError> {
        let JsxNode::Element(elem) = node else {
            return Ok(());
        };

        let (id, mut props) = Self::resolve_id_and_props(self.overrides, elem, path);
        if !prop_bool(&props, "enabled", true) {
            return Ok(());
        }
        let opacity = (parent_opacity * prop_f32(&props, "opacity", 1.0)).clamp(0.0, 1.0);
        let full_bbox = [0.0, 0.0, self.canvas_w, self.canvas_h];

        match elem.tag.as_str() {
            "Video" => {
                if let Some(bg) = props.get("background") {
                    self.plan.clear_color = parse_color_json(bg, self.plan.clear_color);
                }
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, section_start_sec)?;
                }
            }

            "Section" => {
                let abs_start = props
                    .get("__absStartSec")
                    .and_then(JsonValue::as_f64)
                    .unwrap_or_else(|| {
                        let s = props
                            .get("start")
                            .map(|v| parse_timecode_value(v, self.config.fps.as_f64(), self.config.bpm, self.config.beat_offset_sec))
                            .unwrap_or(0.0);
                        section_start_sec + s
                    });
                if prop_bool(&props, "__active", true) {
                    self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
                }
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, abs_start)?;
                }
            }

            "Audio" => self.lower_audio(id, elem, props, section_start_sec),

            "Text" => {
                if offset_xy[0].abs() > 1e-4 {
                    props.insert("x".to_owned(), JsonValue::from(prop_f32(&props, "x", 0.0) + offset_xy[0]));
                }
                if offset_xy[1].abs() > 1e-4 {
                    props.insert("y".to_owned(), JsonValue::from(prop_f32(&props, "y", 0.0) + offset_xy[1]));
                }
                let text = prop_str(&props, "text")
                    .map(str::to_owned)
                    .unwrap_or_else(|| collect_text_children(&elem.children));
                let bbox = shape_text_node(
                    self.text_engine,
                    &text,
                    &props,
                    opacity,
                    &mut self.plan.glyph_bitmaps,
                    &mut self.plan.text_glyphs,
                );
                props.insert("text".to_owned(), JsonValue::String(text));
                self.record_meta(id, &elem.tag, bbox, elem.source.clone(), props);
            }

            "Shape2D" => {
                let mut shape = build_shape_2d(&props, opacity);
                shape.center_size[0] += offset_xy[0];
                shape.center_size[1] += offset_xy[1];
                let bbox = [
                    shape.center_size[0] - shape.center_size[2],
                    shape.center_size[1] - shape.center_size[3],
                    shape.center_size[2] * 2.0,
                    shape.center_size[3] * 2.0,
                ];
                self.plan.shapes_2d.push(shape);
                self.record_meta(id, &elem.tag, bbox, elem.source.clone(), props);
            }

            "Repeater2D" => {
                let mut shapes = expand_repeater_2d(&props, opacity);
                let (mut min_x, mut min_y, mut max_x, mut max_y) =
                    (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
                for s in &mut shapes {
                    s.center_size[0] += offset_xy[0];
                    s.center_size[1] += offset_xy[1];
                    min_x = min_x.min(s.center_size[0] - s.center_size[2]);
                    min_y = min_y.min(s.center_size[1] - s.center_size[3]);
                    max_x = max_x.max(s.center_size[0] + s.center_size[2]);
                    max_y = max_y.max(s.center_size[1] + s.center_size[3]);
                }
                self.plan.shapes_2d.extend(shapes);
                let bbox = if min_x.is_finite() {
                    [min_x, min_y, max_x - min_x, max_y - min_y]
                } else {
                    [0.0; 4]
                };
                self.record_meta(id, &elem.tag, bbox, elem.source.clone(), props);
            }

            "Path2D" => {
                let bbox = lower_path_2d(&props, opacity, &mut self.plan.main_commands, &mut self.plan.filled_meshes_2d);
                self.record_meta(id, &elem.tag, bbox, elem.source.clone(), props);
            }

            "MathCurve2D" => {
                let bbox = lower_math_curve_2d(&props, opacity, &mut self.plan.main_commands, &mut self.plan.shapes_2d);
                self.record_meta(id, &elem.tag, bbox, elem.source.clone(), props);
            }

            "MatteGroup" => {
                let mut group = MatteGroup2D {
                    invert: prop_bool(&props, "invert", false),
                    ..Default::default()
                };
                for mnode in &elem.matte {
                    lower_into_matte_side(self.text_engine, &mut self.plan.glyph_bitmaps, mnode, opacity, true, &mut group);
                }
                for cnode in &elem.children {
                    lower_into_matte_side(self.text_engine, &mut self.plan.glyph_bitmaps, cnode, opacity, false, &mut group);
                }
                self.plan.matte_groups_2d.push(group);
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "Scene3D" => {
                self.lower_scene_3d(id, elem, props, path, opacity, offset_xy, section_start_sec)?;
            }

            "PointCloud" => {
                lower_point_cloud(&mut self.plan, elem, &props, opacity);
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "Wireframe" => {
                lower_wireframe(&mut self.plan, elem, &props, opacity);
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "Mesh3D" => {
                if let Some(gltf_path) = lower_mesh_3d(&mut self.plan, &id, &props) {
                    self.register_asset("model3d", &gltf_path);
                }
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "CardRing" => {
                let overrides = self.overrides;
                lower_card_ring(&mut self.plan, &id, elem, &props, path, opacity, |e, p| {
                    Self::resolve_id_and_props(overrides, e, p)
                })?;
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "CardTexture" => {
                let model = build_transform_3d(&props);
                lower_single_card_texture(&mut self.plan, &id, elem, &props, model, opacity)?;
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "Canvas" => self.lower_canvas(id, elem, props, opacity, offset_xy)?,

            "Shader" => {
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, section_start_sec)?;
                }
                self.lower_shader(&id, &props, elem.source.as_ref());
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "PostFX" => {
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, section_start_sec)?;
                }
                if let Some(lut_src) = prop_str(&props, "lut") {
                    self.register_asset("lut", lut_src);
                }
                apply_postfx_props(
                    &props,
                    self.project_dir,
                    &mut self.plan.clear_color,
                    &mut self.plan.bloom,
                    &mut self.plan.water,
                    &mut self.plan.pv_stylize,
                    &mut self.plan.grade,
                    &mut self.plan.custom_shaders,
                );
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "VideoClip" => {
                if let Some(src) = prop_str(&props, "src") {
                    self.register_asset("video", src);
                }
                if let Some(effect) = parse_nle_clip_effect(&props) {
                    self.plan.nle_effects.push(effect);
                }
                self.record_meta(id, &elem.tag, full_bbox, elem.source.clone(), props);
            }

            "NleSequence" | "Music" | "Model3D" => self.lower_domain_attachment(id, elem, props),

            "PythonLayer" => self.lower_python_layer(id, elem, props, opacity, offset_xy),

            "WebLayer" => self.lower_web_layer(id, elem, props, opacity, offset_xy),

            "Group" => {
                let gx = prop_f32(&props, "x", 0.0);
                let gy = prop_f32(&props, "y", 0.0);
                let gw = prop_f32(&props, "width", self.canvas_w);
                let gh = prop_f32(&props, "height", self.canvas_h);
                let next_off = [offset_xy[0] + gx, offset_xy[1] + gy];
                self.record_meta(id, &elem.tag, [next_off[0], next_off[1], gw, gh], elem.source.clone(), props);
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, next_off, section_start_sec)?;
                }
            }

            "Image2D" => {
                let src = prop_str(&props, "src").unwrap_or("").to_owned();
                self.register_asset("image", &src);
                let bbox = self.try_load_image_quad(
                    &src,
                    prop_f32(&props, "x", 0.0) + offset_xy[0],
                    prop_f32(&props, "y", 0.0) + offset_xy[1],
                    props.get("width").and_then(JsonValue::as_f64).map(|v| v as f32),
                    props.get("height").and_then(JsonValue::as_f64).map(|v| v as f32),
                    prop_f32(&props, "radius", 0.0),
                    props.get("tint").map(|v| parse_color_json(v, HdrColor::WHITE)).unwrap_or(HdrColor::WHITE).with_alpha(opacity),
                    parse_blend(props.get("blend")),
                );
                self.record_meta(id, &elem.tag, bbox, elem.source.clone(), props);
            }

            "GlassPanel" => {
                let cx = prop_f32(&props, "cx", self.canvas_w * 0.5) + offset_xy[0];
                let cy = prop_f32(&props, "cy", self.canvas_h * 0.5) + offset_xy[1];
                let w = prop_f32(&props, "width", 400.0);
                let h = prop_f32(&props, "height", 200.0);
                self.plan.glass_panels.push(BackdropGlassRect2D {
                    cx,
                    cy,
                    width: w,
                    height: h,
                    corner_radius: prop_f32_any(&props, &["cornerRadius", "corner_radius"], 12.0),
                    rotation_rad: prop_f32_any(&props, &["rotationRad", "rotation_rad"], 0.0),
                    blur_radius_px: prop_f32_any(&props, &["blurRadiusPx", "blur_radius_px"], 14.0),
                    refraction_px: prop_f32_any(&props, &["refractionPx", "refraction_px"], 6.0),
                    tint: props.get("tint").map(|v| parse_color_json(v, HdrColor::new(0.08, 0.1, 0.14, 0.45))).unwrap_or(HdrColor::new(0.08, 0.1, 0.14, 0.45)),
                    border_color: props.get("borderColor").or_else(|| props.get("border_color")).map(|v| parse_color_json(v, HdrColor::new(1.0, 1.0, 1.0, 0.35))).unwrap_or(HdrColor::new(1.0, 1.0, 1.0, 0.35)),
                    border_width: prop_f32_any(&props, &["borderWidth", "border_width"], 1.5),
                });
                self.record_meta(id, &elem.tag, [cx - w * 0.5, cy - h * 0.5, w, h], elem.source.clone(), props);
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, section_start_sec)?;
                }
            }

            _ => {
                for (i, ch) in elem.children.iter().enumerate() {
                    self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, section_start_sec)?;
                }
            }
        }
        Ok(())
    }

    fn lower_audio(
        &mut self,
        id: String,
        elem: &JsxElement,
        props: Map<String, JsonValue>,
        section_start_sec: f64,
    ) {
        let src = prop_str(&props, "src").unwrap_or("").to_owned();
        if !src.is_empty() {
            self.register_asset("audio", &src);
            let tc = |v: &JsonValue| {
                parse_timecode_value(v, self.config.fps.as_f64(), self.config.bpm, self.config.beat_offset_sec)
            };
            let abs_at = props
                .get("__absAtSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or_else(|| section_start_sec + props.get("at").map(tc).unwrap_or(0.0));
            let gain = prop_f32(&props, "gain", 1.0).max(0.0);
            let gain_db = props
                .get("gainDb")
                .or_else(|| props.get("gain_db"))
                .and_then(JsonValue::as_f64)
                .map(|v| v as f32)
                .unwrap_or_else(|| if gain <= 1e-5 { -120.0 } else { 20.0 * gain.log10() });
            self.audio_clips.push(CollectedAudioClip {
                node_id: id.clone(),
                src,
                timeline_start_sec: abs_at,
                source_in_sec: props.get("sourceIn").map(tc).unwrap_or(0.0),
                duration_sec: props.get("duration").map(tc),
                gain,
                gain_db,
                fade_in_sec: prop_f32_any(&props, &["fadeIn", "fade_in"], 0.0) as f64,
                fade_out_sec: prop_f32_any(&props, &["fadeOut", "fade_out"], 0.0) as f64,
                pan: prop_f32(&props, "pan", 0.0).clamp(-1.0, 1.0),
                loop_clip: prop_bool(&props, "loop", false),
                is_voiceover: prop_bool(&props, "isVoiceover", false),
                source: elem.source.clone(),
            });
        }
        self.record_meta(id, &elem.tag, [0.0; 4], elem.source.clone(), props);
    }

    #[allow(clippy::too_many_arguments)]
    fn lower_scene_3d(
        &mut self,
        id: String,
        elem: &JsxElement,
        props: Map<String, JsonValue>,
        path: &str,
        opacity: f32,
        offset_xy: [f32; 2],
        section_start_sec: f64,
    ) -> Result<(), RuntimeError> {
        if let Some(cam_val) = props.get("camera") {
            self.plan.camera = parse_camera_3d(cam_val);
        }
        if let Some(cc) = props.get("clearColor").or_else(|| props.get("clear_color")) {
            self.plan.clear_color = parse_color_json(cc, self.plan.clear_color);
        }
        let lights = parse_lights(props.get("lights"));
        if !lights.is_empty()
            || props.contains_key("ambientSky")
            || props.contains_key("ambientGround")
            || props.contains_key("fogDensity")
        {
            let scene = self.plan.raster_3d.get_or_insert_with(RasterScene3D::default);
            if !lights.is_empty() {
                scene.lights = lights;
            }
            if props.contains_key("ambientSky") {
                scene.ambient_sky = parse_vec3(props.get("ambientSky"), Vec3::from(scene.ambient_sky)).to_array();
            }
            if props.contains_key("ambientGround") {
                scene.ambient_ground = parse_vec3(props.get("ambientGround"), Vec3::from(scene.ambient_ground)).to_array();
            }
            scene.fog_density = prop_f32(&props, "fogDensity", scene.fog_density);
            scene.fog_start = prop_f32(&props, "fogStart", scene.fog_start);
            if props.contains_key("fogColor") {
                scene.fog_color = parse_vec3(props.get("fogColor"), Vec3::from(scene.fog_color)).to_array();
            }
        }
        self.record_meta(id, &elem.tag, [0.0, 0.0, self.canvas_w, self.canvas_h], elem.source.clone(), props);
        for (i, ch) in elem.children.iter().enumerate() {
            self.lower_node(ch, &format!("{path}.{i}"), opacity, offset_xy, section_start_sec)?;
        }
        Ok(())
    }

    fn lower_canvas(
        &mut self,
        id: String,
        elem: &JsxElement,
        props: Map<String, JsonValue>,
        opacity: f32,
        offset_xy: [f32; 2],
    ) -> Result<(), RuntimeError> {
        let cw = prop_f32(&props, "width", self.canvas_w);
        let ch = prop_f32(&props, "height", self.canvas_h);
        if let Some(payload) = &elem.canvas {
            if !payload.bytes.is_empty() {
                let stats = decode_canvas_buffer(
                    &payload.bytes,
                    &mut self.plan.main_commands,
                    &mut self.plan.shapes_2d,
                    &mut self.plan.filled_meshes_2d,
                )?;
                self.canvas_stats.command_count += stats.command_count;
                self.canvas_stats.polyline_count += stats.polyline_count;
                self.canvas_stats.particle_count += stats.particle_count;
                self.canvas_stats.wire_edge_count += stats.wire_edge_count;
                self.canvas_stats.shape_count += stats.shape_count;
                self.canvas_stats.filled_mesh_count += stats.filled_mesh_count;
            }
            for td in &payload.texts {
                let style = TextStyle {
                    font_size: td.font_size,
                    line_height: td.font_size * 1.25,
                    family: match td.family.as_str() {
                        "mono" => FontFamily::Monospace,
                        "serif" => FontFamily::Serif,
                        _ => FontFamily::SansSerif,
                    },
                    weight: 600,
                    align: match td.align.as_str() {
                        "center" => TextAlign::Center,
                        "right" => TextAlign::Right,
                        _ => TextAlign::Left,
                    },
                    color: td.color.with_alpha((td.color.a * opacity).clamp(0.0, 1.0)),
                    shadow: None,
                    glow: None,
                    blend: td.blend,
                };
                self.text_engine.layout_text(
                    &td.text,
                    td.x + offset_xy[0],
                    td.y + offset_xy[1],
                    td.max_width.unwrap_or(cw),
                    td.font_size * 2.0,
                    &style,
                    &mut self.plan.glyph_bitmaps,
                    &mut self.plan.text_glyphs,
                );
            }
            for im in &payload.images {
                self.register_asset("image", &im.src);
                self.try_load_image_quad(
                    &im.src,
                    im.x + offset_xy[0],
                    im.y + offset_xy[1],
                    im.width,
                    im.height,
                    0.0,
                    HdrColor::WHITE.with_alpha((im.alpha * opacity).clamp(0.0, 1.0)),
                    im.blend,
                );
            }
        }
        self.record_meta(id, &elem.tag, [offset_xy[0], offset_xy[1], cw, ch], elem.source.clone(), props);
        Ok(())
    }

    fn lower_domain_attachment(
        &mut self,
        id: String,
        elem: &JsxElement,
        props: Map<String, JsonValue>,
    ) {
        let (kind, full_box) = match elem.tag.as_str() {
            "Music" => {
                if let Some(sf2) = prop_str(&props, "soundfont") {
                    self.register_asset("soundfont", sf2);
                }
                ("music", [0.0; 4])
            }
            "Model3D" => ("model3d", [0.0, 0.0, self.canvas_w, self.canvas_h]),
            _ => ("nle", [0.0, 0.0, self.canvas_w, self.canvas_h]),
        };
        if let Some(src) = prop_str(&props, "src") {
            self.register_asset(kind, src);
        }
        let mut payload = props
            .get("spec")
            .cloned()
            .unwrap_or_else(|| JsonValue::Object(props.clone()));
        if let Some(obj) = payload.as_object_mut() {
            obj.entry("node_id".to_owned())
                .or_insert_with(|| JsonValue::String(id.clone()));
            if let Some(src) = prop_str(&props, "src") {
                obj.entry("src".to_owned())
                    .or_insert_with(|| JsonValue::String(src.to_owned()));
            }
        }
        match elem.tag.as_str() {
            "Music" => self.embedded_music_specs.push(payload),
            "Model3D" => self.embedded_model3d_specs.push(payload),
            _ => self.embedded_nle_specs.push(payload),
        }
        self.record_meta(id, &elem.tag, full_box, elem.source.clone(), props);
    }

    fn lower_python_layer(
        &mut self,
        id: String,
        elem: &JsxElement,
        props: Map<String, JsonValue>,
        opacity: f32,
        offset_xy: [f32; 2],
    ) {
        let src = prop_str(&props, "src").unwrap_or("").to_owned();
        self.register_asset("python", &src);
        let w = props.get("width").and_then(JsonValue::as_u64).map(|v| v as u32).unwrap_or(self.config.width);
        let h = props.get("height").and_then(JsonValue::as_u64).map(|v| v as u32).unwrap_or(self.config.height);
        let rect = [prop_f32(&props, "x", 0.0) + offset_xy[0], prop_f32(&props, "y", 0.0) + offset_xy[1], w as f32, h as f32];
        let args = props
            .get("args")
            .and_then(JsonValue::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        self.python_layers.push(PythonLayerRequest {
            node_id: id.clone(),
            src,
            width: w,
            height: h,
            args,
            params: props.get("params").cloned().unwrap_or(JsonValue::Object(Map::new())),
            timeout_ms: props.get("timeoutMs").and_then(JsonValue::as_u64),
            shm_buffers: props.get("shmBuffers").and_then(JsonValue::as_u64).map(|v| (v as u32).clamp(1, 4)).unwrap_or(2),
            rect,
            opacity,
            blend: parse_blend(props.get("blend")),
            source: elem.source.clone(),
        });
        self.record_meta(id, &elem.tag, rect, elem.source.clone(), props);
    }

    fn lower_web_layer(
        &mut self,
        id: String,
        elem: &JsxElement,
        props: Map<String, JsonValue>,
        opacity: f32,
        offset_xy: [f32; 2],
    ) {
        let src = prop_str(&props, "src").unwrap_or("").to_owned();
        self.register_asset("web", &src);
        let w = props.get("width").and_then(JsonValue::as_u64).map(|v| v as u32).unwrap_or(self.config.width);
        let h = props.get("height").and_then(JsonValue::as_u64).map(|v| v as u32).unwrap_or(self.config.height);
        let rect = [prop_f32(&props, "x", 0.0) + offset_xy[0], prop_f32(&props, "y", 0.0) + offset_xy[1], w as f32, h as f32];
        self.web_layers.push(WebLayerRequest {
            node_id: id.clone(),
            src,
            width: w,
            height: h,
            dpr: prop_f32(&props, "dpr", 1.0).clamp(0.5, 4.0),
            params: props.get("params").cloned().unwrap_or(JsonValue::Object(Map::new())),
            timeout_ms: props.get("timeoutMs").and_then(JsonValue::as_u64),
            transparent: prop_bool(&props, "transparent", true),
            rect,
            opacity,
            blend: parse_blend(props.get("blend")),
            source: elem.source.clone(),
        });
        self.record_meta(id, &elem.tag, rect, elem.source.clone(), props);
    }

    fn lower_shader(&mut self, id: &str, props: &Map<String, JsonValue>, source: Option<&SourceLocation>) {
        if let Some(passes) = props.get("passes").and_then(JsonValue::as_array) {
            for (idx, p) in passes.iter().enumerate() {
                if let Some(pobj) = p.as_object() {
                    let pass_id = prop_str(pobj, "id").map(str::to_owned).unwrap_or_else(|| format!("{id}:pass-{idx}"));
                    if let Some(wgsl) = self.resolve_wgsl(pobj, source) {
                        self.plan.custom_shaders.push(CustomShaderPass {
                            id: pass_id,
                            wgsl_source: wgsl,
                            uniforms: parse_shader_uniforms(pobj.get("uniforms")),
                        });
                    }
                }
            }
            return;
        }
        if let Some(wgsl) = self.resolve_wgsl(props, source) {
            self.plan.custom_shaders.push(CustomShaderPass {
                id: id.to_owned(),
                wgsl_source: wgsl,
                uniforms: parse_shader_uniforms(props.get("uniforms")),
            });
        }
    }

    fn resolve_wgsl(&mut self, props: &Map<String, JsonValue>, source: Option<&SourceLocation>) -> Option<String> {
        if let Some(inline) = prop_str(props, "wgsl") {
            return Some(inline.to_owned());
        }
        if let Some(src) = prop_str(props, "src") {
            self.register_asset("shader", src);
            match std::fs::read_to_string(self.project_dir.join(src)) {
                Ok(text) => return Some(text),
                Err(err) => self.diagnostics.push(CompileDiagnostic {
                    file: source.map(|s| s.file.clone()).unwrap_or_default(),
                    line: source.map(|s| s.line).unwrap_or(1),
                    col: source.map(|s| s.col).unwrap_or(1),
                    message: format!("failed to load shader '{src}': {err}"),
                    severity: DiagnosticSeverity::Warning,
                }),
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn try_load_image_quad(
        &mut self,
        src: &str,
        x: f32,
        y: f32,
        width: Option<f32>,
        height: Option<f32>,
        radius: f32,
        tint: HdrColor,
        blend: BlendMode,
    ) -> [f32; 4] {
        let img_id = deterministic_u64_id("image", src);
        let path = self.project_dir.join(src);
        let mut resolved_w = width.unwrap_or(0.0);
        let mut resolved_h = height.unwrap_or(0.0);
        if path.is_file()
            && let Ok(asset) = load_image_file(&path, img_id)
        {
            if resolved_w <= 0.0 {
                resolved_w = asset.width as f32;
            }
            if resolved_h <= 0.0 {
                resolved_h = asset.height as f32;
            }
            if !self.plan.images.iter().any(|i| i.id == img_id) {
                self.plan.images.push(asset);
            }
            let mut quad = ImageQuad2D::new(img_id, x, y, resolved_w, resolved_h)
                .with_radius(radius)
                .with_tint(tint);
            quad.blend = blend;
            self.plan.image_quads.push(quad);
        }
        [x, y, resolved_w, resolved_h]
    }
}

