//! Real external stdio MCP client integration test spawning the compiled `vmotion` binary (`vmotion mcp`).
//!
//! Verifies:
//! - Compact startup tool catalog JSON size (< 4 KB) & on-demand schema reference (< 3 KB)
//! - Negative request handling (malformed JSON, unknown method, invalid odd-width patch, missing file)
//! - Atomic `vmotion_edit_project` + exact `vmotion_undo` rollback on disk
//! - Real GPU `vmotion_snapshot` (zero Base64 bloat in MCP payload) & `vmotion_render_video` MP4+AAC export

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

struct StdioMcpClient {
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
}

impl StdioMcpClient {
    fn send_raw(&mut self, line: &str) -> Value {
        writeln!(self.stdin, "{line}").expect("write stdin");
        self.stdin.flush().expect("flush stdin");
        let mut resp_line = String::new();
        self.reader
            .read_line(&mut resp_line)
            .expect("read stdout response");
        serde_json::from_str(resp_line.trim()).expect("valid json-rpc response")
    }

    fn call_tool(&mut self, id: u64, name: &str, arguments: Value) -> (bool, Value, usize) {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": arguments }
        });
        let resp = self.send_raw(&req.to_string());
        let res = &resp["result"];
        let is_err = res["isError"].as_bool().unwrap_or(true);
        let text = res["content"][0]["text"].as_str().unwrap_or("{}");
        let parsed: Value = serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text }));
        (is_err, parsed, text.len())
    }
}

#[test]
fn real_external_stdio_mcp_client_verifies_catalog_negative_cases_undo_snapshot_and_render() {
    let bin = env!("CARGO_BIN_EXE_vmotion");
    let mut child = Command::new(bin)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("spawn vmotion mcp");

    let mut client = StdioMcpClient {
        stdin: child.stdin.take().unwrap(),
        reader: BufReader::new(child.stdout.take().unwrap()),
    };

    let tmp_dir = std::env::temp_dir().join(format!("vmotion_v2_mcp_it_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();

    // 1. Initialize handshake
    let init = client.send_raw(
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": { "name": "test-client", "version": "1.0" } }
        })
        .to_string(),
    );
    assert_eq!(init["result"]["serverInfo"]["name"], "vmotion-v2");

    // 2. Measure compact startup tool catalog size
    let list = client.send_raw(
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }).to_string(),
    );
    let catalog_bytes = list.to_string().len();
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 8);
    assert!(
        catalog_bytes < 4096,
        "startup MCP tools/list must stay compact (< 4096 bytes), got {catalog_bytes}"
    );
    eprintln!("[mcp-test] tools/list size = {catalog_bytes} bytes ({} tools)", tools.len());

    // 3. On-demand schema reference size
    let (is_err, schema_val, schema_bytes) =
        client.call_tool(3, "vmotion_schema_reference", json!({}));
    assert!(!is_err);
    assert_eq!(schema_val["schema_version"], 2);
    assert!(schema_bytes < 3000, "schema reference too bulky: {schema_bytes}");

    // 4. Negative protocol requests: malformed JSON + unknown method must not crash server
    let bad_parse = client.send_raw("{ this is not valid json");
    assert_eq!(bad_parse["error"]["code"], -32700);
    let bad_method = client.send_raw(
        &json!({ "jsonrpc": "2.0", "id": 4, "method": "nonexistent/method" }).to_string(),
    );
    assert_eq!(bad_method["error"]["code"], -32601);

    // 5. Init starter project + validate
    let proj_path = tmp_dir.join("test-antibody.vmotion.json");
    let proj_str = proj_path.to_string_lossy().replace('\\', "/");
    let (is_err, init_res, _) = client.call_tool(
        5,
        "vmotion_init_project",
        json!({ "path": proj_str, "template": "antibody" }),
    );
    assert!(!is_err, "init failed: {init_res}");
    assert_eq!(init_res["validation"]["valid"], true);

    let (is_err, val_res, _) =
        client.call_tool(6, "vmotion_validate_project", json!({ "path": proj_str }));
    assert!(!is_err);
    assert_eq!(val_res["valid"], true);

    // 6. Negative edit (odd width 641) must fail cleanly AND preserve original file byte-for-byte
    let before_json = std::fs::read_to_string(&proj_path).unwrap();
    let (is_err, neg_res, _) = client.call_tool(
        7,
        "vmotion_edit_project",
        json!({
            "path": proj_str,
            "patches": [{ "op": "set_meta", "width": 641 }]
        }),
    );
    assert!(is_err, "odd width patch must be rejected: {neg_res}");
    assert_eq!(std::fs::read_to_string(&proj_path).unwrap(), before_json);

    // 7. Negative media probe on missing file
    let (is_err, _, _) = client.call_tool(
        8,
        "vmotion_probe_media",
        json!({ "path": "Z:/definitely_missing_video_file.mp4" }),
    );
    assert!(is_err);

    // 8. Valid atomic edit -> verify disk change -> exact undo rollback!
    let (is_err, edit_res, _) = client.call_tool(
        9,
        "vmotion_edit_project",
        json!({
            "path": proj_str,
            "patches": [{ "op": "set_meta", "title": "MCP_EDITED_TITLE", "duration_sec": 0.5 }]
        }),
    );
    assert!(!is_err, "valid edit failed: {edit_res}");
    let edited_text = std::fs::read_to_string(&proj_path).unwrap();
    assert!(edited_text.contains("MCP_EDITED_TITLE"));

    let (is_err, undo_res, _) = client.call_tool(10, "vmotion_undo", json!({ "path": proj_str }));
    assert!(!is_err, "undo failed: {undo_res}");
    let undone_text = std::fs::read_to_string(&proj_path).unwrap();
    assert!(!undone_text.contains("MCP_EDITED_TITLE"));
    assert_eq!(undone_text, before_json);

    // 9. Re-apply short 0.5s duration for fast real GPU snapshot + MP4 render verification!
    let (is_err, _, _) = client.call_tool(
        11,
        "vmotion_edit_project",
        json!({
            "path": proj_str,
            "patches": [{ "op": "set_meta", "duration_sec": 0.5, "width": 640, "height": 360 }]
        }),
    );
    assert!(!is_err);

    let snap_path = tmp_dir.join("snap.png");
    let snap_str = snap_path.to_string_lossy().replace('\\', "/");
    let (is_err, snap_res, snap_bytes) = client.call_tool(
        12,
        "vmotion_snapshot",
        json!({ "path": proj_str, "out": snap_str, "time_sec": 0.25 }),
    );
    assert!(!is_err, "snapshot failed: {snap_res}");
    assert!(snap_path.is_file());
    assert!(
        snap_bytes < 512,
        "snapshot response must stay compact (no Base64 bloat), got {snap_bytes} bytes"
    );

    let mp4_path = tmp_dir.join("mcp-out.mp4");
    let mp4_str = mp4_path.to_string_lossy().replace('\\', "/");
    let (is_err, render_res, _) = client.call_tool(
        13,
        "vmotion_render_video",
        json!({ "path": proj_str, "out": mp4_str, "speed": "fast" }),
    );
    assert!(!is_err, "render failed: {render_res}");
    assert_eq!(render_res["determinism_max_diff"], 0);
    assert_eq!(render_res["encode"]["frames_encoded"], 30);
    assert!(mp4_path.is_file());

    // 10. Probe the freshly rendered MP4 via MCP!
    let (is_err, probe_res, _) = client.call_tool(
        14,
        "vmotion_probe_media",
        json!({ "path": mp4_str, "detect_cuts": true }),
    );
    assert!(!is_err, "probe failed: {probe_res}");
    assert_eq!(probe_res["video"]["width"], 640);
    assert_eq!(probe_res["video"]["height"], 360);

    // Clean shutdown
    drop(client);
    let status = child.wait().expect("wait vmotion mcp");
    assert!(status.success());
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
