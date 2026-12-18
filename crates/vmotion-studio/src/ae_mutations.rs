//! After Effects-style visual motion graphics, keyframe animation, easing curves,
//! blend modes, GPU transitions, no-code 2D graphic layers (`Text2D` / `Shape2D` / `GlassPanel`),
//! and composition-wide GPU `PostFx` mutations persisted atomically to `project.vmotion.json`.

use crate::ipc_types::{AeLayerUi, ClipTransitionUi, CompPostFxUi, KeyframeUi};
use serde_json::Value as JsonValue;
use std::collections::BTreeMap;
use vmotion_core::{
    AudioGpuFrame, BlendMode, Easing, Keyframe, PvStylizeSettings, TransitionKind,
};
use vmotion_nle::{AnimValue, ClipTransition, NleSequenceSpec, NleVideoClip};
use vmotion_project::{
    AnimScalar, ColorSpec, EasingName, EditorialTypoSpec, LayerItemSpec, LayerKindSpec,
    ProjectSpec, ScalarKey, Shape2DSpec, load_project,
};
use vmotion_service::{EditActor, ProjectJournal, ProjectKind, ProjectSession};

/// Returns `true` for composition-level AE ops (`add_ae_layer`, `update_ae_layer`,
/// `set_ae_layer_keyframe`, `delete_ae_layer_keyframe`, `apply_ae_layer_preset`,
/// `delete_ae_layer`, `update_post_fx`).
pub fn is_comp_ae_op(op_name: &str) -> bool {
    matches!(
        op_name,
        "add_ae_layer"
            | "update_ae_layer"
            | "set_ae_layer_keyframe"
            | "delete_ae_layer_keyframe"
            | "apply_ae_layer_preset"
            | "delete_ae_layer"
            | "update_post_fx"
    )
}

/// Convert `vmotion_core::Easing` into a stable UI string token.
pub fn easing_to_str(e: Easing) -> &'static str {
    match e {
        Easing::Hold => "hold",
        Easing::Linear => "linear",
        Easing::EaseInOutCubic | Easing::CubicBezier(_, _, _, _) => "ease_in_out",
        Easing::EaseOutExpo => "ease_out",
        Easing::EaseInExpo => "ease_in",
        Easing::BackOut => "back_out",
    }
}

/// Parse a UI easing token into `vmotion_core::Easing`.
pub fn parse_easing(raw: &str) -> Easing {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hold" => Easing::Hold,
        "ease_in_out" | "ease_in_out_cubic" | "easy_ease" => Easing::EaseInOutCubic,
        "ease_out" | "ease_out_expo" => Easing::EaseOutExpo,
        "ease_in" | "ease_in_expo" => Easing::EaseInExpo,
        "back_out" | "overshoot" => Easing::BackOut,
        _ => Easing::Linear,
    }
}

/// Convert `vmotion_project::EasingName` into a stable UI string token.
pub fn easing_name_to_str(e: EasingName) -> &'static str {
    match e {
        EasingName::Hold => "hold",
        EasingName::Linear => "linear",
        EasingName::EaseInOutCubic => "ease_in_out",
        EasingName::EaseOutExpo => "ease_out",
        EasingName::EaseInExpo => "ease_in",
        EasingName::BackOut => "back_out",
    }
}

/// Parse a UI easing token into `vmotion_project::EasingName`.
pub fn parse_easing_name(raw: &str) -> EasingName {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hold" => EasingName::Hold,
        "ease_in_out" | "ease_in_out_cubic" | "easy_ease" => EasingName::EaseInOutCubic,
        "ease_out" | "ease_out_expo" => EasingName::EaseOutExpo,
        "ease_in" | "ease_in_expo" => EasingName::EaseInExpo,
        "back_out" | "overshoot" => EasingName::BackOut,
        _ => EasingName::Linear,
    }
}

/// Convert `BlendMode` into a stable UI string token.
pub fn blend_mode_to_str(b: BlendMode) -> &'static str {
    match b {
        BlendMode::Alpha => "alpha",
        BlendMode::Additive => "additive",
        BlendMode::Multiply => "multiply",
        BlendMode::Screen => "screen",
        BlendMode::Difference => "difference",
    }
}

/// Parse a UI blend mode string into `BlendMode`.
pub fn parse_blend_mode(raw: &str) -> BlendMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "additive" | "add" => BlendMode::Additive,
        "multiply" => BlendMode::Multiply,
        "screen" => BlendMode::Screen,
        "difference" | "diff" => BlendMode::Difference,
        _ => BlendMode::Alpha,
    }
}

/// Convert `TransitionKind` into a stable UI string token.
pub fn transition_kind_to_str(k: TransitionKind) -> &'static str {
    match k {
        TransitionKind::CrossDissolve => "cross_dissolve",
        TransitionKind::HdrFlash => "hdr_flash",
        TransitionKind::WhipPan => "whip_pan",
        TransitionKind::ZoomPunch => "zoom_punch",
        TransitionKind::GlitchSplit => "glitch_split",
        TransitionKind::DiagonalWipe => "diagonal_wipe",
    }
}

/// Parse a UI transition kind string into `Option<TransitionKind>`.
pub fn parse_transition_kind(raw: &str) -> Option<TransitionKind> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "cross_dissolve" | "dissolve" => Some(TransitionKind::CrossDissolve),
        "hdr_flash" | "flash" => Some(TransitionKind::HdrFlash),
        "whip_pan" | "whip" => Some(TransitionKind::WhipPan),
        "zoom_punch" | "zoom" => Some(TransitionKind::ZoomPunch),
        "glitch_split" | "glitch" => Some(TransitionKind::GlitchSplit),
        "diagonal_wipe" | "wipe" => Some(TransitionKind::DiagonalWipe),
        _ => None,
    }
}

/// Convert a `ColorSpec` into a display `#RRGGBB` sRGB hex string.
pub fn color_spec_to_hex(spec: &ColorSpec) -> String {
    match spec {
        ColorSpec::Hex(s) if s.starts_with('#') && s.len() >= 7 => s[..7].to_owned(),
        _ => {
            let hdr = spec.to_hdr();
            let to_u8 = |v: f32| -> u8 {
                let srgb = v.clamp(0.0, 1.0).powf(1.0 / 2.2);
                (srgb * 255.0).round().clamp(0.0, 255.0) as u8
            };
            format!("#{:02x}{:02x}{:02x}", to_u8(hdr.r), to_u8(hdr.g), to_u8(hdr.b))
        }
    }
}

/// Extract clip transform keyframe channels (`x`, `y`, `scale`, `rotationDeg`, `opacity`)
/// for the AE dopesheet & Graph Editor.
pub fn extract_clip_keyframes(clip: &NleVideoClip) -> BTreeMap<String, Vec<KeyframeUi>> {
    let mut map = BTreeMap::new();
    let collect = |anim: &AnimValue, to_deg: bool| -> Vec<KeyframeUi> {
        match anim {
            AnimValue::Const(_) => Vec::new(),
            AnimValue::Keys { keys } => {
                let mut out: Vec<KeyframeUi> = keys
                    .iter()
                    .map(|k| KeyframeUi {
                        time_sec: (k.time * 1000.0).round() / 1000.0,
                        value: if to_deg { k.value.to_degrees() } else { k.value },
                        easing: easing_to_str(k.easing).to_owned(),
                    })
                    .collect();
                out.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
                out
            }
        }
    };
    map.insert("x".to_owned(), collect(&clip.transform.x, false));
    map.insert("y".to_owned(), collect(&clip.transform.y, false));
    map.insert("scale".to_owned(), collect(&clip.transform.scale_x, false));
    map.insert(
        "rotationDeg".to_owned(),
        collect(&clip.transform.rotation_rad, true),
    );
    map.insert("opacity".to_owned(), collect(&clip.transform.opacity, false));
    map
}

/// Extract clip incoming transition descriptor for UI display.
pub fn extract_clip_transition(clip: &NleVideoClip) -> Option<ClipTransitionUi> {
    clip.transition_in.map(|tr| ClipTransitionUi {
        kind: transition_kind_to_str(tr.kind).to_owned(),
        duration_sec: tr.duration_sec,
    })
}

fn anim_scalar_keyframes(anim: &AnimScalar, to_deg: bool) -> Vec<KeyframeUi> {
    match anim {
        AnimScalar::Keyframes { keys } => {
            let mut out: Vec<KeyframeUi> = keys
                .iter()
                .map(|k| KeyframeUi {
                    time_sec: (k.t * 1000.0).round() / 1000.0,
                    value: if to_deg { k.v.to_degrees() } else { k.v },
                    easing: easing_name_to_str(k.ease).to_owned(),
                })
                .collect();
            out.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
            out
        }
        _ => Vec::new(),
    }
}

/// Extract no-code AE graphic layers (`Text2D`, `Shape2D`, `GlassPanel`) and composition-wide
/// `PostFx` values evaluated at `current_sec` from a `ProjectSpec`.
pub fn extract_ae_layers_and_postfx(
    spec: &ProjectSpec,
    current_sec: f64,
) -> (Vec<AeLayerUi>, CompPostFxUi) {
    let audio = AudioGpuFrame::default();
    let mut ae_layers = Vec::new();
    let mut post_fx = CompPostFxUi::default();

    for layer in &spec.tracks {
        let end_sec = if layer.end_sec > layer.start_sec {
            layer.end_sec
        } else {
            spec.duration_sec.max(1.0)
        };
        let local_t = (current_sec - layer.start_sec).max(0.0);

        match &layer.kind {
            LayerKindSpec::Text2D {
                text,
                x,
                y,
                width,
                height,
                font_size,
                mode,
                color,
                accent_color,
                blend,
                typo,
                ..
            } => {
                let mut keyframes = BTreeMap::new();
                keyframes.insert("x".to_owned(), anim_scalar_keyframes(x, false));
                keyframes.insert("y".to_owned(), anim_scalar_keyframes(y, false));
                keyframes.insert(
                    "rotationDeg".to_owned(),
                    anim_scalar_keyframes(&typo.rotation_rad, true),
                );
                ae_layers.push(AeLayerUi {
                    id: layer.id.clone(),
                    kind: "text".to_owned(),
                    name: if text.is_empty() {
                        layer.id.clone()
                    } else {
                        text.chars().take(24).collect()
                    },
                    enabled: layer.enabled,
                    start_sec: layer.start_sec,
                    end_sec,
                    x: x.eval(local_t, &audio),
                    y: y.eval(local_t, &audio),
                    width: *width,
                    height: *height,
                    rotation_deg: typo.rotation_rad.eval(local_t, &audio).to_degrees(),
                    color: color_spec_to_hex(color),
                    accent_color: accent_color
                        .as_ref()
                        .map(color_spec_to_hex)
                        .unwrap_or_else(|| "#38bdf8".to_owned()),
                    blend: blend_mode_to_str(*blend).to_owned(),
                    text: Some(text.clone()),
                    font_size: Some(*font_size),
                    text_mode: Some(mode.clone()),
                    glow_radius: Some(typo.glow_radius),
                    shape: None,
                    corner_radius: None,
                    stroke_width: Some(typo.outline_px),
                    blur_radius: None,
                    keyframes,
                });
            }
            LayerKindSpec::Shape2D(sh) => {
                let mut keyframes = BTreeMap::new();
                keyframes.insert("x".to_owned(), anim_scalar_keyframes(&sh.cx, false));
                keyframes.insert("y".to_owned(), anim_scalar_keyframes(&sh.cy, false));
                keyframes.insert("width".to_owned(), anim_scalar_keyframes(&sh.width, false));
                keyframes.insert(
                    "rotationDeg".to_owned(),
                    anim_scalar_keyframes(&sh.rotation_rad, true),
                );
                let w = sh.width.eval(local_t, &audio);
                let h_raw = sh.height.eval(local_t, &audio);
                let h = if h_raw.abs() < 0.01 { w } else { h_raw };
                ae_layers.push(AeLayerUi {
                    id: layer.id.clone(),
                    kind: "shape".to_owned(),
                    name: format!("形状 · {}", sh.shape),
                    enabled: layer.enabled,
                    start_sec: layer.start_sec,
                    end_sec,
                    x: sh.cx.eval(local_t, &audio),
                    y: sh.cy.eval(local_t, &audio),
                    width: w,
                    height: h,
                    rotation_deg: sh.rotation_rad.eval(local_t, &audio).to_degrees(),
                    color: color_spec_to_hex(&sh.fill_start),
                    accent_color: sh
                        .stroke_color
                        .as_ref()
                        .map(color_spec_to_hex)
                        .unwrap_or_else(|| "#ffffff".to_owned()),
                    blend: blend_mode_to_str(sh.blend).to_owned(),
                    text: None,
                    font_size: None,
                    text_mode: None,
                    glow_radius: None,
                    shape: Some(sh.shape.clone()),
                    corner_radius: Some(sh.corner_radius.eval(local_t, &audio)),
                    stroke_width: Some(sh.stroke_width.eval(local_t, &audio)),
                    blur_radius: None,
                    keyframes,
                });
            }
            LayerKindSpec::GlassPanel {
                cx,
                cy,
                width,
                height,
                corner_radius,
                rotation_rad,
                blur_radius_px,
                tint,
                border_color,
                border_width,
                ..
            } => {
                let mut keyframes = BTreeMap::new();
                keyframes.insert("x".to_owned(), anim_scalar_keyframes(cx, false));
                keyframes.insert("y".to_owned(), anim_scalar_keyframes(cy, false));
                keyframes.insert("width".to_owned(), anim_scalar_keyframes(width, false));
                keyframes.insert(
                    "rotationDeg".to_owned(),
                    anim_scalar_keyframes(rotation_rad, true),
                );
                ae_layers.push(AeLayerUi {
                    id: layer.id.clone(),
                    kind: "glass".to_owned(),
                    name: "毛玻璃卡片".to_owned(),
                    enabled: layer.enabled,
                    start_sec: layer.start_sec,
                    end_sec,
                    x: cx.eval(local_t, &audio),
                    y: cy.eval(local_t, &audio),
                    width: width.eval(local_t, &audio),
                    height: height.eval(local_t, &audio),
                    rotation_deg: rotation_rad.eval(local_t, &audio).to_degrees(),
                    color: color_spec_to_hex(tint),
                    accent_color: color_spec_to_hex(border_color),
                    blend: "alpha".to_owned(),
                    text: None,
                    font_size: None,
                    text_mode: None,
                    glow_radius: None,
                    shape: None,
                    corner_radius: Some(*corner_radius),
                    stroke_width: Some(*border_width),
                    blur_radius: Some(*blur_radius_px),
                    keyframes,
                });
            }
            LayerKindSpec::PostFx {
                pv_stylize,
                bloom_intensity,
                exposure,
                vignette,
                chromatic_aberration_px,
                scanlines,
                ..
            } => {
                if let Some(b) = bloom_intensity {
                    post_fx.bloom_intensity = b.eval(local_t, &audio);
                }
                if let Some(c) = chromatic_aberration_px {
                    post_fx.chromatic_aberration_px = c.eval(local_t, &audio);
                }
                if let Some(v) = vignette {
                    post_fx.vignette = *v;
                }
                if let Some(s) = scanlines {
                    post_fx.scanlines = *s;
                }
                if let Some(ex) = exposure {
                    post_fx.exposure = ex.eval(local_t, &audio);
                }
                if let Some(pv) = pv_stylize {
                    post_fx.film_grain = pv.film_grain;
                    post_fx.halation_strength = pv.halation_strength;
                    post_fx.radial_blur_strength = pv.radial_blur_strength;
                    post_fx.halftone_strength = pv.halftone_strength;
                    post_fx.quadtree_strength = pv.quadtree_strength;
                }
            }
            _ => {}
        }
    }

    (ae_layers, post_fx)
}

/// Update an `AnimValue` channel cleanly: if it already holds keyframes, upsert at `local_t`
/// (AE auto-keyframe behavior); otherwise store `Const(value)`.
pub fn update_anim_value_preserving_keys(channel: &mut AnimValue, local_t: f64, value: f32) {
    match channel {
        AnimValue::Const(_) => *channel = AnimValue::Const(value),
        AnimValue::Keys { keys } => {
            let t = local_t.max(0.0);
            if let Some(existing) = keys.iter_mut().find(|k| (k.time - t).abs() <= 0.03) {
                existing.value = value;
            } else {
                keys.push(Keyframe {
                    time: t,
                    value,
                    easing: Easing::EaseInOutCubic,
                });
                keys.sort_by(|a, b| a.time.total_cmp(&b.time));
            }
        }
    }
}

fn upsert_anim_key(channel: &mut AnimValue, time_sec: f64, value: f32, easing: Easing) {
    let t = time_sec.max(0.0);
    let mut keys = match channel {
        AnimValue::Keys { keys } => keys.clone(),
        AnimValue::Const(prev) => {
            if t > 0.04 {
                vec![Keyframe {
                    time: 0.0,
                    value: *prev,
                    easing: Easing::EaseInOutCubic,
                }]
            } else {
                Vec::new()
            }
        }
    };
    if let Some(existing) = keys.iter_mut().find(|k| (k.time - t).abs() <= 0.03) {
        existing.value = value;
        existing.easing = easing;
    } else {
        keys.push(Keyframe {
            time: t,
            value,
            easing,
        });
    }
    keys.sort_by(|a, b| a.time.total_cmp(&b.time));
    *channel = AnimValue::Keys { keys };
}

fn remove_anim_key(channel: &mut AnimValue, time_sec: f64) {
    if let AnimValue::Keys { keys } = channel {
        let prev_val = keys.first().map(|k| k.value).unwrap_or(0.0);
        keys.retain(|k| (k.time - time_sec).abs() > 0.035);
        if keys.is_empty() {
            *channel = AnimValue::Const(prev_val);
        }
    }
}

fn find_video_clip_mut<'a>(
    seq: &'a mut NleSequenceSpec,
    clip_id: &str,
) -> Result<&'a mut NleVideoClip, String> {
    let target_loc = seq
        .video_tracks
        .iter()
        .enumerate()
        .find_map(|(ti, t)| {
            t.clips
                .iter()
                .position(|c| c.id == clip_id)
                .map(|ci| (ti, ci))
        })
        .or_else(|| {
            seq.video_tracks
                .iter()
                .enumerate()
                .find_map(|(ti, t)| (!t.clips.is_empty()).then_some((ti, 0)))
        });
    let Some((ti, ci)) = target_loc else {
        return Err(format!("未找到目标视频片段 '{clip_id}'"));
    };
    Ok(&mut seq.video_tracks[ti].clips[ci])
}

/// Handle clip-level AE operations (`set_keyframe`, `delete_keyframe`, `clear_keyframes`,
/// `apply_motion_preset`, `set_clip_blend`, `set_clip_transition`).
/// Returns `None` if `op_name` is not a clip AE op.
pub fn apply_clip_ae_op(
    seq: &mut NleSequenceSpec,
    op_name: &str,
    params: &JsonValue,
) -> Option<Result<String, String>> {
    match op_name {
        "set_keyframe" => Some((|| {
            let clip_id = params.get("clipId").and_then(JsonValue::as_str).unwrap_or("");
            let channel = params
                .get("channel")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "set_keyframe missing channel".to_owned())?;
            let time_sec = params
                .get("timeSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0)
                .max(0.0);
            let value = params
                .get("value")
                .and_then(JsonValue::as_f64)
                .ok_or_else(|| "set_keyframe missing value".to_owned())? as f32;
            let easing = params
                .get("easing")
                .and_then(JsonValue::as_str)
                .map(parse_easing)
                .unwrap_or(Easing::EaseInOutCubic);

            let clip = find_video_clip_mut(seq, clip_id)?;
            let clamped_t = time_sec.min(clip.duration.max(0.05));
            match channel {
                "x" => upsert_anim_key(&mut clip.transform.x, clamped_t, value, easing),
                "y" => upsert_anim_key(&mut clip.transform.y, clamped_t, value, easing),
                "scale" => {
                    let s = value.clamp(0.05, 8.0);
                    upsert_anim_key(&mut clip.transform.scale_x, clamped_t, s, easing);
                    upsert_anim_key(&mut clip.transform.scale_y, clamped_t, s, easing);
                }
                "rotationDeg" => upsert_anim_key(
                    &mut clip.transform.rotation_rad,
                    clamped_t,
                    value.to_radians(),
                    easing,
                ),
                "opacity" => upsert_anim_key(
                    &mut clip.transform.opacity,
                    clamped_t,
                    value.clamp(0.0, 1.0),
                    easing,
                ),
                other => return Err(format!("不支持的关键帧通道 '{other}'")),
            }
            Ok(format!("已设置关键帧 {channel} @ {clamped_t:.2}s"))
        })()),
        "delete_keyframe" => Some((|| {
            let clip_id = params.get("clipId").and_then(JsonValue::as_str).unwrap_or("");
            let channel = params
                .get("channel")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "delete_keyframe missing channel".to_owned())?;
            let time_sec = params
                .get("timeSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            let clip = find_video_clip_mut(seq, clip_id)?;
            match channel {
                "x" => remove_anim_key(&mut clip.transform.x, time_sec),
                "y" => remove_anim_key(&mut clip.transform.y, time_sec),
                "scale" => {
                    remove_anim_key(&mut clip.transform.scale_x, time_sec);
                    remove_anim_key(&mut clip.transform.scale_y, time_sec);
                }
                "rotationDeg" => remove_anim_key(&mut clip.transform.rotation_rad, time_sec),
                "opacity" => remove_anim_key(&mut clip.transform.opacity, time_sec),
                other => return Err(format!("不支持的关键帧通道 '{other}'")),
            }
            Ok(format!("已删除关键帧 {channel} @ {time_sec:.2}s"))
        })()),
        "clear_keyframes" => Some((|| {
            let clip_id = params.get("clipId").and_then(JsonValue::as_str).unwrap_or("");
            let channel = params
                .get("channel")
                .and_then(JsonValue::as_str)
                .unwrap_or("all");
            let clip = find_video_clip_mut(seq, clip_id)?;
            let eval0 = clip.transform.evaluate(0.0);
            match channel {
                "x" => clip.transform.x = AnimValue::Const(eval0.x),
                "y" => clip.transform.y = AnimValue::Const(eval0.y),
                "scale" => {
                    clip.transform.scale_x = AnimValue::Const(eval0.scale_x);
                    clip.transform.scale_y = AnimValue::Const(eval0.scale_y);
                }
                "rotationDeg" => clip.transform.rotation_rad = AnimValue::Const(eval0.rotation_rad),
                "opacity" => clip.transform.opacity = AnimValue::Const(eval0.opacity),
                _ => {
                    clip.transform.x = AnimValue::Const(0.0);
                    clip.transform.y = AnimValue::Const(0.0);
                    clip.transform.scale_x = AnimValue::Const(1.0);
                    clip.transform.scale_y = AnimValue::Const(1.0);
                    clip.transform.rotation_rad = AnimValue::Const(0.0);
                    clip.transform.opacity = AnimValue::Const(1.0);
                }
            }
            Ok(format!("已清除 {channel} 关键帧"))
        })()),
        "apply_motion_preset" => Some((|| {
            let clip_id = params.get("clipId").and_then(JsonValue::as_str).unwrap_or("");
            let preset = params
                .get("preset")
                .and_then(JsonValue::as_str)
                .unwrap_or("fade_in_out");
            let clip = find_video_clip_mut(seq, clip_id)?;
            let dur = clip.duration.max(0.5);
            let intro = (dur * 0.25).clamp(0.25, 0.8);
            let outro = (dur - intro).max(intro + 0.05);

            match preset {
                "fade_in_out" => {
                    clip.transform.opacity = AnimValue::Keys {
                        keys: vec![
                            Keyframe { time: 0.0, value: 0.0, easing: Easing::EaseInOutCubic },
                            Keyframe { time: intro, value: 1.0, easing: Easing::Linear },
                            Keyframe { time: outro, value: 1.0, easing: Easing::EaseInOutCubic },
                            Keyframe { time: dur, value: 0.0, easing: Easing::Linear },
                        ],
                    };
                }
                "zoom_in" => {
                    let keys = vec![
                        Keyframe { time: 0.0, value: 1.0, easing: Easing::EaseOutExpo },
                        Keyframe { time: dur, value: 1.16, easing: Easing::Linear },
                    ];
                    clip.transform.scale_x = AnimValue::Keys { keys: keys.clone() };
                    clip.transform.scale_y = AnimValue::Keys { keys };
                }
                "slide_in_left" => {
                    clip.transform.x = AnimValue::Keys {
                        keys: vec![
                            Keyframe { time: 0.0, value: -360.0, easing: Easing::EaseOutExpo },
                            Keyframe { time: intro, value: 0.0, easing: Easing::Linear },
                        ],
                    };
                    clip.transform.opacity = AnimValue::Keys {
                        keys: vec![
                            Keyframe { time: 0.0, value: 0.0, easing: Easing::EaseOutExpo },
                            Keyframe { time: intro * 0.7, value: 1.0, easing: Easing::Linear },
                        ],
                    };
                }
                "pop_bounce" => {
                    let keys = vec![
                        Keyframe { time: 0.0, value: 0.72, easing: Easing::BackOut },
                        Keyframe { time: intro, value: 1.0, easing: Easing::Linear },
                    ];
                    clip.transform.scale_x = AnimValue::Keys { keys: keys.clone() };
                    clip.transform.scale_y = AnimValue::Keys { keys };
                }
                "spin_in" => {
                    clip.transform.rotation_rad = AnimValue::Keys {
                        keys: vec![
                            Keyframe { time: 0.0, value: (-18.0f32).to_radians(), easing: Easing::EaseOutExpo },
                            Keyframe { time: intro, value: 0.0, easing: Easing::Linear },
                        ],
                    };
                    let s_keys = vec![
                        Keyframe { time: 0.0, value: 1.24, easing: Easing::EaseOutExpo },
                        Keyframe { time: intro, value: 1.0, easing: Easing::Linear },
                    ];
                    clip.transform.scale_x = AnimValue::Keys { keys: s_keys.clone() };
                    clip.transform.scale_y = AnimValue::Keys { keys: s_keys };
                }
                _ => {
                    clip.transform.x = AnimValue::Const(0.0);
                    clip.transform.y = AnimValue::Const(0.0);
                    clip.transform.scale_x = AnimValue::Const(1.0);
                    clip.transform.scale_y = AnimValue::Const(1.0);
                    clip.transform.rotation_rad = AnimValue::Const(0.0);
                    clip.transform.opacity = AnimValue::Const(1.0);
                }
            }
            Ok(format!("已应用动效预设 '{preset}'"))
        })()),
        "set_clip_blend" => Some((|| {
            let clip_id = params.get("clipId").and_then(JsonValue::as_str).unwrap_or("");
            let blend = params
                .get("blend")
                .and_then(JsonValue::as_str)
                .map(parse_blend_mode)
                .unwrap_or(BlendMode::Alpha);
            let clip = find_video_clip_mut(seq, clip_id)?;
            clip.blend = blend;
            Ok(format!("混合模式已切换为 {}", blend_mode_to_str(blend)))
        })()),
        "set_clip_transition" => Some((|| {
            let clip_id = params.get("clipId").and_then(JsonValue::as_str).unwrap_or("");
            let kind_str = params.get("kind").and_then(JsonValue::as_str).unwrap_or("none");
            let dur = params
                .get("durationSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.5)
                .clamp(0.1, 3.0);
            let clip = find_video_clip_mut(seq, clip_id)?;
            clip.transition_in = parse_transition_kind(kind_str).map(|kind| ClipTransition {
                kind,
                duration_sec: dur,
                intensity: 1.0,
                angle_rad: 0.0,
            });
            Ok(format!("已更新片段转场为 {kind_str}"))
        })()),
        _ => None,
    }
}

fn upsert_scalar_key(anim: &mut AnimScalar, time_sec: f64, value: f32, ease: EasingName) {
    let t = time_sec.max(0.0);
    let mut keys = match anim {
        AnimScalar::Keyframes { keys } => keys.clone(),
        AnimScalar::Const(prev) => {
            if t > 0.04 {
                vec![ScalarKey {
                    t: 0.0,
                    v: *prev,
                    ease: EasingName::EaseInOutCubic,
                }]
            } else {
                Vec::new()
            }
        }
        AnimScalar::Reactive { base, .. } => vec![ScalarKey {
            t: 0.0,
            v: *base,
            ease: EasingName::EaseInOutCubic,
        }],
    };
    if let Some(existing) = keys.iter_mut().find(|k| (k.t - t).abs() <= 0.03) {
        existing.v = value;
        existing.ease = ease;
    } else {
        keys.push(ScalarKey { t, v: value, ease });
    }
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
    *anim = AnimScalar::Keyframes { keys };
}

fn remove_scalar_key(anim: &mut AnimScalar, time_sec: f64) {
    if let AnimScalar::Keyframes { keys } = anim {
        let fallback = keys.first().map(|k| k.v).unwrap_or(0.0);
        keys.retain(|k| (k.t - time_sec).abs() > 0.035);
        if keys.is_empty() {
            *anim = AnimScalar::Const(fallback);
        }
    }
}

fn update_scalar_preserving_keys(anim: &mut AnimScalar, local_t: f64, value: f32) {
    match anim {
        AnimScalar::Keyframes { .. } => {
            upsert_scalar_key(anim, local_t, value, EasingName::EaseInOutCubic);
        }
        _ => *anim = AnimScalar::Const(value),
    }
}

/// Mutate composition-level no-code AE graphic layers & GPU `PostFx` inside `project.vmotion.json`
/// atomically through `ProjectJournal` (shared Ctrl+Z undo stack).
pub fn apply_comp_ae_op(
    session: &mut ProjectSession,
    params: &JsonValue,
) -> Result<String, String> {
    if session.active().kind() != ProjectKind::VmotionJson {
        return Err("AE 图形层与后期特效仅支持 .vmotion.json 项目".to_owned());
    }
    let entry = session.entry_path().to_path_buf();
    let mut spec = load_project(&entry).map_err(|e| e.to_string())?;
    let op_name = params.get("op").and_then(JsonValue::as_str).unwrap_or("");

    let summary = match op_name {
        "add_ae_layer" => add_ae_layer_to_spec(&mut spec, params)?,
        "update_ae_layer" => update_ae_layer_in_spec(&mut spec, params)?,
        "set_ae_layer_keyframe" => set_ae_layer_keyframe_in_spec(&mut spec, params)?,
        "delete_ae_layer_keyframe" => delete_ae_layer_keyframe_in_spec(&mut spec, params)?,
        "apply_ae_layer_preset" => apply_ae_layer_preset_in_spec(&mut spec, params)?,
        "delete_ae_layer" => delete_ae_layer_in_spec(&mut spec, params)?,
        "update_post_fx" => update_post_fx_in_spec(&mut spec, params)?,
        other => return Err(format!("未知 AE 操作 '{other}'")),
    };

    let coalesce_key = params.get("coalesceKey").and_then(JsonValue::as_str);
    let pretty = serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
    let journal = ProjectJournal::new(session.project_dir());
    journal
        .record_write_coalesced(
            EditActor::Human,
            &summary,
            &entry,
            &pretty,
            coalesce_key,
            1_500,
        )
        .map_err(|e| e.to_string())?;
    let _ = session.reload_candidate();
    Ok(summary)
}

fn add_ae_layer_to_spec(spec: &mut ProjectSpec, params: &JsonValue) -> Result<String, String> {
    let kind = params
        .get("kind")
        .and_then(JsonValue::as_str)
        .unwrap_or("text");
    let start_sec = params
        .get("startSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0)
        .max(0.0);
    let dur = params
        .get("durationSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(4.0)
        .max(0.25);
    let end_sec = start_sec + dur;
    spec.duration_sec = spec.duration_sec.max(end_sec);

    let seq_idx = spec.tracks.len() + 1;
    let layer = match kind {
        "shape" => {
            let shape = params
                .get("shape")
                .and_then(JsonValue::as_str)
                .unwrap_or("ring")
                .to_owned();
            let id = format!("ae_shape_{seq_idx}");
            LayerItemSpec {
                id,
                start_sec,
                end_sec,
                enabled: true,
                kind: LayerKindSpec::Shape2D(Box::new(Shape2DSpec {
                    shape: shape.clone(),
                    cx: AnimScalar::Const(960.0),
                    cy: AnimScalar::Const(540.0),
                    width: AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: 220.0, ease: EasingName::BackOut },
                            ScalarKey { t: 0.55, v: 380.0, ease: EasingName::Linear },
                        ],
                    },
                    height: AnimScalar::Const(380.0),
                    rotation_rad: AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: 0.0, ease: EasingName::Linear },
                            ScalarKey { t: dur, v: std::f32::consts::FRAC_PI_2, ease: EasingName::Linear },
                        ],
                    },
                    skew_x: AnimScalar::Const(0.0),
                    corner_radius: AnimScalar::Const(24.0),
                    stroke_width: AnimScalar::Const(4.0),
                    param0: AnimScalar::Const(10.0),
                    param1: AnimScalar::Const(0.0),
                    param2: AnimScalar::Const(0.0),
                    fill_start: ColorSpec::Hex("#E8EDF5".to_owned()),
                    fill_end: None,
                    gradient_mode: None,
                    gradient_angle_rad: AnimScalar::Const(0.0),
                    stroke_color: Some(ColorSpec::Hex("#FFFFFF".to_owned())),
                    clip_rect: None,
                    blend: BlendMode::Alpha,
                })),
            }
        }
        "glass" => {
            let id = format!("ae_glass_{seq_idx}");
            LayerItemSpec {
                id,
                start_sec,
                end_sec,
                enabled: true,
                kind: LayerKindSpec::GlassPanel {
                    cx: AnimScalar::Const(960.0),
                    cy: AnimScalar::Const(540.0),
                    track_world_pos: None,
                    width: AnimScalar::Const(720.0),
                    height: AnimScalar::Const(240.0),
                    corner_radius: 18.0,
                    rotation_rad: AnimScalar::Const(0.0),
                    blur_radius_px: 14.0,
                    refraction_px: 12.0,
                    tint: ColorSpec::Rgba([0.12, 0.14, 0.18, 0.34]),
                    border_color: ColorSpec::Rgba([0.85, 0.88, 0.94, 0.55]),
                    border_width: 2.0,
                },
            }
        }
        _ => {
            let text = params
                .get("text")
                .and_then(JsonValue::as_str)
                .unwrap_or("AE 动态标题")
                .to_owned();
            let id = format!("ae_text_{seq_idx}");
            LayerItemSpec {
                id,
                start_sec,
                end_sec,
                enabled: true,
                kind: LayerKindSpec::Text2D {
                    text,
                    x: AnimScalar::Const(260.0),
                    y: AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: 520.0, ease: EasingName::EaseOutExpo },
                            ScalarKey { t: 0.45, v: 460.0, ease: EasingName::Linear },
                        ],
                    },
                    width: 1400.0,
                    height: 160.0,
                    font_size: 84.0,
                    family: "sans".to_owned(),
                    weight: 800,
                    align: "center".to_owned(),
                    mode: "standard".to_owned(),
                    color: ColorSpec::Hex("#F4F6FA".to_owned()),
                    accent_color: Some(ColorSpec::Hex("#38BDF8".to_owned())),
                    inner_fill: None,
                    progress: None,
                    blend: BlendMode::Alpha,
                    typo: EditorialTypoSpec {
                        shadow: true,
                        glow_radius: 2.0,
                        ..Default::default()
                    },
                },
            }
        }
    };

    let added_id = layer.id.clone();
    spec.tracks.push(layer);
    Ok(format!("已添加 AE 动效层 '{added_id}'"))
}

fn update_ae_layer_in_spec(spec: &mut ProjectSpec, params: &JsonValue) -> Result<String, String> {
    let layer_id = params
        .get("layerId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "update_ae_layer missing layerId".to_owned())?;
    let patch = params
        .get("patch")
        .ok_or_else(|| "update_ae_layer missing patch".to_owned())?;
    let time_sec = params
        .get("timeSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0);

    let layer = spec
        .tracks
        .iter_mut()
        .find(|l| l.id == layer_id)
        .ok_or_else(|| format!("未找到动效层 '{layer_id}'"))?;

    if let Some(en) = patch.get("enabled").and_then(JsonValue::as_bool) {
        layer.enabled = en;
    }
    if let Some(st) = patch.get("startSec").and_then(JsonValue::as_f64) {
        layer.start_sec = st.max(0.0);
    }
    if let Some(ed) = patch.get("endSec").and_then(JsonValue::as_f64) {
        layer.end_sec = ed.max(layer.start_sec + 0.1);
    }
    let local_t = (time_sec - layer.start_sec).max(0.0);

    match &mut layer.kind {
        LayerKindSpec::Text2D {
            text,
            x,
            y,
            width,
            height,
            font_size,
            mode,
            color,
            accent_color,
            blend,
            typo,
            ..
        } => {
            if let Some(t) = patch.get("text").and_then(JsonValue::as_str) {
                *text = t.to_owned();
            }
            if let Some(v) = patch.get("x").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(x, local_t, v as f32);
            }
            if let Some(v) = patch.get("y").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(y, local_t, v as f32);
            }
            if let Some(v) = patch.get("width").and_then(JsonValue::as_f64) {
                *width = (v as f32).clamp(60.0, 3840.0);
            }
            if let Some(v) = patch.get("height").and_then(JsonValue::as_f64) {
                *height = (v as f32).clamp(24.0, 2160.0);
            }
            if let Some(v) = patch.get("fontSize").and_then(JsonValue::as_f64) {
                *font_size = (v as f32).clamp(12.0, 320.0);
            }
            if let Some(m) = patch.get("textMode").and_then(JsonValue::as_str) {
                *mode = m.to_owned();
            }
            if let Some(v) = patch.get("rotationDeg").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(&mut typo.rotation_rad, local_t, (v as f32).to_radians());
            }
            if let Some(v) = patch.get("glowRadius").and_then(JsonValue::as_f64) {
                typo.glow_radius = (v as f32).clamp(0.0, 12.0);
            }
            if let Some(v) = patch.get("strokeWidth").and_then(JsonValue::as_f64) {
                typo.outline_px = (v as f32).clamp(0.0, 16.0);
            }
            if let Some(hex) = patch.get("color").and_then(JsonValue::as_str) {
                *color = ColorSpec::Hex(hex.to_owned());
            }
            if let Some(hex) = patch.get("accentColor").and_then(JsonValue::as_str) {
                *accent_color = Some(ColorSpec::Hex(hex.to_owned()));
            }
            if let Some(b) = patch.get("blend").and_then(JsonValue::as_str) {
                *blend = parse_blend_mode(b);
            }
        }
        LayerKindSpec::Shape2D(sh) => {
            if let Some(s) = patch.get("shape").and_then(JsonValue::as_str) {
                sh.shape = s.to_owned();
            }
            if let Some(v) = patch.get("x").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(&mut sh.cx, local_t, v as f32);
            }
            if let Some(v) = patch.get("y").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(&mut sh.cy, local_t, v as f32);
            }
            if let Some(v) = patch.get("width").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(&mut sh.width, local_t, (v as f32).clamp(8.0, 2400.0));
            }
            if let Some(v) = patch.get("height").and_then(JsonValue::as_f64) {
                sh.height = AnimScalar::Const((v as f32).clamp(8.0, 2400.0));
            }
            if let Some(v) = patch.get("rotationDeg").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(&mut sh.rotation_rad, local_t, (v as f32).to_radians());
            }
            if let Some(v) = patch.get("cornerRadius").and_then(JsonValue::as_f64) {
                sh.corner_radius = AnimScalar::Const((v as f32).clamp(0.0, 400.0));
            }
            if let Some(v) = patch.get("strokeWidth").and_then(JsonValue::as_f64) {
                sh.stroke_width = AnimScalar::Const((v as f32).clamp(0.0, 48.0));
            }
            if let Some(hex) = patch.get("color").and_then(JsonValue::as_str) {
                sh.fill_start = ColorSpec::Hex(hex.to_owned());
            }
            if let Some(hex) = patch.get("accentColor").and_then(JsonValue::as_str) {
                sh.stroke_color = Some(ColorSpec::Hex(hex.to_owned()));
            }
            if let Some(b) = patch.get("blend").and_then(JsonValue::as_str) {
                sh.blend = parse_blend_mode(b);
            }
        }
        LayerKindSpec::GlassPanel {
            cx,
            cy,
            width,
            height,
            corner_radius,
            rotation_rad,
            blur_radius_px,
            tint,
            border_color,
            border_width,
            ..
        } => {
            if let Some(v) = patch.get("x").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(cx, local_t, v as f32);
            }
            if let Some(v) = patch.get("y").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(cy, local_t, v as f32);
            }
            if let Some(v) = patch.get("width").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(width, local_t, (v as f32).clamp(40.0, 2400.0));
            }
            if let Some(v) = patch.get("height").and_then(JsonValue::as_f64) {
                *height = AnimScalar::Const((v as f32).clamp(40.0, 1400.0));
            }
            if let Some(v) = patch.get("rotationDeg").and_then(JsonValue::as_f64) {
                update_scalar_preserving_keys(rotation_rad, local_t, (v as f32).to_radians());
            }
            if let Some(v) = patch.get("cornerRadius").and_then(JsonValue::as_f64) {
                *corner_radius = (v as f32).clamp(0.0, 240.0);
            }
            if let Some(v) = patch.get("blurRadius").and_then(JsonValue::as_f64) {
                *blur_radius_px = (v as f32).clamp(0.0, 48.0);
            }
            if let Some(v) = patch.get("strokeWidth").and_then(JsonValue::as_f64) {
                *border_width = (v as f32).clamp(0.0, 16.0);
            }
            if let Some(hex) = patch.get("color").and_then(JsonValue::as_str) {
                *tint = ColorSpec::Hex(hex.to_owned());
            }
            if let Some(hex) = patch.get("accentColor").and_then(JsonValue::as_str) {
                *border_color = ColorSpec::Hex(hex.to_owned());
            }
        }
        _ => return Err(format!("图层 '{layer_id}' 不支持 AE 属性更新")),
    }

    Ok(format!("已更新动效层 '{layer_id}'"))
}

fn set_ae_layer_keyframe_in_spec(
    spec: &mut ProjectSpec,
    params: &JsonValue,
) -> Result<String, String> {
    let layer_id = params
        .get("layerId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "set_ae_layer_keyframe missing layerId".to_owned())?;
    let channel = params
        .get("channel")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "set_ae_layer_keyframe missing channel".to_owned())?;
    let time_sec = params
        .get("timeSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0)
        .max(0.0);
    let value = params
        .get("value")
        .and_then(JsonValue::as_f64)
        .ok_or_else(|| "set_ae_layer_keyframe missing value".to_owned())? as f32;
    let ease = params
        .get("easing")
        .and_then(JsonValue::as_str)
        .map(parse_easing_name)
        .unwrap_or(EasingName::EaseInOutCubic);

    let layer = spec
        .tracks
        .iter_mut()
        .find(|l| l.id == layer_id)
        .ok_or_else(|| format!("未找到动效层 '{layer_id}'"))?;

    match (&mut layer.kind, channel) {
        (LayerKindSpec::Text2D { x, .. }, "x") => upsert_scalar_key(x, time_sec, value, ease),
        (LayerKindSpec::Text2D { y, .. }, "y") => upsert_scalar_key(y, time_sec, value, ease),
        (LayerKindSpec::Text2D { typo, .. }, "rotationDeg") => {
            upsert_scalar_key(&mut typo.rotation_rad, time_sec, value.to_radians(), ease);
        }
        (LayerKindSpec::Shape2D(sh), "x") => upsert_scalar_key(&mut sh.cx, time_sec, value, ease),
        (LayerKindSpec::Shape2D(sh), "y") => upsert_scalar_key(&mut sh.cy, time_sec, value, ease),
        (LayerKindSpec::Shape2D(sh), "width") => {
            upsert_scalar_key(&mut sh.width, time_sec, value.clamp(8.0, 2400.0), ease);
        }
        (LayerKindSpec::Shape2D(sh), "rotationDeg") => {
            upsert_scalar_key(&mut sh.rotation_rad, time_sec, value.to_radians(), ease);
        }
        (LayerKindSpec::GlassPanel { cx, .. }, "x") => upsert_scalar_key(cx, time_sec, value, ease),
        (LayerKindSpec::GlassPanel { cy, .. }, "y") => upsert_scalar_key(cy, time_sec, value, ease),
        (LayerKindSpec::GlassPanel { width, .. }, "width") => {
            upsert_scalar_key(width, time_sec, value.clamp(40.0, 2400.0), ease);
        }
        (LayerKindSpec::GlassPanel { rotation_rad, .. }, "rotationDeg") => {
            upsert_scalar_key(rotation_rad, time_sec, value.to_radians(), ease);
        }
        _ => return Err(format!("图层 '{layer_id}' 不支持通道 '{channel}' 关键帧")),
    }
    Ok(format!("已设置图层关键帧 {layer_id}.{channel} @ {time_sec:.2}s"))
}

fn delete_ae_layer_keyframe_in_spec(
    spec: &mut ProjectSpec,
    params: &JsonValue,
) -> Result<String, String> {
    let layer_id = params
        .get("layerId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "delete_ae_layer_keyframe missing layerId".to_owned())?;
    let channel = params
        .get("channel")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "delete_ae_layer_keyframe missing channel".to_owned())?;
    let time_sec = params
        .get("timeSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0);

    let layer = spec
        .tracks
        .iter_mut()
        .find(|l| l.id == layer_id)
        .ok_or_else(|| format!("未找到动效层 '{layer_id}'"))?;

    match (&mut layer.kind, channel) {
        (LayerKindSpec::Text2D { x, .. }, "x") => remove_scalar_key(x, time_sec),
        (LayerKindSpec::Text2D { y, .. }, "y") => remove_scalar_key(y, time_sec),
        (LayerKindSpec::Text2D { typo, .. }, "rotationDeg") => {
            remove_scalar_key(&mut typo.rotation_rad, time_sec);
        }
        (LayerKindSpec::Shape2D(sh), "x") => remove_scalar_key(&mut sh.cx, time_sec),
        (LayerKindSpec::Shape2D(sh), "y") => remove_scalar_key(&mut sh.cy, time_sec),
        (LayerKindSpec::Shape2D(sh), "width") => remove_scalar_key(&mut sh.width, time_sec),
        (LayerKindSpec::Shape2D(sh), "rotationDeg") => {
            remove_scalar_key(&mut sh.rotation_rad, time_sec);
        }
        (LayerKindSpec::GlassPanel { cx, .. }, "x") => remove_scalar_key(cx, time_sec),
        (LayerKindSpec::GlassPanel { cy, .. }, "y") => remove_scalar_key(cy, time_sec),
        (LayerKindSpec::GlassPanel { width, .. }, "width") => remove_scalar_key(width, time_sec),
        (LayerKindSpec::GlassPanel { rotation_rad, .. }, "rotationDeg") => {
            remove_scalar_key(rotation_rad, time_sec);
        }
        _ => {}
    }
    Ok(format!("已删除图层关键帧 {layer_id}.{channel}"))
}

fn apply_ae_layer_preset_in_spec(
    spec: &mut ProjectSpec,
    params: &JsonValue,
) -> Result<String, String> {
    let layer_id = params
        .get("layerId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "apply_ae_layer_preset missing layerId".to_owned())?;
    let preset = params
        .get("preset")
        .and_then(JsonValue::as_str)
        .unwrap_or("slide_up");
    let total = spec.duration_sec.max(1.0);
    let layer = spec
        .tracks
        .iter_mut()
        .find(|l| l.id == layer_id)
        .ok_or_else(|| format!("未找到动效层 '{layer_id}'"))?;
    let dur = (if layer.end_sec > layer.start_sec {
        layer.end_sec - layer.start_sec
    } else {
        total
    })
    .max(0.5);
    let audio = AudioGpuFrame::default();

    match &mut layer.kind {
        LayerKindSpec::Text2D { y, typo, .. } => {
            let cur_y = y.eval(0.5, &audio);
            match preset {
                "slide_up" => {
                    *y = AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: cur_y + 90.0, ease: EasingName::EaseOutExpo },
                            ScalarKey { t: 0.5, v: cur_y, ease: EasingName::Linear },
                        ],
                    };
                }
                "spin" => {
                    typo.rotation_rad = AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: (-12.0f32).to_radians(), ease: EasingName::BackOut },
                            ScalarKey { t: 0.6, v: 0.0, ease: EasingName::Linear },
                        ],
                    };
                }
                "beat_pulse" => {
                    *y = AnimScalar::Reactive {
                        base: cur_y,
                        ramp: 0.0,
                        sin_amp: 8.0,
                        sin_freq: 3.0,
                        sin_phase: 0.0,
                        beat: -24.0,
                        bass: 0.0,
                        mid: 0.0,
                    };
                }
                _ => {
                    *y = AnimScalar::Const(cur_y);
                    typo.rotation_rad = AnimScalar::Const(0.0);
                }
            }
        }
        LayerKindSpec::Shape2D(sh) => {
            let cur_w = sh.width.eval(0.5, &audio).max(60.0);
            match preset {
                "pop_scale" => {
                    sh.width = AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: cur_w * 0.25, ease: EasingName::BackOut },
                            ScalarKey { t: 0.55, v: cur_w, ease: EasingName::Linear },
                        ],
                    };
                }
                "spin" => {
                    sh.rotation_rad = AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: 0.0, ease: EasingName::Linear },
                            ScalarKey { t: dur, v: std::f32::consts::TAU, ease: EasingName::Linear },
                        ],
                    };
                }
                "beat_pulse" => {
                    sh.width = AnimScalar::Reactive {
                        base: cur_w,
                        ramp: 0.0,
                        sin_amp: 12.0,
                        sin_freq: 2.5,
                        sin_phase: 0.0,
                        beat: 96.0,
                        bass: 40.0,
                        mid: 0.0,
                    };
                }
                _ => {
                    sh.width = AnimScalar::Const(cur_w);
                    sh.rotation_rad = AnimScalar::Const(0.0);
                }
            }
        }
        LayerKindSpec::GlassPanel { cy, width, rotation_rad, .. } => {
            let cur_y = cy.eval(0.5, &audio);
            let cur_w = width.eval(0.5, &audio).max(120.0);
            match preset {
                "slide_up" => {
                    *cy = AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: cur_y + 110.0, ease: EasingName::EaseOutExpo },
                            ScalarKey { t: 0.55, v: cur_y, ease: EasingName::Linear },
                        ],
                    };
                }
                "pop_scale" => {
                    *width = AnimScalar::Keyframes {
                        keys: vec![
                            ScalarKey { t: 0.0, v: cur_w * 0.4, ease: EasingName::BackOut },
                            ScalarKey { t: 0.55, v: cur_w, ease: EasingName::Linear },
                        ],
                    };
                }
                _ => {
                    *cy = AnimScalar::Const(cur_y);
                    *width = AnimScalar::Const(cur_w);
                    *rotation_rad = AnimScalar::Const(0.0);
                }
            }
        }
        _ => return Err(format!("图层 '{layer_id}' 不支持动效预设")),
    }
    Ok(format!("已对图层 '{layer_id}' 应用动效预设 '{preset}'"))
}

fn delete_ae_layer_in_spec(spec: &mut ProjectSpec, params: &JsonValue) -> Result<String, String> {
    let layer_id = params
        .get("layerId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "delete_ae_layer missing layerId".to_owned())?;
    let before = spec.tracks.len();
    spec.tracks.retain(|l| l.id != layer_id);
    if spec.tracks.len() == before {
        return Err(format!("未找到动效层 '{layer_id}'"));
    }
    Ok(format!("已删除动效层 '{layer_id}'"))
}

fn update_post_fx_in_spec(spec: &mut ProjectSpec, params: &JsonValue) -> Result<String, String> {
    let patch = params
        .get("patch")
        .ok_or_else(|| "update_post_fx missing patch".to_owned())?;

    let existing_idx = spec
        .tracks
        .iter()
        .position(|l| matches!(l.kind, LayerKindSpec::PostFx { .. }));

    let idx = if let Some(i) = existing_idx {
        i
    } else {
        spec.tracks.insert(
            0,
            LayerItemSpec {
                id: "ae_comp_postfx".to_owned(),
                start_sec: 0.0,
                end_sec: spec.duration_sec.max(1.0),
                enabled: true,
                kind: LayerKindSpec::PostFx {
                    clear_color: Some(ColorSpec::Rgba([0.0, 0.0, 0.0, 1.0])),
                    pv_stylize: Some(PvStylizeSettings::default()),
                    bloom_intensity: Some(AnimScalar::Const(0.0)),
                    bloom_threshold: Some(0.95),
                    exposure: Some(AnimScalar::Const(1.0)),
                    vignette: Some(0.0),
                    chromatic_aberration_px: Some(AnimScalar::Const(0.0)),
                    scanlines: Some(0.0),
                    color_3way: None,
                    lut_id: None,
                    lut_strength: 1.0,
                },
            },
        );
        0
    };

    if let LayerKindSpec::PostFx {
        pv_stylize,
        bloom_intensity,
        exposure,
        vignette,
        chromatic_aberration_px,
        scanlines,
        ..
    } = &mut spec.tracks[idx].kind
    {
        if let Some(v) = patch.get("bloomIntensity").and_then(JsonValue::as_f64) {
            *bloom_intensity = Some(AnimScalar::Const((v as f32).clamp(0.0, 2.5)));
        }
        if let Some(v) = patch.get("chromaticAberrationPx").and_then(JsonValue::as_f64) {
            *chromatic_aberration_px = Some(AnimScalar::Const((v as f32).clamp(0.0, 16.0)));
        }
        if let Some(v) = patch.get("vignette").and_then(JsonValue::as_f64) {
            *vignette = Some((v as f32).clamp(0.0, 1.0));
        }
        if let Some(v) = patch.get("scanlines").and_then(JsonValue::as_f64) {
            *scanlines = Some((v as f32).clamp(0.0, 1.0));
        }
        if let Some(v) = patch.get("exposure").and_then(JsonValue::as_f64) {
            *exposure = Some(AnimScalar::Const((v as f32).clamp(0.2, 2.5)));
        }
        let pv = pv_stylize.get_or_insert_with(PvStylizeSettings::default);
        if let Some(v) = patch.get("filmGrain").and_then(JsonValue::as_f64) {
            pv.film_grain = (v as f32).clamp(0.0, 0.2);
        }
        if let Some(v) = patch.get("halationStrength").and_then(JsonValue::as_f64) {
            pv.halation_strength = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(v) = patch.get("radialBlurStrength").and_then(JsonValue::as_f64) {
            pv.radial_blur_strength = (v as f32).clamp(0.0, 1.0);
        }
        if let Some(v) = patch.get("halftoneStrength").and_then(JsonValue::as_f64) {
            pv.halftone_strength = (v as f32).clamp(0.0, 1.0);
            if pv.halftone_cell_px < 1.0 {
                pv.halftone_cell_px = 8.0;
            }
        }
        if let Some(v) = patch.get("quadtreeStrength").and_then(JsonValue::as_f64) {
            pv.quadtree_strength = (v as f32).clamp(0.0, 1.0);
            if pv.quadtree_max_block_px < 1.0 {
                pv.quadtree_max_block_px = 36.0;
                pv.quadtree_edge_threshold = 0.08;
                pv.quadtree_grid_opacity = 0.25;
            }
        }
    }
    Ok("已更新合成 GPU 特效".to_owned())
}
