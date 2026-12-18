//! Full 37-command JSON-RPC IPC dispatcher matching `v2/studio-ui/IPC_PROTOCOL.md` & `types.ts`
//! 1:1, plus ergonomic command aliases for CLI/smoke-test automation.

use crate::bridge::StudioBridge;
use crate::ipc_handlers_domains::{
    handle_export_start, handle_forge3d_export_blender, handle_forge3d_select_animation,
    handle_forge3d_update_material, handle_inbox_answer, handle_inbox_create, handle_inbox_resolve,
    handle_model3d_edit_alias, handle_music_edit_alias, handle_music_edit_note,
    handle_music_set_mixer, handle_music_toggle_step, handle_music_update_channel, handle_nle_op,
    handle_run_visual_audit, handle_save_snapshot, handle_track_toggle, push_snapshot, to_json,
};
use crate::ipc_types::{HostEvent, PreviewScale, ViewportBounds, ViewportTool, WorkspaceMode};
use crate::starter_project::create_starter_project;
use crate::state_builder::build_writeback_plan_ui;
use serde_json::{Value as JsonValue, json};
use std::path::PathBuf;
use vmotion_service::{EditActor, normalize_slash_path, now_epoch_ms};

/// Canonical list of all 37 IPC commands specified in `v2/studio-ui/IPC_PROTOCOL.md`.
pub const CANONICAL_IPC_COMMANDS: [&str; 37] = [
    "get_state",
    "open_project",
    "set_workspace",
    "viewport_bounds",
    "viewport_pointer",
    "transport_play",
    "transport_loop",
    "transport_seek",
    "transport_step",
    "set_preview_scale",
    "set_agent_hold",
    "undo",
    "redo",
    "set_trust",
    "nle_op",
    "track_toggle",
    "select_clip",
    "select_motion_node",
    "set_override",
    "clear_override",
    "writeback_plan",
    "writeback_apply",
    "music_select_pattern",
    "music_set_step_count",
    "music_toggle_step",
    "music_edit_note",
    "music_update_channel",
    "music_set_mixer",
    "forge3d_select_node",
    "forge3d_update_material",
    "forge3d_select_animation",
    "forge3d_export_blender",
    "inbox_create",
    "inbox_answer",
    "inbox_resolve",
    "run_visual_audit",
    "export_start",
];

/// Route an incoming Studio IPC command to the live [`StudioBridge`].
pub fn dispatch_ipc_request(
    bridge: &mut StudioBridge,
    method: &str,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    match method {
        // ── 1. Session & Lifecycle ─────────────────────────────────────────────────────────────
        "get_state" | "ready" => {
            let state = bridge.build_studio_state()?;
            to_json(&state)
        }
        "open_project" | "open_project_dialog" | "init_project" => {
            handle_open_project(bridge, params)
        }
        "set_workspace" | "set_workspace_mode" => handle_set_workspace(bridge, params),

        // ── 2. Viewport Cutout, Hit-Testing, Safe Area & 3D Orbit ─────────────────────────────
        "viewport_bounds" => handle_viewport_bounds(bridge, params),
        "viewport_pointer" => handle_viewport_pointer(bridge, params),
        "viewport_click" => {
            let mut merged = params.clone();
            if let Some(obj) = merged.as_object_mut() {
                obj.insert("kind".to_owned(), JsonValue::String("click".to_owned()));
            }
            handle_viewport_pointer(bridge, &merged)
        }
        "viewport_orbit" => {
            let mut merged = params.clone();
            if let Some(obj) = merged.as_object_mut() {
                obj.insert("kind".to_owned(), JsonValue::String("orbit".to_owned()));
            }
            handle_viewport_pointer(bridge, &merged)
        }
        "viewport_set_tool" => {
            let tool: ViewportTool = params
                .get("tool")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(ViewportTool::Select);
            bridge.viewport.set_tool(tool);
            bridge.mark_dirty();
            Ok(json!({ "ok": true }))
        }
        "viewport_set_safe_area" => {
            let enabled = params
                .get("enabled")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            bridge.viewport.set_safe_area(enabled);
            bridge.mark_dirty();
            Ok(json!({ "ok": true }))
        }

        // ── 3. Transport & Audio-Master Clock ──────────────────────────────────────────────────
        "transport_play" => {
            let playing = params
                .get("playing")
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            bridge.audio_player.set_playing(playing);
            push_transport(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "transport_pause" => {
            bridge.audio_player.pause();
            push_transport(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "transport_toggle" => {
            let next = !bridge.audio_player.is_playing();
            bridge.audio_player.set_playing(next);
            push_transport(bridge)?;
            Ok(json!({ "ok": true, "playing": next }))
        }
        "transport_loop" | "transport_set_loop" => {
            let looping = params
                .get("loop")
                .or_else(|| params.get("looping"))
                .and_then(JsonValue::as_bool)
                .unwrap_or(true);
            bridge.audio_player.set_looping(looping);
            push_transport(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "transport_seek" => handle_transport_seek(bridge, params),
        "transport_step" => handle_transport_step(bridge, params),
        "transport_set_volume" => {
            if let Some(vol) = params.get("volume").and_then(JsonValue::as_f64) {
                bridge.audio_player.set_volume(vol as f32);
            }
            if let Some(muted) = params.get("muted").and_then(JsonValue::as_bool) {
                bridge.audio_player.set_muted(muted);
            }
            Ok(json!({ "ok": true }))
        }
        "set_preview_scale" | "transport_set_scale" => {
            let scale: PreviewScale = params
                .get("scale")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or(PreviewScale::Full);
            bridge.viewport.set_preview_scale(scale);
            bridge.mark_dirty();
            push_transport(bridge)?;
            Ok(json!({ "ok": true }))
        }

        // ── 4. Co-Editing: Hold Lock, Shared Undo/Redo, Workspace Trust ────────────────────────
        "set_agent_hold" => handle_set_agent_hold(bridge, params),
        "undo" => handle_undo_redo(bridge, false),
        "redo" => handle_undo_redo(bridge, true),
        "set_trust" | "set_workspace_trust" => handle_set_trust(bridge, params),

        // ── 5. Multi-Track NLE Edit Workspace ──────────────────────────────────────────────────
        "nle_op" => handle_nle_op(bridge, params),
        "track_toggle" => handle_track_toggle(bridge, params),
        "select_clip" => {
            bridge.selected_clip_id = params
                .get("clipId")
                .and_then(JsonValue::as_str)
                .map(str::to_owned);
            push_snapshot(bridge)?;
            Ok(json!({ "ok": true }))
        }

        // ── 6. Motion Workspace: Retained Nodes, Overrides & oxc AST Write-Back ────────────────
        "select_motion_node" => {
            bridge.selected_motion_node_id = params
                .get("nodeId")
                .and_then(JsonValue::as_str)
                .map(str::to_owned);
            bridge.sync_selected_node_bbox();
            bridge.mark_dirty();
            push_snapshot(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "set_override" => handle_set_override(bridge, params),
        "clear_override" => handle_clear_override(bridge, params),
        "writeback_plan" | "plan_writeback" => {
            let plan = bridge
                .service
                .plan_writeback()
                .map_err(|e| format!("writeback_plan failed: {e}"))?;
            to_json(&build_writeback_plan_ui(&plan))
        }
        "writeback_apply" | "apply_writeback" => handle_writeback_apply(bridge, params),

        // ── 7. Music FL DAW Workspace ──────────────────────────────────────────────────────────
        "music_select_pattern" => {
            let pattern_id = params
                .get("patternId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "music_select_pattern missing patternId".to_owned())?;
            bridge.music_active_pattern_id = Some(pattern_id.to_owned());
            push_snapshot(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "music_set_step_count" => {
            let sc = params
                .get("stepCount")
                .and_then(JsonValue::as_u64)
                .unwrap_or(16);
            bridge.music_step_count = if sc == 32 { 32 } else { 16 };
            push_snapshot(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "music_toggle_step" => handle_music_toggle_step(bridge, params),
        "music_edit_note" => handle_music_edit_note(bridge, params),
        "music_update_channel" => handle_music_update_channel(bridge, params),
        "music_set_mixer" => handle_music_set_mixer(bridge, params),
        "music_edit" => handle_music_edit_alias(bridge, params),

        // ── 8. 3D Forge Workspace & Blender .glb Export ────────────────────────────────────────
        "forge3d_select_node" => {
            let node_id = params
                .get("nodeId")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "forge3d_select_node missing nodeId".to_owned())?;
            bridge.forge3d_selected_node_id = Some(node_id.to_owned());
            push_snapshot(bridge)?;
            Ok(json!({ "ok": true }))
        }
        "forge3d_update_material" => handle_forge3d_update_material(bridge, params),
        "forge3d_select_animation" => handle_forge3d_select_animation(bridge, params),
        "forge3d_export_blender" => handle_forge3d_export_blender(bridge, params),
        "model3d_edit" => handle_model3d_edit_alias(bridge, params),

        // ── 9. GPU Canvas Inbox ────────────────────────────────────────────────────────────────
        "inbox_create" => handle_inbox_create(bridge, params),
        "inbox_answer" => handle_inbox_answer(bridge, params),
        "inbox_resolve" => handle_inbox_resolve(bridge, params),
        "inbox_refresh" => {
            let list = bridge.list_inbox_ui();
            bridge.push_event(HostEvent::InboxUpdated(list.clone()));
            to_json(&list)
        }

        // ── 10. Visual Audit, Background Export & Snapshots ────────────────────────────────────
        "run_visual_audit" | "run_audit" => handle_run_visual_audit(bridge),
        "export_start" | "export_artifact" => handle_export_start(bridge, params),
        "save_snapshot" => handle_save_snapshot(bridge, params),

        other => Err(format!("Unknown IPC method: {other}")),
    }
}

fn handle_open_project(bridge: &mut StudioBridge, params: &JsonValue) -> Result<JsonValue, String> {
    if let Some(path_str) = params.get("path").and_then(JsonValue::as_str)
        && !path_str.trim().is_empty()
    {
        let state = bridge.open_project_path(std::path::Path::new(path_str))?;
        bridge.push_event(HostEvent::toast(
            "info",
            format!("Opened project: {path_str}"),
        ));
        return to_json(&state);
    }

    if let Some(tpl) = params.get("template").and_then(JsonValue::as_str)
        && !tpl.trim().is_empty()
    {
        let dir = if let Some(target_dir) = params.get("targetDir").and_then(JsonValue::as_str) {
            PathBuf::from(target_dir)
        } else {
            std::env::temp_dir().join(format!(
                "vmotion-studio-tpl-{}-{}",
                tpl.replace(|c: char| !c.is_ascii_alphanumeric(), "_"),
                now_epoch_ms() % 1_000_000
            ))
        };
        let entry = create_starter_project(tpl, &dir)?;
        let _ = bridge
            .service
            .set_workspace_trust(&dir, true, true, true, Some("Built-in Studio template".to_owned()));
        let state = bridge.open_project_path(&entry)?;
        bridge.push_event(HostEvent::toast(
            "info",
            format!(
                "Initialized '{tpl}' project at {}",
                normalize_slash_path(&dir)
            ),
        ));
        return to_json(&state);
    }

    if !bridge.headless_mode {
        let picked = rfd::FileDialog::new()
            .set_title(
                "Open Vmotion v2 Project (video.tsx / .vmotion.json / .vmmusic.json / .vm3d.json / .otio / .fcpxml)",
            )
            .add_filter("Vmotion Projects", &["tsx", "json", "otio", "fcpxml", "mid"])
            .pick_file();
        if let Some(file_path) = picked {
            let state = bridge.open_project_path(&file_path)?;
            bridge.push_event(HostEvent::toast(
                "info",
                format!("Opened {}", normalize_slash_path(&file_path)),
            ));
            return to_json(&state);
        }
    }

    let state = bridge.build_studio_state()?;
    to_json(&state)
}

fn handle_set_workspace(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let raw = params
        .get("workspace")
        .or_else(|| params.get("mode"))
        .cloned()
        .ok_or_else(|| "set_workspace missing 'workspace'".to_owned())?;
    let ws: WorkspaceMode =
        serde_json::from_value(raw).map_err(|e| format!("invalid workspace mode: {e}"))?;
    bridge.workspace = ws;
    if ws == WorkspaceMode::Forge3d {
        bridge.viewport.set_tool(ViewportTool::Orbit);
    } else if ws == WorkspaceMode::Overview {
        // Pure final-export master screening: no selection box overlays or ad-hoc orbit offsets.
        bridge.viewport.set_tool(ViewportTool::Select);
        bridge.viewport.reset_orbit();
        bridge.viewport.set_selected_bbox(None);
    } else if bridge.viewport.tool() == ViewportTool::Orbit {
        bridge.viewport.set_tool(ViewportTool::Select);
        bridge.viewport.reset_orbit();
    }
    bridge.mark_dirty();
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

fn handle_viewport_bounds(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let bounds: ViewportBounds = serde_json::from_value(params.clone())
        .map_err(|e| format!("invalid viewport_bounds payload: {e}"))?;
    bridge.viewport.set_bounds(bounds);
    bridge.mark_dirty();
    Ok(json!({ "ok": true }))
}

fn handle_viewport_pointer(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let kind = params
        .get("kind")
        .and_then(JsonValue::as_str)
        .unwrap_or("click");
    match kind {
        "orbit" => {
            let dx = params.get("dx").and_then(JsonValue::as_f64).unwrap_or(0.0) as f32;
            let dy = params.get("dy").and_then(JsonValue::as_f64).unwrap_or(0.0) as f32;
            let wheel = params
                .get("wheel")
                .and_then(JsonValue::as_f64)
                .unwrap_or(0.0) as f32;
            bridge.viewport.orbit_delta(dx, dy, wheel);
            bridge.mark_dirty();
            Ok(json!({ "hitNodeId": bridge.selected_motion_node_id }))
        }
        _ => {
            let nx = params.get("nx").and_then(JsonValue::as_f64).unwrap_or(0.5) as f32;
            let ny = params.get("ny").and_then(JsonValue::as_f64).unwrap_or(0.5) as f32;
            let (cw, ch) = bridge
                .service
                .session()
                .map(|s| s.active().dimensions())
                .unwrap_or((1920, 1080));
            let hit_id = bridge
                .viewport
                .hit_test_normalized(&bridge.last_eval_nodes, cw, ch, nx, ny)
                .map(|n| n.id.clone());
            if let Some(id) = &hit_id {
                bridge.selected_motion_node_id = Some(id.clone());
                bridge.sync_selected_node_bbox();
                bridge.mark_dirty();
                push_snapshot(bridge)?;
            }
            Ok(json!({ "hitNodeId": hit_id }))
        }
    }
}

fn handle_transport_seek(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let (fps, total_frames) = bridge
        .service
        .session()
        .map(|s| {
            (
                s.active().fps().as_f64().max(1.0),
                s.active().total_frames().max(1),
            )
        })
        .ok_or_else(|| "no project is currently open".to_owned())?;

    let target_sec = if let Some(frame_f) = params.get("frame").and_then(JsonValue::as_f64) {
        let clamped = (frame_f.round().max(0.0) as u64).min(total_frames.saturating_sub(1));
        clamped as f64 / fps
    } else if let Some(sec) = params.get("seconds").and_then(JsonValue::as_f64) {
        sec.max(0.0)
    } else {
        return Err("transport_seek requires 'frame' or 'seconds'".to_owned());
    };

    bridge.audio_player.seek(target_sec);
    bridge.mark_dirty();
    push_transport(bridge)?;
    Ok(json!({ "ok": true }))
}

fn handle_transport_step(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let delta = params
        .get("delta")
        .and_then(JsonValue::as_i64)
        .unwrap_or(1);
    let (fps, total_frames) = bridge
        .service
        .session()
        .map(|s| {
            (
                s.active().fps().as_f64().max(1.0),
                s.active().total_frames().max(1),
            )
        })
        .ok_or_else(|| "no project is currently open".to_owned())?;
    let cur = bridge.current_frame_index() as i64;
    let next = (cur + delta).clamp(0, total_frames.saturating_sub(1) as i64) as u64;
    bridge.audio_player.pause();
    bridge.audio_player.seek(next as f64 / fps);
    bridge.refresh_frame_eval_cache();
    bridge.mark_dirty();
    push_transport(bridge)?;
    Ok(json!({ "ok": true }))
}

fn handle_set_agent_hold(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let held = params
        .get("hold")
        .or_else(|| params.get("held"))
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let reason = params
        .get("reason")
        .and_then(JsonValue::as_str)
        .unwrap_or("Human director enabled AGENT_ON_HOLD in Studio");
    let (_, project_dir) = bridge.active_paths()?;
    bridge
        .service
        .set_agent_hold(&project_dir, held, reason)
        .map_err(|e| format!("set_agent_hold failed: {e}"))?;
    push_transport(bridge)?;
    bridge.push_event(HostEvent::toast(
        if held { "warn" } else { "info" },
        if held {
            "AGENT_ON_HOLD active — external MCP agent writes locked"
        } else {
            "AGENT_ON_HOLD released — agent writes enabled"
        },
    ));
    Ok(json!({ "ok": true }))
}

fn handle_undo_redo(bridge: &mut StudioBridge, is_redo: bool) -> Result<JsonValue, String> {
    let (_, project_dir) = bridge.active_paths()?;
    let result = if is_redo {
        bridge.service.redo(&project_dir, EditActor::Human)
    } else {
        bridge.service.undo(&project_dir, EditActor::Human)
    };
    match result {
        Ok(res) => {
            bridge.rebuild_audio_player(true);
            bridge.refresh_frame_eval_cache();
            bridge.mark_dirty();
            push_snapshot(bridge)?;
            let verb = if is_redo { "Redo" } else { "Undo" };
            bridge.push_event(HostEvent::toast("info", format!("{verb}: {}", res.label)));
            Ok(json!({ "ok": true, "label": res.label }))
        }
        Err(err) => {
            bridge.push_event(HostEvent::toast("warn", err.to_string()));
            Ok(json!({ "ok": false, "reason": err.to_string() }))
        }
    }
}

fn handle_set_trust(bridge: &mut StudioBridge, params: &JsonValue) -> Result<JsonValue, String> {
    let (_, project_dir) = bridge.active_paths()?;
    let trusted = params
        .get("trusted")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let allow_py = params
        .get("allowPythonLayer")
        .and_then(JsonValue::as_bool)
        .unwrap_or(trusted);
    let allow_web = params
        .get("allowWebLayer")
        .and_then(JsonValue::as_bool)
        .unwrap_or(trusted);
    let reason = params
        .get("reason")
        .and_then(JsonValue::as_str)
        .map(str::to_owned);
    let state = bridge
        .service
        .set_workspace_trust(&project_dir, trusted, allow_py, allow_web, reason)
        .map_err(|e| format!("set_trust failed: {e}"))?;
    bridge.refresh_frame_eval_cache();
    bridge.mark_dirty();
    push_snapshot(bridge)?;
    to_json(&state)
}

fn handle_set_override(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let node_id = params
        .get("nodeId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "set_override missing nodeId".to_owned())?;
    let prop = params
        .get("prop")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "set_override missing prop".to_owned())?;
    let value = params
        .get("value")
        .cloned()
        .ok_or_else(|| "set_override missing value".to_owned())?;
    bridge
        .service
        .set_override(EditActor::Human, node_id, prop, value)
        .map_err(|e| format!("set_override failed: {e}"))?;
    bridge.refresh_frame_eval_cache();
    bridge.mark_dirty();
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

fn handle_clear_override(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let node_id = params
        .get("nodeId")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| "clear_override missing nodeId".to_owned())?;
    let prop = params.get("prop").and_then(JsonValue::as_str);
    bridge
        .service
        .clear_override(EditActor::Human, node_id, prop)
        .map_err(|e| format!("clear_override failed: {e}"))?;
    bridge.refresh_frame_eval_cache();
    bridge.mark_dirty();
    push_snapshot(bridge)?;
    Ok(json!({ "ok": true }))
}

fn handle_writeback_apply(
    bridge: &mut StudioBridge,
    params: &JsonValue,
) -> Result<JsonValue, String> {
    let filter_ids: Option<Vec<String>> = params
        .get("itemIds")
        .and_then(JsonValue::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(JsonValue::as_str)
                .map(str::to_owned)
                .collect()
        });
    let report = bridge
        .service
        .apply_writeback(EditActor::Human, filter_ids.as_deref())
        .map_err(|e| format!("writeback_apply failed: {e}"))?;
    bridge.refresh_frame_eval_cache();
    bridge.mark_dirty();
    push_snapshot(bridge)?;
    bridge.push_event(HostEvent::toast(
        "info",
        format!(
            "Applied {} AST literal edit(s), {} dynamic override(s) preserved",
            report.applied, report.skipped
        ),
    ));
    Ok(json!({
        "applied": report.applied,
        "skipped": report.skipped
    }))
}

fn push_transport(bridge: &mut StudioBridge) -> Result<(), String> {
    let t = bridge.build_transport_snapshot()?;
    bridge.push_event(HostEvent::TransportTick(t));
    Ok(())
}
