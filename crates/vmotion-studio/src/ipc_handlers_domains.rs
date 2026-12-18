//! Domain-specific IPC handlers for NLE, Music FL DAW, 3D Forge, GPU Canvas Inbox, Visual Audit,
//! background Export, and Snapshots.

use crate::bridge::StudioBridge;
use crate::domain_mutations::{
    apply_studio_nle_op, apply_track_toggle, edit_music_note, mutate_music_song,
    patch_music_channel, patch_music_mixer, select_forge3d_animation, toggle_music_step,
    update_forge3d_material,
};
use crate::export_worker::spawn_export_job;
use crate::ipc_types::{ExportJobConfigUi, HostEvent, InboxCreatePayloadUi};
use crate::state_builder::{
    build_diagnostics_from_audit, build_hot_reload_error, build_inbox_request_ui,
    build_video_scopes_ui,
};
use serde_json::{Value as JsonValue, json};
use std::path::PathBuf;
use vmotion_service::{
    CreateInboxInput, ExportRequest, ExportTarget, InboxAnswer, InboxMaskKind, NormPoint, NormRect,
    now_epoch_ms,
};

pub(crate) fn handle_nle_op(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let op_name = params.get("op").and_then(JsonValue::as_str).unwrap_or("");
    let mut effective_params = params.clone();

    if op_name == "import_media" {
        let has_paths = effective_params
            .get("paths")
            .and_then(JsonValue::as_array)
            .is_some_and(|a| !a.is_empty());
        if !has_paths && !bridge.headless_mode {
            let picked = rfd::FileDialog::new()
                .set_title("导入媒体文件 (视频 / 图片 / 音频 / 3D LUT)")
                .add_filter(
                    "媒体文件",
                    &[
                        "mp4", "mov", "mkv", "webm", "avi", "m4v", "png", "jpg", "jpeg", "webp",
                        "bmp", "wav", "mp3", "flac", "ogg", "m4a", "cube",
                    ],
                )
                .pick_files();
            let Some(files) = picked else {
                return Ok(json!({ "ok": true, "cancelled": true }));
            };
            if files.is_empty() {
                return Ok(json!({ "ok": true, "cancelled": true }));
            }
            let path_vals: Vec<JsonValue> = files
                .into_iter()
                .map(|p| JsonValue::String(p.to_string_lossy().into_owned()))
                .collect();
            if let Some(obj) = effective_params.as_object_mut() {
                obj.insert("paths".to_owned(), JsonValue::Array(path_vals));
            }
        }
    }

    // Inject current playhead timeSec if omitted so AE auto-keyframing targets the live playhead.
    if effective_params.get("timeSec").is_none()
        && let Some(obj) = effective_params.as_object_mut()
    {
        obj.insert(
            "timeSec".to_owned(),
            json!(bridge.audio_player.current_seconds()),
        );
    }

    // If the user initiates a real human NLE / AE action while sitting on a TSX starter without
    // a `.vmotion.json` NLE sequence, transparently open a clean trusted NLE editing project!
    let needs_nle = matches!(
        op_name,
        "import_media" | "add_subtitle" | "add_adjustment" | "add_ae_layer" | "update_post_fx"
    );
    if needs_nle {
        let has_json_nle = bridge
            .service
            .session()
            .is_some_and(|s| s.active().project_spec().is_some());
        if !has_json_nle {
            let dir = std::env::temp_dir().join(format!(
                "vmotion-studio-edit-{}",
                now_epoch_ms() % 1_000_000
            ));
            let entry = crate::starter_project::create_starter_project("nle-empty", &dir)?;
            let _ = bridge.service.set_workspace_trust(
                &dir,
                true,
                true,
                true,
                Some("Studio NLE workspace".to_owned()),
            );
            bridge.open_project_path(&entry)?;
        }
    }

    let summary = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        apply_studio_nle_op(sess, &effective_params, &mut bridge.fallback_inspector)?
    };
    bridge.rebuild_audio_player(true);
    bridge.refresh_frame_eval_cache();
    bridge.mark_dirty();
    push_snapshot(bridge)?;
    bridge.push_event(HostEvent::toast("info", summary));
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_track_toggle(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let track_id = params
        .get("trackId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "track_toggle missing trackId".to_owned())?;
    let field = params
        .get("field")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "track_toggle missing field".to_owned())?;
    let changed = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        apply_track_toggle(sess, track_id, field)?
    };
    if changed {
        bridge.rebuild_audio_player(true);
        bridge.mark_dirty();
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_music_toggle_step(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let channel_id = params
        .get("channelId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "music_toggle_step missing channelId".to_owned())?;
    let step_idx = params
        .get("stepIndex")
        .and_then(JsonValue::as_u64)
        .unwrap_or(0) as usize;
    let pat_id = bridge
        .music_active_pattern_id
        .clone()
        .unwrap_or_else(|| "main".to_owned());
    let sc = bridge.music_step_count as usize;
    let changed = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        mutate_music_song(
            sess,
            &format!("Toggle step {channel_id}[{step_idx}]"),
            |song| toggle_music_step(song, &pat_id, channel_id, step_idx, sc),
        )?
    };
    if changed {
        bridge.rebuild_audio_player(true);
        bridge.mark_dirty();
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_music_edit_note(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let action = params
        .get("action")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "music_edit_note missing action".to_owned())?;
    let note = params
        .get("note")
        .ok_or_else(|| "music_edit_note missing note".to_owned())?;
    let pat_id = bridge
        .music_active_pattern_id
        .clone()
        .unwrap_or_else(|| "main".to_owned());
    let changed = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        mutate_music_song(sess, &format!("Piano roll {action} note"), |song| {
            edit_music_note(song, &pat_id, action, note)
        })?
    };
    if changed {
        bridge.rebuild_audio_player(true);
        bridge.mark_dirty();
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_music_update_channel(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let channel_id = params
        .get("channelId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "music_update_channel missing channelId".to_owned())?;
    bridge.music_selected_channel_id = Some(channel_id.to_owned());
    let patch = params.get("patch").cloned().unwrap_or_else(|| json!({}));
    let has_keys = patch.as_object().is_some_and(|o| !o.is_empty());
    if has_keys {
        let changed = {
            let sess = bridge
                .service
                .session_mut()
                .ok_or_else(|| "no project is currently open".to_owned())?;
            mutate_music_song(
                sess,
                &format!("Update music channel {channel_id}"),
                |song| patch_music_channel(song, channel_id, &patch),
            )?
        };
        if changed {
            bridge.rebuild_audio_player(true);
            bridge.mark_dirty();
        }
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_music_set_mixer(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let strip_id = params
        .get("stripId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "music_set_mixer missing stripId".to_owned())?;
    let patch = params.get("patch").cloned().unwrap_or_else(|| json!({}));
    let changed = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        mutate_music_song(sess, &format!("Update mixer bus {strip_id}"), |song| {
            patch_music_mixer(song, strip_id, &patch)
        })?
    };
    if changed {
        bridge.rebuild_audio_player(true);
        bridge.mark_dirty();
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_music_edit_alias(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let kind = params
        .get("kind")
        .or_else(|| params.get("op"))
        .and_then(JsonValue::as_str)
        .unwrap_or("toggle_step");
    match kind {
        "toggle_step" => handle_music_toggle_step(bridge, params),
        "edit_note" | "add" | "delete" | "resize" => handle_music_edit_note(bridge, params),
        "update_channel" => handle_music_update_channel(bridge, params),
        "set_mixer" => handle_music_set_mixer(bridge, params),
        other => Err(format!("unsupported music_edit kind '{other}'")),
    }
}

pub(crate) fn handle_forge3d_update_material(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let material_id = params
        .get("materialId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "forge3d_update_material missing materialId".to_owned())?;
    let patch = params.get("patch").cloned().unwrap_or_else(|| json!({}));
    let changed = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        update_forge3d_material(sess, material_id, &patch)?
    };
    if changed {
        bridge.mark_dirty();
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_forge3d_select_animation(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let animation_id = params
        .get("animationId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "forge3d_select_animation missing animationId".to_owned())?;
    bridge.forge3d_active_animation_id = Some(animation_id.to_owned());
    let changed = {
        let sess = bridge
            .service
            .session_mut()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        select_forge3d_animation(sess, animation_id)?
    };
    if changed {
        bridge.mark_dirty();
    }
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_forge3d_export_blender(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let generate_py = params
        .get("generatePy")
        .and_then(JsonValue::as_bool)
        .unwrap_or(true);
    let (_, project_dir) = bridge.active_paths()?;
    let out_glb = params
        .get("outputPath")
        .and_then(JsonValue::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| project_dir.join("out").join("model_rig.glb"));
    let res = bridge
        .service
        .export(ExportRequest {
            output_path: out_glb,
            target: ExportTarget::Glb {
                generate_blender_py: generate_py,
                render_engine: Some("CYCLES".to_owned()),
            },
        })
        .map_err(|e| format!("forge3d_export_blender failed: {e}"))?;
    let py_path = res.extra_outputs.first().cloned();
    bridge.forge3d_last_glb_path = Some(res.output_path.clone());
    push_snapshot(bridge)?;
    let msg = match &py_path {
        Some(py) => format!("Exported {} + {py}", res.output_path),
        None => format!("Exported {}", res.output_path),
    };
    bridge.push_event(HostEvent::toast("info", msg));
    Ok(json!({
        "glbPath": res.output_path,
        "pyPath": py_path
    }))
}

pub(crate) fn handle_model3d_edit_alias(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let kind = params
        .get("kind")
        .or_else(|| params.get("op"))
        .and_then(JsonValue::as_str)
        .unwrap_or("update_material");
    match kind {
        "update_material" => handle_forge3d_update_material(bridge, params),
        "select_animation" => handle_forge3d_select_animation(bridge, params),
        "export_blender" => handle_forge3d_export_blender(bridge, params),
        other => Err(format!("unsupported model3d_edit kind '{other}'")),
    }
}

pub(crate) fn handle_inbox_create(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let payload: InboxCreatePayloadUi = serde_json::from_value(params.clone())
        .map_err(|e| format!("invalid inbox_create payload: {e}"))?;
    let (_, project_dir) = bridge.active_paths()?;
    let frame = bridge.current_frame_index();
    let (cw, ch, seconds, beat) = {
        let sess = bridge
            .service
            .session()
            .ok_or_else(|| "no project is currently open".to_owned())?;
        let active = sess.active();
        let (w, h) = active.dimensions();
        let fps = active.fps().as_f64().max(1.0);
        let sec = frame as f64 / fps;
        let beat = sec * (active.bpm().max(1.0) / 60.0);
        (w, h, sec, beat)
    };

    // Capture current frame PNG bytes for `<id>-frame.png` (gracefully optional if GPU unavailable).
    let frame_rgba8 = bridge
        .capture_current_frame_rgba8(None)
        .ok()
        .map(|(_, _, b)| b);
    let mask_kind = match payload.mask_kind.to_ascii_lowercase().as_str() {
        "brush" => InboxMaskKind::Brush,
        "point" => InboxMaskKind::Point,
        _ => InboxMaskKind::Box,
    };
    let box_norm = payload.box_norm.map(|b| NormRect {
        x: b.x,
        y: b.y,
        w: b.w,
        h: b.h,
    });
    let brush_strokes_norm = payload
        .brush_strokes_norm
        .unwrap_or_default()
        .into_iter()
        .map(|stroke| {
            stroke
                .into_iter()
                .map(|p| NormPoint { x: p.x, y: p.y })
                .collect()
        })
        .collect();

    let created = bridge
        .service
        .inbox_create(
            &project_dir,
            CreateInboxInput {
                prompt: payload.prompt,
                frame,
                seconds,
                beat_index: Some(beat),
                section_id: None,
                canvas_width: cw,
                canvas_height: ch,
                mask_kind,
                box_norm,
                brush_strokes_norm,
                brush_radius_px: 18.0,
                nodes: bridge.last_eval_nodes.clone(),
                frame_rgba8,
            },
        )
        .map_err(|e| format!("inbox_create failed: {e}"))?;

    bridge.viewport.set_inbox_preview(None, Vec::new());
    let ui_item = build_inbox_request_ui(&created);
    let all = bridge.list_inbox_ui();
    bridge.push_event(HostEvent::InboxUpdated(all));
    to_json(&ui_item)
}

pub(crate) fn handle_inbox_answer(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let req_id = params
        .get("requestId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "inbox_answer missing requestId".to_owned())?;
    let question_id = params
        .get("questionId")
        .and_then(JsonValue::as_str)
        .unwrap_or("q-1");
    let answer = params
        .get("answer")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "inbox_answer missing answer".to_owned())?;
    let (_, project_dir) = bridge.active_paths()?;
    bridge
        .service
        .inbox_answer(
            &project_dir,
            req_id,
            vec![InboxAnswer {
                question_id: question_id.to_owned(),
                answer: answer.to_owned(),
                answered_at_ms: now_epoch_ms(),
            }],
        )
        .map_err(|e| format!("inbox_answer failed: {e}"))?;
    let all = bridge.list_inbox_ui();
    bridge.push_event(HostEvent::InboxUpdated(all));
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_inbox_resolve(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let req_id = params
        .get("requestId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "inbox_resolve missing requestId".to_owned())?;
    let summary = params
        .get("summary")
        .and_then(JsonValue::as_str)
        .unwrap_or("Resolved in Vmotion Studio");
    let (_, project_dir) = bridge.active_paths()?;
    bridge
        .service
        .inbox_complete(&project_dir, req_id, summary)
        .map_err(|e| format!("inbox_resolve failed: {e}"))?;
    let all = bridge.list_inbox_ui();
    bridge.push_event(HostEvent::InboxUpdated(all));
    Ok(json!({ "ok": true }))
}

pub(crate) fn handle_run_visual_audit(bridge: &mut StudioBridge) -> Result<JsonValue, String> {
    let report = bridge
        .service
        .audit(3)
        .map_err(|e| format!("run_visual_audit failed: {e}"))?;
    if let Some(first_sample) = report.samples.first() {
        bridge.last_scopes = build_video_scopes_ui(&first_sample.scopes);
        bridge.push_event(HostEvent::ScopesUpdate(bridge.last_scopes.clone()));
    }
    let hot_err = bridge
        .service
        .session()
        .and_then(|s| s.last_reload_error())
        .map(build_hot_reload_error);
    let diag = build_diagnostics_from_audit(&report, hot_err);
    bridge.diagnostics = diag.clone();
    bridge.push_event(HostEvent::toast(
        if report.passed { "info" } else { "warn" },
        format!(
            "Visual Audit complete · determinism_max_diff = {} ({} findings)",
            report.determinism_max_diff,
            report.anomalies.len()
        ),
    ));
    to_json(&diag)
}

pub(crate) fn handle_export_start(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let cfg: ExportJobConfigUi = serde_json::from_value(params.clone())
        .map_err(|e| format!("invalid export_start payload: {e}"))?;
    let (entry_path, project_dir) = bridge.active_paths()?;
    let trust_mgr = bridge.service.trust_manager().clone();
    let job_id = spawn_export_job(
        entry_path,
        project_dir,
        trust_mgr,
        cfg,
        bridge.async_event_tx.clone(),
    );
    Ok(json!({ "jobId": job_id }))
}

pub(crate) fn handle_save_snapshot(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let (_, project_dir) = bridge.active_paths()?;
    let frame = params
        .get("frame")
        .and_then(JsonValue::as_u64)
        .unwrap_or_else(|| bridge.current_frame_index());
    let out_path = params
        .get("outputPath")
        .and_then(JsonValue::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            project_dir
                .join("out")
                .join(format!("snapshot-f{frame:04}.png"))
        });
    let res = bridge
        .service
        .export(ExportRequest {
            output_path: out_path,
            target: ExportTarget::Snapshot {
                time_sec: None,
                frame: Some(frame),
                width: None,
                height: None,
            },
        })
        .map_err(|e| format!("save_snapshot failed: {e}"))?;
    bridge.push_event(HostEvent::toast(
        "info",
        format!("Saved snapshot -> {}", res.output_path),
    ));
    to_json(&res)
}

pub(crate) fn push_snapshot(bridge: &mut StudioBridge) -> Result<(), String> {
    let s = bridge.build_studio_state()?;
    bridge.push_event(HostEvent::StateSnapshot(Box::new(s)));
    Ok(())
}

pub(crate) fn to_json<T: serde::Serialize>(val: &T) -> Result<JsonValue, String> {
    serde_json::to_value(val).map_err(|e| format!("JSON serialization error: {e}"))
}
