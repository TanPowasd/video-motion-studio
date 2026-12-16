//! Integration tests for Phase 3 Escape Hatches:
//! - `<PythonLayer>` Shared Memory (`memmap2`) real Python worker, determinism, timeout, cleanup, and `SafePreview` rejection.
//! - `<WebLayer>` trust gating, HTML validation, deterministic clock-shim verification inside QuickJS-NG, and SHA-256 frame caching.

use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use vmotion_core::{FrameClock, Rational};
use vmotion_runtime::{
    JsRuntime, PythonFrameRequest, PythonShmWorker, PythonWorkerConfig, RuntimeAudioInput,
    RuntimeError, TrustPolicy, TsxProjectRuntime, WEB_CLOCK_SHIM_JS, WebCaptureBackend,
    WebCaptureRequest, WebLayerHost, find_python_executable,
};

static ESCAPE_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = ESCAPE_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "vmotion_esc_{prefix}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn write(&self, rel: &str, content: &str) -> PathBuf {
        let full = self.path.join(rel);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("create parent dirs");
        }
        std::fs::write(&full, content).expect("write temp file");
        full
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn python_layer_refused_in_safe_preview_sandbox() {
    let dir = TempDir::new("py_untrusted");
    let script = dir.write(
        "sim.py",
        "def render_frame(buf, w, h, frame, seconds, audio, params):\n    pass\n",
    );

    let cfg = PythonWorkerConfig::new(&script, 32, 32);
    let err = match PythonShmWorker::spawn(cfg, TrustPolicy::SafePreview) {
        Ok(_) => panic!("SafePreview must block PythonShmWorker"),
        Err(e) => e,
    };
    assert!(
        matches!(err, RuntimeError::UntrustedSandbox { feature: "PythonLayer", .. }),
        "expected UntrustedSandbox for PythonLayer, got {err:?}"
    );

    // Also verify end-to-end via TsxProjectRuntime under SafePreview
    let tsx = r#"
export const config = { width: 64, height: 64, fps: 30, duration: 1.0 };
export default function Scene() {
  return <PythonLayer id="py-1" src="sim.py" width={32} height={32} />;
}
"#;
    let mut rt = TsxProjectRuntime::load_source(
        dir.path(),
        "video.tsx",
        tsx,
        json!({}),
        TrustPolicy::SafePreview,
    )
    .expect("load tsx");
    let err2 = rt
        .evaluate_frame(rt.js().base_clock().unwrap(), &RuntimeAudioInput::default(), None)
        .expect_err("SafePreview must refuse PythonLayer during frame evaluation");
    assert!(matches!(
        err2,
        RuntimeError::UntrustedSandbox { feature: "PythonLayer", .. }
    ));
}

#[test]
fn python_layer_end_to_end_shm_render_determinism_and_cleanup() {
    if find_python_executable().is_none() {
        eprintln!("skipping python_layer_end_to_end_shm_render_determinism_and_cleanup: python not found on PATH");
        return;
    }

    let dir = TempDir::new("py_e2e");
    let script = dir.write(
        "render_pattern.py",
        r#"
def render_frame(buf, width, height, frame, seconds, audio, params):
    bias = int(params.get("bias", 10))
    idx = 0
    for y in range(height):
        for x in range(width):
            buf[idx] = (x * 7 + frame * 13 + bias) & 255
            buf[idx + 1] = (y * 11 + bias) & 255
            buf[idx + 2] = int(seconds * 60.0) & 255
            buf[idx + 3] = 255
            idx += 4
"#,
    );

    let shm_file_path: PathBuf;
    {
        let mut cfg = PythonWorkerConfig::new(&script, 32, 24);
        cfg.node_id = "py-pattern".to_owned();
        cfg.slot_count = 2;
        let mut worker = PythonShmWorker::spawn(cfg, TrustPolicy::Trusted)
            .expect("spawn trusted Python SHM worker");
        shm_file_path = worker.shm_path().to_path_buf();
        assert!(shm_file_path.is_file(), "SHM file should exist while worker is alive");

        let req_f5 = PythonFrameRequest {
            frame: 5,
            seconds: 5.0 / 60.0,
            audio: json!({ "rms": 0.42 }),
            params: json!({ "bias": 17 }),
        };
        let req_f12 = PythonFrameRequest {
            frame: 12,
            seconds: 12.0 / 60.0,
            audio: json!({ "rms": 0.85 }),
            params: json!({ "bias": 17 }),
        };

        let img_f5_a = worker.render_frame(&req_f5).expect("render frame 5 (slot 0)");
        let img_f12 = worker.render_frame(&req_f12).expect("render frame 12 (slot 1)");
        let img_f5_b = worker.render_frame(&req_f5).expect("re-render frame 5 (slot 0)");

        assert_eq!((img_f5_a.width, img_f5_a.height), (32, 24));
        assert_eq!(img_f5_a.rgba8.len(), 32 * 24 * 4);
        assert!(img_f5_a.rgba8.iter().any(|&b| b != 0), "pixels must be non-empty");
        // Verify exact expected pixel at (x=0, y=0) for frame 5, bias 17: R=(0+65+17)=82, G=17, B=5, A=255
        assert_eq!(&img_f5_a.rgba8[0..4], &[82, 17, 5, 255]);

        // Verify frame 12 differs from frame 5
        assert_ne!(img_f5_a.rgba8, img_f12.rgba8);
        assert_ne!(img_f5_a.version, img_f12.version);

        // Verify bit-exact random-seek determinism across double-buffered slots!
        assert_eq!(img_f5_a.rgba8, img_f5_b.rgba8);
        assert_eq!(img_f5_a.id, img_f5_b.id);
        assert_eq!(img_f5_a.version, img_f5_b.version);
    }

    // Verify clean Drop terminated child & removed temp SHM backing file!
    assert!(
        !shm_file_path.exists(),
        "SHM file must be cleaned up on Drop: {}",
        shm_file_path.display()
    );
}

#[test]
fn python_layer_timeout_enforced_cleanly() {
    if find_python_executable().is_none() {
        return;
    }
    let dir = TempDir::new("py_timeout");
    let script = dir.write(
        "slow.py",
        "import time\ndef render_frame(buf, w, h, frame, seconds, audio, params):\n    time.sleep(5.0)\n",
    );
    let mut cfg = PythonWorkerConfig::new(&script, 16, 16);
    cfg.timeout = Duration::from_millis(250);
    let mut worker = PythonShmWorker::spawn(cfg, TrustPolicy::Trusted).expect("spawn slow worker");
    let err = worker
        .render_frame(&PythonFrameRequest {
            frame: 0,
            seconds: 0.0,
            audio: json!({}),
            params: json!({}),
        })
        .expect_err("slow Python script must time out");
    assert!(matches!(err, RuntimeError::Timeout { .. }), "got {err:?}");
}

struct MockWebBackend {
    captures: u32,
    saw_clock_shim: bool,
}

impl WebCaptureBackend for MockWebBackend {
    fn capture_frame(
        &mut self,
        req: &WebCaptureRequest,
        clock_shim_js: &str,
    ) -> Result<Vec<u8>, RuntimeError> {
        self.captures += 1;
        self.saw_clock_shim = clock_shim_js.contains("window.__VMOTION__")
            && clock_shim_js.contains("requestAnimationFrame")
            && clock_shim_js.contains("performance");
        let n = (req.width as usize) * (req.height as usize);
        let mut rgba = Vec::with_capacity(n * 4);
        let f_byte = (req.frame & 0xff) as u8;
        for i in 0..n {
            rgba.push((i & 0xff) as u8);
            rgba.push(f_byte);
            rgba.push(0x99);
            rgba.push(255);
        }
        Ok(rgba)
    }
}

#[test]
fn web_layer_trust_gating_and_html_asset_validation() {
    let dir = TempDir::new("web_validate");
    dir.write("stage.html", "<!doctype html><html><body><canvas></canvas></body></html>");
    dir.write("notes.txt", "not html");

    // SafePreview refuses WebLayer immediately
    let mut untrusted = WebLayerHost::with_backend(
        dir.path(),
        TrustPolicy::SafePreview,
        MockWebBackend {
            captures: 0,
            saw_clock_shim: false,
        },
    );
    let err = untrusted
        .render_frame(
            "web-1",
            "stage.html",
            64,
            64,
            1.0,
            0,
            0.0,
            42,
            true,
            json!({}),
            json!({}),
            Duration::from_secs(2),
        )
        .expect_err("SafePreview must refuse WebLayer");
    assert!(matches!(
        err,
        RuntimeError::UntrustedSandbox { feature: "WebLayer", .. }
    ));

    // Trusted host validates HTML path constraints
    let trusted = WebLayerHost::with_backend(
        dir.path(),
        TrustPolicy::Trusted,
        MockWebBackend {
            captures: 0,
            saw_clock_shim: false,
        },
    );
    assert!(trusted.validate_html_asset("stage.html").is_ok());
    assert!(trusted.validate_html_asset("https://example.com/x.html").is_err());
    assert!(trusted.validate_html_asset("missing.html").is_err());
    assert!(trusted.validate_html_asset("notes.txt").is_err());
    assert!(trusted.validate_html_asset("../outside.html").is_err());
}

#[test]
fn web_layer_clock_shim_determinism_in_quickjs_and_host_frame_cache() {
    // 1. Execute WEB_CLOCK_SHIM_JS inside embedded QuickJS-NG with a synthetic `window`
    //    to prove Date.now, performance.now, requestAnimationFrame, and Math.random are 100% deterministic!
    let rt = rquickjs::Runtime::new().unwrap();
    let ctx = rquickjs::Context::full(&rt).unwrap();
    let probe: String = ctx
        .with(|ctx| -> rquickjs::Result<String> {
            ctx.eval::<(), _>(
                "globalThis.window = globalThis; globalThis.performance = { now: () => 999999 }; globalThis.document = { querySelector: () => null };",
            )?;
            ctx.eval::<(), _>(WEB_CLOCK_SHIM_JS)?;
            ctx.eval::<String, _>(
                r#"
                (function() {
                  let rafTime = -1;
                  window.__VMOTION__.setSeed(777);
                  window.__VMOTION__.onSeek((clock) => {
                    window.requestAnimationFrame((ts) => { rafTime = ts; });
                  });
                  window.__VMOTION__.seek(10, 1.5, 1280, 720, { rms: 0.5 });
                  const d1 = Date.now();
                  const p1 = performance.now();
                  const r1 = Math.random();
                  const raf1 = rafTime;

                  // Seek elsewhere then seek back to frame 10 -> must reproduce identical values!
                  window.__VMOTION__.seek(99, 9.9, 1280, 720, { rms: 0.1 });
                  window.__VMOTION__.seek(10, 1.5, 1280, 720, { rms: 0.5 });
                  const d2 = Date.now();
                  const p2 = performance.now();
                  const r2 = Math.random();
                  const raf2 = rafTime;

                  if (d1 !== d2 || p1 !== p2 || r1 !== r2 || raf1 !== raf2) {
                    return "MISMATCH:" + JSON.stringify({ d1, d2, p1, p2, r1, r2, raf1, raf2 });
                  }
                  if (p1 !== 1500 || raf1 !== 1500) {
                    return "BAD_TIME:" + p1 + ":" + raf1;
                  }
                  return "OK";
                })()
                "#,
            )
        })
        .unwrap();
    assert_eq!(probe, "OK", "WEB_CLOCK_SHIM_JS determinism check failed: {probe}");

    // 2. Verify WebLayerHost cache key determinism, cache hit/miss, and TsxProjectRuntime integration
    let dir = TempDir::new("web_cache");
    dir.write("stage.html", "<!doctype html><canvas width='64' height='48'></canvas>");
    let tsx = r#"
export const config = { width: 64, height: 48, fps: 60, duration: 2.0, seed: 42 };
export default function Scene(clock: any) {
  return <WebLayer id="three-stage" src="stage.html" width={64} height={48} params={{ mood: "cyber" }} />;
}
"#;
    let js = JsRuntime::load_source(dir.path(), "video.tsx", tsx, json!({})).expect("load tsx");
    let mut host_rt = TsxProjectRuntime::with_web_backend(
        js,
        TrustPolicy::Trusted,
        MockWebBackend {
            captures: 0,
            saw_clock_shim: false,
        },
    );

    let clock_f10 = FrameClock::new(10, 120, Rational::FPS_60, 64, 48, 42).unwrap();
    let clock_f20 = FrameClock::new(20, 120, Rational::FPS_60, 64, 48, 42).unwrap();
    let audio = RuntimeAudioInput::default();

    let f10_a = host_rt.evaluate_frame(clock_f10, &audio, None).expect("frame 10 first");
    assert_eq!(host_rt.web_host().cache_misses(), 1);
    assert_eq!(host_rt.web_host().cache_hits(), 0);
    assert_eq!(f10_a.plan.images.len(), 1);
    assert_eq!(f10_a.plan.image_quads.len(), 1);

    // Repeat frame 10 -> instant cache HIT with bit-identical ImageAsset!
    let f10_b = host_rt.evaluate_frame(clock_f10, &audio, None).expect("frame 10 cached");
    assert_eq!(host_rt.web_host().cache_misses(), 1);
    assert_eq!(host_rt.web_host().cache_hits(), 1);
    assert_eq!(f10_a.plan.images[0].rgba8, f10_b.plan.images[0].rgba8);
    assert_eq!(f10_a.plan.images[0].version, f10_b.plan.images[0].version);

    // Different frame 20 -> cache MISS with distinct pixels & version
    let f20 = host_rt.evaluate_frame(clock_f20, &audio, None).expect("frame 20");
    assert_eq!(host_rt.web_host().cache_misses(), 2);
    assert_ne!(f10_a.plan.images[0].rgba8, f20.plan.images[0].rgba8);
    assert_ne!(f10_a.plan.images[0].version, f20.plan.images[0].version);
}
