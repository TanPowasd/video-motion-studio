//! Phase 3 Escape Hatch #2: `<WebLayer src="..." />` deterministic offscreen WebView2 / `wry` host.
//!
//! Injects [`WEB_CLOCK_SHIM_JS`] before page scripts run to lock `Date.now`, `performance.now`,
//! `requestAnimationFrame`, and seeded `Math.random`, exposing `window.__VMOTION__.seek(...)` so
//! HTML/CSS3D/Three.js/ECharts stages render deterministically and support arbitrary random seeking.
//!
//! Strictly gated by [`TrustPolicy::Trusted`] (refuses with [`RuntimeError::UntrustedSandbox`]
//! under [`TrustPolicy::SafePreview`]).

use crate::error::{RuntimeError, TrustPolicy};
use crate::ir_helpers::deterministic_u64_id;
use crate::prepare_cache::{canonical_json_string, hex_encode, sha256_bytes};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use vmotion_core::ImageAsset;

/// Deterministic clock & PRNG lock script injected into `<WebLayer>` pages before document scripts run.
///
/// Overrides:
/// - `Date.now()` & `new Date()` (fixed virtual epoch `1_700_000_000_000 + seconds * 1000`)
/// - `performance.now()` (`seconds * 1000`)
/// - `Math.random()` (deterministic Mulberry32 re-seeded per frame from `seed ^ frame`)
/// - `requestAnimationFrame` / `cancelAnimationFrame` (deterministic manual queue flushed on `seek`)
///
/// Exposes `window.__VMOTION__`:
/// - `seek(frame, seconds, width, height, audio, params?)`: host-driven frame step
/// - `seek(callback)` / `onSeek(callback)`: register page callback matching `@vmotion/sdk::VmotionWebBridge`
/// - `ready()`: signal scene readiness
/// - `captureCanvasPng()`: helper extracting PNG data URL from the page's primary `<canvas>`
pub const WEB_CLOCK_SHIM_JS: &str = r#"
(function(w) {
  "use strict";
  const BASE_EPOCH_MS = 1700000000000;
  const OrigDate = w.Date;
  let virtualMs = 0;
  let prngState = 0x9e3779b9 >>> 0;
  let rafNextId = 1;
  let rafQueue = new Map();
  let seekCallbacks = [];
  let isReady = false;
  let projectSeed = 42;

  function reseedPrng(seedNum, frameNum) {
    let s = ((seedNum >>> 0) ^ Math.imul((frameNum >>> 0) + 1, 0x9e3779b9)) >>> 0;
    prngState = s || 0x6d2b79f5;
  }

  function deterministicRandom() {
    prngState = (prngState + 0x6d2b79f5) | 0;
    let t = Math.imul(prngState ^ (prngState >>> 15), 1 | prngState);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  }

  // Lock Math.random
  Math.random = deterministicRandom;

  // Lock Date.now and default new Date()
  function DeterministicDate(...args) {
    if (!(this instanceof DeterministicDate)) {
      return new OrigDate(BASE_EPOCH_MS + virtualMs).toString();
    }
    if (args.length === 0) {
      return new OrigDate(BASE_EPOCH_MS + virtualMs);
    }
    return new OrigDate(...args);
  }
  DeterministicDate.prototype = OrigDate.prototype;
  DeterministicDate.UTC = OrigDate.UTC;
  DeterministicDate.parse = OrigDate.parse;
  DeterministicDate.now = function() { return BASE_EPOCH_MS + virtualMs; };
  w.Date = DeterministicDate;

  // Lock performance.now
  if (w.performance && typeof w.performance === "object") {
    try {
      Object.defineProperty(w.performance, "now", {
        configurable: true,
        writable: true,
        value: function() { return virtualMs; }
      });
    } catch (_e) {
      w.performance.now = function() { return virtualMs; };
    }
  }

  // Lock requestAnimationFrame / cancelAnimationFrame
  w.requestAnimationFrame = function(cb) {
    const id = rafNextId++;
    rafQueue.set(id, cb);
    return id;
  };
  w.cancelAnimationFrame = function(id) {
    rafQueue.delete(id);
  };

  function flushRaf() {
    const pending = Array.from(rafQueue.values());
    rafQueue.clear();
    for (let i = 0; i < pending.length; i++) {
      try { pending[i](virtualMs); } catch (_e) {}
    }
  }

  w.__VMOTION__ = {
    version: "0.1.0-pre.1",
    setSeed: function(seed) {
      projectSeed = Number(seed) || 42;
    },
    onSeek: function(cb) {
      if (typeof cb === "function") seekCallbacks.push(cb);
    },
    ready: function() {
      isReady = true;
      if (w.ipc && typeof w.ipc.postMessage === "function") {
        w.ipc.postMessage(JSON.stringify({ kind: "ready" }));
      }
    },
    isReady: function() { return isReady; },
    seek: function(frameOrCb, seconds, width, height, audio, params) {
      if (typeof frameOrCb === "function") {
        seekCallbacks.push(frameOrCb);
        return;
      }
      const frame = Number(frameOrCb) || 0;
      const sec = Number(seconds) || 0;
      virtualMs = sec * 1000.0;
      reseedPrng(projectSeed, frame);
      const clock = {
        frame: frame,
        seconds: sec,
        width: Number(width) || w.innerWidth || 1920,
        height: Number(height) || w.innerHeight || 1080,
        seed: projectSeed
      };
      const audioObj = audio || {};
      const paramsObj = params || {};
      const promises = [];
      for (let i = 0; i < seekCallbacks.length; i++) {
        const ret = seekCallbacks[i](clock, audioObj, paramsObj);
        if (ret && typeof ret.then === "function") {
          promises.push(ret);
        }
      }
      if (promises.length > 0) {
        return Promise.all(promises).then(function() {
          flushRaf();
          return { frame: frame, seconds: sec, virtualMs: virtualMs };
        });
      }
      flushRaf();
      return { frame: frame, seconds: sec, virtualMs: virtualMs };
    },
    captureCanvasPng: function() {
      const c = document.querySelector("canvas");
      if (c && typeof c.toDataURL === "function") {
        return c.toDataURL("image/png");
      }
      return "";
    }
  };
})(window);
"#;

/// Request passed to [`WebLayerHost::render_frame`] and [`WebCaptureBackend::capture_frame`].
#[derive(Debug, Clone)]
pub struct WebCaptureRequest {
    /// Stable node identifier.
    pub node_id: String,
    /// Validated absolute path to the local HTML entry file.
    pub html_path: PathBuf,
    /// SHA-256 hex digest of the HTML source file contents.
    pub html_hash: String,
    /// Capture width in pixels.
    pub width: u32,
    /// Capture height in pixels.
    pub height: u32,
    /// Device pixel ratio (`1.0` default).
    pub dpr: f32,
    /// Zero-based frame index.
    pub frame: u64,
    /// Exact frame timestamp in seconds.
    pub seconds: f64,
    /// Deterministic project seed.
    pub seed: u64,
    /// Transparent page background flag.
    pub transparent: bool,
    /// Audio telemetry JSON forwarded to `window.__VMOTION__.seek(...)`.
    pub audio: JsonValue,
    /// User parameters JSON forwarded to `window.__VMOTION__.seek(...)`.
    pub params: JsonValue,
    /// Per-frame timeout budget.
    pub timeout: Duration,
}

impl WebCaptureRequest {
    /// Compute a deterministic SHA-256 frame cache key covering HTML content, dimensions, time, seed, and params.
    pub fn cache_key(&self) -> String {
        let mut buf = Vec::with_capacity(192);
        buf.extend_from_slice(b"vmotion-weblayer-v1\0");
        buf.extend_from_slice(self.html_hash.as_bytes());
        buf.push(0);
        buf.extend_from_slice(&self.width.to_le_bytes());
        buf.extend_from_slice(&self.height.to_le_bytes());
        buf.extend_from_slice(&self.dpr.to_bits().to_le_bytes());
        buf.extend_from_slice(&self.frame.to_le_bytes());
        buf.extend_from_slice(&self.seconds.to_bits().to_le_bytes());
        buf.extend_from_slice(&self.seed.to_le_bytes());
        buf.push(u8::from(self.transparent));
        buf.extend_from_slice(canonical_json_string(&self.params).as_bytes());
        buf.push(0);
        buf.extend_from_slice(canonical_json_string(&self.audio).as_bytes());
        hex_encode(&sha256_bytes(&buf))
    }

    /// Build the JS invocation snippet executed inside the offscreen WebView to advance to this frame.
    pub fn seek_script(&self) -> String {
        let audio_json = serde_json::to_string(&self.audio).unwrap_or_else(|_| "{}".to_owned());
        let params_json = serde_json::to_string(&self.params).unwrap_or_else(|_| "{}".to_owned());
        format!(
            "window.__VMOTION__.setSeed({}); window.__VMOTION__.seek({}, {}, {}, {}, {}, {});",
            self.seed, self.frame, self.seconds, self.width, self.height, audio_json, params_json
        )
    }
}

/// Pluggable backend trait for offscreen `<WebLayer>` frame capture.
///
/// Defaults to [`WryWebView2Backend`] on desktop Windows, while headless CI tests can supply a
/// deterministic mock implementation verifying clock shim injection, validation, trust gating, and cache hits.
pub trait WebCaptureBackend {
    /// Render the requested HTML frame with `clock_shim_js` injected and return tightly-packed `RGBA8` bytes (`width * height * 4`).
    fn capture_frame(
        &mut self,
        req: &WebCaptureRequest,
        clock_shim_js: &str,
    ) -> Result<Vec<u8>, RuntimeError>;
}

/// Offscreen `<WebLayer>` host managing Workspace Trust gating, HTML asset validation, deterministic
/// clock shim injection, and content-hashed RGBA8 frame caching.
pub struct WebLayerHost<B: WebCaptureBackend = WryWebView2Backend> {
    project_dir: PathBuf,
    trust: TrustPolicy,
    backend: B,
    frame_cache: HashMap<String, ImageAsset>,
    cache_hits: u64,
    cache_misses: u64,
}

impl WebLayerHost<WryWebView2Backend> {
    /// Create a production `<WebLayer>` host backed by offscreen `wry` / WebView2.
    pub fn new(project_dir: impl Into<PathBuf>, trust: TrustPolicy) -> Self {
        Self::with_backend(project_dir, trust, WryWebView2Backend)
    }
}

impl<B: WebCaptureBackend> WebLayerHost<B> {
    /// Create a `<WebLayer>` host using an explicit [`WebCaptureBackend`].
    pub fn with_backend(project_dir: impl Into<PathBuf>, trust: TrustPolicy, backend: B) -> Self {
        Self {
            project_dir: project_dir.into(),
            trust,
            backend,
            frame_cache: HashMap::new(),
            cache_hits: 0,
            cache_misses: 0,
        }
    }

    /// Return the active [`TrustPolicy`].
    #[inline]
    pub fn trust_policy(&self) -> TrustPolicy {
        self.trust
    }

    /// Number of frame cache hits recorded by this host.
    #[inline]
    pub fn cache_hits(&self) -> u64 {
        self.cache_hits
    }

    /// Number of frame cache misses (backend captures) recorded by this host.
    #[inline]
    pub fn cache_misses(&self) -> u64 {
        self.cache_misses
    }

    /// Validate that `src` is a local `.html`/`.htm` file inside `project_dir` and return
    /// `(canonical_path, content_sha256_hex)`.
    pub fn validate_html_asset(&self, src: &str) -> Result<(PathBuf, String), RuntimeError> {
        if src.trim().is_empty() {
            return Err(RuntimeError::WebLayer(
                "WebLayer 'src' path cannot be empty".to_owned(),
            ));
        }
        let lower = src.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Err(RuntimeError::WebLayer(format!(
                "remote URL '{src}' is disallowed for deterministic WebLayer; use a local .html asset"
            )));
        }
        let candidate = self.project_dir.join(src);
        let canon_root = self
            .project_dir
            .canonicalize()
            .unwrap_or_else(|_| self.project_dir.clone());
        let canon_target = candidate.canonicalize().map_err(|e| {
            RuntimeError::WebLayer(format!("WebLayer HTML asset not found '{src}': {e}"))
        })?;
        if !canon_target.starts_with(&canon_root) {
            return Err(RuntimeError::WebLayer(format!(
                "WebLayer path '{src}' escapes project directory"
            )));
        }
        let ext = canon_target
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext != "html" && ext != "htm" {
            return Err(RuntimeError::WebLayer(format!(
                "WebLayer asset '{src}' must have .html or .htm extension"
            )));
        }
        let bytes = std::fs::read(&canon_target)?;
        Ok((canon_target, hex_encode(&sha256_bytes(&bytes))))
    }

    /// Render (or retrieve from cache) a single deterministic `<WebLayer>` frame.
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        node_id: &str,
        src: &str,
        width: u32,
        height: u32,
        dpr: f32,
        frame: u64,
        seconds: f64,
        seed: u64,
        transparent: bool,
        audio: JsonValue,
        params: JsonValue,
        timeout: Duration,
    ) -> Result<ImageAsset, RuntimeError> {
        if !self.trust.is_trusted() {
            return Err(RuntimeError::UntrustedSandbox {
                feature: "WebLayer",
                path: src.to_owned(),
            });
        }
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err(RuntimeError::WebLayer(format!(
                "invalid WebLayer dimensions {width}x{height}"
            )));
        }

        let (html_path, html_hash) = self.validate_html_asset(src)?;
        let req = WebCaptureRequest {
            node_id: node_id.to_owned(),
            html_path,
            html_hash,
            width,
            height,
            dpr: dpr.clamp(0.5, 4.0),
            frame,
            seconds,
            seed,
            transparent,
            audio,
            params,
            timeout,
        };

        let key = req.cache_key();
        if let Some(cached) = self.frame_cache.get(&key) {
            self.cache_hits += 1;
            return Ok(cached.clone());
        }

        let rgba8 = self.backend.capture_frame(&req, WEB_CLOCK_SHIM_JS)?;
        let expected_len = (width as usize) * (height as usize) * 4;
        if rgba8.len() != expected_len {
            return Err(RuntimeError::WebLayer(format!(
                "backend returned {} RGBA8 bytes, expected {expected_len}",
                rgba8.len()
            )));
        }

        let asset_id = deterministic_u64_id("web_layer", &format!("{node_id}:{src}"));
        let version = deterministic_u64_id("web_frame_ver", &key);
        let asset = ImageAsset {
            id: asset_id,
            version,
            width,
            height,
            rgba8,
        };
        self.cache_misses += 1;
        self.frame_cache.insert(key, asset.clone());
        Ok(asset)
    }
}

/// Real Windows offscreen WebView2 capture backend powered by `winit` + `wry` + `png`.
///
/// Runs a hidden offscreen `winit` window hosting a `wry::WebView` with [`WEB_CLOCK_SHIM_JS`]
/// injected via `with_initialization_script`, steps `window.__VMOTION__.seek(...)`, and decodes
/// the captured PNG canvas payload into tightly-packed `RGBA8` pixels.
///
/// Gracefully returns `Err(RuntimeError::WebLayer(...))` if no interactive desktop session is active.
#[derive(Debug, Default)]
pub struct WryWebView2Backend;

impl WebCaptureBackend for WryWebView2Backend {
    fn capture_frame(
        &mut self,
        req: &WebCaptureRequest,
        clock_shim_js: &str,
    ) -> Result<Vec<u8>, RuntimeError> {
        #[cfg(target_os = "windows")]
        {
            capture_with_wry_windows(req, clock_shim_js)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (req, clock_shim_js);
            Err(RuntimeError::WebLayer(
                "offscreen WryWebView2Backend is currently supported on Windows desktop sessions"
                    .to_owned(),
            ))
        }
    }
}

/// Decode standard PNG bytes into tightly-packed `RGBA8` matching `(width, height)`.
pub fn decode_png_to_rgba8(
    png_bytes: &[u8],
    expected_w: u32,
    expected_h: u32,
) -> Result<Vec<u8>, RuntimeError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder
        .read_info()
        .map_err(|e| RuntimeError::WebLayer(format!("PNG decode header error: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| RuntimeError::WebLayer(format!("PNG decode frame error: {e}")))?;
    buf.truncate(info.buffer_size());

    if info.width != expected_w || info.height != expected_h {
        return Err(RuntimeError::WebLayer(format!(
            "captured PNG dimensions {}x{} do not match requested {}x{}",
            info.width, info.height, expected_w, expected_h
        )));
    }
    if info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight {
        return Ok(buf);
    }
    Err(RuntimeError::WebLayer(format!(
        "unsupported PNG output format {:?}/{:?}",
        info.color_type, info.bit_depth
    )))
}

#[cfg(target_os = "windows")]
fn capture_with_wry_windows(
    req: &WebCaptureRequest,
    clock_shim_js: &str,
) -> Result<Vec<u8>, RuntimeError> {
    use winit::application::ApplicationHandler;
    use winit::dpi::PhysicalSize;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
    use winit::platform::windows::EventLoopBuilderExtWindows;
    use winit::window::{Window, WindowAttributes, WindowId};
    use wry::WebViewBuilder;

    let html_content = std::fs::read_to_string(&req.html_path)?;
    let seek_js = req.seek_script();
    let capture_js = format!(
        "(async () => {{ try {{ {seek_js} const dataUrl = window.__VMOTION__.captureCanvasPng(); window.ipc.postMessage(JSON.stringify({{ kind: 'frame', dataUrl }})); }} catch (e) {{ window.ipc.postMessage(JSON.stringify({{ kind: 'error', message: String(e) }})); }} }})();"
    );

    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, String>>();
    let width = req.width;
    let height = req.height;
    let transparent = req.transparent;
    let shim = clock_shim_js.to_owned();

    let mut builder = EventLoop::builder();
    builder.with_any_thread(true);
    let event_loop = builder.build().map_err(|e| {
        RuntimeError::WebLayer(format!(
            "failed to initialize offscreen desktop event loop for WebView2: {e}"
        ))
    })?;

    struct OffscreenCaptureApp {
        width: u32,
        height: u32,
        transparent: bool,
        shim: String,
        html: String,
        capture_js: String,
        tx: mpsc::Sender<Result<Vec<u8>, String>>,
        window: Option<Window>,
        webview: Option<wry::WebView>,
        dispatched: bool,
        deadline: std::time::Instant,
    }

    impl ApplicationHandler for OffscreenCaptureApp {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            if self.window.is_some() {
                return;
            }
            let attrs = WindowAttributes::default()
                .with_title("Vmotion WebLayer Offscreen")
                .with_visible(false)
                .with_decorations(false)
                .with_transparent(self.transparent)
                .with_inner_size(PhysicalSize::new(self.width, self.height));

            let window = match event_loop.create_window(attrs) {
                Ok(w) => w,
                Err(e) => {
                    let _ = self.tx.send(Err(format!("create_window failed: {e}")));
                    event_loop.exit();
                    return;
                }
            };

            let tx_ipc = self.tx.clone();
            let webview = WebViewBuilder::new()
                .with_transparent(self.transparent)
                .with_initialization_script(&self.shim)
                .with_html(&self.html)
                .with_ipc_handler(move |msg| {
                    let body = msg.body();
                    if let Ok(val) = serde_json::from_str::<JsonValue>(body) {
                        match val.get("kind").and_then(JsonValue::as_str) {
                            Some("frame") => {
                                let data_url = val
                                    .get("dataUrl")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("");
                                match decode_data_url_png(data_url) {
                                    Ok(bytes) => {
                                        let _ = tx_ipc.send(Ok(bytes));
                                    }
                                    Err(err) => {
                                        let _ = tx_ipc.send(Err(err));
                                    }
                                }
                            }
                            Some("error") => {
                                let err = val
                                    .get("message")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("WebLayer script error");
                                let _ = tx_ipc.send(Err(err.to_owned()));
                            }
                            _ => {}
                        }
                    }
                })
                .build(&window);

            match webview {
                Ok(wv) => {
                    self.webview = Some(wv);
                    self.window = Some(window);
                }
                Err(e) => {
                    let _ = self.tx.send(Err(format!("WebView2 build failed: {e}")));
                    event_loop.exit();
                }
            }
        }

        fn window_event(
            &mut self,
            event_loop: &ActiveEventLoop,
            _id: WindowId,
            event: WindowEvent,
        ) {
            if matches!(event, WindowEvent::CloseRequested) {
                event_loop.exit();
            }
        }

        fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
            if !self.dispatched
                && let Some(wv) = &self.webview
            {
                self.dispatched = true;
                if let Err(e) = wv.evaluate_script(&self.capture_js) {
                    let _ = self.tx.send(Err(format!("evaluate_script failed: {e}")));
                    event_loop.exit();
                    return;
                }
            }
            if std::time::Instant::now() >= self.deadline {
                event_loop.exit();
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(self.deadline));
            }
        }
    }

    let mut app = OffscreenCaptureApp {
        width,
        height,
        transparent,
        shim,
        html: html_content,
        capture_js,
        tx,
        window: None,
        webview: None,
        dispatched: false,
        deadline: std::time::Instant::now() + req.timeout,
    };

    let _ = event_loop.run_app(&mut app);

    match rx.try_recv() {
        Ok(Ok(png_bytes)) => decode_png_to_rgba8(&png_bytes, req.width, req.height),
        Ok(Err(msg)) => Err(RuntimeError::WebLayer(msg)),
        Err(_) => Err(RuntimeError::Timeout {
            operation: format!("WebLayer({})", req.node_id),
            timeout_ms: req.timeout.as_millis() as u64,
        }),
    }
}

#[cfg(target_os = "windows")]
fn decode_data_url_png(data_url: &str) -> Result<Vec<u8>, String> {
    let b64 = data_url
        .strip_prefix("data:image/png;base64,")
        .ok_or_else(|| "WebLayer page did not produce a PNG canvas data URL".to_owned())?;
    decode_base64_std(b64)
}

#[cfg(target_os = "windows")]
fn decode_base64_std(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("invalid base64 character in PNG capture".to_owned()),
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}
