//! Modular production CLI subcommand handlers routed 100% through `vmotion-service`.

use crate::args::{
    flag_val, flag_val_any, has_flag, parse_bitrate_kbps, parse_codec, parse_inbox_status,
    parse_opt_f64, parse_opt_u32, parse_opt_u64, parse_size, parse_speed, parse_time_range,
    positional_args, resolve_project_dir,
};
use crate::preview;
use crate::templates::init_starter_project;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use vmotion_media::{EncodeSpeed, VideoCodec};
use vmotion_project::{DiagnosticSeverity, ValidationDiagnostic, ValidationReport, schema_guide_for_topic};
use vmotion_service::{
    EditActor, ExportRequest, ExportTarget, InboxAnswer, InboxQuestion, InboxQuestionOption,
    UnifiedProjectService, normalize_slash_path,
};

/// Print compact CLI usage guide.
pub(crate) fn print_usage(to_stderr: bool) {
    let usage = format!(
        "vmotion {} — Programmable PV, AI NLE, AI Music & AI 3D Workstation\n\n\
         USAGE:\n  \
           vmotion --version | -V\n  \
           vmotion --help | -h\n  \
           vmotion doctor\n  \
           vmotion init <path> [--template tsx-pv|nle-edit|music-pv|model3d|geometry|antibody|edit|glass] [--clips a.mp4,b.mp4]\n  \
           vmotion validate <project>\n  \
           vmotion inspect <project>\n  \
           vmotion probe <media> [--cuts] [--beats]\n  \
           vmotion sample <project> -o <sheet.png> [--frames N | --every-section | --beats] [--cols N]\n  \
           vmotion snapshot <project> -o <frame.png> [--time SEC | --frame N | --contact-sheet N] [--width W --height H]\n  \
           vmotion audit <project> [--samples N] [--width W --height H]\n  \
           vmotion diff <proj_a> [<proj_b>] [--time SEC | --frame N] -o <diff.png> [--width W --height H]\n  \
           vmotion writeback <project> [--apply] [--items id1,id2]\n  \
           vmotion inbox <project> <list|get|claim|ask|answer|done|reply> [...]\n  \
           vmotion export <project> --format <mp4|glb|blender-py|midi|stems|wav|fcpxml|otio> -o <path> [options]\n  \
           vmotion render <project> -o <out.mp4> [--codec h264|hevc|av1|x264] [--speed fast|balanced|quality] [--bitrate 18M] [--range START..END] [--width W --height H]\n  \
           vmotion studio [project]\n  \
           vmotion preview <project>\n  \
           vmotion schema [--topic overview|tsx|nle|music|model3d]\n  \
           vmotion mcp",
        env!("CARGO_PKG_VERSION")
    );
    if to_stderr {
        eprintln!("{usage}");
    } else {
        println!("{usage}");
    }
}

/// `vmotion doctor`
pub(crate) fn cmd_doctor(service: &UnifiedProjectService) -> Result<(), Box<dyn std::error::Error>> {
    let report = service.doctor();
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

/// `vmotion schema [--topic overview|tsx|nle|music|model3d]`
pub(crate) fn cmd_schema(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let topic = flag_val_any(args, &["--topic", "-t"])
        .or_else(|| positional_args(args, &["--topic", "-t"]).into_iter().next())
        .unwrap_or_else(|| "overview".to_owned());
    let guide = schema_guide_for_topic(&topic);
    println!("{}", serde_json::to_string_pretty(&guide)?);
    Ok(())
}

/// `vmotion init <path> [--template ...] [--clips ...]`
pub(crate) fn cmd_init(
    service: &UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let pos = positional_args(args, &["--template", "-t", "--clips"]);
    let target = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion init <path> [--template tsx-pv|nle-edit|music-pv|model3d|geometry|antibody|edit|glass] [--clips a.mp4,b.mp4]")?,
    );
    let tpl = flag_val_any(args, &["--template", "-t"]);
    let clips: Vec<String> = flag_val(args, "--clips")
        .map(|s| {
            s.split(',')
                .map(|x| x.trim().to_owned())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let (saved, canonical_tpl, report) =
        init_starter_project(service, &target, tpl.as_deref(), &clips)?;
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "path": normalize_slash_path(&saved),
            "template": canonical_tpl,
            "validation": report,
        }))?
    );
    Ok(())
}

/// `vmotion validate <project>` (exits with code 2 on invalid project).
pub(crate) fn cmd_validate(
    service: &UnifiedProjectService,
    args: &[String],
) -> Result<i32, Box<dyn std::error::Error>> {
    let pos = positional_args(args, &[]);
    let proj = PathBuf::from(pos.first().ok_or("usage: vmotion validate <project>")?);
    let report = match service.validate_path(&proj) {
        Ok(rep) => rep,
        Err(err) => ValidationReport {
            valid: false,
            total_frames: 0,
            active_layers: 0,
            diagnostics: vec![ValidationDiagnostic {
                severity: DiagnosticSeverity::Error,
                code: "load_error".to_owned(),
                message: err.to_string(),
                path: normalize_slash_path(&proj),
            }],
        },
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(if report.valid { 0 } else { 2 })
}

/// `vmotion inspect <project>`
pub(crate) fn cmd_inspect(
    service: &mut UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let pos = positional_args(args, &[]);
    let proj = PathBuf::from(pos.first().ok_or("usage: vmotion inspect <project>")?);
    service.open(&proj, None)?;
    let summary = service.context_summary()?;
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}

/// `vmotion probe <media> [--cuts] [--beats]`
pub(crate) fn cmd_probe(
    service: &UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let pos = positional_args(args, &[]);
    let media = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion probe <media> [--cuts] [--beats]")?,
    );
    let detect_cuts = has_flag(args, "--cuts");
    let detect_beats = has_flag(args, "--beats");
    let report = service.probe_media(&media, detect_cuts, detect_beats)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

/// `vmotion sample <project> (--out|-o) <sheet.png> [--frames N | --every-section | --beats] [--cols N]`
pub(crate) fn cmd_sample(
    service: &mut UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let value_flags = [
        "--out",
        "-o",
        "--frames",
        "--cols",
        "--tile-width",
        "--tile-height",
    ];
    let pos = positional_args(args, &value_flags);
    let proj = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion sample <project> --out <sheet.png> [--frames N | --every-section | --beats] [--cols N]")?,
    );
    let out = PathBuf::from(
        flag_val_any(args, &["--out", "-o"]).unwrap_or_else(|| "contact-sheet.png".to_owned()),
    );
    let cols = parse_opt_u32(args, "--cols")?.unwrap_or(4).clamp(1, 8);
    let tile_width = parse_opt_u32(args, "--tile-width")?.unwrap_or(480);
    let tile_height = parse_opt_u32(args, "--tile-height")?.unwrap_or(270);
    let explicit_frames = parse_opt_u32(args, "--frames")?;
    let every_section = has_flag(args, "--every-section");
    let beats_mode = has_flag(args, "--beats");

    let sess = service.open(&proj, None)?;
    let count = if let Some(n) = explicit_frames {
        n.clamp(2, 24)
    } else if beats_mode {
        let peaks = sess.active().beat_peaks().len();
        if peaks >= 2 {
            (peaks as u32).clamp(2, 16)
        } else {
            8
        }
    } else if every_section {
        let dur_bins = sess.active().duration_sec().ceil() as u32;
        dur_bins.max(cols).clamp(4, 12)
    } else {
        8
    };

    let res = service.export(ExportRequest {
        output_path: out,
        target: ExportTarget::ContactSheet {
            count,
            cols,
            tile_width,
            tile_height,
        },
    })?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

/// `vmotion snapshot <project> (--out|-o) <frame.png> [--time SEC | --frame N | --contact-sheet N] [--width W --height H]`
pub(crate) fn cmd_snapshot(
    service: &mut UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let value_flags = [
        "--out",
        "-o",
        "--time",
        "--frame",
        "--contact-sheet",
        "--cols",
        "--width",
        "--height",
    ];
    let pos = positional_args(args, &value_flags);
    let proj = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion snapshot <project> --out <frame.png> [--time SEC | --frame N | --contact-sheet N] [--width W --height H]")?,
    );
    let out = PathBuf::from(
        flag_val_any(args, &["--out", "-o"]).unwrap_or_else(|| "snapshot.png".to_owned()),
    );
    let time_sec = parse_opt_f64(args, "--time")?;
    let frame = parse_opt_u64(args, "--frame")?;
    let cs = parse_opt_u32(args, "--contact-sheet")?;
    let width = parse_opt_u32(args, "--width")?;
    let height = parse_opt_u32(args, "--height")?;
    let override_size = match (width, height) {
        (Some(w), Some(h)) => Some((w, h)),
        _ => None,
    };

    service.open(&proj, override_size)?;
    let target = if let Some(n) = cs.filter(|&v| v > 1) {
        let cols = parse_opt_u32(args, "--cols")?
            .unwrap_or_else(|| if n >= 8 { 4 } else { n.min(4) })
            .clamp(1, 8);
        ExportTarget::ContactSheet {
            count: n.clamp(2, 24),
            cols,
            tile_width: 480,
            tile_height: 270,
        }
    } else {
        ExportTarget::Snapshot {
            time_sec,
            frame,
            width,
            height,
        }
    };

    let res = service.export(ExportRequest {
        output_path: out,
        target,
    })?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

/// `vmotion audit <project> [--samples N] [--width W --height H]`
pub(crate) fn cmd_audit(
    service: &mut UnifiedProjectService,
    args: &[String],
) -> Result<i32, Box<dyn std::error::Error>> {
    let pos = positional_args(args, &["--samples", "--width", "--height"]);
    let proj = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion audit <project> [--samples N]")?,
    );
    let samples = parse_opt_u32(args, "--samples")?.unwrap_or(6).clamp(1, 24) as usize;
    let size = parse_size(args);
    service.open(&proj, size)?;
    let report = service.audit(samples)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(if report.passed { 0 } else { 2 })
}

/// `vmotion diff <proj_a> [<proj_b>] [--time SEC | --frame N] (--out|-o) <diff.png>`
pub(crate) fn cmd_diff(
    service: &mut UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let value_flags = [
        "--time",
        "--frame",
        "--out",
        "-o",
        "--baseline",
        "--width",
        "--height",
    ];
    let pos = positional_args(args, &value_flags);
    let proj_a = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion diff <proj_a> <proj_b> --time SEC --out <diff.png>")?,
    );
    let proj_b = if let Some(b) = pos.get(1) {
        PathBuf::from(b)
    } else if let Some(base) = flag_val(args, "--baseline") {
        PathBuf::from(base)
    } else {
        proj_a.clone()
    };
    let out = PathBuf::from(
        flag_val_any(args, &["--out", "-o"]).unwrap_or_else(|| "diff.png".to_owned()),
    );
    let size = parse_size(args);
    let time_sec = if let Some(t) = parse_opt_f64(args, "--time")? {
        t
    } else if let Some(f) = parse_opt_u64(args, "--frame")? {
        let sess = service.open(&proj_a, size)?;
        sess.active().fps().frame_to_seconds(f)
    } else {
        0.0
    };

    let report = service.diff_project_paths(&proj_a, &proj_b, time_sec, &out, size)?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

/// `vmotion writeback <project> [--apply] [--items id1,id2]`
pub(crate) fn cmd_writeback(
    service: &mut UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let pos = positional_args(args, &["--items"]);
    let proj = PathBuf::from(
        pos.first()
            .ok_or("usage: vmotion writeback <project> [--apply]")?,
    );
    let apply = has_flag(args, "--apply");
    let items: Option<Vec<String>> = flag_val(args, "--items").map(|raw| {
        raw.split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect()
    });

    service.open(&proj, None)?;
    if apply {
        let report = service.apply_writeback(EditActor::Human, items.as_deref())?;
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let plan = service.plan_writeback()?;
        println!("{}", serde_json::to_string_pretty(&plan)?);
    }
    Ok(())
}

/// `vmotion inbox <project> <list|get|claim|ask|answer|done|reply> [...]`
///
/// Also supports `vmotion inbox <list|get|claim|ask|answer|done|reply> <project> [...]`.
pub(crate) fn cmd_inbox(
    service: &UnifiedProjectService,
    args: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    let value_flags = [
        "--status",
        "--id",
        "--action",
        "--prompt",
        "--question-id",
        "--options",
        "--questions-json",
        "--answer",
        "--answers-json",
        "--summary",
    ];
    let pos = positional_args(args, &value_flags);
    if pos.len() < 2 {
        return Err("usage: vmotion inbox <project> <list|get|claim|ask|answer|done> [...]".into());
    }

    let is_action = |s: &str| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "list" | "get" | "claim" | "ask" | "answer" | "done" | "reply"
        )
    };

    let (proj_str, action, rest_pos) = if is_action(&pos[0]) && !is_action(&pos[1]) {
        (pos[1].as_str(), pos[0].to_ascii_lowercase(), &pos[2..])
    } else {
        (pos[0].as_str(), pos[1].to_ascii_lowercase(), &pos[2..])
    };
    let project_dir = resolve_project_dir(Path::new(proj_str));

    let req_id = || -> Result<String, String> {
        flag_val(args, "--id")
            .or_else(|| rest_pos.first().cloned())
            .ok_or_else(|| format!("usage: vmotion inbox <project> {action} <request_id>"))
    };

    let effective_action = if action == "reply" {
        flag_val(args, "--action")
            .ok_or("inbox reply requires --action claim|ask|answer|done")?
            .to_ascii_lowercase()
    } else {
        action.clone()
    };

    match effective_action.as_str() {
        "list" => {
            let status = match flag_val(args, "--status") {
                Some(s) => Some(parse_inbox_status(&s)?),
                None => None,
            };
            let list = service.inbox_list(&project_dir, status)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "count": list.len(), "requests": list }))?
            );
        }
        "get" => {
            let id = req_id()?;
            let req = service.inbox_get(&project_dir, &id)?;
            println!("{}", serde_json::to_string_pretty(&req)?);
        }
        "claim" => {
            let id = req_id()?;
            let req = service.inbox_claim(&project_dir, &id)?;
            println!("{}", serde_json::to_string_pretty(&req)?);
        }
        "ask" => {
            let id = req_id()?;
            let questions: Vec<InboxQuestion> = if let Some(raw_json) =
                flag_val(args, "--questions-json")
            {
                serde_json::from_str(&raw_json)?
            } else {
                let prompt = flag_val(args, "--prompt")
                    .or_else(|| rest_pos.get(1).cloned())
                    .ok_or("inbox ask requires --prompt <text> or --questions-json <json>")?;
                let qid = flag_val(args, "--question-id").unwrap_or_else(|| "q1".to_owned());
                let options: Vec<InboxQuestionOption> = flag_val(args, "--options")
                    .map(|raw| {
                        raw.split(',')
                            .enumerate()
                            .filter_map(|(i, item)| {
                                let t = item.trim();
                                if t.is_empty() {
                                    return None;
                                }
                                let (oid, label) = match t.split_once(':') {
                                    Some((k, v)) => (k.trim().to_owned(), v.trim().to_owned()),
                                    None => (format!("opt{}", i + 1), t.to_owned()),
                                };
                                Some(InboxQuestionOption { id: oid, label })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                vec![InboxQuestion {
                    id: qid,
                    prompt,
                    options,
                }]
            };
            let req = service.inbox_ask(&project_dir, &id, questions)?;
            println!("{}", serde_json::to_string_pretty(&req)?);
        }
        "answer" => {
            let id = req_id()?;
            let answers: Vec<InboxAnswer> = if let Some(raw_json) = flag_val(args, "--answers-json")
            {
                serde_json::from_str(&raw_json)?
            } else {
                let question_id =
                    flag_val(args, "--question-id").unwrap_or_else(|| "q1".to_owned());
                let answer = flag_val(args, "--answer")
                    .or_else(|| rest_pos.get(1).cloned())
                    .ok_or("inbox answer requires --answer <text> or --answers-json <json>")?;
                vec![InboxAnswer {
                    question_id,
                    answer,
                    answered_at_ms: 0,
                }]
            };
            let req = service.inbox_answer(&project_dir, &id, answers)?;
            println!("{}", serde_json::to_string_pretty(&req)?);
        }
        "done" => {
            let id = req_id()?;
            let summary = flag_val(args, "--summary")
                .or_else(|| rest_pos.get(1).cloned())
                .unwrap_or_else(|| "Completed".to_owned());
            let req = service.inbox_complete(&project_dir, &id, summary)?;
            println!("{}", serde_json::to_string_pretty(&req)?);
        }
        other => {
            return Err(format!(
                "unsupported inbox action '{other}' (expected list|get|claim|ask|answer|done)"
            )
            .into());
        }
    }
    Ok(())
}

/// `vmotion export` and `vmotion render` unified handler.
pub(crate) fn cmd_export(
    service: &mut UnifiedProjectService,
    args: &[String],
    forced_format: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    let value_flags = [
        "--format",
        "-f",
        "--out",
        "-o",
        "--codec",
        "--speed",
        "--bitrate",
        "--range",
        "--width",
        "--height",
        "--glb",
        "--engine",
    ];
    let pos = positional_args(args, &value_flags);
    let proj = PathBuf::from(pos.first().ok_or(if forced_format.is_some() {
        "usage: vmotion render <project> --out <out.mp4> [--codec ...] [--speed ...] [--bitrate ...] [--range START..END] [--width W --height H]"
    } else {
        "usage: vmotion export <project> --format <mp4|glb|blender-py|midi|stems|wav|fcpxml|otio> --out <path>"
    })?);

    let format = forced_format
        .map(ToOwned::to_owned)
        .or_else(|| flag_val_any(args, &["--format", "-f"]))
        .ok_or("export requires --format <mp4|glb|blender-py|midi|stems|wav|fcpxml|otio>")?;

    let fmt_norm = format.trim().to_ascii_lowercase().replace('-', "_");
    let default_out = match fmt_norm.as_str() {
        "mp4" => "output.mp4",
        "glb" => "model.glb",
        "blender_py" => "import_to_blender.py",
        "midi" => "song.mid",
        "stems" => "stems",
        "wav" => "master.wav",
        "fcpxml" => "timeline.fcpxml",
        "otio" => "timeline.otio",
        _ => "output.bin",
    };
    let out = PathBuf::from(
        flag_val_any(args, &["--out", "-o"]).unwrap_or_else(|| default_out.to_owned()),
    );

    let width = parse_opt_u32(args, "--width")?;
    let height = parse_opt_u32(args, "--height")?;
    let override_size = match (width, height) {
        (Some(w), Some(h)) => Some((w, h)),
        _ => None,
    };

    let target = match fmt_norm.as_str() {
        "mp4" => {
            let codec = match flag_val(args, "--codec") {
                Some(raw) => parse_codec(&raw)?,
                None => VideoCodec::AutoH264,
            };
            let speed = match flag_val(args, "--speed") {
                Some(raw) => parse_speed(&raw)?,
                None => EncodeSpeed::Fast,
            };
            let bitrate_kbps = match flag_val(args, "--bitrate") {
                Some(raw) => parse_bitrate_kbps(&raw)?,
                None => 18_000,
            };
            let (start_sec, end_sec) = match flag_val(args, "--range") {
                Some(raw) => parse_time_range(&raw)?,
                None => (None, None),
            };
            ExportTarget::Mp4 {
                codec,
                speed,
                bitrate_kbps,
                start_sec,
                end_sec,
                width,
                height,
            }
        }
        "glb" => ExportTarget::Glb {
            generate_blender_py: has_flag(args, "--blender-py"),
            render_engine: flag_val(args, "--engine"),
        },
        "blender_py" => ExportTarget::BlenderPy {
            glb_filename: flag_val(args, "--glb").unwrap_or_else(|| "model.glb".to_owned()),
            render_engine: flag_val(args, "--engine"),
        },
        "midi" => ExportTarget::Midi,
        "stems" => ExportTarget::Stems,
        "wav" => ExportTarget::Wav,
        "fcpxml" => ExportTarget::Fcpxml,
        "otio" => ExportTarget::Otio,
        other => {
            return Err(format!(
                "unsupported export format '{other}' (expected mp4|glb|blender-py|midi|stems|wav|fcpxml|otio)"
            )
            .into());
        }
    };

    service.open(&proj, override_size)?;
    let res = service.export(ExportRequest {
        output_path: out,
        target,
    })?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

/// `vmotion studio [project]` — launch sibling `vmotion-studio` executable, falling back cleanly
/// to `vmotion preview <project>` if `vmotion-studio` is not built yet.
pub(crate) fn cmd_studio(args: &[String]) -> Result<i32, Box<dyn std::error::Error>> {
    let exe_name = if cfg!(windows) {
        "vmotion-studio.exe"
    } else {
        "vmotion-studio"
    };

    if let Ok(cur_exe) = std::env::current_exe()
        && let Some(dir) = cur_exe.parent()
    {
        let sibling = dir.join(exe_name);
        if sibling.is_file() {
            let status = Command::new(&sibling).args(args).status()?;
            return Ok(status.code().unwrap_or(0));
        }
    }

    if let Some(proj) = args.first() {
        eprintln!(
            "[vmotion] Sibling `{exe_name}` not found next to CLI binary; falling back to native `vmotion preview`."
        );
        preview::run_preview_window(PathBuf::from(proj))?;
        return Ok(0);
    }

    Err(format!(
        "`{exe_name}` was not found next to `vmotion`; build `vmotion-studio` or pass a project path (`vmotion studio <project>`) to fall back to `preview`."
    )
    .into())
}
