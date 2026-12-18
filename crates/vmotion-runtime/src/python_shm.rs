//! Phase 3 Escape Hatch #1: `<PythonLayer src="..." />` zero-pipe-copy Shared Memory (`memmap2`)
//! worker pool.
//!
//! Spawns a hidden Python worker (`CREATE_NO_WINDOW` on Windows) running an embedded pure-stdlib
//! runner (`vmotion_shm_runner.py`) mapped directly onto a dual-slot `RGBA8` shared-memory file.
//! Strictly gated by [`TrustPolicy::Trusted`] (refuses with [`RuntimeError::UntrustedSandbox`]
//! under [`TrustPolicy::SafePreview`]).

use crate::error::{RuntimeError, TrustPolicy};
use crate::ir_helpers::deterministic_u64_id;
use crate::prepare_cache::{canonical_json_string, sha256_bytes};
use memmap2::MmapMut;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use vmotion_core::ImageAsset;

/// Embedded pure-stdlib Python shared-memory runner script.
pub const PYTHON_SHM_RUNNER_SCRIPT: &str = include_str!("vmotion_shm_runner.py");

/// Shared-memory binary header magic bytes (`"VMSHM001"`).
pub const SHM_MAGIC: [u8; 8] = *b"VMSHM001";

/// Fixed 64-byte header size preceding the contiguous `RGBA8` frame slots.
pub const SHM_HEADER_BYTES: usize = 64;

/// Default per-frame worker timeout in milliseconds.
pub const DEFAULT_PYTHON_TIMEOUT_MS: u64 = 15_000;

static WORKER_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Configuration for spawning a [`PythonShmWorker`].
#[derive(Debug, Clone)]
pub struct PythonWorkerConfig {
    /// Path to the user Python script defining `render_frame(buf, width, height, frame, seconds, audio, params)`.
    pub script_path: PathBuf,
    /// Stable node identifier (used for deterministic `ImageAsset::id`).
    pub node_id: String,
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Number of double/ring SHM slots (default `2`, clamped to `1..=4`).
    pub slot_count: u32,
    /// Per-frame execution timeout.
    pub timeout: Duration,
    /// Optional explicit Python binary path (defaults to `VMOTION_PYTHON` env -> `python` -> `python3`).
    pub python_executable: Option<PathBuf>,
    /// Extra CLI arguments appended after runner arguments.
    pub extra_args: Vec<String>,
}

impl PythonWorkerConfig {
    /// Construct a default double-buffered configuration for `script_path`.
    pub fn new(script_path: impl Into<PathBuf>, width: u32, height: u32) -> Self {
        Self {
            script_path: script_path.into(),
            node_id: "python-layer".to_owned(),
            width: width.max(1),
            height: height.max(1),
            slot_count: 2,
            timeout: Duration::from_millis(DEFAULT_PYTHON_TIMEOUT_MS),
            python_executable: None,
            extra_args: Vec::new(),
        }
    }
}

/// Request payload sent for a single `<PythonLayer>` frame evaluation.
#[derive(Debug, Clone)]
pub struct PythonFrameRequest {
    /// Zero-based frame index.
    pub frame: u64,
    /// Exact frame timestamp in seconds.
    pub seconds: f64,
    /// Compact audio telemetry summary JSON passed to `render_frame`.
    pub audio: JsonValue,
    /// User parameters JSON passed to `render_frame`.
    pub params: JsonValue,
}

#[derive(Serialize)]
struct RunnerCommand<'a> {
    cmd: &'static str,
    slot: u32,
    width: u32,
    height: u32,
    frame: u64,
    seconds: f64,
    audio: &'a JsonValue,
    params: &'a JsonValue,
}

#[derive(Deserialize)]
struct RunnerResponse {
    ok: bool,
    #[serde(default)]
    slot: u32,
    #[serde(default)]
    error: Option<String>,
}

/// Discover a usable Python executable on the current machine (`VMOTION_PYTHON` -> `python` -> `python3`).
pub fn find_python_executable() -> Option<PathBuf> {
    if let Ok(env_py) = std::env::var("VMOTION_PYTHON")
        && !env_py.trim().is_empty()
    {
        return Some(PathBuf::from(env_py));
    }
    for candidate in ["python", "python3"] {
        let mut cmd = Command::new(candidate);
        cmd.arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_hidden_window(&mut cmd);
        if let Ok(status) = cmd.status()
            && status.success()
        {
            return Some(PathBuf::from(candidate));
        }
    }
    None
}

fn apply_hidden_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

/// Persistent shared-memory Python worker for a single `<PythonLayer>` instance.
///
/// Automatically terminates the child process and removes temporary SHM / runner files on [`Drop`].
pub struct PythonShmWorker {
    config: PythonWorkerConfig,
    asset_id: u64,
    script_hash: [u8; 32],
    slot_stride: usize,
    next_slot: u32,
    shm_path: PathBuf,
    runner_path: PathBuf,
    mmap: Option<MmapMut>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: Receiver<Result<String, String>>,
    reader_thread: Option<JoinHandle<()>>,
}

impl PythonShmWorker {
    /// Spawn a new shared-memory Python worker after enforcing `trust == TrustPolicy::Trusted`.
    pub fn spawn(config: PythonWorkerConfig, trust: TrustPolicy) -> Result<Self, RuntimeError> {
        if !trust.is_trusted() {
            return Err(RuntimeError::UntrustedSandbox {
                feature: "PythonLayer",
                path: config.script_path.to_string_lossy().into_owned(),
            });
        }
        if !config.script_path.is_file() {
            return Err(RuntimeError::PythonWorker(format!(
                "script not found: '{}'",
                config.script_path.display()
            )));
        }
        if config.width == 0 || config.height == 0 || config.width > 8192 || config.height > 8192 {
            return Err(RuntimeError::PythonWorker(format!(
                "invalid dimensions {}x{}",
                config.width, config.height
            )));
        }

        let python_bin = config
            .python_executable
            .clone()
            .or_else(find_python_executable)
            .ok_or_else(|| {
                RuntimeError::PythonWorker(
                    "Python interpreter not found on PATH (set VMOTION_PYTHON to override)"
                        .to_owned(),
                )
            })?;

        let script_bytes = std::fs::read(&config.script_path)?;
        let script_hash = sha256_bytes(&script_bytes);
        let asset_id = deterministic_u64_id(
            "python_layer",
            &format!("{}:{}", config.node_id, config.script_path.display()),
        );

        let slot_count = config.slot_count.clamp(1, 4);
        let frame_bytes = (config.width as usize)
            .checked_mul(config.height as usize)
            .and_then(|v| v.checked_mul(4))
            .ok_or_else(|| RuntimeError::PythonWorker("frame buffer size overflow".to_owned()))?;
        let slot_stride = align_up(frame_bytes, 64);
        let total_size = SHM_HEADER_BYTES
            .checked_add(slot_stride.saturating_mul(slot_count as usize))
            .ok_or_else(|| RuntimeError::PythonWorker("SHM file size overflow".to_owned()))?;

        let unique_id = WORKER_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let tmp_dir = std::env::temp_dir();
        let shm_path = tmp_dir.join(format!("vmotion_py_shm_{pid}_{unique_id}.bin"));
        let runner_path = tmp_dir.join(format!("vmotion_shm_runner_{pid}_{unique_id}.py"));

        // Create & size the shared-memory backing file.
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&shm_path)?;
        file.set_len(total_size as u64)?;

        // SAFETY: We exclusively created this unique temporary file with fixed length `total_size`;
        // synchronization with the Python worker is strictly lock-step per slot over stdin/stdout JSON.
        let mut mmap = unsafe { MmapMut::map_mut(&file)? };
        write_shm_header(&mut mmap, config.width, config.height, slot_count, slot_stride);
        mmap.flush()?;

        std::fs::write(&runner_path, PYTHON_SHM_RUNNER_SCRIPT)?;

        let mut cmd = Command::new(&python_bin);
        cmd.arg("-u")
            .arg(&runner_path)
            .arg(&shm_path)
            .arg(&config.script_path)
            .arg(SHM_HEADER_BYTES.to_string())
            .arg(slot_stride.to_string())
            .args(&config.extra_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_hidden_window(&mut cmd);

        let mut child = cmd.spawn().map_err(|e| {
            let _ = std::fs::remove_file(&runner_path);
            let _ = std::fs::remove_file(&shm_path);
            RuntimeError::PythonWorker(format!(
                "failed to spawn '{}' for '{}': {e}",
                python_bin.display(),
                config.script_path.display()
            ))
        })?;

        let stdin = child.stdin.take().ok_or_else(|| {
            RuntimeError::PythonWorker("failed to capture Python worker stdin".to_owned())
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            RuntimeError::PythonWorker("failed to capture Python worker stdout".to_owned())
        })?;

        let (tx, rx) = mpsc::channel::<Result<String, String>>();
        let reader_thread = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if tx.send(Ok(line.trim().to_owned())).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.to_string()));
                        break;
                    }
                }
            }
        });

        Ok(Self {
            config: PythonWorkerConfig {
                slot_count,
                ..config
            },
            asset_id,
            script_hash,
            slot_stride,
            next_slot: 0,
            shm_path,
            runner_path,
            mmap: Some(mmap),
            child: Some(child),
            stdin: Some(stdin),
            rx,
            reader_thread: Some(reader_thread),
        })
    }

    /// Return the stable deterministic `ImageAsset::id` for this worker.
    #[inline]
    pub fn asset_id(&self) -> u64 {
        self.asset_id
    }

    /// Return the backing SHM file path (useful for diagnostics/tests).
    #[inline]
    pub fn shm_path(&self) -> &Path {
        &self.shm_path
    }

    /// Compute a deterministic `ImageAsset::version` from script hash, frame, seconds, and params.
    pub fn deterministic_version(&self, req: &PythonFrameRequest) -> u64 {
        let mut payload = Vec::with_capacity(96);
        payload.extend_from_slice(&self.script_hash);
        payload.extend_from_slice(&req.frame.to_le_bytes());
        payload.extend_from_slice(&req.seconds.to_bits().to_le_bytes());
        payload.extend_from_slice(&self.config.width.to_le_bytes());
        payload.extend_from_slice(&self.config.height.to_le_bytes());
        payload.extend_from_slice(canonical_json_string(&req.params).as_bytes());
        let digest = sha256_bytes(&payload);
        u64::from_le_bytes(digest[..8].try_into().unwrap_or([1; 8])).max(1)
    }

    /// Render a single frame via the shared-memory slot and return a deterministic [`ImageAsset`].
    pub fn render_frame(&mut self, req: &PythonFrameRequest) -> Result<ImageAsset, RuntimeError> {
        let slot = self.next_slot % self.config.slot_count;
        self.next_slot = self.next_slot.wrapping_add(1);

        let frame_bytes = (self.config.width as usize) * (self.config.height as usize) * 4;
        let slot_offset = SHM_HEADER_BYTES + (slot as usize) * self.slot_stride;

        // Zero target slot deterministically before handing control to Python so stale pixels never leak.
        if let Some(mmap) = self.mmap.as_mut() {
            mmap[slot_offset..slot_offset + frame_bytes].fill(0);
        } else {
            return Err(RuntimeError::PythonWorker("SHM mapping closed".to_owned()));
        }

        let cmd = RunnerCommand {
            cmd: "render",
            slot,
            width: self.config.width,
            height: self.config.height,
            frame: req.frame,
            seconds: req.seconds,
            audio: &req.audio,
            params: &req.params,
        };
        let line = serde_json::to_string(&cmd)?;
        {
            let stdin = self.stdin.as_mut().ok_or_else(|| {
                RuntimeError::PythonWorker("Python worker stdin closed".to_owned())
            })?;
            stdin.write_all(line.as_bytes())?;
            stdin.write_all(b"\n")?;
            stdin.flush()?;
        }

        let resp_line = match self.rx.recv_timeout(self.config.timeout) {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => {
                return Err(RuntimeError::PythonWorker(format!(
                    "worker stdout read error: {e}"
                )));
            }
            Err(RecvTimeoutError::Timeout) => {
                self.kill_child_now();
                return Err(RuntimeError::Timeout {
                    operation: format!("PythonLayer({})", self.config.node_id),
                    timeout_ms: self.config.timeout.as_millis() as u64,
                });
            }
            Err(RecvTimeoutError::Disconnected) => {
                let stderr_msg = self.collect_stderr();
                return Err(RuntimeError::PythonWorker(format!(
                    "Python worker exited unexpectedly{}",
                    if stderr_msg.is_empty() {
                        String::new()
                    } else {
                        format!(": {stderr_msg}")
                    }
                )));
            }
        };

        let resp: RunnerResponse = serde_json::from_str(&resp_line).map_err(|e| {
            RuntimeError::PythonWorker(format!("invalid worker response '{resp_line}': {e}"))
        })?;
        if !resp.ok {
            return Err(RuntimeError::PythonWorker(
                resp.error.unwrap_or_else(|| "unknown Python exception".to_owned()),
            ));
        }

        let read_slot = resp.slot % self.config.slot_count;
        let read_offset = SHM_HEADER_BYTES + (read_slot as usize) * self.slot_stride;
        let mmap = self
            .mmap
            .as_ref()
            .ok_or_else(|| RuntimeError::PythonWorker("SHM mapping closed".to_owned()))?;

        let mut rgba8 = vec![0u8; frame_bytes];
        rgba8.copy_from_slice(&mmap[read_offset..read_offset + frame_bytes]);

        Ok(ImageAsset {
            id: self.asset_id,
            version: self.deterministic_version(req),
            width: self.config.width,
            height: self.config.height,
            rgba8,
        })
    }

    fn kill_child_now(&mut self) {
        self.stdin.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn collect_stderr(&mut self) -> String {
        use std::io::Read;
        let mut msg = String::new();
        if let Some(child) = self.child.as_mut()
            && let Some(mut err) = child.stderr.take()
        {
            let _ = err.read_to_string(&mut msg);
        }
        msg.trim().to_owned()
    }
}

impl Drop for PythonShmWorker {
    fn drop(&mut self) {
        // 1. Politely request shutdown, then close stdin.
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"{\"cmd\":\"shutdown\"}\n");
            let _ = stdin.flush();
        }
        // 2. Wait briefly or forcefully terminate child so its mmap handle closes on Windows.
        if let Some(mut child) = self.child.take() {
            let mut exited = false;
            for _ in 0..20 {
                if let Ok(Some(_)) = child.try_wait() {
                    exited = true;
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
        // 3. Release our mmap BEFORE removing the temporary backing files on Windows.
        self.mmap.take();
        let _ = std::fs::remove_file(&self.shm_path);
        let _ = std::fs::remove_file(&self.runner_path);
    }
}

fn align_up(n: usize, align: usize) -> usize {
    if align == 0 {
        return n;
    }
    n.div_ceil(align) * align
}

fn write_shm_header(
    mmap: &mut MmapMut,
    width: u32,
    height: u32,
    slot_count: u32,
    slot_stride: usize,
) {
    mmap[..SHM_HEADER_BYTES].fill(0);
    mmap[0..8].copy_from_slice(&SHM_MAGIC);
    mmap[8..12].copy_from_slice(&1u32.to_le_bytes()); // version = 1
    mmap[12..16].copy_from_slice(&width.to_le_bytes());
    mmap[16..20].copy_from_slice(&height.to_le_bytes());
    mmap[20..24].copy_from_slice(&slot_count.to_le_bytes());
    mmap[24..32].copy_from_slice(&(slot_stride as u64).to_le_bytes());
}
