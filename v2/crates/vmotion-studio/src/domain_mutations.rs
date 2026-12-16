//! Atomic journal-backed mutations for NLE, Music, and 3D Forge workspaces.
//!
//! Every persisted edit flows through `vmotion_service::ProjectJournal` (`EditActor::Human`) so
//! Studio, CLI, and external MCP agents share one unified `Ctrl+Z` / `Ctrl+Y` undo timeline.

pub use crate::domain_mutations_media::*;

use crate::ipc_types::EditInspectorState;
use serde_json::Value as JsonValue;
use vmotion_core::{Easing, HdrColor, VectorMaskShape};
use vmotion_nle::{AnimValue, NleEditOp, NleSequenceSpec, SpeedKeyframe, apply_nle_op};
use vmotion_project::{LayerKindSpec, load_project, resolve_asset_path};
use vmotion_service::{EditActor, ProjectJournal, ProjectKind, ProjectSession};

/// Apply an NLE edit operation from `studio-ui` (`nle_op` IPC) and persist via [`ProjectJournal`].
pub fn apply_studio_nle_op(
    session: &mut ProjectSession,
    params: &JsonValue,
    fallback_inspector: &mut EditInspectorState,
) -> Result<String, String> {
    let op_name = params
        .get("op")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "nle_op missing 'op' field".to_owned())?;

    let mut seq_opt = session.active().resolve_nle_sequence().ok().flatten();
    if let Some(ref mut seq) = seq_opt {
        let summary = mutate_nle_sequence(seq, op_name, params)?;
        persist_nle_sequence(session, seq, &summary)?;
        let _ = session.reload_candidate();
        return Ok(summary);
    }

    // Project has no NLE sequence yet: update inspector preview state cleanly when editing effects.
    if op_name == "update_clip_effect"
        && let Some(patch) = params.get("patch")
    {
        apply_inspector_patch_fallback(fallback_inspector, patch);
        return Ok("Updated preview effect inspector".to_owned());
    }

    Err(format!(
        "active project does not contain an editable NleSequence for '{op_name}'"
    ))
}

/// Toggle `muted`, `solo`, `locked`, or `visible` on an NLE track and persist via
/// [`ProjectJournal`].
pub fn apply_track_toggle(
    session: &mut ProjectSession,
    track_id: &str,
    field: &str,
) -> Result<bool, String> {
    let Some(mut seq) = session.active().resolve_nle_sequence().ok().flatten() else {
        return Ok(false);
    };

    let mut changed = false;
    for vt in &mut seq.video_tracks {
        if vt.id == track_id {
            match field {
                "muted" | "visible" => vt.enabled = !vt.enabled,
                "solo" => vt.solo = !vt.solo,
                "locked" => vt.locked = !vt.locked,
                _ => {}
            }
            changed = true;
        }
    }
    for at in &mut seq.audio_tracks {
        if at.id == track_id {
            match field {
                "muted" => at.mute = !at.mute,
                "solo" => at.solo = !at.solo,
                "locked" => at.locked = !at.locked,
                _ => {}
            }
            changed = true;
        }
    }
    for adj in &mut seq.adjustment_tracks {
        if adj.id == track_id {
            match field {
                "muted" | "visible" => adj.enabled = !adj.enabled,
                "locked" => adj.locked = !adj.locked,
                _ => {}
            }
            changed = true;
        }
    }
    for sub in &mut seq.subtitle_tracks {
        if sub.id == track_id && matches!(field, "muted" | "visible") {
            sub.enabled = !sub.enabled;
            changed = true;
        }
    }

    if changed {
        persist_nle_sequence(session, &seq, &format!("Toggle track {track_id}.{field}"))?;
        let _ = session.reload_candidate();
    }
    Ok(changed)
}

fn mutate_nle_sequence(
    seq: &mut NleSequenceSpec,
    op_name: &str,
    params: &JsonValue,
) -> Result<String, String> {
    match op_name {
        "razor_cut" => {
            let track_id = params
                .get("trackId")
                .and_then(JsonValue::as_str)
                .unwrap_or("V1")
                .to_owned();
            let time_sec = params
                .get("timeSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            let rep = apply_nle_op(seq, &NleEditOp::RazorCut { track_id, time_sec })
                .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "ripple_delete" => {
            let track_id = params
                .get("trackId")
                .and_then(JsonValue::as_str)
                .unwrap_or("V1")
                .to_owned();
            let clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "ripple_delete missing clipId".to_owned())?
                .to_owned();
            let rep = apply_nle_op(seq, &NleEditOp::RippleDelete { track_id, clip_id })
                .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "ripple_trim" => {
            let clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "ripple_trim missing clipId".to_owned())?
                .to_owned();
            let edge = params.get("edge").and_then(JsonValue::as_str).unwrap_or("out");
            let delta = params
                .get("deltaSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            let track_id = find_clip_track_id(seq, &clip_id).unwrap_or_else(|| "V1".to_owned());
            let (delta_start, delta_end) = if edge == "in" { (delta, 0.0) } else { (0.0, delta) };
            let rep = apply_nle_op(
                seq,
                &NleEditOp::RippleTrim {
                    track_id,
                    clip_id,
                    delta_start,
                    delta_end,
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "slip_edit" => {
            let clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "slip_edit missing clipId".to_owned())?
                .to_owned();
            let delta_source_sec = params
                .get("deltaSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            let track_id = find_clip_track_id(seq, &clip_id).unwrap_or_else(|| "V1".to_owned());
            let rep = apply_nle_op(
                seq,
                &NleEditOp::SlipEdit {
                    track_id,
                    clip_id,
                    delta_source_sec,
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "move_clip" => {
            let clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "move_clip missing clipId".to_owned())?;
            let new_start = params
                .get("newStartSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0)
                .max(0.0);
            for vt in &mut seq.video_tracks {
                if let Some(c) = vt.clips.iter_mut().find(|c| c.id == clip_id) {
                    c.timeline_start = new_start;
                    vt.clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                    return Ok(format!("Moved clip {clip_id} to {new_start:.2}s"));
                }
            }
            for at in &mut seq.audio_tracks {
                if let Some(c) = at.clips.iter_mut().find(|c| c.id == clip_id) {
                    c.timeline_start = new_start;
                    at.clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                    return Ok(format!("Moved audio clip {clip_id} to {new_start:.2}s"));
                }
            }
            Err(format!("clip '{clip_id}' not found"))
        }
        "split_av_jl_cut" => {
            let video_clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "split_av_jl_cut missing clipId".to_owned())?
                .to_owned();
            let audio_head_delta_sec = params
                .get("audioHeadDeltaSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            let audio_tail_delta_sec = params
                .get("audioTailDeltaSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            let rep = apply_nle_op(
                seq,
                &NleEditOp::SplitAvJlCut {
                    video_clip_id,
                    audio_head_delta_sec,
                    audio_tail_delta_sec,
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "auto_silence_cut" => {
            let clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "auto_silence_cut missing clipId".to_owned())?
                .to_owned();
            let threshold_db = params
                .get("thresholdDb")
                .and_then(JsonValue::as_f64)
                .unwrap_or(-38.0) as f32;
            let min_silence_sec = params
                .get("minSilenceSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.35);
            let audio_track_id = seq
                .audio_tracks
                .iter()
                .find(|t| t.clips.iter().any(|c| c.id == clip_id))
                .map(|t| t.id.clone())
                .unwrap_or_else(|| "A1".to_owned());
            let rep = apply_nle_op(
                seq,
                &NleEditOp::AutoSilenceCut {
                    audio_track_id,
                    clip_id,
                    threshold_db,
                    min_silence_sec,
                    padding_sec: 0.08,
                    ripple_video_track_id: seq.video_tracks.first().map(|t| t.id.clone()),
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "auto_beat_assembly" => {
            let video_track_id = params
                .get("trackId")
                .and_then(JsonValue::as_str)
                .unwrap_or("V1")
                .to_owned();
            let media_ids: Vec<String> = seq.media_pool.keys().cloned().collect();
            if media_ids.is_empty() {
                return Err("media pool is empty for auto_beat_assembly".to_owned());
            }
            let bpm = seq.bpm.unwrap_or(128.0).max(40.0);
            let beat_step = 60.0 / bpm * 2.0;
            let total = seq.duration_sec().max(4.0);
            let mut beat_times_sec = Vec::new();
            let mut t = 0.0;
            while t <= total + 1e-4 {
                beat_times_sec.push(t);
                t += beat_step;
            }
            let rep = apply_nle_op(
                seq,
                &NleEditOp::AutoBeatAssembly {
                    video_track_id,
                    media_ids,
                    beat_times_sec,
                    transition: None,
                },
            )
            .map_err(|e| e.to_string())?;
            Ok(rep.summary)
        }
        "update_clip_effect" => {
            let clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .unwrap_or("");
            let patch = params
                .get("patch")
                .ok_or_else(|| "update_clip_effect missing patch".to_owned())?;
            apply_clip_effect_patch(seq, clip_id, patch)?;
            Ok(format!("Updated effects on clip {clip_id}"))
        }
        other => Err(format!("unknown nle_op '{other}'")),
    }
}

fn apply_clip_effect_patch(
    seq: &mut NleSequenceSpec,
    clip_id: &str,
    patch: &JsonValue,
) -> Result<(), String> {
    // Resolve `(track_idx, clip_idx)` immutably first to avoid overlapping mutable borrows.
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
        return Err(format!("no video clip found for effect patch '{clip_id}'"));
    };
    let target = &mut seq.video_tracks[ti].clips[ci];

    if let Some(tf) = patch.get("transform") {
        if let Some(v) = tf.get("x").and_then(JsonValue::as_f64) {
            target.transform.x = AnimValue::Const(v as f32);
        }
        if let Some(v) = tf.get("y").and_then(JsonValue::as_f64) {
            target.transform.y = AnimValue::Const(v as f32);
        }
        if let Some(v) = tf.get("scale").and_then(JsonValue::as_f64) {
            target.transform.scale_x = AnimValue::Const(v as f32);
            target.transform.scale_y = AnimValue::Const(v as f32);
        }
        if let Some(v) = tf.get("rotationDeg").and_then(JsonValue::as_f64) {
            target.transform.rotation_rad = AnimValue::Const((v as f32).to_radians());
        }
        if let Some(v) = tf.get("opacity").and_then(JsonValue::as_f64) {
            target.transform.opacity = AnimValue::Const((v as f32).clamp(0.0, 1.0));
        }
        if let Some(v) = tf.get("cropLeft").and_then(JsonValue::as_f64) {
            target.transform.crop_ltrb[0] = (v as f32).clamp(0.0, 0.9);
        }
        if let Some(v) = tf.get("cropTop").and_then(JsonValue::as_f64) {
            target.transform.crop_ltrb[1] = (v as f32).clamp(0.0, 0.9);
        }
        if let Some(v) = tf.get("cropRight").and_then(JsonValue::as_f64) {
            target.transform.crop_ltrb[2] = (v as f32).clamp(0.0, 0.9);
        }
        if let Some(v) = tf.get("cropBottom").and_then(JsonValue::as_f64) {
            target.transform.crop_ltrb[3] = (v as f32).clamp(0.0, 0.9);
        }
        if let Some(v) = tf.get("speed").and_then(JsonValue::as_f64) {
            let sp = v.clamp(0.1, 8.0);
            target.speed_ramp = vec![SpeedKeyframe {
                local_time_sec: 0.0,
                speed: sp,
                easing: Easing::Linear,
            }];
        }
    }

    if let Some(gr) = patch.get("grade") {
        if let Some(arr) = parse_f32_3(gr.get("lift")) {
            target.grade.lift = arr;
        }
        if let Some(arr) = parse_f32_3(gr.get("gamma")) {
            target.grade.gamma = arr;
        }
        if let Some(arr) = parse_f32_3(gr.get("gain")) {
            target.grade.gain = arr;
        }
        if let Some(v) = gr.get("contrast").and_then(JsonValue::as_f64) {
            target.grade.contrast = v as f32;
        }
        if let Some(v) = gr.get("saturation").and_then(JsonValue::as_f64) {
            target.grade.saturation = v as f32;
        }
        if let Some(v) = gr.get("temperature").and_then(JsonValue::as_f64) {
            target.grade.temperature = v as f32;
        }
        if let Some(v) = gr.get("tint").and_then(JsonValue::as_f64) {
            target.grade.tint = v as f32;
        }
    }

    if let Some(ck) = patch.get("chromaKey") {
        if let Some(en) = ck.get("enabled").and_then(JsonValue::as_bool) {
            target.effect.chroma_key.enabled = en;
        }
        if let Some(hex) = ck.get("keyColor").and_then(JsonValue::as_str)
            && let Ok(hdr) = HdrColor::from_hex(hex)
        {
            target.effect.chroma_key.key_color = [hdr.r, hdr.g, hdr.b];
        }
        if let Some(v) = ck.get("similarity").and_then(JsonValue::as_f64) {
            target.effect.chroma_key.similarity = v as f32;
        }
        if let Some(v) = ck.get("smoothness").and_then(JsonValue::as_f64) {
            target.effect.chroma_key.smoothness = v as f32;
        }
        if let Some(v) = ck.get("spillSuppress").and_then(JsonValue::as_f64) {
            target.effect.chroma_key.spill_suppress = v as f32;
        }
    }

    if let Some(vm) = patch.get("vectorMask") {
        if let Some(sh) = vm.get("shape").and_then(JsonValue::as_str) {
            target.effect.mask.shape = match sh {
                "rect" => VectorMaskShape::Rect,
                "ellipse" => VectorMaskShape::Ellipse,
                _ => VectorMaskShape::None,
            };
        }
        if let Some(v) = vm.get("featherPx").and_then(JsonValue::as_f64) {
            target.effect.mask.feather = ((v as f32) / 400.0).clamp(0.0, 0.5);
        }
        if let Some(inv) = vm.get("invert").and_then(JsonValue::as_bool) {
            target.effect.mask.invert = inv;
        }
        if let Some(v) = vm.get("cx").and_then(JsonValue::as_f64) {
            target.effect.mask.center[0] = v as f32;
        }
        if let Some(v) = vm.get("cy").and_then(JsonValue::as_f64) {
            target.effect.mask.center[1] = v as f32;
        }
        if let Some(v) = vm.get("rx").and_then(JsonValue::as_f64) {
            target.effect.mask.size[0] = (v as f32 * 2.0).clamp(0.02, 2.0);
        }
        if let Some(v) = vm.get("ry").and_then(JsonValue::as_f64) {
            target.effect.mask.size[1] = (v as f32 * 2.0).clamp(0.02, 2.0);
        }
    }

    if let Some(cv) = patch.get("curves") {
        let mut knots = target.curve_knots.clone().unwrap_or_default();
        if let Some(pts) = parse_curve_points(cv.get("luma")) {
            knots.luma = pts;
        }
        if let Some(pts) = parse_curve_points(cv.get("r")) {
            knots.red = pts;
        }
        if let Some(pts) = parse_curve_points(cv.get("g")) {
            knots.green = pts;
        }
        if let Some(pts) = parse_curve_points(cv.get("b")) {
            knots.blue = pts;
        }
        target.effect.curves = knots.to_lut256();
        target.curve_knots = Some(knots);
    }

    Ok(())
}

fn persist_nle_sequence(
    session: &ProjectSession,
    seq: &NleSequenceSpec,
    label: &str,
) -> Result<(), String> {
    let journal = ProjectJournal::new(session.project_dir());
    let entry = session.entry_path().to_path_buf();
    match session.active().kind() {
        ProjectKind::Nle => {
            let ext = entry
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let text = if ext == "fcpxml" || ext == "xml" {
                vmotion_nle::export_fcpxml(seq).map_err(|e| e.to_string())?
            } else if ext == "otio" {
                vmotion_nle::export_otio(seq).map_err(|e| e.to_string())?
            } else {
                serde_json::to_string_pretty(seq).map_err(|e| e.to_string())?
            };
            journal
                .record_write(EditActor::Human, label, &entry, &text)
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        ProjectKind::VmotionJson => {
            let mut spec = load_project(&entry).map_err(|e| e.to_string())?;
            for layer in &mut spec.tracks {
                if let LayerKindSpec::NleSequence {
                    spec: inline_slot,
                    sequence_id,
                    ..
                } = &mut layer.kind
                {
                    if inline_slot.is_some() {
                        *inline_slot = Some(Box::new(seq.clone()));
                        let pretty =
                            serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
                        journal
                            .record_write(EditActor::Human, label, &entry, &pretty)
                            .map_err(|e| e.to_string())?;
                        return Ok(());
                    }
                    if let Some(sid) = sequence_id
                        && let Some(raw_path) = spec.assets.nle_sequences.get(sid)
                    {
                        let abs = resolve_asset_path(session.project_dir(), raw_path);
                        let ext = abs
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let text = if ext == "fcpxml" || ext == "xml" {
                            vmotion_nle::export_fcpxml(seq).map_err(|e| e.to_string())?
                        } else if ext == "otio" {
                            vmotion_nle::export_otio(seq).map_err(|e| e.to_string())?
                        } else {
                            serde_json::to_string_pretty(seq).map_err(|e| e.to_string())?
                        };
                        journal
                            .record_write(EditActor::Human, label, &abs, &text)
                            .map_err(|e| e.to_string())?;
                        return Ok(());
                    }
                }
            }
            Err("no editable NleSequence layer found in project JSON".to_owned())
        }
        _ => Err(
            "direct NLE persistence is supported on .vmotion.json, .otio, and .fcpxml projects"
                .to_owned(),
        ),
    }
}

fn find_clip_track_id(seq: &NleSequenceSpec, clip_id: &str) -> Option<String> {
    for vt in &seq.video_tracks {
        if vt.clips.iter().any(|c| c.id == clip_id) {
            return Some(vt.id.clone());
        }
    }
    for at in &seq.audio_tracks {
        if at.clips.iter().any(|c| c.id == clip_id) {
            return Some(at.id.clone());
        }
    }
    None
}

fn parse_f32_3(val: Option<&JsonValue>) -> Option<[f32; 3]> {
    let arr = val?.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    Some([
        arr[0].as_f64()? as f32,
        arr[1].as_f64()? as f32,
        arr[2].as_f64()? as f32,
    ])
}

fn parse_curve_points(val: Option<&JsonValue>) -> Option<Vec<[f32; 2]>> {
    let arr = val?.as_array()?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let x = item.get("x").and_then(JsonValue::as_f64)? as f32;
        let y = item.get("y").and_then(JsonValue::as_f64)? as f32;
        out.push([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
    }
    Some(out)
}

fn apply_inspector_patch_fallback(state: &mut EditInspectorState, patch: &JsonValue) {
    if let Some(tf) = patch.get("transform") {
        if let Some(v) = tf.get("x").and_then(JsonValue::as_f64) {
            state.transform.x = v as f32;
        }
        if let Some(v) = tf.get("y").and_then(JsonValue::as_f64) {
            state.transform.y = v as f32;
        }
        if let Some(v) = tf.get("scale").and_then(JsonValue::as_f64) {
            state.transform.scale = v as f32;
        }
        if let Some(v) = tf.get("opacity").and_then(JsonValue::as_f64) {
            state.transform.opacity = (v as f32).clamp(0.0, 1.0);
        }
    }
    if let Some(gr) = patch.get("grade") {
        if let Some(v) = gr.get("contrast").and_then(JsonValue::as_f64) {
            state.grade.contrast = v as f32;
        }
        if let Some(v) = gr.get("saturation").and_then(JsonValue::as_f64) {
            state.grade.saturation = v as f32;
        }
    }
    if let Some(ck) = patch.get("chromaKey")
        && let Some(en) = ck.get("enabled").and_then(JsonValue::as_bool)
    {
        state.chroma_key.enabled = en;
    }
}
