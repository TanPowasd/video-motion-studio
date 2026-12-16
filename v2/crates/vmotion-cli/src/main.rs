#![deny(missing_docs)]
//! Production `vmotion` CLI, Compact 15-Tool Stdio MCP Server (`< 4KB` catalog),
//! and zero-readback `winit + wgpu + cpal` interactive live preview window.
//!
//! All project, audit, export, write-back, journal, inbox, and probing business logic routes
//! directly through Layer 3 [`vmotion_service::UnifiedProjectService`].

mod args;
mod commands;
mod edit_ops;
mod mcp;
mod preview;
mod templates;

use std::path::PathBuf;
use vmotion_service::UnifiedProjectService;

fn main() {
    match run() {
        Ok(0) => {}
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    }
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let Some(cmd) = args.get(1).map(String::as_str) else {
        commands::print_usage(false);
        return Ok(0);
    };
    let tail = &args[2..];

    match cmd {
        "--version" | "-V" => {
            println!("vmotion {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        "--help" | "-h" | "help" => {
            commands::print_usage(false);
            return Ok(0);
        }
        "mcp" => {
            mcp::run_stdio_mcp()?;
            return Ok(0);
        }
        "schema" => {
            commands::cmd_schema(tail)?;
            return Ok(0);
        }
        "studio" => {
            return commands::cmd_studio(tail);
        }
        "preview" => {
            let proj = PathBuf::from(tail.first().ok_or("usage: vmotion preview <project>")?);
            preview::run_preview_window(proj)?;
            return Ok(0);
        }
        _ => {}
    }

    let mut service = UnifiedProjectService::new();
    match cmd {
        "doctor" => {
            commands::cmd_doctor(&service)?;
            Ok(0)
        }
        "init" => {
            commands::cmd_init(&service, tail)?;
            Ok(0)
        }
        "validate" => commands::cmd_validate(&service, tail),
        "inspect" => {
            commands::cmd_inspect(&mut service, tail)?;
            Ok(0)
        }
        "probe" => {
            commands::cmd_probe(&service, tail)?;
            Ok(0)
        }
        "sample" => {
            commands::cmd_sample(&mut service, tail)?;
            Ok(0)
        }
        "snapshot" => {
            commands::cmd_snapshot(&mut service, tail)?;
            Ok(0)
        }
        "audit" => commands::cmd_audit(&mut service, tail),
        "diff" => {
            commands::cmd_diff(&mut service, tail)?;
            Ok(0)
        }
        "writeback" => {
            commands::cmd_writeback(&mut service, tail)?;
            Ok(0)
        }
        "inbox" => {
            commands::cmd_inbox(&service, tail)?;
            Ok(0)
        }
        "export" => {
            commands::cmd_export(&mut service, tail, None)?;
            Ok(0)
        }
        "render" => {
            commands::cmd_export(&mut service, tail, Some("mp4"))?;
            Ok(0)
        }
        _ => {
            commands::print_usage(true);
            Ok(1)
        }
    }
}
