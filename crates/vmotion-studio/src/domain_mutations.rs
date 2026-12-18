//! Atomic journal-backed mutations for NLE, Music, and 3D Forge workspaces.
//!
//! Every persisted edit flows through `vmotion_service::ProjectJournal` (`EditActor::Human`) so
//! Studio, CLI, and external MCP agents share one unified `Ctrl+Z` / `Ctrl+Y` undo timeline.

pub use crate::domain_mutations_media::*;

use crate::ae_mutations::{
    apply_clip_ae_op, apply_comp_ae_op, is_comp_ae_op, update_anim_value_preserving_keys,
};
use crate::ipc_types::EditInspectorState;
use serde_json::Value as JsonValue;
use std::path::Path;
use vmotion_core::{Easing, HdrColor, VectorMaskShape};
use vmotion_nle::{
    AdjustmentClipSpec, AdjustmentTrackSpec, AudioTrackSpec, MediaKind, MediaPoolItem,
    NleAudioClip, NleEditOp, NleSequenceSpec, NleVideoClip, SpeedKeyframe, SubtitleCueSpec,
    SubtitleTrackSpec, VideoTrackSpec, apply_nle_op,
};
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

    if is_comp_ae_op(op_name) {
        return apply_comp_ae_op(session, params);
    }

    let coalesce_key = params.get("coalesceKey").and_then(JsonValue::as_str);
    let mut seq_opt = session.active().resolve_nle_sequence().ok().flatten();
    if let Some(ref mut seq) = seq_opt {
        let project_dir = session.project_dir().to_path_buf();
        let summary = mutate_nle_sequence(seq, &project_dir, op_name, params)?;
        persist_nle_sequence(session, seq, &summary, coalesce_key)?;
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
        persist_nle_sequence(session, &seq, &format!("Toggle track {track_id}.{field}"), None)?;
        let _ = session.reload_candidate();
    }
    Ok(changed)
}

fn mutate_nle_sequence(
    seq: &mut NleSequenceSpec,
    project_dir: &Path,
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
            let target_track_id = params.get("trackId").and_then(JsonValue::as_str);
            let new_start = params
                .get("newStartSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0)
                .max(0.0);

            // Video tracks (supports cross-track video->video migration)
            if let Some(src_ti) = seq
                .video_tracks
                .iter()
                .position(|vt| vt.clips.iter().any(|c| c.id == clip_id))
            {
                let dst_ti = target_track_id
                    .and_then(|tid| seq.video_tracks.iter().position(|vt| vt.id == tid))
                    .unwrap_or(src_ti);
                if src_ti == dst_ti {
                    if let Some(c) = seq.video_tracks[src_ti].clips.iter_mut().find(|c| c.id == clip_id) {
                        c.timeline_start = new_start;
                    }
                    seq.video_tracks[src_ti]
                        .clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                } else if let Some(ci) = seq.video_tracks[src_ti].clips.iter().position(|c| c.id == clip_id) {
                    let mut clip = seq.video_tracks[src_ti].clips.remove(ci);
                    clip.timeline_start = new_start;
                    seq.video_tracks[dst_ti].clips.push(clip);
                    seq.video_tracks[dst_ti]
                        .clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                }
                return Ok(format!(
                    "Moved clip {clip_id} to {} @ {new_start:.2}s",
                    seq.video_tracks[dst_ti].id
                ));
            }

            // Audio tracks (supports cross-track audio->audio migration)
            if let Some(src_ti) = seq
                .audio_tracks
                .iter()
                .position(|at| at.clips.iter().any(|c| c.id == clip_id))
            {
                let dst_ti = target_track_id
                    .and_then(|tid| seq.audio_tracks.iter().position(|at| at.id == tid))
                    .unwrap_or(src_ti);
                if src_ti == dst_ti {
                    if let Some(c) = seq.audio_tracks[src_ti].clips.iter_mut().find(|c| c.id == clip_id) {
                        c.timeline_start = new_start;
                    }
                    seq.audio_tracks[src_ti]
                        .clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                } else if let Some(ci) = seq.audio_tracks[src_ti].clips.iter().position(|c| c.id == clip_id) {
                    let mut clip = seq.audio_tracks[src_ti].clips.remove(ci);
                    clip.timeline_start = new_start;
                    seq.audio_tracks[dst_ti].clips.push(clip);
                    seq.audio_tracks[dst_ti]
                        .clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                }
                return Ok(format!(
                    "Moved audio clip {clip_id} to {} @ {new_start:.2}s",
                    seq.audio_tracks[dst_ti].id
                ));
            }

            // Adjustment tracks
            for adj in &mut seq.adjustment_tracks {
                if let Some(c) = adj.clips.iter_mut().find(|c| c.id == clip_id) {
                    c.timeline_start = new_start;
                    adj.clips
                        .sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
                    return Ok(format!("Moved adjustment clip {clip_id} to {new_start:.2}s"));
                }
            }

            // Subtitle tracks
            for sub in &mut seq.subtitle_tracks {
                if let Some(c) = sub.cues.iter_mut().find(|c| c.id == clip_id) {
                    let dur = (c.end_sec - c.start_sec).max(0.25);
                    c.start_sec = new_start;
                    c.end_sec = new_start + dur;
                    return Ok(format!("Moved subtitle cue {clip_id} to {new_start:.2}s"));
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
            let current_sec = params
                .get("timeSec")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0);
            apply_clip_effect_patch(seq, clip_id, current_sec, patch)?;
            Ok(format!("Updated effects on clip {clip_id}"))
        }
        "import_media" => import_media_into_sequence(seq, project_dir, params),
        "append_clip" => append_media_clip_to_sequence(seq, params),
        "add_subtitle" => add_subtitle_cue_to_sequence(seq, params),
        "add_adjustment" => add_adjustment_clip_to_sequence(seq, params),
        other => {
            if let Some(res) = apply_clip_ae_op(seq, other, params) {
                res
            } else {
                Err(format!("unknown nle_op '{other}'"))
            }
        }
    }
}

fn import_media_into_sequence(
    seq: &mut NleSequenceSpec,
    project_dir: &Path,
    params: &JsonValue,
) -> Result<String, String> {
    let raw_paths: Vec<String> = params
        .get("paths")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if raw_paths.is_empty() {
        return Err("import_media requires at least one file path".to_owned());
    }
    let auto_append = params
        .get("autoAppend")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);

    let media_dir = project_dir.join("media");
    std::fs::create_dir_all(&media_dir)
        .map_err(|e| format!("failed to create media directory: {e}"))?;

    let mut imported_ids = Vec::new();
    for raw in raw_paths {
        let src = Path::new(&raw);
        if !src.exists() {
            return Err(format!("media file not found: {raw}"));
        }
        let file_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("clip.mp4")
            .to_owned();
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        // Copy into project_dir/media/ with collision-safe name so the project stays self-contained.
        let mut dest_name = file_name.clone();
        let mut dest = media_dir.join(&dest_name);
        if dest != src && dest.exists() {
            let stem = src
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("media");
            let mut suffix = 2u32;
            while dest.exists() {
                dest_name = if ext.is_empty() {
                    format!("{stem}_{suffix}")
                } else {
                    format!("{stem}_{suffix}.{ext}")
                };
                dest = media_dir.join(&dest_name);
                suffix += 1;
            }
        }
        if dest != src {
            std::fs::copy(src, &dest)
                .map_err(|e| format!("failed to copy '{}' into media pool: {e}", src.display()))?;
        }
        let rel_path = format!("media/{dest_name}");

        let base_id: String = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("media")
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' })
            .collect();
        let mut media_id = if base_id.trim_matches('_').is_empty() {
            format!("media_{:02}", seq.media_pool.len() + 1)
        } else {
            base_id
        };
        let mut idx = 2u32;
        while seq.media_pool.contains_key(&media_id) {
            media_id = format!("{}_{idx}", media_id.trim_end_matches(|c: char| c.is_ascii_digit() || c == '_'));
            idx += 1;
        }

        let item = match ext.as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => {
                let mut img = MediaPoolItem::image(media_id.clone(), rel_path);
                img.duration_sec = Some(5.0);
                img
            }
            "wav" | "mp3" | "flac" | "ogg" | "m4a" | "aac" => {
                let dur = vmotion_media::probe_video(&dest)
                    .ok()
                    .map(|m| m.duration_sec)
                    .filter(|d| *d > 0.05)
                    .or(Some(8.0));
                MediaPoolItem::audio(media_id.clone(), rel_path, dur)
            }
            "cube" => MediaPoolItem::lut(media_id.clone(), rel_path),
            _ => {
                let probed = vmotion_media::probe_video(&dest).ok();
                let dur = probed
                    .as_ref()
                    .map(|m| m.duration_sec)
                    .filter(|d| *d > 0.05)
                    .or(Some(6.0));
                let mut v = MediaPoolItem::video(media_id.clone(), rel_path, dur);
                if let Some(meta) = probed {
                    if meta.width > 0 {
                        v.width = Some(meta.width);
                    }
                    if meta.height > 0 {
                        v.height = Some(meta.height);
                    }
                    v.has_audio = meta.has_audio;
                }
                v
            }
        };

        seq.media_pool.insert(media_id.clone(), item);
        imported_ids.push(media_id);
    }

    if auto_append {
        for mid in &imported_ids {
            let _ = append_media_clip_to_sequence(seq, &serde_json::json!({ "mediaId": mid }));
        }
    }

    Ok(format!("已导入 {} 个媒体到媒体池", imported_ids.len()))
}

fn append_media_clip_to_sequence(
    seq: &mut NleSequenceSpec,
    params: &JsonValue,
) -> Result<String, String> {
    let media_id = params
        .get("mediaId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "append_clip missing mediaId".to_owned())?;
    let item = seq
        .media_pool
        .get(media_id)
        .cloned()
        .ok_or_else(|| format!("media '{media_id}' not found in media pool"))?;

    let dur = item.duration_sec.unwrap_or(5.0).max(0.25);
    let label = Path::new(&item.path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(media_id)
        .to_owned();
    let explicit_start = params.get("startSec").and_then(JsonValue::as_f64);

    match item.kind {
        MediaKind::Audio => {
            if seq.audio_tracks.is_empty() {
                seq.audio_tracks.push(AudioTrackSpec::new("A1", "Audio 1"));
            }
            let tr = &mut seq.audio_tracks[0];
            let start = explicit_start.unwrap_or_else(|| {
                tr.clips
                    .iter()
                    .map(|c| c.timeline_start + c.duration)
                    .fold(0.0_f64, f64::max)
            });
            let cid = format!("aclip_{}_{}", tr.clips.len() + 1, media_id);
            let mut clip = NleAudioClip::new(cid, media_id, start, dur);
            clip.label = label.clone();
            tr.clips.push(clip);
            Ok(format!("已将音频 '{label}' 追加到 A1"))
        }
        MediaKind::Video | MediaKind::Image => {
            if seq.video_tracks.is_empty() {
                seq.video_tracks.push(VideoTrackSpec::new("V1", "Video 1"));
            }
            let target_track_id = params.get("trackId").and_then(JsonValue::as_str);
            let v_idx = target_track_id
                .and_then(|tid| seq.video_tracks.iter().position(|t| t.id == tid))
                .unwrap_or(0);
            let vt = &mut seq.video_tracks[v_idx];
            let start = explicit_start.unwrap_or_else(|| {
                vt.clips
                    .iter()
                    .map(|c| c.timeline_start + c.duration)
                    .fold(0.0_f64, f64::max)
            });
            let cid = format!("vclip_{}_{}", vt.clips.len() + 1, media_id);
            let mut clip = NleVideoClip::new(cid.clone(), media_id, start, dur);
            clip.label = label.clone();

            if item.kind == MediaKind::Video && item.has_audio {
                if seq.audio_tracks.is_empty() {
                    seq.audio_tracks.push(AudioTrackSpec::new("A1", "Audio 1"));
                }
                let at = &mut seq.audio_tracks[0];
                let aid = format!("aclip_{}_{}", at.clips.len() + 1, media_id);
                let mut aclip = NleAudioClip::new(aid.clone(), media_id, start, dur);
                aclip.label = label.clone();
                aclip.linked_video_clip_id = Some(cid);
                clip.linked_audio_clip_id = Some(aid);
                at.clips.push(aclip);
            }

            vt.clips.push(clip);
            Ok(format!("已将 '{label}' 追加到 {}", vt.id))
        }
        MediaKind::Lut => {
            if seq.adjustment_tracks.is_empty() {
                seq.adjustment_tracks
                    .push(AdjustmentTrackSpec::new("ADJ1", "Color Grade"));
            }
            let adj_dur = seq.duration_sec().max(5.0);
            let at = &mut seq.adjustment_tracks[0];
            let start = explicit_start.unwrap_or(0.0);
            let mut clip = AdjustmentClipSpec::new(
                format!("lut_{}_{}", at.clips.len() + 1, media_id),
                start,
                adj_dur,
            );
            clip.lut_id = Some(media_id.to_owned());
            clip.label = label.clone();
            at.clips.push(clip);
            Ok(format!("已应用 LUT '{label}' 到调整层 ADJ1"))
        }
    }
}

fn add_subtitle_cue_to_sequence(
    seq: &mut NleSequenceSpec,
    params: &JsonValue,
) -> Result<String, String> {
    let text = params
        .get("text")
        .and_then(JsonValue::as_str)
        .unwrap_or("新标题字幕")
        .to_owned();
    let start = params
        .get("startSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0)
        .max(0.0);
    let dur = params
        .get("durationSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(3.0)
        .max(0.25);

    if seq.subtitle_tracks.is_empty() {
        seq.subtitle_tracks
            .push(SubtitleTrackSpec::new("SUB1", "字幕与标题"));
    }
    let st = &mut seq.subtitle_tracks[0];
    let cid = format!("sub_{}", st.cues.len() + 1);
    st.cues.push(SubtitleCueSpec {
        id: cid,
        start_sec: start,
        end_sec: start + dur,
        text: text.clone(),
        words: Vec::new(),
        style: None,
    });
    Ok(format!("已添加字幕 '{text}' 到 SUB1"))
}

fn add_adjustment_clip_to_sequence(
    seq: &mut NleSequenceSpec,
    params: &JsonValue,
) -> Result<String, String> {
    let label = params
        .get("label")
        .and_then(JsonValue::as_str)
        .unwrap_or("调色调整层")
        .to_owned();
    let start = params
        .get("startSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(0.0)
        .max(0.0);
    let dur = params
        .get("durationSec")
        .and_then(JsonValue::as_f64)
        .unwrap_or(4.0)
        .max(0.25);

    if seq.adjustment_tracks.is_empty() {
        seq.adjustment_tracks
            .push(AdjustmentTrackSpec::new("ADJ1", "调整图层"));
    }
    let at = &mut seq.adjustment_tracks[0];
    let mut clip = AdjustmentClipSpec::new(format!("adj_{}", at.clips.len() + 1), start, dur);
    clip.label = label.clone();
    at.clips.push(clip);
    Ok(format!("已添加调整图层 '{label}' 到 ADJ1"))
}

fn apply_clip_effect_patch(
    seq: &mut NleSequenceSpec,
    clip_id: &str,
    current_sec: f64,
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
    let local_t = (current_sec - target.timeline_start).clamp(0.0, target.duration.max(0.05));

    if let Some(tf) = patch.get("transform") {
        if let Some(v) = tf.get("x").and_then(JsonValue::as_f64) {
            update_anim_value_preserving_keys(&mut target.transform.x, local_t, v as f32);
        }
        if let Some(v) = tf.get("y").and_then(JsonValue::as_f64) {
            update_anim_value_preserving_keys(&mut target.transform.y, local_t, v as f32);
        }
        if let Some(v) = tf.get("scale").and_then(JsonValue::as_f64) {
            update_anim_value_preserving_keys(&mut target.transform.scale_x, local_t, v as f32);
            update_anim_value_preserving_keys(&mut target.transform.scale_y, local_t, v as f32);
        }
        if let Some(v) = tf.get("rotationDeg").and_then(JsonValue::as_f64) {
            update_anim_value_preserving_keys(
                &mut target.transform.rotation_rad,
                local_t,
                (v as f32).to_radians(),
            );
        }
        if let Some(v) = tf.get("opacity").and_then(JsonValue::as_f64) {
            update_anim_value_preserving_keys(
                &mut target.transform.opacity,
                local_t,
                (v as f32).clamp(0.0, 1.0),
            );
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
    coalesce_key: Option<&str>,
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
                .record_write_coalesced(EditActor::Human, label, &entry, &text, coalesce_key, 1_500)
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
                        spec.duration_sec = spec.duration_sec.max(seq.duration_sec().max(1.0));
                        let pretty =
                            serde_json::to_string_pretty(&spec).map_err(|e| e.to_string())?;
                        journal
                            .record_write_coalesced(
                                EditActor::Human,
                                label,
                                &entry,
                                &pretty,
                                coalesce_key,
                                1_500,
                            )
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
                            .record_write_coalesced(
                                EditActor::Human,
                                label,
                                &abs,
                                &text,
                                coalesce_key,
                                1_500,
                            )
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
