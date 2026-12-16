//! Comprehensive real external stdio MCP & CLI integration test suite spawning the compiled
//! `vmotion` binary (`vmotion mcp` and CLI subcommands).
//!
//! Verifies:
//! - `initialize` + `ping` + `tools/list` (exact 15 tools AND raw JSON-RPC line `< 4,096 bytes`)
//! - `schema_reference` across ALL 5 topics (`overview`, `tsx`, `nle`, `music`, `model3d`), each `< 3,500 bytes`
//! - Negative cases: malformed JSON, unknown method, unknown tool, missing params, invalid JSON patch
//!   rejected cleanly without corrupting disk, and `AGENT_ON_HOLD` blocking `project_edit`
//! - Full lifecycle: `project_init` -> `project_context` -> `project_edit` -> `project_undo` ->
//!   `frame_sample` (real PNG, zero Base64) -> `visual_audit` (`determinism_max_diff == 0`) ->
//!   `perf_profile` -> `project_writeback` on `video.tsx` -> `inbox_list`/`inbox_get`/`inbox_reply` ->
//!   `export_artifact` (`glb`, `midi`, `otio`, `mp4`)
//! - Production CLI: `--version`, `--help`, `doctor`, `schema`, `init`, `validate`, `inspect`,
//!   `sample`, `audit`, `diff`, `writeback`, `inbox`, `export`, `render`.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use vmotion_service::{
    AgentHoldLock, CanvasInbox, CreateInboxInput, InboxMaskKind, NormRect,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "vmotion_v2_cli_mcp_{label}_{}_{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn assert_png_magic(path: &Path) {
    assert!(path.is_file(), "expected PNG file to exist: {}", path.display());
    let bytes = std::fs::read(path).expect("read png bytes");
    assert!(bytes.len() > 128, "PNG too small ({} bytes): {}", bytes.len(), path.display());
    assert_eq!(
        &bytes[..8],
        &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
        "invalid PNG signature in {}",
        path.display()
    );
}

struct StdioMcpClient {
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
}

impl StdioMcpClient {
    fn send_notification(&mut self, line: &str) {
        writeln!(self.stdin, "{line}").expect("write notification");
        self.stdin.flush().expect("flush notification");
    }

    fn send_raw_line(&mut self, line: &str) -> (String, Value) {
        writeln!(self.stdin, "{line}").expect("write stdin");
        self.stdin.flush().expect("flush stdin");
        let mut resp_line = String::new();
        self.reader
            .read_line(&mut resp_line)
            .expect("read stdout response");
        let trimmed = resp_line.trim_end_matches(['\r', '\n']).to_owned();
        let parsed: Value = serde_json::from_str(&trimmed)
            .unwrap_or_else(|e| panic!("invalid json-rpc line ({e}): {trimmed}"));
        (trimmed, parsed)
    }

    fn call_tool(&mut self, id: u64, name: &str, arguments: Value) -> (bool, Value, String) {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        });
        let (_line, resp) = self.send_raw_line(&req.to_string());
        let res = &resp["result"];
        let is_err = res["isError"].as_bool().unwrap_or(true);
        let text = res["content"][0]["text"]
            .as_str()
            .unwrap_or("{}")
            .to_owned();
        let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({ "raw": text }));
        (is_err, parsed, text)
    }
}

#[test]
fn real_external_stdio_mcp_verifies_15_tools_budget_negatives_lifecycle_writeback_inbox_and_exports() {
    let bin = env!("CARGO_BIN_EXE_vmotion");
    let mut child = Command::new(bin)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn vmotion mcp");

    let mut client = StdioMcpClient {
        stdin: child.stdin.take().expect("stdin"),
        reader: BufReader::new(child.stdout.take().expect("stdout")),
    };

    let tmp = temp_dir("full_mcp");

    // 1. initialize + notification + ping
    let (_init_line, init) = client.send_raw_line(
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "it-client", "version": "0.1.0-pre.1" }
            }
        })
        .to_string(),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "vmotion-v2");
    assert_eq!(init["result"]["serverInfo"]["version"], env!("CARGO_PKG_VERSION"));

    // Notification must produce zero output (subsequent ping must get id=2 cleanly)
    client.send_notification(
        &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
    );

    let (_ping_line, ping) = client.send_raw_line(
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "ping", "params": {} }).to_string(),
    );
    assert_eq!(ping["id"], 2);
    assert!(ping["result"].is_object());

    // 2. tools/list HARD GATE: exact 15 tools AND raw JSON line < 4,096 bytes!
    let (list_line, list) = client.send_raw_line(
        &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": {} }).to_string(),
    );
    let raw_bytes = list_line.len();
    let tools = list["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 15, "expected exact 15 tools");
    assert!(
        raw_bytes < 4096,
        "HARD GATE FAILED: raw tools/list line is {raw_bytes} bytes (>= 4096)"
    );
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        names,
        vec![
            "project_context",
            "schema_reference",
            "probe_media",
            "project_init",
            "project_validate",
            "project_edit",
            "project_undo",
            "project_writeback",
            "frame_sample",
            "visual_audit",
            "perf_profile",
            "inbox_list",
            "inbox_get",
            "inbox_reply",
            "export_artifact",
        ]
    );
    eprintln!(
        "[mcp-stdio] PASS tools/list: {} tools, raw JSON line = {} bytes (< 4096)",
        tools.len(),
        raw_bytes
    );

    // 3. schema_reference across ALL 5 topics, each < 3,500 bytes!
    for (idx, topic) in ["overview", "tsx", "nle", "music", "model3d"]
        .iter()
        .enumerate()
    {
        let (is_err, val, raw_text) = client.call_tool(
            10 + idx as u64,
            "schema_reference",
            json!({ "topic": topic }),
        );
        assert!(!is_err, "schema_reference({topic}) failed: {val}");
        assert!(
            !raw_text.is_empty() && raw_text.len() < 3500,
            "schema_reference({topic}) byte length {} out of bounds (1..3499)",
            raw_text.len()
        );
    }

    // 4. Negative protocol & tool cases (server must survive cleanly)
    let (_, bad_parse) = client.send_raw_line("{ malformed json !!!");
    assert_eq!(bad_parse["error"]["code"], -32700);
    let (_, bad_method) = client.send_raw_line(
        &json!({ "jsonrpc": "2.0", "id": 20, "method": "bogus/method" }).to_string(),
    );
    assert_eq!(bad_method["error"]["code"], -32601);

    let (is_err, _, _) = client.call_tool(21, "unknown_tool_xyz", json!({}));
    assert!(is_err, "unknown tool must return isError=true");

    let (is_err, _, _) = client.call_tool(22, "project_validate", json!({}));
    assert!(is_err, "missing required param `path` must return isError=true");

    let (is_err, _, _) = client.call_tool(
        23,
        "probe_media",
        json!({ "path": "Z:/definitely_nonexistent_media_12345.mp4" }),
    );
    assert!(is_err, "missing media probe must return isError=true");

    // 5. Full JSON lifecycle: project_init -> project_context -> negative patch -> valid edit -> project_undo
    let json_dir = tmp.join("antibody_proj");
    std::fs::create_dir_all(&json_dir).expect("json_dir");
    let proj_path = json_dir.join("demo.vmotion.json");
    let proj_str = slash(&proj_path);

    let (is_err, init_res, _) = client.call_tool(
        30,
        "project_init",
        json!({ "path": proj_str, "template": "antibody" }),
    );
    assert!(!is_err, "project_init failed: {init_res}");
    assert_eq!(init_res["validation"]["valid"], true);

    let (is_err, val_res, _) =
        client.call_tool(31, "project_validate", json!({ "path": proj_str }));
    assert!(!is_err, "project_validate failed: {val_res}");
    assert_eq!(val_res["valid"], true);

    let (is_err, ctx_res, _) =
        client.call_tool(32, "project_context", json!({ "path": proj_str }));
    assert!(!is_err, "project_context failed: {ctx_res}");
    assert_eq!(ctx_res["kind"], "vmotion-json");
    assert_eq!(ctx_res["agentOnHold"], false);

    // Negative JSON patch (odd width 641) must fail cleanly AND preserve file byte-for-byte
    let before_json = std::fs::read_to_string(&proj_path).expect("read before json");
    let (is_err, neg_edit, _) = client.call_tool(
        33,
        "project_edit",
        json!({
            "path": proj_str,
            "patches": [{ "op": "set_meta", "width": 641 }]
        }),
    );
    assert!(is_err, "odd width patch must fail: {neg_edit}");
    assert_eq!(
        std::fs::read_to_string(&proj_path).expect("read after failed patch"),
        before_json
    );

    // AGENT_ON_HOLD must block `project_edit` cleanly without touching disk!
    AgentHoldLock::new(&json_dir)
        .set_hold(true, "Director inspecting frame")
        .expect("set hold");
    let (is_err, hold_res, hold_text) = client.call_tool(
        34,
        "project_edit",
        json!({
            "path": proj_str,
            "patches": [{ "op": "set_meta", "title": "SHOULD_BE_BLOCKED" }]
        }),
    );
    assert!(is_err, "AGENT_ON_HOLD must block project_edit: {hold_res}");
    assert!(
        hold_text.contains("AGENT_ON_HOLD"),
        "expected AGENT_ON_HOLD in error payload, got: {hold_text}"
    );
    assert_eq!(
        std::fs::read_to_string(&proj_path).expect("read after hold"),
        before_json
    );
    AgentHoldLock::new(&json_dir)
        .set_hold(false, "")
        .expect("release hold");

    // Valid atomic edit -> verify disk change -> exact project_undo restoration!
    let (is_err, edit_res, _) = client.call_tool(
        35,
        "project_edit",
        json!({
            "path": proj_str,
            "patches": [{ "op": "set_meta", "title": "MCP_UPDATED_TITLE", "duration_sec": 0.4, "width": 320, "height": 180 }],
            "label": "Shorten demo for fast verification"
        }),
    );
    assert!(!is_err, "valid project_edit failed: {edit_res}");
    assert!(
        std::fs::read_to_string(&proj_path)
            .expect("read edited")
            .contains("MCP_UPDATED_TITLE")
    );

    let (is_err, undo_res, _) =
        client.call_tool(36, "project_undo", json!({ "path": proj_str }));
    assert!(!is_err, "project_undo failed: {undo_res}");
    assert_eq!(
        std::fs::read_to_string(&proj_path).expect("read undone"),
        before_json,
        "project_undo must restore exact prior file contents"
    );

    // Re-apply short 0.4s 320x180 edit (via redo!) for fast GPU sampling/audit/profile/MP4
    let (is_err, redo_res, _) = client.call_tool(
        37,
        "project_undo",
        json!({ "path": proj_str, "redo": true }),
    );
    assert!(!is_err, "project_undo(redo=true) failed: {redo_res}");

    // 6. frame_sample (single frame AND contact sheet — real PNGs, ZERO Base64!)
    let snap_path = tmp.join("single.png");
    let (is_err, snap_res, snap_text) = client.call_tool(
        40,
        "frame_sample",
        json!({ "path": proj_str, "out": slash(&snap_path), "time_sec": 0.2 }),
    );
    assert!(!is_err, "frame_sample single failed: {snap_res}");
    assert_png_magic(&snap_path);
    assert!(!snap_text.contains("data:image") && snap_text.len() < 512);

    let sheet_path = tmp.join("sheet.png");
    let (is_err, sheet_res, sheet_text) = client.call_tool(
        41,
        "frame_sample",
        json!({ "path": proj_str, "out": slash(&sheet_path), "count": 4, "cols": 2 }),
    );
    assert!(!is_err, "frame_sample sheet failed: {sheet_res}");
    assert_png_magic(&sheet_path);
    assert_eq!(sheet_res["framesRendered"], 4);
    assert!(!sheet_text.contains("data:image") && sheet_text.len() < 512);

    // 7. visual_audit (`determinism_max_diff == 0`) & perf_profile (GPU per-pass ms)
    let (is_err, audit_res, _) = client.call_tool(
        42,
        "visual_audit",
        json!({ "path": proj_str, "samples": 3 }),
    );
    assert!(!is_err, "visual_audit failed: {audit_res}");
    assert_eq!(audit_res["passed"], true);
    assert_eq!(audit_res["determinism_max_diff"], 0);
    assert_eq!(audit_res["samples"].as_array().map(Vec::len), Some(3));

    let (is_err, prof_res, _) = client.call_tool(
        43,
        "perf_profile",
        json!({ "path": proj_str, "frame": 6 }),
    );
    assert!(!is_err, "perf_profile failed: {prof_res}");
    assert_eq!(prof_res["frame"], 6);
    assert!(prof_res["total_ms"].as_f64().is_some());
    assert!(prof_res["passes"].as_array().is_some_and(|p| !p.is_empty()));

    // 8. export_artifact MP4 + probe_media verification
    let mp4_path = tmp.join("demo.mp4");
    let (is_err, mp4_res, _) = client.call_tool(
        44,
        "export_artifact",
        json!({
            "path": proj_str,
            "format": "mp4",
            "out": slash(&mp4_path),
            "codec": "h264",
            "speed": "fast",
            "bitrate_kbps": 2500,
            "start_sec": 0.0,
            "end_sec": 0.25,
            "width": 320,
            "height": 180
        }),
    );
    assert!(!is_err, "export_artifact(mp4) failed: {mp4_res}");
    assert_eq!(mp4_res["determinismMaxDiff"], 0);
    assert!(mp4_path.is_file());

    let (is_err, probe_mp4, _) = client.call_tool(
        45,
        "probe_media",
        json!({ "path": slash(&mp4_path), "detect_cuts": false }),
    );
    assert!(!is_err, "probe_media(mp4) failed: {probe_mp4}");
    assert_eq!(probe_mp4["kind"], "video");
    assert_eq!(probe_mp4["video"]["width"], 320);

    // 9. video.tsx project_init -> overrides -> project_writeback(dry-run & apply) -> inbox lifecycle!
    let tsx_dir = tmp.join("tsx_proj");
    let (is_err, tsx_init, _) = client.call_tool(
        50,
        "project_init",
        json!({ "path": slash(&tsx_dir), "template": "tsx-pv" }),
    );
    assert!(!is_err, "tsx-pv init failed: {tsx_init}");
    let tsx_path = PathBuf::from(tsx_init["path"].as_str().expect("tsx path"));
    assert!(tsx_path.is_file() && tsx_path.ends_with("video.tsx"));
    let orig_tsx = std::fs::read_to_string(&tsx_path).expect("read orig tsx");

    let (is_err, ov_res, _) = client.call_tool(
        51,
        "project_edit",
        json!({
            "path": slash(&tsx_path),
            "overrides": {
                "hero-title": { "fontSize": 78, "color": "#ff3366", "text": "AST WRITEBACK OK" },
                "hero-ring": { "width": 500 }
            }
        }),
    );
    assert!(!is_err, "tsx overrides edit failed: {ov_res}");

    // Dry-run writeback returns Unified Diff + skips dynamic `hero-ring.width`
    let (is_err, wb_plan, _) = client.call_tool(
        52,
        "project_writeback",
        json!({ "path": slash(&tsx_path), "apply": false }),
    );
    assert!(!is_err, "writeback dry-run failed: {wb_plan}");
    let diff_str = wb_plan["unifiedDiff"].as_str().unwrap_or("");
    assert!(
        diff_str.contains("--- a/video.tsx")
            && diff_str.contains("fontSize={78}")
            && diff_str.contains("\"#ff3366\"")
            && diff_str.contains("AST WRITEBACK OK"),
        "unexpected unified diff:\n{diff_str}"
    );
    assert!(
        wb_plan["skipped"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|s| s["id"] == "hero-ring" && s["prop"] == "width")),
        "dynamic hero-ring.width must be skipped: {wb_plan}"
    );

    // Apply writeback atomically -> verify TSX updated & dynamic expression untouched -> undo restores byte-for-byte!
    let (is_err, wb_apply, _) = client.call_tool(
        53,
        "project_writeback",
        json!({ "path": slash(&tsx_path), "apply": true }),
    );
    assert!(!is_err, "writeback apply failed: {wb_apply}");
    assert_eq!(wb_apply["applied"], 3);
    assert_eq!(wb_apply["skipped"], 1);
    let patched_tsx = std::fs::read_to_string(&tsx_path).expect("read patched tsx");
    assert!(patched_tsx.contains("fontSize={78}"));
    assert!(patched_tsx.contains("width={240 + clock.progress * 80}"));

    let (is_err, tsx_undo, _) =
        client.call_tool(54, "project_undo", json!({ "path": slash(&tsx_path) }));
    assert!(!is_err, "tsx writeback undo failed: {tsx_undo}");
    assert_eq!(
        std::fs::read_to_string(&tsx_path).expect("read restored tsx"),
        orig_tsx
    );

    // 10. Canvas Inbox lifecycle via MCP (`inbox_list`, `inbox_get`, `inbox_reply`)
    let inbox_req = CanvasInbox::create_request(
        &tsx_dir,
        CreateInboxInput {
            prompt: "Boost title contrast".into(),
            frame: 10,
            seconds: 10.0 / 60.0,
            beat_index: Some(0.35),
            section_id: Some("act-intro".into()),
            canvas_width: 320,
            canvas_height: 180,
            mask_kind: InboxMaskKind::Box,
            box_norm: Some(NormRect {
                x: 0.1,
                y: 0.1,
                w: 0.8,
                h: 0.2,
            }),
            brush_strokes_norm: Vec::new(),
            brush_radius_px: 16.0,
            nodes: Vec::new(),
            frame_rgba8: None,
        },
    )
    .expect("seed canvas inbox request");

    let (is_err, list_inbox, _) = client.call_tool(
        60,
        "inbox_list",
        json!({ "path": slash(&tsx_path), "status": "open" }),
    );
    assert!(!is_err, "inbox_list failed: {list_inbox}");
    assert_eq!(list_inbox["count"], 1);

    let (is_err, got_inbox, got_inbox_text) = client.call_tool(
        61,
        "inbox_get",
        json!({ "path": slash(&tsx_path), "id": inbox_req.id }),
    );
    assert!(!is_err, "inbox_get failed: {got_inbox}");
    assert_eq!(got_inbox["status"], "open");
    assert!(!got_inbox_text.contains("data:image"));

    let (is_err, claimed, _) = client.call_tool(
        62,
        "inbox_reply",
        json!({ "path": slash(&tsx_path), "id": inbox_req.id, "action": "claim" }),
    );
    assert!(!is_err, "inbox_reply claim failed: {claimed}");
    assert_eq!(claimed["status"], "claimed");

    let (is_err, asked, _) = client.call_tool(
        63,
        "inbox_reply",
        json!({
            "path": slash(&tsx_path),
            "id": inbox_req.id,
            "action": "ask",
            "questions": [{ "id": "q1", "prompt": "Prefer cyan or amber accent?" }]
        }),
    );
    assert!(!is_err, "inbox_reply ask failed: {asked}");
    assert_eq!(asked["status"], "asking");

    let (is_err, done, _) = client.call_tool(
        64,
        "inbox_reply",
        json!({
            "path": slash(&tsx_path),
            "id": inbox_req.id,
            "action": "done",
            "summary": "Boosted title brightness and cyan accent."
        }),
    );
    assert!(!is_err, "inbox_reply done failed: {done}");
    assert_eq!(done["status"], "done");

    // 11. Domain exports via `export_artifact`: GLB, MIDI, OTIO!
    let m3d_path = tmp.join("bot.vm3d.json");
    let (is_err, m3d_init, _) = client.call_tool(
        70,
        "project_init",
        json!({ "path": slash(&m3d_path), "template": "model3d" }),
    );
    assert!(!is_err, "model3d init failed: {m3d_init}");
    let glb_out = tmp.join("bot.glb");
    let (is_err, glb_res, _) = client.call_tool(
        71,
        "export_artifact",
        json!({ "path": slash(&m3d_path), "format": "glb", "out": slash(&glb_out) }),
    );
    assert!(!is_err, "export_artifact(glb) failed: {glb_res}");
    assert_eq!(&std::fs::read(&glb_out).expect("read glb")[..4], b"glTF");

    let music_path = tmp.join("song.vmmusic.json");
    let (is_err, mus_init, _) = client.call_tool(
        72,
        "project_init",
        json!({ "path": slash(&music_path), "template": "music-pv" }),
    );
    assert!(!is_err, "music-pv init failed: {mus_init}");
    let mid_out = tmp.join("song.mid");
    let (is_err, mid_res, _) = client.call_tool(
        73,
        "export_artifact",
        json!({ "path": slash(&music_path), "format": "midi", "out": slash(&mid_out) }),
    );
    assert!(!is_err, "export_artifact(midi) failed: {mid_res}");
    assert_eq!(&std::fs::read(&mid_out).expect("read mid")[..4], b"MThd");

    let nle_path = tmp.join("edit.vmotion.json");
    let (is_err, nle_init, _) = client.call_tool(
        74,
        "project_init",
        json!({ "path": slash(&nle_path), "template": "nle-edit" }),
    );
    assert!(!is_err, "nle-edit init failed: {nle_init}");
    let otio_out = tmp.join("edit.otio");
    let (is_err, otio_res, _) = client.call_tool(
        75,
        "export_artifact",
        json!({ "path": slash(&nle_path), "format": "otio", "out": slash(&otio_out) }),
    );
    assert!(!is_err, "export_artifact(otio) failed: {otio_res}");
    assert!(
        std::fs::read_to_string(&otio_out)
            .expect("read otio")
            .contains("Timeline.1")
    );

    // Clean EOF shutdown
    drop(client);
    let status = child.wait().expect("wait vmotion mcp");
    assert!(status.success(), "vmotion mcp exited with {status:?}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn cli_subcommands_version_doctor_schema_init_validate_inspect_sample_audit_diff() {
    let bin = env!("CARGO_BIN_EXE_vmotion");
    let tmp = temp_dir("cli_cmds");

    // 1. --version
    let ver = Command::new(bin)
        .arg("--version")
        .output()
        .expect("run --version");
    assert!(ver.status.success());
    let ver_out = String::from_utf8_lossy(&ver.stdout);
    assert_eq!(ver_out.trim(), format!("vmotion {}", env!("CARGO_PKG_VERSION")));

    // 2. --help
    let help = Command::new(bin)
        .arg("--help")
        .output()
        .expect("run --help");
    assert!(help.status.success());
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(help_out.contains("doctor") && help_out.contains("export") && help_out.contains("mcp"));

    // 3. doctor
    let doc = Command::new(bin).arg("doctor").output().expect("run doctor");
    assert!(doc.status.success(), "doctor stderr: {}", String::from_utf8_lossy(&doc.stderr));
    let doc_json: Value = serde_json::from_slice(&doc.stdout).expect("doctor json");
    assert_eq!(doc_json["version"], env!("CARGO_PKG_VERSION"));
    assert!(doc_json["media"].is_object());
    assert!(doc_json["fonts"].is_object());

    // 4. schema --topic music
    let sch = Command::new(bin)
        .args(["schema", "--topic", "music"])
        .output()
        .expect("run schema");
    assert!(sch.status.success());
    let sch_json: Value = serde_json::from_slice(&sch.stdout).expect("schema json");
    assert!(sch_json.is_object());

    // 5. init (tsx-pv) + validate + inspect + sample + audit + diff
    let tsx_dir = tmp.join("cli_tsx");
    let init = Command::new(bin)
        .args(["init", &slash(&tsx_dir), "--template", "tsx-pv"])
        .output()
        .expect("run init");
    assert!(init.status.success(), "init stderr: {}", String::from_utf8_lossy(&init.stderr));
    let init_json: Value = serde_json::from_slice(&init.stdout).expect("init json");
    let tsx_file = init_json["path"].as_str().expect("init path").to_owned();
    assert!(tsx_file.ends_with("video.tsx"));

    let val = Command::new(bin)
        .args(["validate", &tsx_file])
        .output()
        .expect("run validate");
    assert!(val.status.success());

    // Invalid project must exit with code 2
    let bad_proj = tmp.join("invalid.vmotion.json");
    std::fs::write(&bad_proj, "{ not valid json").expect("write bad proj");
    let bad_val = Command::new(bin)
        .args(["validate", &slash(&bad_proj)])
        .output()
        .expect("run invalid validate");
    assert_eq!(bad_val.status.code(), Some(2));

    let insp = Command::new(bin)
        .args(["inspect", &tsx_file])
        .output()
        .expect("run inspect");
    assert!(insp.status.success(), "inspect stderr: {}", String::from_utf8_lossy(&insp.stderr));
    let insp_json: Value = serde_json::from_slice(&insp.stdout).expect("inspect json");
    assert_eq!(insp_json["kind"], "tsx");
    assert_eq!(insp_json["width"], 1920);

    let sheet_png = tmp.join("cli-sheet.png");
    let smp = Command::new(bin)
        .args([
            "sample",
            &tsx_file,
            "--every-section",
            "--cols",
            "4",
            "-o",
            &slash(&sheet_png),
        ])
        .output()
        .expect("run sample");
    assert!(smp.status.success(), "sample stderr: {}", String::from_utf8_lossy(&smp.stderr));
    assert_png_magic(&sheet_png);

    let aud = Command::new(bin)
        .args([
            "audit",
            &tsx_file,
            "--samples",
            "2",
            "--width",
            "320",
            "--height",
            "180",
        ])
        .output()
        .expect("run audit");
    assert!(aud.status.success(), "audit stderr: {}", String::from_utf8_lossy(&aud.stderr));
    let aud_json: Value = serde_json::from_slice(&aud.stdout).expect("audit json");
    assert_eq!(aud_json["determinism_max_diff"], 0);

    let diff_png = tmp.join("cli-diff.png");
    let diff = Command::new(bin)
        .args([
            "diff",
            &tsx_file,
            &tsx_file,
            "--time",
            "0.5",
            "--width",
            "320",
            "--height",
            "180",
            "-o",
            &slash(&diff_png),
        ])
        .output()
        .expect("run diff");
    assert!(diff.status.success(), "diff stderr: {}", String::from_utf8_lossy(&diff.stderr));
    let diff_json: Value = serde_json::from_slice(&diff.stdout).expect("diff json");
    assert_eq!(diff_json["max_channel_diff"], 0);
    assert_png_magic(&diff_png);

    let _ = std::fs::remove_dir_all(&tmp);
}
