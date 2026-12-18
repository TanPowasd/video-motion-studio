//! Native `winit 0.30` + Zero-Copy `wgpu` Swapchain + Transparent `wry` WebView2 desktop host,
//! including automated `--smoke-test [--screenshot <out.png>]` verification mode.

use crate::assets::{
    STUDIO_ENTRY_URL, STUDIO_PROTOCOL_SCHEME, serve_protocol_request_with_frame,
};
use crate::bridge::StudioBridge;
use crate::ipc_types::{HostEvent, IpcRequest, ViewportBounds};
use serde::Serialize;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use vmotion_service::normalize_slash_path;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};
#[cfg(target_os = "windows")]
use wry::WebViewBuilderExtWindows;
use wry::{WebContext, WebView, WebViewBuilder};

/// Parsed command-line options for `vmotion-studio`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StudioCliArgs {
    /// Optional project file or directory path to open on launch.
    pub project_path: Option<PathBuf>,
    /// Automated smoke-test verification mode (launches real window/GPU/WebView2, runs IPC checks, exits 0).
    pub smoke_test: bool,
    /// Optional PNG output path captured during `--smoke-test`.
    pub screenshot: Option<PathBuf>,
    /// Print CLI help and exit.
    pub show_help: bool,
    /// Print CLI version and exit.
    pub show_version: bool,
}

impl StudioCliArgs {
    /// Parse `vmotion-studio [project_path] [--smoke-test] [--screenshot <out.png>]`.
    pub fn parse_from_iter<I, S>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut out = Self::default();
        let mut iter = args.into_iter();
        while let Some(raw) = iter.next() {
            let arg = raw.as_ref();
            match arg {
                "-h" | "--help" => out.show_help = true,
                "-V" | "--version" => out.show_version = true,
                "--smoke-test" => out.smoke_test = true,
                "--screenshot" => {
                    let val = iter
                        .next()
                        .ok_or_else(|| "--screenshot requires an output PNG path".to_owned())?;
                    out.screenshot = Some(PathBuf::from(val.as_ref()));
                }
                flag if flag.starts_with("--screenshot=") => {
                    let val = flag.trim_start_matches("--screenshot=");
                    if val.is_empty() {
                        return Err("--screenshot= requires a non-empty path".to_owned());
                    }
                    out.screenshot = Some(PathBuf::from(val));
                }
                flag if flag.starts_with('-') => {
                    return Err(format!("unknown option '{flag}' (try --help)"));
                }
                positional => {
                    if out.project_path.is_none() {
                        out.project_path = Some(PathBuf::from(positional));
                    } else {
                        return Err(format!("unexpected extra positional argument '{positional}'"));
                    }
                }
            }
        }
        Ok(out)
    }
}

/// Structured JSON report emitted to stdout by `vmotion-studio --smoke-test`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeTestSummary {
    /// Overall pass indicator (`true` on exit 0).
    pub ok: bool,
    /// Execution mode tag (`"smoke_test"`).
    pub mode: String,
    /// Active GPU adapter name.
    pub adapter: String,
    /// Graphics backend (`Dx12`, `Vulkan`, `Metal`).
    pub backend: String,
    /// Installed OS WebView2 runtime version (if reported by `wry`).
    pub webview_version: Option<String>,
    /// Whether the embedded `studio-ui` React app completed live WebView2 IPC handshake (`get_state` / `viewport_bounds`).
    pub webview_ipc_handshake: bool,
    /// Physical `#viewport-slot` cutout bounds reported by `studio-ui`, if received.
    pub viewport_bounds: Option<ViewportBounds>,
    /// Number of live frames presented zero-copy onto the `wgpu::Surface`.
    pub frames_presented: u64,
    /// Results of automated IPC self-tests (`ready`, `transport_seek`, `run_visual_audit`).
    pub ipc_checks: SmokeIpcChecks,
    /// Verified midpoint bit-exact determinism drift (`0` = bit-exact).
    pub determinism_max_diff: Option<u32>,
    /// Optional captured PNG path when `--screenshot` was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenshot_path: Option<String>,
    /// Written PNG byte size when `--screenshot` was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenshot_bytes: Option<u64>,
    /// Total smoke-test elapsed wall time in milliseconds.
    pub elapsed_ms: u64,
}

/// Individual IPC self-test outcomes recorded during `--smoke-test`.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SmokeIpcChecks {
    /// `ready` / `get_state` succeeded.
    pub ready_ok: bool,
    /// `transport_seek` succeeded.
    pub seek_ok: bool,
    /// `run_visual_audit` succeeded.
    pub audit_ok: bool,
}

#[derive(Debug)]
enum StudioUserEvent {
    IpcMessage(String),
}

struct StudioDesktopApp {
    bridge: StudioBridge,
    proxy: EventLoopProxy<StudioUserEvent>,
    smoke_test: bool,
    screenshot_path: Option<PathBuf>,
    window: Option<Arc<Window>>,
    web_context: Option<WebContext>,
    webview: Option<WebView>,
    webview_ipc_seen: bool,
    webview_bounds_seen: bool,
    started_at: Instant,
    smoke_summary: Option<SmokeTestSummary>,
    fatal_error: Option<String>,
}

impl StudioDesktopApp {
    fn flush_host_events(&mut self) {
        let events = self.bridge.drain_events();
        let Some(wv) = self.webview.as_ref() else {
            return;
        };
        for ev in events {
            if let Ok(js) = ev.to_eval_js() {
                let _ = wv.evaluate_script(&js);
            }
        }
    }

    fn execute_smoke_gate(&mut self, event_loop: &ActiveEventLoop) {
        let mut checks = SmokeIpcChecks::default();
        let ready_resp = self.bridge.handle_ipc_request(IpcRequest {
            id: 900_001,
            method: "ready".to_owned(),
            params: json!({}),
        });
        checks.ready_ok = ready_resp.ok;

        let seek_resp = self.bridge.handle_ipc_request(IpcRequest {
            id: 900_002,
            method: "transport_seek".to_owned(),
            params: json!({ "frame": 15 }),
        });
        checks.seek_ok = seek_resp.ok;

        let audit_resp = self.bridge.handle_ipc_request(IpcRequest {
            id: 900_003,
            method: "run_visual_audit".to_owned(),
            params: json!({}),
        });
        checks.audit_ok = audit_resp.ok;
        let determinism_max_diff = audit_resp
            .result
            .as_ref()
            .and_then(|v| v.get("lastDeterminismDiff"))
            .and_then(|v| v.as_u64())
            .map(|n| n as u32);

        // Present one final updated frame on the live Swapchain after seek
        let _ = self.bridge.tick_and_render();
        self.flush_host_events();

        let (screenshot_path, screenshot_bytes) = if let Some(ref out_png) = self.screenshot_path {
            match self.bridge.capture_current_frame_rgba8(Some(out_png)) {
                Ok(_) => {
                    let bytes = std::fs::metadata(out_png).map(|m| m.len()).unwrap_or(0);
                    (Some(normalize_slash_path(out_png)), Some(bytes))
                }
                Err(err) => {
                    self.fatal_error = Some(err);
                    event_loop.exit();
                    return;
                }
            }
        } else {
            (None, None)
        };

        let (adapter, backend) = match self.bridge.service_mut().renderer() {
            Ok(gpu) => (
                gpu.ctx.report.name.clone(),
                gpu.ctx.report.backend.clone(),
            ),
            Err(_) => ("unknown".to_owned(), "unknown".to_owned()),
        };

        let ok = checks.ready_ok
            && checks.seek_ok
            && checks.audit_ok
            && determinism_max_diff == Some(0)
            && self.bridge.viewport().total_frames_presented() >= 1
            && screenshot_bytes.is_none_or(|b| b > 100);

        self.smoke_summary = Some(SmokeTestSummary {
            ok,
            mode: "smoke_test".to_owned(),
            adapter,
            backend,
            webview_version: wry::webview_version().ok(),
            webview_ipc_handshake: self.webview_ipc_seen,
            viewport_bounds: self.bridge.viewport().bounds(),
            frames_presented: self.bridge.viewport().total_frames_presented(),
            ipc_checks: checks,
            determinism_max_diff,
            screenshot_path,
            screenshot_bytes,
            elapsed_ms: self.started_at.elapsed().as_millis() as u64,
        });

        event_loop.exit();
    }
}

impl ApplicationHandler<StudioUserEvent> for StudioDesktopApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let title = self
            .bridge
            .service()
            .session()
            .map(|s| format!("Vmotion Studio v2 — {}", s.active().title()))
            .unwrap_or_else(|| "Vmotion Studio v2".to_owned());

        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(1440.0, 900.0))
            .with_min_inner_size(LogicalSize::new(960.0, 600.0))
            .with_visible(true);

        let win = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                self.fatal_error = Some(format!("failed to create native Studio window: {err}"));
                event_loop.exit();
                return;
            }
        };

        // Initialize shared GpuRenderer and enable binary in-process WebView2 GPU frame presentation
        // (avoids Windows Win32 child-HWND DWM white-box artifacts while enabling real frosted-glass HUDs over video).
        if let Err(err) = self
            .bridge
            .service
            .renderer()
            .map_err(|e| format!("GPU renderer init failed: {e}"))
        {
            self.fatal_error = Some(err);
            event_loop.exit();
            return;
        }
        self.bridge.viewport.enable_shared_frame_mode();

        // Create opaque-obsidian WebView2 host serving studio-ui + live GPU frames over vmotion://localhost/.
        let data_dir = resolve_webview_data_dir(self.smoke_test);
        let mut web_context = WebContext::new(Some(data_dir));
        let proxy = self.proxy.clone();
        let shared_frame = self.bridge.shared_frame();
        let builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_transparent(false)
            .with_background_color((22, 22, 24, 255))
            .with_devtools(cfg!(debug_assertions))
            .with_clipboard(true)
            .with_autoplay(true)
            .with_custom_protocol(STUDIO_PROTOCOL_SCHEME.to_owned(), move |_id, req| {
                serve_protocol_request_with_frame(&req, Some(&shared_frame))
            })
            .with_url(STUDIO_ENTRY_URL)
            .with_ipc_handler(move |req| {
                let _ = proxy.send_event(StudioUserEvent::IpcMessage(req.into_body()));
            });
        #[cfg(target_os = "windows")]
        let builder = builder.with_browser_accelerator_keys(false);
        let webview_res = builder.build(&*win);

        match webview_res {
            Ok(wv) => {
                self.window = Some(win);
                self.web_context = Some(web_context);
                self.webview = Some(wv);
                self.bridge.mark_dirty();
            }
            Err(err) => {
                self.fatal_error = Some(format!("failed to create wry WebView2 overlay: {err}"));
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: StudioUserEvent) {
        match event {
            StudioUserEvent::IpcMessage(raw) => {
                self.webview_ipc_seen = true;
                if raw.contains("\"viewport_bounds\"") {
                    self.webview_bounds_seen = true;
                }
                let _ = self.bridge.handle_raw_ipc(&raw);
                self.flush_host_events();
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                self.bridge.audio_player().pause();
                event_loop.exit();
            }
            WindowEvent::Resized(new_size) => {
                resize_surface_on_bridge(&mut self.bridge, new_size.width, new_size.height);
                self.bridge.mark_dirty();
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.bridge.tick_and_render() {
                    self.bridge.push_event(HostEvent::toast("error", err));
                }
                self.flush_host_events();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Err(err) = self.bridge.tick_and_render() {
            self.bridge.push_event(HostEvent::toast("error", err));
        }
        self.flush_host_events();

        if self.smoke_test && self.smoke_summary.is_none() {
            let frames = self.bridge.viewport().total_frames_presented();
            let elapsed = self.started_at.elapsed();
            let handshake_ready = self.webview_ipc_seen && self.webview_bounds_seen && frames >= 3;
            let timeout_ready = elapsed >= Duration::from_secs(6) && frames >= 1;
            if handshake_ready || timeout_ready {
                self.execute_smoke_gate(event_loop);
                return;
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(16),
            ));
            return;
        }

        let wait_ms = if self.bridge.audio_player().is_playing() {
            4
        } else {
            16
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(wait_ms),
        ));
    }
}

/// Launch the native hybrid `winit` + `wgpu` + `wry` Studio desktop application (interactive or `--smoke-test`).
pub fn run_studio(args: StudioCliArgs) -> Result<Option<SmokeTestSummary>, String> {
    let interactive_nle_entry = if !args.smoke_test && args.project_path.is_none() {
        let dir = std::env::temp_dir().join("vmotion-studio-untitled-cut");
        let entry = crate::starter_project::create_starter_project("nle-empty", &dir)?;
        let tm = vmotion_service::TrustManager::default();
        let _ = tm.trust_workspace(&dir);
        Some(entry)
    } else {
        None
    };
    let effective_project = args
        .project_path
        .as_deref()
        .or(interactive_nle_entry.as_deref());
    let bridge = StudioBridge::open(effective_project, None, args.smoke_test)?;
    let event_loop = EventLoop::<StudioUserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("failed to initialize winit EventLoop: {e}"))?;
    let proxy = event_loop.create_proxy();

    let mut app = StudioDesktopApp {
        bridge,
        proxy,
        smoke_test: args.smoke_test,
        screenshot_path: args.screenshot,
        window: None,
        web_context: None,
        webview: None,
        webview_ipc_seen: false,
        webview_bounds_seen: false,
        started_at: Instant::now(),
        smoke_summary: None,
        fatal_error: None,
    };

    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("Studio event loop error: {e}"))?;

    if let Some(err) = app.fatal_error {
        return Err(err);
    }
    Ok(app.smoke_summary)
}

fn resize_surface_on_bridge(bridge: &mut StudioBridge, width: u32, height: u32) {
    if bridge.viewport.has_surface()
        && let Ok(gpu) = bridge.service.renderer()
    {
        bridge.viewport.resize_surface(gpu, width, height);
    }
}

fn resolve_webview_data_dir(smoke_test: bool) -> PathBuf {
    if smoke_test {
        return std::env::temp_dir().join(format!(
            "vmotion-studio-wv2-smoke-{}",
            std::process::id()
        ));
    }
    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA")
        && !local.is_empty()
    {
        return PathBuf::from(local)
            .join("Vmotion")
            .join("StudioWebView2");
    }
    std::env::temp_dir()
        .join("Vmotion")
        .join("StudioWebView2")
}
