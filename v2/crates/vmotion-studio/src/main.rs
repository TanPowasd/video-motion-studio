#![deny(missing_docs)]
//! `vmotion-studio` executable entrypoint (`winit` + zero-copy `wgpu` + `wry` WebView2 + `cpal`).

use std::process::ExitCode;
use tracing_subscriber::EnvFilter;
use vmotion_studio::{CRATE_VERSION, StudioCliArgs, run_studio};

fn print_usage() {
    println!("Vmotion Studio v{CRATE_VERSION} — Hybrid Native Desktop Workstation");
    println!();
    println!("USAGE:");
    println!("  vmotion-studio [project_path] [--smoke-test] [--screenshot <out.png>]");
    println!();
    println!("OPTIONS:");
    println!("  --smoke-test             Launch live window + wgpu + WebView2, run IPC self-test, exit 0");
    println!("  --screenshot <out.png>   Save rendered viewport PNG during --smoke-test");
    println!("  -V, --version            Print version");
    println!("  -h, --help               Print this help");
}

fn main() -> ExitCode {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("warn,fontdb=error")),
        )
        .try_init();

    let args = match StudioCliArgs::parse_from_iter(std::env::args().skip(1)) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::from(2);
        }
    };

    if args.show_help {
        print_usage();
        return ExitCode::SUCCESS;
    }
    if args.show_version {
        println!("vmotion-studio {CRATE_VERSION}");
        return ExitCode::SUCCESS;
    }

    match run_studio(args) {
        Ok(Some(summary)) => {
            if let Ok(pretty) = serde_json::to_string_pretty(&summary) {
                println!("{pretty}");
            }
            if summary.ok {
                ExitCode::SUCCESS
            } else {
                eprintln!("smoke-test checks failed");
                ExitCode::FAILURE
            }
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
