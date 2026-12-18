//! 2D prop extraction, shape/repeater/path/curve/text builders for [`crate::ir_compile`].

use crate::js_engine::{JsxNode, parse_color_json};
use glam::{Vec2, Vec3};
use serde_json::{Map, Value as JsonValue};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use vmotion_assets::{FontFamily, TextAlign, TextEngine, TextStyle, TypographyOptions};
use vmotion_core::{
    BlendMode, DrawStream, GlyphBitmap, HdrColor, MathCurve2D, MatteGroup2D, Path2D, Repeater2D,
    Shape2D, Shape2DKind,
};

/// Deterministically hash a string key into a stable non-zero `u64` asset ID.
pub fn deterministic_u64_id(namespace: &str, key: &str) -> u64 {
    let mut h = DefaultHasher::new();
    namespace.hash(&mut h);
    key.hash(&mut h);
    h.finish().max(1)
}

/// Extract an `f32` prop with fallback default.
#[inline]
pub fn prop_f32(props: &Map<String, JsonValue>, key: &str, default: f32) -> f32 {
    props
        .get(key)
        .and_then(JsonValue::as_f64)
        .map(|v| v as f32)
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

/// Extract an optional `f32` prop trying multiple alias keys (`camelCase` / `snake_case`).
#[inline]
pub fn prop_f32_any(props: &Map<String, JsonValue>, keys: &[&str], default: f32) -> f32 {
    for &k in keys {
        if let Some(v) = props.get(k).and_then(JsonValue::as_f64)
            && v.is_finite()
        {
            return v as f32;
        }
    }
    default
}

/// Extract a `u32` prop with fallback default.
#[inline]
pub fn prop_u32(props: &Map<String, JsonValue>, key: &str, default: u32) -> u32 {
    props
        .get(key)
        .and_then(JsonValue::as_u64)
        .map(|v| v as u32)
        .unwrap_or(default)
}

/// Extract a `bool` prop with fallback default.
#[inline]
pub fn prop_bool(props: &Map<String, JsonValue>, key: &str, default: bool) -> bool {
    props.get(key).and_then(JsonValue::as_bool).unwrap_or(default)
}

/// Extract a `&str` prop.
#[inline]
pub fn prop_str<'a>(props: &'a Map<String, JsonValue>, key: &str) -> Option<&'a str> {
    props.get(key).and_then(JsonValue::as_str)
}

/// Parse a `Vec3` JSON array `[x, y, z]` with fallback default.
pub fn parse_vec3(val: Option<&JsonValue>, default: Vec3) -> Vec3 {
    let Some(arr) = val.and_then(JsonValue::as_array) else {
        return default;
    };
    Vec3::new(
        arr.first().and_then(JsonValue::as_f64).unwrap_or(default.x as f64) as f32,
        arr.get(1).and_then(JsonValue::as_f64).unwrap_or(default.y as f64) as f32,
        arr.get(2).and_then(JsonValue::as_f64).unwrap_or(default.z as f64) as f32,
    )
}

/// Parse a `Vec4` JSON array `[x, y, z, w]`.
pub fn parse_vec4(val: Option<&JsonValue>, default: [f32; 4]) -> [f32; 4] {
    let Some(arr) = val.and_then(JsonValue::as_array) else {
        return default;
    };
    [
        arr.first().and_then(JsonValue::as_f64).unwrap_or(default[0] as f64) as f32,
        arr.get(1).and_then(JsonValue::as_f64).unwrap_or(default[1] as f64) as f32,
        arr.get(2).and_then(JsonValue::as_f64).unwrap_or(default[2] as f64) as f32,
        arr.get(3).and_then(JsonValue::as_f64).unwrap_or(default[3] as f64) as f32,
    ]
}

/// Parse a `JsxBlendMode` string (case-insensitive) into `vmotion_core::BlendMode`.
pub fn parse_blend(val: Option<&JsonValue>) -> BlendMode {
    let Some(s) = val.and_then(JsonValue::as_str) else {
        return BlendMode::Alpha;
    };
    match s.to_ascii_lowercase().as_str() {
        "additive" | "add" | "lighter" => BlendMode::Additive,
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "difference" => BlendMode::Difference,
        _ => BlendMode::Alpha,
    }
}

/// Parse `Shape2DProps` / `Shape2DSpec` JSON map into `vmotion_core::Shape2D`.
pub fn build_shape_2d(props: &Map<String, JsonValue>, opacity: f32) -> Shape2D {
    let shape_name = prop_str(props, "shape").unwrap_or("rounded_rect");
    let cx = prop_f32(props, "cx", 0.0);
    let cy = prop_f32(props, "cy", 0.0);
    let width = prop_f32(props, "width", 100.0).max(1.0);
    let height = prop_f32(props, "height", width).max(1.0);
    let fill_raw = props
        .get("fill")
        .or_else(|| props.get("fill_start"))
        .map(|v| parse_color_json(v, HdrColor::WHITE))
        .unwrap_or(HdrColor::WHITE);
    let fill = fill_raw.with_alpha((fill_raw.a * opacity).clamp(0.0, 1.0));

    let kind = match shape_name {
        "circle" => Shape2DKind::Circle,
        "ring" => Shape2DKind::Ring,
        "arc" => Shape2DKind::Arc,
        "polygon" => Shape2DKind::Polygon,
        "star" | "swiss_sparkle" => Shape2DKind::Star,
        "cross" => Shape2DKind::Cross,
        "capsule" => Shape2DKind::Capsule,
        "chevron" => Shape2DKind::Chevron,
        _ => Shape2DKind::RoundedRect,
    };

    let mut s = Shape2D::new(kind, cx, cy, width * 0.5, height * 0.5, fill);
    s.xform[0] = prop_f32_any(props, &["rotationRad", "rotation_rad"], 0.0);
    s.xform[1] = prop_f32_any(props, &["skewX", "skew_x"], 0.0);
    s.xform[2] = prop_f32_any(props, &["cornerRadius", "corner_radius"], 0.0).max(0.0);

    if shape_name == "swiss_sparkle" {
        s.params[0] = 4.0;
        s.params[1] = 0.20;
    } else {
        s.params[0] = prop_f32(props, "param0", match kind {
            Shape2DKind::Polygon => 6.0,
            Shape2DKind::Star => 5.0,
            Shape2DKind::Ring | Shape2DKind::Arc => 6.0,
            Shape2DKind::Cross | Shape2DKind::Chevron => 0.22,
            _ => 0.0,
        });
        s.params[1] = prop_f32(props, "param1", match kind {
            Shape2DKind::Star => 0.45,
            _ => 0.0,
        });
        s.params[2] = prop_f32(props, "param2", match kind {
            Shape2DKind::Arc => std::f32::consts::PI,
            Shape2DKind::Ring => 0.55,
            _ => 0.0,
        });
    }

    if let Some(fe_val) = props.get("fillEnd").or_else(|| props.get("fill_end"))
        && !fe_val.is_null()
    {
        let fe = parse_color_json(fe_val, fill).with_alpha(fill.a.clamp(0.0, 1.0));
        let mode = prop_str(props, "gradientMode")
            .or_else(|| prop_str(props, "gradient_mode"))
            .unwrap_or("linear");
        if mode == "radial" {
            s = s.with_radial_gradient(fill, fe);
        } else if mode != "solid" {
            let ang = prop_f32_any(props, &["gradientAngleRad", "gradient_angle_rad"], 0.0);
            s = s.with_linear_gradient(fill, fe, ang);
        }
    }

    if let Some(st_val) = props.get("stroke").or_else(|| props.get("stroke_color"))
        && !st_val.is_null()
    {
        let st_c = parse_color_json(st_val, HdrColor::WHITE);
        let sw = prop_f32_any(props, &["strokeWidth", "stroke_width"], 2.0);
        if sw > 0.0 {
            s = s.with_stroke(sw, st_c.with_alpha((st_c.a * opacity).clamp(0.0, 1.0)));
        }
    }

    if let Some(cr) = props.get("clipRect").or_else(|| props.get("clip_rect"))
        && !cr.is_null()
    {
        let rect = parse_vec4(Some(cr), [0.0; 4]);
        s = s.with_clip_rect(rect[0], rect[1], rect[2], rect[3]);
    }

    s.with_blend(parse_blend(props.get("blend")))
}

/// Expand a `<Repeater2D>` props object into `Vec<Shape2D>`.
pub fn expand_repeater_2d(props: &Map<String, JsonValue>, opacity: f32) -> Vec<Shape2D> {
    let Some(tpl_map) = props.get("template").and_then(JsonValue::as_object) else {
        return Vec::new();
    };
    let template = build_shape_2d(tpl_map, opacity);
    let end_color = props
        .get("endColor")
        .or_else(|| props.get("end_color"))
        .filter(|v| !v.is_null())
        .map(|v| parse_color_json(v, HdrColor::WHITE));

    match prop_str(props, "mode").unwrap_or("linear") {
        "radial" => {
            let count = prop_u32(props, "count", 8);
            let cx = prop_f32_any(props, &["centerX", "center_x"], 960.0);
            let cy = prop_f32_any(props, &["centerY", "center_y"], 540.0);
            let radius = prop_f32(props, "radius", 200.0);
            let start_a = prop_f32_any(props, &["startAngleRad", "start_angle_rad"], 0.0);
            let sweep_a = prop_f32_any(props, &["sweepAngleRad", "sweep_angle_rad"], std::f32::consts::TAU);
            let align = prop_bool(
                props,
                if props.contains_key("alignTangent") { "alignTangent" } else { "align_tangent" },
                false,
            );
            Repeater2D::radial(template, count, Vec2::new(cx, cy), radius, start_a, sweep_a, align, end_color)
        }
        "grid" => {
            let cols = prop_u32(props, "cols", 4);
            let rows = prop_u32(props, "rows", 4);
            let cx = prop_f32_any(props, &["centerX", "center_x"], 960.0);
            let cy = prop_f32_any(props, &["centerY", "center_y"], 540.0);
            let dx = prop_f32_any(props, &["deltaX", "delta_x"], 64.0);
            let dy = prop_f32_any(props, &["deltaY", "delta_y"], 64.0);
            let rot = prop_f32_any(props, &["deltaRot", "delta_rot"], 0.0);
            Repeater2D::grid(template, Vec2::new(cx, cy), cols, rows, dx, dy, rot, end_color)
        }
        _ => {
            let count = prop_u32(props, "count", 4);
            let dx = prop_f32_any(props, &["deltaX", "delta_x"], 48.0);
            let dy = prop_f32_any(props, &["deltaY", "delta_y"], 0.0);
            let drot = prop_f32_any(props, &["deltaRot", "delta_rot"], 0.0);
            let sstep = prop_f32_any(props, &["scaleStep", "scale_step"], 0.0);
            Repeater2D::linear(template, count, Vec2::new(dx, dy), drot, sstep, end_color)
        }
    }
}

/// Emit a `<Path2D>` into `filled_meshes_2d` and/or `main_commands` and return its approximate bbox.
pub fn lower_path_2d(
    props: &Map<String, JsonValue>,
    opacity: f32,
    draw_stream: &mut DrawStream,
    filled_meshes: &mut Vec<vmotion_core::FilledMesh2D>,
) -> [f32; 4] {
    let svg_d = prop_str(props, "d").or_else(|| prop_str(props, "svg_d")).unwrap_or("");
    if svg_d.is_empty() {
        return [0.0; 4];
    }
    let ox = prop_f32_any(props, &["offsetX", "offset_x"], 0.0);
    let oy = prop_f32_any(props, &["offsetY", "offset_y"], 0.0);
    let rot = prop_f32_any(props, &["rotationRad", "rotation_rad"], 0.0);
    let sx = prop_f32_any(props, &["scaleX", "scale_x"], 1.0);
    let sy = prop_f32_any(props, &["scaleY", "scale_y"], 1.0);
    let blend = parse_blend(props.get("blend"));

    let path = Path2D::from_svg_d(svg_d).transformed(Vec2::new(ox, oy), rot, Vec2::new(sx, sy));

    if let Some(fill_v) = props.get("fill").or_else(|| props.get("fill_start"))
        && !fill_v.is_null()
    {
        let fc = parse_color_json(fill_v, HdrColor::WHITE);
        let fc = fc.with_alpha((fc.a * opacity).clamp(0.0, 1.0));
        let fe = props
            .get("fillEnd")
            .or_else(|| props.get("fill_end"))
            .filter(|v| !v.is_null())
            .map(|v| parse_color_json(v, fc).with_alpha(fc.a))
            .unwrap_or(fc);
        let grad_a = prop_f32_any(props, &["gradientAngleRad", "gradient_angle_rad"], 0.0);
        let mesh = path.to_filled_mesh(fc, fe, grad_a, blend, 0.5);
        if !mesh.indices.is_empty() {
            filled_meshes.push(mesh);
        }
    }

    if let Some(stroke_v) = props.get("stroke").or_else(|| props.get("stroke_start"))
        && !stroke_v.is_null()
    {
        let sc = parse_color_json(stroke_v, HdrColor::WHITE);
        let sc = sc.with_alpha((sc.a * opacity).clamp(0.0, 1.0));
        let se = props
            .get("strokeEnd")
            .or_else(|| props.get("stroke_end"))
            .filter(|v| !v.is_null())
            .map(|v| parse_color_json(v, sc).with_alpha(sc.a))
            .unwrap_or(sc);
        let sw = prop_f32_any(props, &["strokeWidth", "stroke_width"], 2.0).max(0.5);
        let t0 = prop_f32_any(props, &["trimStart", "trim_start"], 0.0);
        let t1 = prop_f32_any(props, &["trimEnd", "trim_end"], 1.0);
        let toff = prop_f32_any(props, &["trimOffset", "trim_offset"], 0.0);
        path.emit_trimmed_stroke(draw_stream, sw, 0.75, sc, se, blend, t0, t1, toff, 0.5);
    }

    let mut min_p = Vec2::splat(f32::INFINITY);
    let mut max_p = Vec2::splat(f32::NEG_INFINITY);
    for (pts, _) in path.flatten(1.0) {
        for p in pts {
            min_p = min_p.min(p);
            max_p = max_p.max(p);
        }
    }
    if min_p.x.is_finite() {
        [min_p.x, min_p.y, (max_p.x - min_p.x).max(0.0), (max_p.y - min_p.y).max(0.0)]
    } else {
        [ox, oy, 0.0, 0.0]
    }
}

/// Emit a `<MathCurve2D>` curve into `draw_stream` + optional leading tangent dot into `shapes_2d`.
pub fn lower_math_curve_2d(
    props: &Map<String, JsonValue>,
    opacity: f32,
    draw_stream: &mut DrawStream,
    shapes_2d: &mut Vec<Shape2D>,
) -> [f32; 4] {
    let curve = prop_str(props, "curve").unwrap_or("sine_wave");
    let cx = prop_f32(props, "cx", 960.0);
    let cy = prop_f32(props, "cy", 540.0);
    let sx = prop_f32_any(props, &["sizeX", "size_x"], 300.0);
    let sy = prop_f32_any(props, &["sizeY", "size_y"], 150.0);
    let p0 = prop_f32(props, "param0", 3.0);
    let p1 = prop_f32(props, "param1", 2.0);
    let phase = prop_f32_any(props, &["phaseRad", "phase_rad"], 0.0);
    let samples = prop_u32(props, "samples", 128) as usize;
    let width_px = prop_f32_any(props, &["widthPx", "width_px"], 2.5);
    let sc = props
        .get("color")
        .or_else(|| props.get("start_color"))
        .map(|v| parse_color_json(v, HdrColor::WHITE))
        .unwrap_or(HdrColor::WHITE);
    let sc = sc.with_alpha((sc.a * opacity).clamp(0.0, 1.0));
    let ec = props
        .get("endColor")
        .or_else(|| props.get("end_color"))
        .filter(|v| !v.is_null())
        .map(|v| parse_color_json(v, sc).with_alpha(sc.a))
        .unwrap_or(sc);
    let t0 = prop_f32_any(props, &["trimStart", "trim_start"], 0.0);
    let t1 = prop_f32_any(props, &["trimEnd", "trim_end"], 1.0);
    let toff = prop_f32_any(props, &["trimOffset", "trim_offset"], 0.0);
    let blend = parse_blend(props.get("blend"));

    let (pts, closed) = match curve {
        "lissajous" => (MathCurve2D::lissajous(Vec2::new(cx, cy), sx, sy, p0, p1, phase, samples), true),
        "rose_curve" => (MathCurve2D::rose_curve(Vec2::new(cx, cy), sx, p0, phase, samples), true),
        "heart_curve" => (MathCurve2D::heart_curve(Vec2::new(cx, cy), sx, samples), true),
        "spiral" => (MathCurve2D::spiral(Vec2::new(cx, cy), sy.min(sx) * 0.1, sx, p0, phase, samples), false),
        _ => (MathCurve2D::sine_wave(Vec2::new(cx - sx * 0.5, cy), sx, sy, p0, phase, samples), false),
    };

    let tip = MathCurve2D::emit_trimmed_polyline(&pts, closed, draw_stream, width_px, 0.75, sc, ec, blend, t0, t1, toff);
    if prop_bool(props, "showTangentDot", false)
        && let Some(tp) = tip
    {
        let dot_c = props
            .get("dotColor")
            .or_else(|| props.get("dot_color"))
            .map(|v| parse_color_json(v, ec))
            .unwrap_or(ec);
        shapes_2d.push(Shape2D::circle(tp.x, tp.y, (width_px * 2.2).max(4.0), dot_c).with_blend(blend));
    }

    [cx - sx, cy - sy, sx * 2.0, sy * 2.0]
}

/// Shape `<Text>` using `vmotion_assets::TextEngine` and return screen bbox `[x, y, w, h]`.
pub fn shape_text_node(
    text_engine: &TextEngine,
    text: &str,
    props: &Map<String, JsonValue>,
    opacity: f32,
    glyph_bitmaps: &mut Vec<vmotion_core::GlyphBitmap>,
    text_glyphs: &mut Vec<vmotion_core::TextGlyphInstance>,
) -> [f32; 4] {
    let x = prop_f32(props, "x", 0.0);
    let y = prop_f32(props, "y", 0.0);
    let width = prop_f32(props, "width", 1200.0).max(16.0);
    let height = prop_f32(props, "height", 200.0).max(16.0);
    let font_size = prop_f32_any(props, &["fontSize", "font_size"], 36.0).clamp(6.0, 512.0);
    let weight = prop_u32(props, "weight", 600).clamp(100, 900) as u16;
    let align = match prop_str(props, "align").unwrap_or("left") {
        "center" => TextAlign::Center,
        "right" => TextAlign::Right,
        _ => TextAlign::Left,
    };
    let family = match prop_str(props, "family").unwrap_or("sans") {
        "mono" | "monospace" => FontFamily::Monospace,
        "serif" => FontFamily::Serif,
        "sans" | "sans-serif" => FontFamily::SansSerif,
        other => FontFamily::Named(other.to_owned()),
    };
    let base_c = props
        .get("color")
        .map(|v| parse_color_json(v, HdrColor::WHITE))
        .unwrap_or(HdrColor::WHITE);
    let color = base_c.with_alpha((base_c.a * opacity).clamp(0.0, 1.0));
    let shadow = if prop_bool(props, "shadow", true) {
        Some((1.5, 2.0, HdrColor::new(0.0, 0.0, 0.0, 0.65 * opacity)))
    } else {
        None
    };
    let glow_r = prop_f32_any(props, &["glowRadius", "glow_radius"], 0.0);
    let glow = (glow_r > 0.1).then(|| (color.emission(1.4), glow_r));

    let style = TextStyle {
        font_size,
        line_height: font_size * 1.32,
        family,
        weight,
        align,
        color,
        shadow,
        glow,
        blend: parse_blend(props.get("blend")),
    };

    let italic = prop_bool(props, "italic", false);
    let letter_spacing = prop_f32_any(props, &["letterSpacing", "letter_spacing"], 0.0);
    let vertical = prop_bool(props, "vertical", false);
    let rotation_rad = prop_f32_any(props, &["rotationRad", "rotation_rad"], 0.0);
    let skew_x = prop_f32_any(props, &["skewX", "skew_x"], 0.0);
    let outline_px = prop_f32_any(props, &["outlinePx", "outline_px"], 0.0);
    let mode = prop_str(props, "mode").unwrap_or("standard");
    let progress = props.get("progress").and_then(JsonValue::as_f64).map(|v| v as f32);

    let use_editorial = italic
        || letter_spacing.abs() > 0.01
        || vertical
        || rotation_rad.abs() > 1e-4
        || skew_x.abs() > 1e-4
        || outline_px > 0.01
        || mode != "standard";

    if use_editorial {
        let mut opts = TypographyOptions {
            italic,
            letter_spacing_px: letter_spacing,
            vertical,
            rotation_rad,
            skew_x,
            slide_px: prop_f32_any(props, &["slidePx", "slide_px"], 20.0),
            tracking_spread_px: prop_f32_any(props, &["trackingSpread", "tracking_spread"], 10.0),
            outline_px: if mode == "outlined" { outline_px.max(2.0) } else { outline_px },
            outline_color: Some(color),
            inner_fill: props
                .get("innerFill")
                .or_else(|| props.get("inner_fill"))
                .filter(|v| !v.is_null())
                .map(|v| parse_color_json(v, HdrColor::BLACK)),
            ..Default::default()
        };
        if mode == "stagger_reveal" {
            opts.stagger_progress = Some(progress.unwrap_or(1.0));
        } else if mode == "cipher_reveal" {
            opts.cipher_progress = Some(progress.unwrap_or(1.0));
            opts.cipher_seed = 42;
        }
        if let Some(bounds) = text_engine.layout_editorial_text(
            text, x, y, width, height, &style, &opts, glyph_bitmaps, text_glyphs,
        ) {
            return [bounds.min_x, bounds.min_y, bounds.width(), bounds.height()];
        }
    } else {
        let before = text_glyphs.len();
        text_engine.layout_text(text, x, y, width, height, &style, glyph_bitmaps, text_glyphs);
        if text_glyphs.len() > before {
            let (mut min_x, mut min_y, mut max_x, mut max_y) =
                (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
            for g in &text_glyphs[before..] {
                min_x = min_x.min(g.x);
                min_y = min_y.min(g.y);
                max_x = max_x.max(g.x + g.width);
                max_y = max_y.max(g.y + g.height);
            }
            if min_x.is_finite() {
                return [min_x, min_y, (max_x - min_x).max(0.0), (max_y - min_y).max(0.0)];
            }
        }
    }
    [x, y, width, height]
}

/// Concatenate direct text children of a JSX element.
pub fn collect_text_children(children: &[JsxNode]) -> String {
    let mut out = String::new();
    for ch in children {
        if let JsxNode::Text(s) = ch {
            out.push_str(s);
        }
    }
    out
}

/// Lower one side (matte silhouette or masked content) of a `<MatteGroup>` into `MatteGroup2D`.
pub fn lower_into_matte_side(
    text_engine: &TextEngine,
    glyph_bitmaps: &mut Vec<GlyphBitmap>,
    node: &JsxNode,
    opacity: f32,
    is_matte: bool,
    group: &mut MatteGroup2D,
) {
    let JsxNode::Element(elem) = node else {
        return;
    };
    match elem.tag.as_str() {
        "Shape2D" => {
            let s = build_shape_2d(&elem.props, opacity);
            if is_matte {
                group.matte_shapes.push(s);
            } else {
                group.content_shapes.push(s);
            }
        }
        "Repeater2D" => {
            let shapes = expand_repeater_2d(&elem.props, opacity);
            if is_matte {
                group.matte_shapes.extend(shapes);
            } else {
                group.content_shapes.extend(shapes);
            }
        }
        "Text" => {
            let text = prop_str(&elem.props, "text")
                .map(str::to_owned)
                .unwrap_or_else(|| collect_text_children(&elem.children));
            let target = if is_matte {
                &mut group.matte_glyphs
            } else {
                &mut group.content_glyphs
            };
            shape_text_node(text_engine, &text, &elem.props, opacity, glyph_bitmaps, target);
        }
        _ => {
            for ch in &elem.children {
                lower_into_matte_side(text_engine, glyph_bitmaps, ch, opacity, is_matte, group);
            }
        }
    }
}
