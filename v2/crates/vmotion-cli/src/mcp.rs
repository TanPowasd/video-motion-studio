//! Compact JSON-RPC 2.0 Stdio MCP Server (`vmotion mcp`).
//!
//! Designed strictly for low external-AI context cost:
//! - Minimal 8-tool startup catalog (~3 KB total JSON), full `.vmotion.json` schema loaded on demand via `vmotion_schema_reference`.
//! - Shared `ProjectService` with atomic JSON patching, candidate validation, and per-project undo history.
//! - Zero media Base64 duplication in text/metadata (snapshots & renders return clean local file paths + telemetry).

use crate::ops::ProjectService;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use vmotion_media::EncodeSpeed;
use vmotion_project::{ProjectPatch, compact_schema_guide};

const PROTOCOL_VERSION: &str = "2024-11-05";

fn tool_catalog() -> Value {
    json!([
        {
            "name": "vmotion_schema_reference",
            "description": "Return compact .vmotion.json schema guide (anim_scalar, colors, 2D SDF/SVG/Math/Matte/Typography, 3D meshes, 15 layer types) on demand.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        },
        {
            "name": "vmotion_probe_media",
            "description": "Inspect local video (resolution/fps/duration + optional C++20 scene cuts) or audio (sample rate/duration + beat peaks).",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "detect_cuts": { "type": "boolean" },
                    "detect_beats": { "type": "boolean" }
                }
            }
        },
        {
            "name": "vmotion_init_project",
            "description": "Create a validated starter .vmotion.json ('geometry' 2D typo/geom PV, 'antibody' Swiss-Tech PV, 'edit' multi-MP4 montage, or 'glass' DXR).",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "template": { "type": "string", "enum": ["geometry", "antibody", "edit", "glass"] },
                    "clips": { "type": "array", "items": { "type": "string" } }
                }
            }
        },
        {
            "name": "vmotion_validate_project",
            "description": "Validate a .vmotion.json project and return structured diagnostics + frame count.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "vmotion_edit_project",
            "description": "Atomically apply validated ProjectPatch ops (set_meta, upsert_mesh, upsert_layer, update_layer_timing, remove_layer, set_video_asset, set_image_asset, set_lut_asset) with undo snapshot.",
            "inputSchema": {
                "type": "object",
                "required": ["path", "patches"],
                "properties": {
                    "path": { "type": "string" },
                    "patches": { "type": "array", "items": { "type": "object" } }
                }
            }
        },
        {
            "name": "vmotion_undo",
            "description": "Roll back the most recent vmotion_edit_project mutation for a project file.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "vmotion_snapshot",
            "description": "Render a fast GPU single-frame PNG or multi-frame contact sheet PNG for visual verification.",
            "inputSchema": {
                "type": "object",
                "required": ["path", "out"],
                "properties": {
                    "path": { "type": "string" },
                    "out": { "type": "string" },
                    "time_sec": { "type": "number" },
                    "frame": { "type": "integer" },
                    "contact_sheet_frames": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" }
                }
            }
        },
        {
            "name": "vmotion_render_video",
            "description": "Export full GPU NV12 + NVENC H.264 + -14 LUFS AAC MP4 with determinism verification.",
            "inputSchema": {
                "type": "object",
                "required": ["path", "out"],
                "properties": {
                    "path": { "type": "string" },
                    "out": { "type": "string" },
                    "speed": { "type": "string", "enum": ["fast", "balanced", "quality"] },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" }
                }
            }
        }
    ])
}

/// Run the newline-delimited JSON-RPC 2.0 Stdio MCP server loop until EOF.
pub(crate) fn run_stdio_mcp() -> Result<(), Box<dyn std::error::Error>> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut service = ProjectService::new();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("parse error: {e}") }
                });
                writeln!(out, "{err_resp}")?;
                out.flush()?;
                continue;
            }
        };

        let id = req.get("id").cloned();
        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

        // JSON-RPC notifications have no `id` and expect no reply
        if id.is_none() {
            continue;
        }
        let id_val = id.unwrap();

        let resp = match method {
            "initialize" => json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "result": {
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "vmotion-v2", "version": env!("CARGO_PKG_VERSION") }
                }
            }),
            "ping" => json!({ "jsonrpc": "2.0", "id": id_val, "result": {} }),
            "tools/list" => json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "result": { "tools": tool_catalog() }
            }),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                match dispatch_tool(&mut service, name, &args) {
                    Ok(payload) => json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": {
                            "content": [{ "type": "text", "text": payload.to_string() }],
                            "isError": false
                        }
                    }),
                    Err(err_msg) => json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": {
                            "content": [{ "type": "text", "text": json!({ "error": err_msg }).to_string() }],
                            "isError": true
                        }
                    }),
                }
            }
            _ => json!({
                "jsonrpc": "2.0",
                "id": id_val,
                "error": { "code": -32601, "message": format!("unknown method: {method}") }
            }),
        };

        writeln!(out, "{resp}")?;
        out.flush()?;
    }

    Ok(())
}

fn dispatch_tool(
    service: &mut ProjectService,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let req_str = |key: &str| -> Result<String, String> {
        args.get(key)
            .and_then(|v| v.as_str())
            .map(ToOwned::to_owned)
            .ok_or_else(|| format!("missing required string parameter `{key}`"))
    };
    let opt_size = || -> Option<(u32, u32)> {
        let w = args.get("width").and_then(|v| v.as_u64())? as u32;
        let h = args.get("height").and_then(|v| v.as_u64())? as u32;
        Some((w, h))
    };

    match name {
        "vmotion_schema_reference" => Ok(compact_schema_guide()),
        "vmotion_probe_media" => {
            let p = PathBuf::from(req_str("path")?);
            let cuts = args
                .get("detect_cuts")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let beats = args
                .get("detect_beats")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let res = service.probe_media(&p, cuts, beats)?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "vmotion_init_project" => {
            let p = PathBuf::from(req_str("path")?);
            let tpl = args
                .get("template")
                .and_then(|v| v.as_str())
                .unwrap_or("antibody");
            let clips: Vec<String> = args
                .get("clips")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let (saved, report) = service.init_project(&p, tpl, &clips)?;
            Ok(json!({
                "path": saved.to_string_lossy().replace('\\', "/"),
                "validation": report
            }))
        }
        "vmotion_validate_project" => {
            let p = PathBuf::from(req_str("path")?);
            let rep = service.validate_file(&p)?;
            serde_json::to_value(rep).map_err(|e| e.to_string())
        }
        "vmotion_edit_project" => {
            let p = PathBuf::from(req_str("path")?);
            let patches_val = args
                .get("patches")
                .cloned()
                .ok_or_else(|| "missing required array parameter `patches`".to_owned())?;
            let patches: Vec<ProjectPatch> = serde_json::from_value(patches_val)
                .map_err(|e| format!("invalid patches payload: {e}"))?;
            let rep = service.edit_project(&p, &patches)?;
            Ok(json!({ "ok": true, "validation": rep }))
        }
        "vmotion_undo" => {
            let p = PathBuf::from(req_str("path")?);
            let remaining = service.undo_project(&p)?;
            Ok(json!({ "ok": true, "remaining_undo": remaining }))
        }
        "vmotion_snapshot" => {
            let p = PathBuf::from(req_str("path")?);
            let out = PathBuf::from(req_str("out")?);
            let time_sec = args.get("time_sec").and_then(|v| v.as_f64());
            let frame = args.get("frame").and_then(|v| v.as_u64());
            let cs = args.get("contact_sheet_frames").and_then(|v| v.as_u64());
            let res = service.snapshot(&p, &out, time_sec, frame, cs, opt_size())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "vmotion_render_video" => {
            let p = PathBuf::from(req_str("path")?);
            let out = PathBuf::from(req_str("out")?);
            let speed = match args.get("speed").and_then(|v| v.as_str()).unwrap_or("fast") {
                "balanced" => EncodeSpeed::Balanced,
                "quality" => EncodeSpeed::Quality,
                _ => EncodeSpeed::Fast,
            };
            let res = service.render_video(&p, &out, speed, opt_size())?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        _ => Err(format!("unknown tool `{name}`")),
    }
}
