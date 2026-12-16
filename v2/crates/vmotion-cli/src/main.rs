//! Native `vmotion` CLI, Compact Stdio MCP Server, and Live Interactive Preview Window.
//!
//! Commands:
//!   vmotion init <project.vmotion.json> [--template geometry|antibody|edit|glass] [--clips a.mp4,b.mp4]
//!   vmotion validate <project.vmotion.json>
//!   vmotion probe <media_file> [--cuts] [--beats]
//!   vmotion snapshot <project.vmotion.json> --out <out.png> [--time 1.5 | --frame 90 | --contact-sheet 12]
//!   vmotion render <project.vmotion.json> --out <out.mp4> [--speed fast|balanced|quality] [--width W --height H]
//!   vmotion preview <project.vmotion.json>
//!   vmotion schema
//!   vmotion mcp

mod mcp;
mod ops;
mod preview;

use ops::ProjectService;
use std::path::PathBuf;
use vmotion_media::EncodeSpeed;
use vmotion_project::compact_schema_guide;

fn flag_val(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn parse_size(args: &[String]) -> Option<(u32, u32)> {
    let w: u32 = flag_val(args, "--width")?.parse().ok()?;
    let h: u32 = flag_val(args, "--height")?.parse().ok()?;
    Some((w, h))
}

fn print_usage() {
    eprintln!(
        "Vmotion v2 CLI — Programmable PV & AI Video Editing Workstation\n\n\
         USAGE:\n  \
           vmotion init <project.vmotion.json> [--template geometry|antibody|edit|glass] [--clips a.mp4,b.mp4]\n  \
           vmotion validate <project.vmotion.json>\n  \
           vmotion probe <media_file> [--cuts] [--beats]\n  \
           vmotion snapshot <project.vmotion.json> --out <out.png> [--time SEC | --frame N | --contact-sheet N]\n  \
           vmotion render <project.vmotion.json> --out <out.mp4> [--speed fast|balanced|quality] [--width W --height H]\n  \
           vmotion preview <project.vmotion.json>\n  \
           vmotion schema\n  \
           vmotion mcp"
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let Some(cmd) = args.get(1).map(String::as_str) else {
        print_usage();
        return Ok(());
    };

    if cmd == "mcp" {
        return mcp::run_stdio_mcp();
    }
    if cmd == "schema" {
        println!("{}", serde_json::to_string_pretty(&compact_schema_guide())?);
        return Ok(());
    }
    if cmd == "preview" {
        let proj = PathBuf::from(
            args.get(2)
                .ok_or("usage: vmotion preview <project.vmotion.json>")?,
        );
        return preview::run_preview_window(proj);
    }

    let mut service = ProjectService::new();
    match cmd {
        "init" => {
            let proj = PathBuf::from(
                args.get(2)
                    .ok_or("usage: vmotion init <project.vmotion.json>")?,
            );
            let tpl = flag_val(&args, "--template").unwrap_or_else(|| "antibody".into());
            let clips: Vec<String> = flag_val(&args, "--clips")
                .map(|s| {
                    s.split(',')
                        .map(|x| x.trim().to_owned())
                        .filter(|x| !x.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let (saved, report) = service.init_project(&proj, &tpl, &clips)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "path": saved.to_string_lossy().replace('\\', "/"),
                    "validation": report
                }))?
            );
        }
        "validate" => {
            let proj = PathBuf::from(
                args.get(2)
                    .ok_or("usage: vmotion validate <project.vmotion.json>")?,
            );
            let report = service.validate_file(&proj)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.valid {
                std::process::exit(2);
            }
        }
        "probe" => {
            let media = PathBuf::from(
                args.get(2)
                    .ok_or("usage: vmotion probe <media_file> [--cuts] [--beats]")?,
            );
            let res =
                service.probe_media(&media, has_flag(&args, "--cuts"), has_flag(&args, "--beats"))?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        "snapshot" => {
            let proj = PathBuf::from(
                args.get(2)
                    .ok_or("usage: vmotion snapshot <project.vmotion.json> --out <out.png>")?,
            );
            let out = PathBuf::from(
                flag_val(&args, "--out").unwrap_or_else(|| "snapshot.png".into()),
            );
            let time_sec = flag_val(&args, "--time").and_then(|s| s.parse::<f64>().ok());
            let frame_idx = flag_val(&args, "--frame").and_then(|s| s.parse::<u64>().ok());
            let cs = flag_val(&args, "--contact-sheet").and_then(|s| s.parse::<u64>().ok());
            let res = service.snapshot(&proj, &out, time_sec, frame_idx, cs, parse_size(&args))?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        "render" => {
            let proj = PathBuf::from(
                args.get(2)
                    .ok_or("usage: vmotion render <project.vmotion.json> --out <out.mp4>")?,
            );
            let out = PathBuf::from(
                flag_val(&args, "--out").unwrap_or_else(|| "output.mp4".into()),
            );
            let speed = match flag_val(&args, "--speed").as_deref() {
                Some("balanced") => EncodeSpeed::Balanced,
                Some("quality") => EncodeSpeed::Quality,
                _ => EncodeSpeed::Fast,
            };
            let res = service.render_video(&proj, &out, speed, parse_size(&args))?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }
        _ => {
            print_usage();
            std::process::exit(1);
        }
    }

    Ok(())
}
