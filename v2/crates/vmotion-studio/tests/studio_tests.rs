//! Comprehensive headless integration tests for `vmotion-studio`:
//! - Embedded `studio-ui` asset serving over `vmotion://localhost/...`
//! - All 37 canonical IPC commands & 9 host events against live `vmotion-service`
//! - NLE, Music FL DAW, 3D Forge (+ Blender `.glb` export), Motion overrides + `oxc` AST write-back,
//!   `AGENT_ON_HOLD`, shared `Ctrl+Z` / `Ctrl+Y` undo, GPU Canvas Inbox, Visual Audit, hot-reload error recovery,
//!   and non-blocking background export.

use serde_json::json;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use vmotion_service::EditActor;
use vmotion_studio::{
    CANONICAL_IPC_COMMANDS, HostEvent, IpcRequest, PreviewScale, StudioBridge, StudioCliArgs,
    StudioUiAssets, create_starter_project, has_embedded_bundle, list_embedded_paths,
    serve_protocol_request, serve_protocol_request_with_frame,
};
use wry::http::{Request, StatusCode, header};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "vmotion-studio-test-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ipc(bridge: &mut StudioBridge, method: &str, params: serde_json::Value) -> serde_json::Value {
    let resp = bridge.handle_ipc_request(IpcRequest {
        id: 1,
        method: method.to_owned(),
        params,
    });
    assert!(
        resp.ok,
        "IPC method '{method}' failed unexpectedly: {:?}",
        resp.error
    );
    resp.result.expect("IPC response should include result")
}

#[test]
fn embedded_studio_ui_assets_served_with_mime_and_spa_fallback() {
    assert!(
        has_embedded_bundle(),
        "v2/studio-ui/dist/index.html must be embedded"
    );
    let paths = list_embedded_paths();
    assert!(
        paths.iter().any(|p| p == "index.html"),
        "index.html missing from embedded assets: {paths:?}"
    );
    let js_path = paths
        .iter()
        .find(|p| p.ends_with(".js"))
        .expect("embedded JS bundle missing")
        .clone();
    let css_path = paths
        .iter()
        .find(|p| p.ends_with(".css"))
        .expect("embedded CSS bundle missing")
        .clone();

    // Root URL -> index.html
    let req_root = Request::builder()
        .uri("vmotion://localhost/")
        .body(Vec::new())
        .expect("build root req");
    let res_root = serve_protocol_request(&req_root);
    assert_eq!(res_root.status(), StatusCode::OK);
    assert_eq!(
        res_root.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("text/html; charset=utf-8")
    );
    let html = String::from_utf8_lossy(res_root.body());
    assert!(html.contains("id=\"root\""));

    // JS bundle
    let req_js = Request::builder()
        .uri(format!("vmotion://localhost/{js_path}"))
        .body(Vec::new())
        .expect("build js req");
    let res_js = serve_protocol_request(&req_js);
    assert_eq!(res_js.status(), StatusCode::OK);
    assert_eq!(
        res_js.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("application/javascript; charset=utf-8")
    );
    assert!(res_js.body().len() > 1024);

    // CSS bundle
    let req_css = Request::builder()
        .uri(format!("vmotion://localhost/{css_path}"))
        .body(Vec::new())
        .expect("build css req");
    let res_css = serve_protocol_request(&req_css);
    assert_eq!(res_css.status(), StatusCode::OK);
    assert_eq!(
        res_css.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("text/css; charset=utf-8")
    );
    assert!(StudioUiAssets::get(&css_path).is_some());

    // SPA route fallback
    let req_spa = Request::builder()
        .uri("vmotion://localhost/workspace/motion")
        .body(Vec::new())
        .expect("build spa req");
    let res_spa = serve_protocol_request(&req_spa);
    assert_eq!(res_spa.status(), StatusCode::OK);
    assert_eq!(
        res_spa.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()),
        Some("text/html; charset=utf-8")
    );

    // Missing asset file -> 404
    let req_404 = Request::builder()
        .uri("vmotion://localhost/does-not-exist.png")
        .body(Vec::new())
        .expect("build 404 req");
    let res_404 = serve_protocol_request(&req_404);
    assert_eq!(res_404.status(), StatusCode::NOT_FOUND);
}

#[test]
fn canonical_ipc_command_table_and_cli_args_are_complete() {
    assert_eq!(CANONICAL_IPC_COMMANDS.len(), 37);
    let unique: HashSet<&str> = CANONICAL_IPC_COMMANDS.iter().copied().collect();
    assert_eq!(unique.len(), 37);

    // Verify HostEvent JS serialization wrapper
    let ev = HostEvent::toast("info", "Studio ready");
    let js = ev.to_eval_js().expect("serialize toast host event");
    assert!(js.contains("window.__VMOTION_STUDIO_EVENT__"));
    assert!(js.contains("\"type\":\"toast\""));
    assert!(js.contains("Studio ready"));

    // Verify CLI argument parsing
    let parsed = StudioCliArgs::parse_from_iter([
        "my-proj/video.tsx",
        "--smoke-test",
        "--screenshot",
        "out/shot.png",
    ])
    .expect("parse cli args");
    assert_eq!(parsed.project_path, Some(PathBuf::from("my-proj/video.tsx")));
    assert!(parsed.smoke_test);
    assert_eq!(parsed.screenshot, Some(PathBuf::from("out/shot.png")));

    let eq_parsed = StudioCliArgs::parse_from_iter(["--screenshot=snap.png"]).expect("parse =");
    assert_eq!(eq_parsed.screenshot, Some(PathBuf::from("snap.png")));

    assert!(StudioCliArgs::parse_from_iter(["--unknown-flag"]).is_err());
    assert!(StudioCliArgs::parse_from_iter(["--screenshot"]).is_err());
}

#[test]
fn headless_ipc_motion_overrides_hold_undo_writeback_inbox_and_audit() {
    let tmp = TempDirGuard::new("motion");
    let entry = create_starter_project("tsx-pv", tmp.path()).expect("create tsx-pv starter");
    let mut bridge = StudioBridge::open(Some(&entry), None, true)
        .expect("open headless bridge");

    // 1. ready / get_state hydration
    let state = ipc(&mut bridge, "ready", json!({}));
    assert_eq!(state["workspace"], "motion");
    assert!(state["motionNodes"].as_array().is_some_and(|a| !a.is_empty()));

    // 2. Viewport cutout bounds, safe area, preview scale, click hit-testing & orbit
    ipc(
        &mut bridge,
        "viewport_bounds",
        json!({
            "x": 280,
            "y": 48,
            "width": 860,
            "height": 484,
            "dpr": 1.0,
            "cssWidth": 860,
            "cssHeight": 484
        }),
    );
    ipc(&mut bridge, "viewport_set_safe_area", json!({ "enabled": true }));
    ipc(&mut bridge, "viewport_set_tool", json!({ "tool": "select" }));
    ipc(&mut bridge, "set_preview_scale", json!({ "scale": "1/2" }));
    assert_eq!(bridge.viewport().preview_scale(), PreviewScale::Half);
    ipc(&mut bridge, "viewport_orbit", json!({ "dx": 40.0, "dy": -12.0, "wheel": 1.0 }));
    assert!(bridge.viewport().orbit().yaw_rad.abs() > 0.01);

    // Click center of the canvas (title text sits around center)
    let click_res = ipc(&mut bridge, "viewport_click", json!({ "nx": 0.5, "ny": 0.45 }));
    assert!(click_res.get("hitNodeId").is_some());

    // 3. Transport controls
    ipc(&mut bridge, "transport_loop", json!({ "loop": true }));
    ipc(&mut bridge, "transport_seek", json!({ "frame": 30 }));
    assert_eq!(bridge.current_frame_index(), 30);
    ipc(&mut bridge, "transport_step", json!({ "delta": 5 }));
    assert_eq!(bridge.current_frame_index(), 35);
    ipc(&mut bridge, "transport_set_volume", json!({ "volume": 0.75, "muted": false }));
    ipc(&mut bridge, "transport_play", json!({ "playing": true }));
    assert!(bridge.audio_player().is_playing());
    ipc(&mut bridge, "transport_pause", json!({}));
    assert!(!bridge.audio_player().is_playing());

    // 4. Overrides + AGENT_ON_HOLD lock + Undo/Redo + AST Write-Back
    ipc(
        &mut bridge,
        "set_override",
        json!({ "nodeId": "hero-title", "prop": "text", "value": "DIRECTOR CUT" }),
    );
    let after_ov = ipc(&mut bridge, "get_state", json!({}));
    assert!(
        after_ov["overrides"].as_array().is_some_and(|arr| {
            arr.iter()
                .any(|o| o["nodeId"] == "hero-title" && o["prop"] == "text" && o["value"] == "DIRECTOR CUT")
        }),
        "expected hero-title.text override in StudioStateUi.overrides: {:?}",
        after_ov["overrides"]
    );

    // Enable AGENT_ON_HOLD -> external Agent writes MUST be blocked while Human edits still work!
    ipc(
        &mut bridge,
        "set_agent_hold",
        json!({ "hold": true, "reason": "Director tweaking title" }),
    );
    let agent_attempt = bridge
        .service_mut()
        .set_override(EditActor::Agent, "hero-title", "text", json!("AGENT HIJACK"));
    assert!(
        agent_attempt.is_err(),
        "AGENT_ON_HOLD must block EditActor::Agent writes"
    );
    ipc(&mut bridge, "set_agent_hold", json!({ "hold": false }));

    // Plan & apply oxc AST write-back into video.tsx
    let plan = ipc(&mut bridge, "writeback_plan", json!({}));
    let items = plan["items"].as_array().expect("writeback items array");
    assert!(!items.is_empty(), "expected at least 1 AST writeback item");
    assert_eq!(items[0]["status"], "apply");

    let apply = ipc(&mut bridge, "writeback_apply", json!({}));
    assert!(apply["applied"].as_u64().unwrap_or(0) >= 1);
    let tsx_on_disk = std::fs::read_to_string(&entry).expect("read updated video.tsx");
    assert!(
        tsx_on_disk.contains("DIRECTOR CUT"),
        "AST write-back should rewrite literal in video.tsx"
    );

    // Shared Undo should restore original video.tsx literal
    let undo_res = ipc(&mut bridge, "undo", json!({}));
    assert_eq!(undo_res["ok"], true);
    let tsx_restored = std::fs::read_to_string(&entry).expect("read undone video.tsx");
    assert!(
        tsx_restored.contains("VMOTION STUDIO"),
        "Undo should revert video.tsx back to original literal"
    );
    let redo_res = ipc(&mut bridge, "redo", json!({}));
    assert_eq!(redo_res["ok"], true);

    // Clear override path
    ipc(
        &mut bridge,
        "set_override",
        json!({ "nodeId": "hero-title", "prop": "x", "value": 980 }),
    );
    ipc(
        &mut bridge,
        "clear_override",
        json!({ "nodeId": "hero-title", "prop": "x" }),
    );

    // 5. GPU Canvas Inbox create -> answer -> resolve + disk artifact check
    let created = ipc(
        &mut bridge,
        "inbox_create",
        json!({
            "prompt": "Boost cyan glow on hero title",
            "maskKind": "box",
            "boxNorm": { "x": 0.25, "y": 0.35, "w": 0.5, "h": 0.25 }
        }),
    );
    let req_id = created["id"]
        .as_str()
        .expect("inbox request id")
        .to_owned();
    let mask_file = tmp.path().join(".vmotion").join("requests").join(format!("{req_id}-mask.png"));
    assert!(mask_file.exists(), "mask PNG should be written to disk");

    ipc(
        &mut bridge,
        "inbox_answer",
        json!({ "requestId": req_id, "questionId": "q-1", "answer": "Use #00F0FF" }),
    );
    ipc(
        &mut bridge,
        "inbox_resolve",
        json!({ "requestId": req_id, "summary": "Applied neon glow" }),
    );
    let refreshed = ipc(&mut bridge, "inbox_refresh", json!({}));
    assert_eq!(refreshed[0]["status"], "done");

    // 6. Workspace Trust & Visual Audit + Snapshot
    let trust = ipc(
        &mut bridge,
        "set_trust",
        json!({ "trusted": true, "allowPythonLayer": true, "allowWebLayer": true }),
    );
    assert_eq!(trust["trusted"], true);

    let audit = ipc(&mut bridge, "run_visual_audit", json!({}));
    assert_eq!(audit["lastDeterminismDiff"], 0);

    let snap_out = tmp.path().join("out").join("test-snap.png");
    ipc(
        &mut bridge,
        "save_snapshot",
        json!({ "frame": 10, "outputPath": snap_out.to_string_lossy() }),
    );
    assert!(
        std::fs::metadata(&snap_out).map(|m| m.len()).unwrap_or(0) > 200,
        "snapshot PNG should exist and be non-empty"
    );
}

#[test]
fn headless_ipc_nle_music_forge3d_and_async_export() {
    let nle_dir = TempDirGuard::new("nle");
    let music_dir = TempDirGuard::new("music");
    let forge_dir = TempDirGuard::new("forge3d");

    // 1. NLE Edit workspace: razor_cut, update_clip_effect, track_toggle, undo
    let nle_entry = create_starter_project("nle-edit", nle_dir.path()).expect("create nle starter");
    let mut bridge = StudioBridge::open(Some(&nle_entry), None, true)
        .expect("open nle bridge");
    let before = ipc(&mut bridge, "get_state", json!({}));
    let v1_clips_before = before["timeline"]["clips"]
        .as_array()
        .map_or(0, |arr| arr.iter().filter(|c| c["trackId"] == "V1").count());
    assert!(v1_clips_before >= 1, "expected initial V1 clips in nle-edit");

    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "razor_cut", "trackId": "V1", "timeSec": 1.0 }),
    );
    let after_cut = ipc(&mut bridge, "get_state", json!({}));
    let v1_clips_after = after_cut["timeline"]["clips"]
        .as_array()
        .map_or(0, |arr| arr.iter().filter(|c| c["trackId"] == "V1").count());
    assert_eq!(
        v1_clips_after,
        v1_clips_before + 1,
        "razor_cut should split V1 clip"
    );

    let first_clip_id = after_cut["timeline"]["clips"]
        .as_array()
        .and_then(|arr| arr.iter().find(|c| c["trackId"] == "V1"))
        .and_then(|c| c["id"].as_str())
        .unwrap_or("clip-1")
        .to_owned();
    ipc(&mut bridge, "select_clip", json!({ "clipId": first_clip_id }));
    ipc(
        &mut bridge,
        "nle_op",
        json!({
            "op": "update_clip_effect",
            "clipId": first_clip_id,
            "patch": {
                "grade": { "contrast": 1.25, "saturation": 1.15 },
                "chromaKey": { "enabled": true, "similarity": 0.35 }
            }
        }),
    );
    ipc(
        &mut bridge,
        "track_toggle",
        json!({ "trackId": "V1", "field": "locked" }),
    );
    ipc(&mut bridge, "undo", json!({}));

    // 2. Music FL DAW workspace: switch project via open_project template
    let music_state = ipc(
        &mut bridge,
        "open_project",
        json!({
            "template": "music-pv",
            "targetDir": music_dir.path().to_string_lossy()
        }),
    );
    assert_eq!(music_state["workspace"], "music");
    let first_ch_id = music_state["music"]["channels"][0]["id"]
        .as_str()
        .expect("music channel id")
        .to_owned();
    ipc(&mut bridge, "music_set_step_count", json!({ "stepCount": 32 }));
    ipc(
        &mut bridge,
        "music_toggle_step",
        json!({ "channelId": first_ch_id, "stepIndex": 2 }),
    );
    ipc(
        &mut bridge,
        "music_edit_note",
        json!({
            "action": "add",
            "note": { "channelId": first_ch_id, "pitch": 64, "startStep": 4, "durationSteps": 2, "velocity": 0.9 }
        }),
    );
    ipc(
        &mut bridge,
        "music_update_channel",
        json!({ "channelId": first_ch_id, "patch": { "cutoffHz": 4200.0, "resonance": 0.35 } }),
    );
    ipc(
        &mut bridge,
        "music_set_mixer",
        json!({ "stripId": "master", "patch": { "gainDb": -1.5 } }),
    );

    // 3. 3D Forge workspace + Blender .glb / .py export
    let forge_state = ipc(
        &mut bridge,
        "open_project",
        json!({
            "template": "model3d",
            "targetDir": forge_dir.path().to_string_lossy()
        }),
    );
    assert_eq!(forge_state["workspace"], "forge3d");
    let first_mat_id = forge_state["forge3d"]["materials"][0]["id"]
        .as_str()
        .expect("3D material id")
        .to_owned();
    let first_node_id = forge_state["forge3d"]["nodes"][0]["id"]
        .as_str()
        .unwrap_or("root")
        .to_owned();
    ipc(&mut bridge, "forge3d_select_node", json!({ "nodeId": first_node_id }));
    ipc(
        &mut bridge,
        "forge3d_update_material",
        json!({ "materialId": first_mat_id, "patch": { "metallic": 0.85, "roughness": 0.22 } }),
    );
    let glb_out = forge_dir.path().join("out").join("export_test.glb");
    let blender = ipc(
        &mut bridge,
        "forge3d_export_blender",
        json!({ "generatePy": true, "outputPath": glb_out.to_string_lossy() }),
    );
    assert!(glb_out.exists(), "GLB output should be created");
    let py_path = blender["pyPath"].as_str().expect("Blender .py script path");
    assert!(Path::new(py_path).exists(), "Blender .py script should be created");

    // 4. Non-blocking background export_start streaming ExportProgress -> done
    let png_out = forge_dir.path().join("out").join("async_export.png");
    let job = ipc(
        &mut bridge,
        "export_start",
        json!({
            "target": "png",
            "outputPath": png_out.to_string_lossy(),
            "preset": "1080p",
            "fps": 30,
            "crf": 18,
            "proresProfile": "422hq"
        }),
    );
    assert!(job["jobId"].as_str().is_some());

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut saw_done = false;
    while Instant::now() < deadline {
        let _ = bridge.tick_and_render();
        for ev in bridge.drain_events() {
            if let HostEvent::ExportProgress(p) = ev {
                if p.status == "done" {
                    saw_done = true;
                    break;
                }
                assert_ne!(
                    p.status, "error",
                    "background export failed: {}",
                    p.message
                );
            }
        }
        if saw_done {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(saw_done, "expected ExportProgress status='done' within timeout");
    assert!(png_out.exists(), "async PNG export file should exist");
}

#[test]
fn hot_reload_error_emits_diagnostic_and_preserves_last_good_frame() {
    let tmp = TempDirGuard::new("hotreload");
    let entry = create_starter_project("tsx-pv", tmp.path()).expect("create starter");
    let mut bridge = StudioBridge::open(Some(&entry), None, true)
        .expect("open bridge");
    let _ = bridge.drain_events();

    // Introduce intentional syntax error into video.tsx after short delay so mtime changes
    std::thread::sleep(Duration::from_millis(80));
    std::fs::write(&entry, "export default function Broken( { return <Canvas />;")
        .expect("write broken tsx");

    let deadline = Instant::now() + Duration::from_secs(3);
    let mut saw_reload_error = false;
    while Instant::now() < deadline {
        let _ = bridge.tick_and_render();
        let events = bridge.drain_events();
        if events
            .iter()
            .any(|e| matches!(e, HostEvent::HotReloadError(Some(_))))
        {
            saw_reload_error = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(
        saw_reload_error,
        "expected HotReloadError(Some(_)) event on broken TSX"
    );

    // Last-good frame MUST still render cleanly despite broken candidate
    let (w, h, rgba) = bridge
        .capture_current_frame_rgba8(None)
        .expect("last-good frame should remain renderable");
    assert!(w > 0 && h > 0 && rgba.len() == (w * h * 4) as usize);
}

#[test]
fn starter_tsx_frame_renders_visible_white_title_glyphs_and_4s_duration() {
    let tmp = TempDirGuard::new("starter_glyphs");
    let entry = create_starter_project("tsx-pv", tmp.path()).expect("create starter");
    let mut bridge = StudioBridge::open(Some(&entry), None, true).expect("open bridge");

    let state = bridge.build_studio_state().expect("studio state");
    assert!(
        (state.project.duration_sec - 4.0).abs() < 1e-3,
        "expected 4.0s starter duration (config.duration), got {}",
        state.project.duration_sec
    );
    assert_eq!(state.transport.total_frames, 240);

    // Capture frame 0 after StudioBridge::open() ran refresh_frame_eval_cache():
    // white title glyphs (`#EEF2F8`) inside `hero-title` box (x=340..940, y=308..380) must render!
    let (w, h, rgba) = bridge
        .capture_current_frame_rgba8(None)
        .expect("capture starter frame 0");
    assert_eq!((w, h), (1280, 720));

    let mut white_title_px = 0usize;
    for y in 308..380usize {
        for x in 340..940usize {
            let off = (y * (w as usize) + x) * 4;
            if rgba[off] > 180 && rgba[off + 1] > 180 && rgba[off + 2] > 180 {
                white_title_px += 1;
            }
        }
    }
    assert!(
        white_title_px > 400,
        "expected visible white 'VMOTION STUDIO v2' title glyphs inside x=340..940, y=308..380, got only {white_title_px} pixels"
    );
}

#[test]
fn shared_frame_protocol_serves_live_gpu_rgba8_packet_and_auto_trusts_default_starter() {
    let mut bridge = StudioBridge::open(None, None, true).expect("open default built-in starter");
    let state = ipc(&mut bridge, "ready", json!({}));
    assert_eq!(
        state["trust"]["trusted"], true,
        "built-in default starter must be auto-trusted without showing a false Untrusted banner"
    );

    let shared = bridge.shared_frame();
    let frame_req = Request::builder()
        .uri("vmotion://localhost/viewport-frame?seq=0")
        .body(Vec::new())
        .expect("build viewport-frame request");
    let before = serve_protocol_request_with_frame(&frame_req, Some(&shared));
    assert_eq!(before.status(), StatusCode::NO_CONTENT);

    bridge.viewport_mut().enable_shared_frame_mode();
    bridge.mark_dirty();
    assert!(
        bridge.tick_and_render().expect("render shared frame"),
        "shared frame mode should present frame 0"
    );

    let after = serve_protocol_request_with_frame(&frame_req, Some(&shared));
    assert_eq!(after.status(), StatusCode::OK);
    assert_eq!(
        after
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("application/octet-stream")
    );
    let body = after.body();
    assert!(body.len() >= 12);
    let w = u32::from_le_bytes(body[0..4].try_into().expect("width bytes"));
    let h = u32::from_le_bytes(body[4..8].try_into().expect("height bytes"));
    let seq = u32::from_le_bytes(body[8..12].try_into().expect("seq bytes"));
    assert_eq!((w, h), (1280, 720));
    assert!(seq >= 1);
    assert_eq!(body.len(), 12 + (w as usize) * (h as usize) * 4);

    let pixels = &body[12..];
    let mut bright_px = 0usize;
    for chunk in pixels.chunks_exact(4) {
        if chunk[0] > 160 || chunk[1] > 160 || chunk[2] > 160 {
            bright_px += 1;
        }
    }
    assert!(
        bright_px > 500,
        "shared GPU viewport frame must contain visible rendered content, got {bright_px} bright pixels"
    );

    // 1/2 preview scale must scale shared frame resolution cleanly
    ipc(&mut bridge, "set_preview_scale", json!({ "scale": "1/2" }));
    assert!(bridge.tick_and_render().expect("render 1/2 shared frame"));
    let half = serve_protocol_request_with_frame(&frame_req, Some(&shared));
    assert_eq!(half.status(), StatusCode::OK);
    let hbody = half.body();
    let hw = u32::from_le_bytes(hbody[0..4].try_into().expect("half width"));
    let hh = u32::from_le_bytes(hbody[4..8].try_into().expect("half height"));
    assert_eq!((hw, hh), (640, 360));
}

#[test]
fn nle_import_media_and_append_clip_roundtrip() {
    let tmp = TempDirGuard::new("import_media");
    let entry = create_starter_project("nle-empty", tmp.path()).expect("create empty nle project");
    let mut bridge = StudioBridge::open(Some(&entry), None, true).expect("open empty nle");

    let initial = ipc(&mut bridge, "get_state", json!({}));
    assert_eq!(initial["workspace"], "edit");
    assert_eq!(initial["timeline"]["mediaPool"].as_array().map_or(99, Vec::len), 0);

    // Create a real local PNG asset to import
    let sample_png = tmp.path().join("hero_shot.png");
    let rgba = [28u8, 120, 210, 255].repeat(64 * 36);
    vmotion_media::write_png(&sample_png, 64, 36, &rgba).expect("write test png");

    ipc(
        &mut bridge,
        "nle_op",
        json!({
            "op": "import_media",
            "paths": [sample_png.to_string_lossy()],
            "autoAppend": true
        }),
    );

    let after = ipc(&mut bridge, "get_state", json!({}));
    let pool = after["timeline"]["mediaPool"].as_array().expect("mediaPool array");
    assert_eq!(pool.len(), 1);
    assert_eq!(pool[0]["kind"], "image");
    assert_eq!(pool[0]["name"], "hero_shot.png");
    let clips = after["timeline"]["clips"].as_array().expect("clips array");
    assert!(
        clips.iter().any(|c| c["trackId"] == "V1" && c["label"] == "hero_shot.png"),
        "imported image should be appended onto V1: {clips:?}"
    );

    // Add subtitle & adjustment layer with zero code
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "add_subtitle", "text": "主标题", "startSec": 0.5, "durationSec": 2.5 }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "add_adjustment", "label": "胶片调色层", "startSec": 0.0, "durationSec": 5.0 }),
    );
    let with_layers = ipc(&mut bridge, "get_state", json!({}));
    let tracks = with_layers["timeline"]["tracks"].as_array().expect("tracks");
    assert!(tracks.iter().any(|t| t["id"] == "SUB1"));
    assert!(tracks.iter().any(|t| t["id"] == "ADJ1"));
}

#[test]
fn ae_keyframes_layers_blend_transition_and_postfx_roundtrip() {
    let tmp = TempDirGuard::new("ae_studio");
    let entry = create_starter_project("nle-empty", tmp.path()).expect("create empty nle project");
    let mut bridge = StudioBridge::open(Some(&entry), None, true).expect("open empty nle");

    // 1. Import a media image onto V1 so we can test clip keyframes, blend modes & GPU transitions
    let sample_png = tmp.path().join("plate.png");
    let rgba = [32u8, 64, 128, 255].repeat(64 * 36);
    vmotion_media::write_png(&sample_png, 64, 36, &rgba).expect("write test png");
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "import_media", "paths": [sample_png.to_string_lossy()], "autoAppend": true }),
    );
    let st0 = ipc(&mut bridge, "get_state", json!({}));
    let clip_id = st0["timeline"]["clips"]
        .as_array()
        .and_then(|arr| arr.iter().find(|c| c["trackId"] == "V1"))
        .and_then(|c| c["id"].as_str())
        .expect("V1 clip id")
        .to_owned();

    // 2. Clip keyframes + blend mode + GPU transition
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "set_keyframe", "clipId": clip_id, "channel": "scale", "timeSec": 0.0, "value": 1.0, "easing": "ease_out" }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "set_keyframe", "clipId": clip_id, "channel": "scale", "timeSec": 2.0, "value": 1.35, "easing": "linear" }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "set_clip_blend", "clipId": clip_id, "blend": "screen" }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "set_clip_transition", "clipId": clip_id, "kind": "glitch_split", "durationSec": 0.6 }),
    );

    // 3. Add no-code AE graphic layers (Text2D + Shape2D + GlassPanel) and composition PostFX
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "add_ae_layer", "kind": "text", "text": "VMOTION AE MOTION", "startSec": 0.0, "durationSec": 4.0 }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "add_ae_layer", "kind": "shape", "shape": "swiss_sparkle", "startSec": 0.0, "durationSec": 4.0 }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "add_ae_layer", "kind": "glass", "startSec": 0.0, "durationSec": 4.0 }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({
            "op": "update_post_fx",
            "patch": {
                "bloomIntensity": 0.55,
                "chromaticAberrationPx": 2.4,
                "radialBlurStrength": 0.18,
                "halationStrength": 0.32
            }
        }),
    );

    let st1 = ipc(&mut bridge, "get_state", json!({}));
    assert_eq!(st1["editInspector"]["blendMode"], "screen");
    assert_eq!(st1["editInspector"]["transitionIn"]["kind"], "glitch_split");
    assert_eq!(
        st1["editInspector"]["keyframes"]["scale"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let ae_layers = st1["editInspector"]["aeLayers"]
        .as_array()
        .expect("aeLayers array");
    assert_eq!(ae_layers.len(), 3);
    let text_id = ae_layers[0]["id"].as_str().expect("text id").to_owned();
    assert!((st1["editInspector"]["postFx"]["bloomIntensity"].as_f64().unwrap() - 0.55).abs() < 1e-3);

    // 4. Update AE text layer & keyframe it, then render a real GPU frame!
    ipc(
        &mut bridge,
        "nle_op",
        json!({
            "op": "update_ae_layer",
            "layerId": text_id,
            "patch": { "fontSize": 96, "textMode": "outlined", "color": "#FFFFFF", "blend": "additive" }
        }),
    );
    ipc(
        &mut bridge,
        "nle_op",
        json!({ "op": "set_ae_layer_keyframe", "layerId": text_id, "channel": "x", "timeSec": 1.0, "value": 340.0, "easing": "back_out" }),
    );

    ipc(&mut bridge, "transport_seek", json!({ "frame": 30 }));
    let (w, h, rgba_out) = bridge
        .capture_current_frame_rgba8(None)
        .expect("GPU frame with AE layers + PostFX should render");
    assert!(w > 0 && h > 0 && rgba_out.len() == (w * h * 4) as usize);

    // 5. Delete AE layer and verify shared Undo restores it
    ipc(&mut bridge, "nle_op", json!({ "op": "delete_ae_layer", "layerId": text_id }));
    let after_del = ipc(&mut bridge, "get_state", json!({}));
    assert_eq!(after_del["editInspector"]["aeLayers"].as_array().map(Vec::len), Some(2));
    ipc(&mut bridge, "undo", json!({}));
    let after_undo = ipc(&mut bridge, "get_state", json!({}));
    assert_eq!(after_undo["editInspector"]["aeLayers"].as_array().map(Vec::len), Some(3));
}
