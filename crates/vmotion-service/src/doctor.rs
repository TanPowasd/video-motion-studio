//! Host environment diagnostics (`doctor_report`) covering GPU/DXR, FFmpeg/hardware encoders,
//! bundled/system fonts, Python availability, and Microsoft Edge WebView2 runtime detection.

use crate::journal::normalize_slash_path;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use vmotion_assets::TextEngine;
use vmotion_gpu::{AdapterReport, GpuContext, GpuPreference};
use vmotion_media::{MediaEnvReport, probe_media_environment};
use vmotion_runtime::find_python_executable;

/// Font environment diagnostics reported by [`doctor_report`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontDoctorReport {
    /// Resolved `<exe_dir>/fonts/` directory if present.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundled_dir: Option<String>,
    /// Number of bundled `.ttf`/`.otf`/`.ttc` files found in `<exe_dir>/fonts/`.
    pub bundled_font_files: usize,
    /// Whether at least one CJK-capable sans/serif font family was discovered.
    pub has_cjk_font: bool,
    /// Whether at least one monospace font family was discovered.
    pub has_mono_font: bool,
}

/// Complete host environment report for `vmotion doctor` and Studio preflight checks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    /// Vmotion workspace crate version.
    pub version: String,
    /// Selected GPU hardware adapter metadata (if initialized successfully).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<AdapterReport>,
    /// Error message if GPU initialization failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_error: Option<String>,
    /// Whether hardware ray tracing (`EXPERIMENTAL_RAY_QUERY` / DXR 1.1) is supported.
    pub supports_dxr: bool,
    /// Resolved FFmpeg/FFprobe toolchain and hardware-verified usable encoders.
    pub media: MediaEnvReport,
    /// Bundled and OS font discovery summary.
    pub fonts: FontDoctorReport,
    /// Whether a Python interpreter is available for `<PythonLayer>`.
    pub python_available: bool,
    /// Resolved Python executable path if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub python_path: Option<String>,
    /// Whether Microsoft Edge WebView2 Runtime is available (for Studio & `<WebLayer>`).
    pub webview2_available: bool,
    /// Additional detail on WebView2 availability.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub webview2_detail: Option<String>,
}

/// Probe host GPU/DXR, FFmpeg/hardware encoders, bundled/system fonts, Python, and WebView2.
pub fn doctor_report() -> DoctorReport {
    let (gpu, gpu_error) = match GpuContext::new(GpuPreference::HighPerformance) {
        Ok(ctx) => (Some(ctx.report), None),
        Err(err) => (None, Some(err.to_string())),
    };
    let supports_dxr = gpu.as_ref().is_some_and(|g| g.supports_ray_query);
    let media = probe_media_environment();
    let fonts = probe_fonts();

    let python = find_python_executable();
    let python_available = python.is_some();
    let python_path = python.map(|p| normalize_slash_path(&p));

    let (webview2_available, webview2_detail) = probe_webview2();

    DoctorReport {
        version: crate::CRATE_VERSION.to_owned(),
        gpu,
        gpu_error,
        supports_dxr,
        media,
        fonts,
        python_available,
        python_path,
        webview2_available,
        webview2_detail,
    }
}

fn probe_fonts() -> FontDoctorReport {
    let text = TextEngine::new();
    let bundled_dir_path = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("fonts")))
        .filter(|d| d.is_dir());

    let bundled_font_files = bundled_dir_path
        .as_ref()
        .map(|d| count_font_files(d))
        .unwrap_or(0);

    let has_cjk_font = [
        "Noto Sans CJK SC",
        "Noto Sans SC",
        "Microsoft YaHei",
        "SimHei",
        "PingFang SC",
        "Hiragino Sans GB",
        "Source Han Sans SC",
        "DengXian",
        "Yu Gothic",
    ]
    .iter()
    .any(|name| text.has_font_family(name));

    let has_mono_font = [
        "Cascadia Mono",
        "Cascadia Code",
        "JetBrains Mono",
        "Consolas",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Menlo",
    ]
    .iter()
    .any(|name| text.has_font_family(name));

    FontDoctorReport {
        bundled_dir: bundled_dir_path.map(|d| normalize_slash_path(&d)),
        bundled_font_files,
        has_cjk_font,
        has_mono_font,
    }
}

fn count_font_files(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0usize;
    for ent in entries.flatten() {
        let p = ent.path();
        if p.is_dir() {
            total += count_font_files(&p);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str())
            && matches!(ext.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")
        {
            total += 1;
        }
    }
    total
}

fn probe_webview2() -> (bool, Option<String>) {
    #[cfg(windows)]
    {
        let mut candidates: Vec<PathBuf> = Vec::new();
        for env_key in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(env_key) {
                candidates.push(
                    PathBuf::from(root)
                        .join("Microsoft")
                        .join("EdgeWebView")
                        .join("Application"),
                );
            }
        }
        for base in candidates {
            if base.is_dir()
                && let Ok(entries) = std::fs::read_dir(&base)
            {
                for ent in entries.flatten() {
                    let p = ent.path();
                    if p.is_dir() && p.join("msedgewebview2.exe").is_file() {
                        let ver = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("installed");
                        return (true, Some(format!("Microsoft Edge WebView2 {ver}")));
                    }
                }
            }
        }
        (
            false,
            Some("Microsoft Edge WebView2 Runtime not found".to_owned()),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = PathBuf::new();
        (
            false,
            Some("WebView2 is Windows-specific (use system WebKit on macOS/Linux)".to_owned()),
        )
    }
}
