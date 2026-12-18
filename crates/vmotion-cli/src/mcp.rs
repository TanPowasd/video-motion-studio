//! Compact 15-Tool JSON-RPC 2.0 Stdio MCP Server (`vmotion mcp`).
//!
//! Strictly honors Vmotion's low-context-budget contract:
//! - Exactly 15 orthogonal tools matching `v2/skills/vmotion/SKILL.md`
//! - Raw `tools/list` JSON-RPC response strictly `< 4,096 bytes`
//! - On-demand `schema_reference(topic=...)` strictly `< 3,500 bytes` per topic
//! - Zero Base64 media leakage (`frame_sample` and `inbox_get` return local paths + telemetry only)
//! - Single shared Layer 3 [`UnifiedProjectService`] enforcing `AGENT_ON_HOLD`, candidate validation,
//!   atomic writes, and disk-backed shared `Ctrl+Z` undo.

use crate::args::{parse_codec, parse_inbox_status, parse_speed, resolve_project_dir};
use crate::edit_ops::{EditToolError, execute_project_edit};
use crate::templates::init_starter_project;
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use vmotion_media::{EncodeSpeed, VideoCodec};
use vmotion_project::schema_guide_for_topic;
use vmotion_service::{
    EditActor, ExportRequest, ExportTarget, InboxAnswer, InboxQuestion, UnifiedProjectService,
    normalize_slash_path,
};

const PROTOCOL_VERSION: &str = "2024-11-05";

/// Construct the compact 15-tool MCP catalog (total `tools/list` JSON line `< 4,096 bytes`).
pub(crate) fn tool_catalog() -> Value {
    json!([
        {
            "name": "project_context",
            "description": "Project summary, nodes, hold/undo.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "schema_reference",
            "description": "IR guide (overview|tsx|nle|music|model3d, <3KB).",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "properties": { "topic": { "type": "string" } }
            }
        },
        {
            "name": "probe_media",
            "description": "Probe media/glTF/MIDI/SF2/NLE.",
            "annotations": { "readOnlyHint": true },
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
            "name": "project_init",
            "description": "Init starter (tsx-pv|nle-edit|music-pv|model3d|geometry|antibody|edit|glass).",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "template": { "type": "string" },
                    "clips": { "type": "array" }
                }
            }
        },
        {
            "name": "project_validate",
            "description": "Validate syntax, schema, assets.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": { "path": { "type": "string" } }
            }
        },
        {
            "name": "project_edit",
            "description": "Atomic patches/NLE/overrides (hold-aware).",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "patches": { "type": "array" },
                    "overrides": { "type": "object" }
                }
            }
        },
        {
            "name": "project_undo",
            "description": "Undo/redo shared journal.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "redo": { "type": "boolean" }
                }
            }
        },
        {
            "name": "project_writeback",
            "description": "Plan/apply oxc AST write-back.",
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "apply": { "type": "boolean" }
                }
            }
        },
        {
            "name": "frame_sample",
            "description": "Render frame/sheet PNG (path only, no Base64).",
            "inputSchema": {
                "type": "object",
                "required": ["path", "out"],
                "properties": {
                    "path": { "type": "string" },
                    "out": { "type": "string" },
                    "time_sec": { "type": "number" },
                    "frame": { "type": "integer" },
                    "count": { "type": "integer" },
                    "cols": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" }
                }
            }
        },
        {
            "name": "visual_audit",
            "description": "Visual/scopes/LUFS/determinism audit.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "samples": { "type": "integer" }
                }
            }
        },
        {
            "name": "perf_profile",
            "description": "GPU FrameProfile per-pass ms.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "frame": { "type": "integer" },
                    "time_sec": { "type": "number" }
                }
            }
        },
        {
            "name": "inbox_list",
            "description": "List Canvas Inbox requests.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": { "type": "string" },
                    "status": { "type": "string" }
                }
            }
        },
        {
            "name": "inbox_get",
            "description": "Get Inbox request + hit nodes.",
            "annotations": { "readOnlyHint": true },
            "inputSchema": {
                "type": "object",
                "required": ["path", "id"],
                "properties": {
                    "path": { "type": "string" },
                    "id": { "type": "string" }
                }
            }
        },
        {
            "name": "inbox_reply",
            "description": "Reply Inbox (claim|ask|done).",
            "inputSchema": {
                "type": "object",
                "required": ["path", "id", "action"],
                "properties": {
                    "path": { "type": "string" },
                    "id": { "type": "string" },
                    "action": { "type": "string" },
                    "summary": { "type": "string" },
                    "questions": { "type": "array" }
                }
            }
        },
        {
            "name": "export_artifact",
            "description": "Export mp4|glb|blender_py|midi|stems|wav|fcpxml|otio.",
            "inputSchema": {
                "type": "object",
                "required": ["path", "format", "out"],
                "properties": {
                    "path": { "type": "string" },
                    "format": { "type": "string" },
                    "out": { "type": "string" },
                    "codec": { "type": "string" },
                    "speed": { "type": "string" },
                    "start_sec": { "type": "number" },
                    "end_sec": { "type": "number" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" }
                }
            }
        }
    ])
}

/// Run the newline-delimited JSON-RPC 2.0 Stdio MCP server loop until stdin EOF.
pub(crate) fn run_stdio_mcp() -> Result<(), Box<dyn std::error::Error>> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut service = UnifiedProjectService::new();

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

        // JSON-RPC notifications have no `id` and expect no reply.
        let Some(id_val) = req.get("id").cloned() else {
            continue;
        };
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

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
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                match dispatch_tool(&mut service, name, &args) {
                    Ok(payload) => json!({
                        "jsonrpc": "2.0",
                        "id": id_val,
                        "result": {
                            "content": [{ "type": "text", "text": payload.to_string() }],
                            "isError": false
                        }
                    }),
                    Err(err) => {
                        let err_obj = match err.code {
                            Some(code) => json!({ "code": code, "error": err.message }),
                            None => json!({ "error": err.message }),
                        };
                        json!({
                            "jsonrpc": "2.0",
                            "id": id_val,
                            "result": {
                                "content": [{ "type": "text", "text": err_obj.to_string() }],
                                "isError": true
                            }
                        })
                    }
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
    service: &mut UnifiedProjectService,
    name: &str,
    args: &Value,
) -> Result<Value, EditToolError> {
    let req_str = |key: &str| -> Result<String, EditToolError> {
        args.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .ok_or_else(|| EditToolError::msg(format!("missing required string parameter `{key}`")))
    };
    let opt_u32 = |key: &str| -> Option<u32> { args.get(key).and_then(Value::as_u64).map(|v| v as u32) };
    let opt_size = || -> Option<(u32, u32)> { Some((opt_u32("width")?, opt_u32("height")?)) };

    match name {
        "project_context" => {
            let p = PathBuf::from(req_str("path")?);
            service
                .open(&p, None)
                .map_err(EditToolError::from_service)?;
            let summary = service
                .context_summary()
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(summary).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "schema_reference" => {
            let topic = args
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("overview");
            Ok(schema_guide_for_topic(topic))
        }
        "probe_media" => {
            let p = PathBuf::from(req_str("path")?);
            let cuts = args
                .get("detect_cuts")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let beats = args
                .get("detect_beats")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let rep = service
                .probe_media(&p, cuts, beats)
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(rep).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "project_init" => {
            let p = PathBuf::from(req_str("path")?);
            let tpl = args.get("template").and_then(Value::as_str);
            let clips: Vec<String> = args
                .get("clips")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let (saved, canonical_tpl, report) =
                init_starter_project(service, &p, tpl, &clips).map_err(EditToolError::msg)?;
            Ok(json!({
                "path": normalize_slash_path(&saved),
                "template": canonical_tpl,
                "validation": report,
            }))
        }
        "project_validate" => {
            let p = PathBuf::from(req_str("path")?);
            let rep = service
                .validate_path(&p)
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(rep).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "project_edit" => {
            let p = PathBuf::from(req_str("path")?);
            execute_project_edit(service, &p, args, EditActor::Agent)
        }
        "project_undo" => {
            let p = PathBuf::from(req_str("path")?);
            let dir = resolve_project_dir(&p);
            let is_redo = args.get("redo").and_then(Value::as_bool).unwrap_or(false);
            let res = if is_redo {
                service.redo(&dir, EditActor::Agent)
            } else {
                service.undo(&dir, EditActor::Agent)
            }
            .map_err(EditToolError::from_service)?;
            serde_json::to_value(res).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "project_writeback" => {
            let p = PathBuf::from(req_str("path")?);
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(false);
            let items: Option<Vec<String>> = args.get("items").and_then(Value::as_array).map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect()
            });
            service
                .open(&p, None)
                .map_err(EditToolError::from_service)?;
            if apply {
                let rep = service
                    .apply_writeback(EditActor::Agent, items.as_deref())
                    .map_err(EditToolError::from_service)?;
                serde_json::to_value(rep).map_err(|e| EditToolError::msg(e.to_string()))
            } else {
                let plan = service
                    .plan_writeback()
                    .map_err(EditToolError::from_service)?;
                serde_json::to_value(plan).map_err(|e| EditToolError::msg(e.to_string()))
            }
        }
        "frame_sample" => {
            let p = PathBuf::from(req_str("path")?);
            let out = PathBuf::from(req_str("out")?);
            let size = opt_size();
            service
                .open(&p, size)
                .map_err(EditToolError::from_service)?;
            let count = opt_u32("count").or_else(|| opt_u32("contact_sheet_frames"));
            let target = if let Some(n) = count.filter(|&v| v > 1) {
                let cols = opt_u32("cols")
                    .unwrap_or_else(|| if n >= 8 { 4 } else { n.min(4) })
                    .clamp(1, 8);
                ExportTarget::ContactSheet {
                    count: n.clamp(2, 24),
                    cols,
                    tile_width: opt_u32("tile_width").unwrap_or(480),
                    tile_height: opt_u32("tile_height").unwrap_or(270),
                }
            } else {
                ExportTarget::Snapshot {
                    time_sec: args.get("time_sec").and_then(Value::as_f64),
                    frame: args.get("frame").and_then(Value::as_u64),
                    width: opt_u32("width"),
                    height: opt_u32("height"),
                }
            };
            let res = service
                .export(ExportRequest {
                    output_path: out,
                    target,
                })
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(res).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "visual_audit" => {
            let p = PathBuf::from(req_str("path")?);
            let samples = opt_u32("samples").unwrap_or(6).clamp(1, 24) as usize;
            service
                .open(&p, opt_size())
                .map_err(EditToolError::from_service)?;
            let report = service
                .audit(samples)
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(report).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "perf_profile" => {
            let p = PathBuf::from(req_str("path")?);
            let sess = service
                .open(&p, opt_size())
                .map_err(EditToolError::from_service)?;
            let total = sess.active().total_frames().max(1);
            let fps = sess.active().fps();
            let target_frame = if let Some(f) = args.get("frame").and_then(Value::as_u64) {
                f.min(total - 1)
            } else if let Some(sec) = args.get("time_sec").and_then(Value::as_f64) {
                fps.seconds_to_frame(sec.max(0.0)).min(total - 1)
            } else {
                total / 2
            };
            let prof = service
                .profile_frame(target_frame)
                .map_err(EditToolError::from_service)?;
            let passes: Vec<Value> = prof
                .passes
                .iter()
                .map(|pass| {
                    json!({
                        "name": pass.name,
                        "micros": pass.micros,
                        "ms": (pass.micros as f64 / 100.0).round() / 10.0,
                    })
                })
                .collect();
            Ok(json!({
                "frame": prof.frame,
                "total_micros": prof.total_micros,
                "total_ms": (prof.total_micros as f64 / 100.0).round() / 10.0,
                "draw_commands": prof.draw_commands,
                "ribbon_vertices": prof.ribbon_vertices,
                "particle_count": prof.particle_count,
                "wireframe_edges": prof.wireframe_edges,
                "passes": passes,
            }))
        }
        "inbox_list" => {
            let p = PathBuf::from(req_str("path")?);
            let dir = resolve_project_dir(&p);
            let status = match args.get("status").and_then(Value::as_str) {
                Some(raw) => Some(parse_inbox_status(raw).map_err(EditToolError::msg)?),
                None => None,
            };
            let list = service
                .inbox_list(&dir, status)
                .map_err(EditToolError::from_service)?;
            Ok(json!({ "count": list.len(), "requests": list }))
        }
        "inbox_get" => {
            let p = PathBuf::from(req_str("path")?);
            let id = req_str("id")?;
            let dir = resolve_project_dir(&p);
            let req = service
                .inbox_get(&dir, &id)
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(req).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "inbox_reply" => {
            let p = PathBuf::from(req_str("path")?);
            let id = req_str("id")?;
            let action = req_str("action")?.to_ascii_lowercase();
            let dir = resolve_project_dir(&p);
            let updated = match action.as_str() {
                "claim" => service.inbox_claim(&dir, &id),
                "ask" => {
                    let questions: Vec<InboxQuestion> =
                        if let Some(q_val) = args.get("questions").cloned() {
                            serde_json::from_value(q_val).map_err(|e| {
                                EditToolError::msg(format!("invalid `questions` array: {e}"))
                            })?
                        } else if let Some(prompt) = args.get("prompt").and_then(Value::as_str) {
                            vec![InboxQuestion {
                                id: "q1".to_owned(),
                                prompt: prompt.to_owned(),
                                options: Vec::new(),
                            }]
                        } else {
                            return Err(EditToolError::msg(
                                "inbox_reply(action=ask) requires `questions` array or `prompt`",
                            ));
                        };
                    service.inbox_ask(&dir, &id, questions)
                }
                "answer" => {
                    let a_val = args.get("answers").cloned().ok_or_else(|| {
                        EditToolError::msg("inbox_reply(action=answer) requires `answers` array")
                    })?;
                    let answers: Vec<InboxAnswer> = serde_json::from_value(a_val)
                        .map_err(|e| EditToolError::msg(format!("invalid `answers`: {e}")))?;
                    service.inbox_answer(&dir, &id, answers)
                }
                "done" => {
                    let summary = args
                        .get("summary")
                        .and_then(Value::as_str)
                        .unwrap_or("Completed");
                    service.inbox_complete(&dir, &id, summary)
                }
                other => {
                    return Err(EditToolError::msg(format!(
                        "unsupported inbox_reply action '{other}' (expected claim|ask|done)"
                    )));
                }
            }
            .map_err(EditToolError::from_service)?;
            serde_json::to_value(updated).map_err(|e| EditToolError::msg(e.to_string()))
        }
        "export_artifact" => {
            let p = PathBuf::from(req_str("path")?);
            let fmt = req_str("format")?
                .trim()
                .to_ascii_lowercase()
                .replace('-', "_");
            let out = PathBuf::from(req_str("out")?);
            let width = opt_u32("width");
            let height = opt_u32("height");
            let override_size = match (width, height) {
                (Some(w), Some(h)) => Some((w, h)),
                _ => None,
            };

            let target = match fmt.as_str() {
                "mp4" => ExportTarget::Mp4 {
                    codec: match args.get("codec").and_then(Value::as_str) {
                        Some(c) => parse_codec(c).map_err(EditToolError::msg)?,
                        None => VideoCodec::AutoH264,
                    },
                    speed: match args.get("speed").and_then(Value::as_str) {
                        Some(s) => parse_speed(s).map_err(EditToolError::msg)?,
                        None => EncodeSpeed::Fast,
                    },
                    bitrate_kbps: opt_u32("bitrate_kbps").unwrap_or(18_000),
                    start_sec: args.get("start_sec").and_then(Value::as_f64),
                    end_sec: args.get("end_sec").and_then(Value::as_f64),
                    width,
                    height,
                },
                "glb" => ExportTarget::Glb {
                    generate_blender_py: args
                        .get("generate_blender_py")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    render_engine: args
                        .get("render_engine")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                },
                "blender_py" => ExportTarget::BlenderPy {
                    glb_filename: args
                        .get("glb_filename")
                        .and_then(Value::as_str)
                        .unwrap_or("model.glb")
                        .to_owned(),
                    render_engine: args
                        .get("render_engine")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                },
                "midi" => ExportTarget::Midi,
                "stems" => ExportTarget::Stems,
                "wav" => ExportTarget::Wav,
                "fcpxml" => ExportTarget::Fcpxml,
                "otio" => ExportTarget::Otio,
                other => {
                    return Err(EditToolError::msg(format!(
                        "unsupported format '{other}' (expected mp4|glb|blender_py|midi|stems|wav|fcpxml|otio)"
                    )));
                }
            };

            service
                .open(&p, override_size)
                .map_err(EditToolError::from_service)?;
            let res = service
                .export(ExportRequest {
                    output_path: out,
                    target,
                })
                .map_err(EditToolError::from_service)?;
            serde_json::to_value(res).map_err(|e| EditToolError::msg(e.to_string()))
        }
        _ => Err(EditToolError::msg(format!("unknown tool `{name}`"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_tool_catalog_has_exact_15_tools_and_fits_strictly_under_4096_bytes() {
        let resp = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": { "tools": tool_catalog() }
        });
        let raw = resp.to_string();
        let tools = resp["result"]["tools"].as_array().expect("tools array");
        assert_eq!(tools.len(), 15, "expected exactly 15 compact MCP tools");
        assert!(
            raw.len() < 4096,
            "raw tools/list JSON-RPC line must be < 4,096 bytes, got {} bytes",
            raw.len()
        );
    }
}
