//! GPU adapter selection, device creation, and hardware capability telemetry (including RT Cores).

use crate::error::GpuError;
use serde::{Deserialize, Serialize};

/// Adapter selection preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuPreference {
    /// Prefer discrete hardware GPU (e.g. RTX / RX) with hardware RT support, falling back to iGPU.
    #[default]
    HighPerformance,
    /// Opt-in software fallback adapter (e.g. DX12 WARP for headless CI determinism checks).
    SoftwareFallback,
}

/// Hardware adapter report surfaced in diagnostics and benchmark artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterReport {
    /// Adapter marketing name (e.g. `NVIDIA GeForce RTX 5080`).
    pub name: String,
    /// Graphics backend (`Vulkan`, `Dx12`, `Metal`, etc.).
    pub backend: String,
    /// Device class (`DiscreteGpu`, `IntegratedGpu`, `Cpu`, etc.).
    pub device_type: String,
    /// Driver description.
    pub driver: String,
    /// PCI vendor id.
    pub vendor: u32,
    /// PCI device id.
    pub device_id: u32,
    /// Whether hardware ray-tracing acceleration structures (`BLAS`/`TLAS` + inline `ray_query`) are active.
    pub supports_ray_query: bool,
}

/// Shared GPU device and submission queue owned by the render engine.
pub struct GpuContext {
    /// Active wgpu instance (usable by native preview windows to create Swapchain surfaces).
    pub instance: wgpu::Instance,
    /// Selected hardware adapter.
    pub adapter: wgpu::Adapter,
    /// Active wgpu device.
    pub device: wgpu::Device,
    /// Active command queue.
    pub queue: wgpu::Queue,
    /// Selected hardware adapter metadata.
    pub report: AdapterReport,
}

impl GpuContext {
    /// Initialize a new `GpuContext`, honoring `VMOTION_GPU_ADAPTER=warp` and
    /// optional `VMOTION_GPU_BACKEND=vulkan|dx12` overrides.
    pub fn new(preference: GpuPreference) -> Result<Self, GpuError> {
        let env_warp = matches!(
            std::env::var("VMOTION_GPU_ADAPTER")
                .ok()
                .as_deref()
                .map(str::trim),
            Some("warp") | Some("fallback") | Some("cpu")
        );
        let use_software = env_warp || preference == GpuPreference::SoftwareFallback;

        let backend_override = std::env::var("VMOTION_GPU_BACKEND")
            .ok()
            .map(|s| s.trim().to_ascii_lowercase());

        let backends = match backend_override.as_deref() {
            Some("vulkan") | Some("vk") => wgpu::Backends::VULKAN,
            Some("dx12") | Some("d3d12") => wgpu::Backends::DX12,
            Some("metal") => wgpu::Backends::METAL,
            _ => {
                if cfg!(target_os = "windows") {
                    wgpu::Backends::DX12 | wgpu::Backends::VULKAN
                } else if cfg!(target_os = "macos") {
                    wgpu::Backends::METAL
                } else {
                    wgpu::Backends::VULKAN
                }
            }
        };

        let mut instance_desc = wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        };
        #[cfg(target_os = "windows")]
        if let Some(dxc_compiler) = discover_windows_dxc_compiler() {
            instance_desc.backend_options.dx12.shader_compiler = dxc_compiler;
        }

        let instance = wgpu::Instance::new(instance_desc);

        let adapter = if use_software {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                force_fallback_adapter: true,
                compatible_surface: None,
                ..Default::default()
            }))
            .map_err(|e| GpuError::NoAdapter(format!("software fallback failed: {e}")))?
        } else {
            // Enumerate adapters and explicitly rank DiscreteGpu > IntegratedGpu,
            // preferring adapters exposing hardware RT (`EXPERIMENTAL_RAY_QUERY`)
            // while filtering out virtual display adapters.
            let candidates = pollster::block_on(instance.enumerate_adapters(backends));
            let best = candidates
                .into_iter()
                .filter(|a| {
                    let info = a.get_info();
                    matches!(
                        info.device_type,
                        wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu
                    )
                })
                .max_by_key(|a| {
                    let info = a.get_info();
                    let type_score = match info.device_type {
                        wgpu::DeviceType::DiscreteGpu => 200,
                        wgpu::DeviceType::IntegratedGpu => 100,
                        _ => 0,
                    };
                    let rt_score = if a.features().contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY)
                    {
                        60
                    } else {
                        0
                    };
                    let backend_score = match info.backend {
                        wgpu::Backend::Dx12 if cfg!(target_os = "windows") => 20,
                        wgpu::Backend::Metal if cfg!(target_os = "macos") => 20,
                        wgpu::Backend::Vulkan => 15,
                        _ => 0,
                    };
                    type_score + rt_score + backend_score
                });

            match best {
                Some(a) => a,
                None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    force_fallback_adapter: false,
                    compatible_surface: None,
                    ..Default::default()
                }))
                .map_err(|e| GpuError::NoAdapter(e.to_string()))?,
            }
        };

        let info = adapter.get_info();
        let adapter_features = adapter.features();
        let supports_ray_query =
            !use_software && adapter_features.contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY);

        let report = AdapterReport {
            name: info.name.clone(),
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
            driver: format!("{} {}", info.driver, info.driver_info)
                .trim()
                .to_owned(),
            vendor: info.vendor,
            device_id: info.device,
            supports_ray_query,
        };

        let adapter_limits = adapter.limits();
        let mut limits = wgpu::Limits::default().using_resolution(adapter_limits.clone());
        let mut required_features = wgpu::Features::empty();
        let experimental_features = if supports_ray_query {
            required_features |= wgpu::Features::EXPERIMENTAL_RAY_QUERY;
            limits = limits.using_acceleration_structure_values(adapter_limits);
            // SAFETY: `supports_ray_query` is gated on `adapter.features()` reporting
            // `Features::EXPERIMENTAL_RAY_QUERY`, and all BLAS/TLAS builds go through
            // wgpu's safe `build_acceleration_structures` API.
            unsafe { wgpu::ExperimentalFeatures::enabled() }
        } else {
            wgpu::ExperimentalFeatures::disabled()
        };

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("vmotion-v2-gpu-device"),
            required_features,
            required_limits: limits,
            experimental_features,
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            ..Default::default()
        }))
        .map_err(|e| GpuError::DeviceRequest(e.to_string()))?;

        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            report,
        })
    }
}

#[cfg(target_os = "windows")]
fn discover_windows_dxc_compiler() -> Option<wgpu::Dx12Compiler> {
    if let Some(from_env) = wgpu::Dx12Compiler::from_env() {
        return Some(from_env);
    }

    // 1. Check alongside current executable first (portable packaged builds)
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let local = dir.join("dxcompiler.dll");
        if local.is_file() {
            return Some(wgpu::Dx12Compiler::DynamicDxc {
                dxc_path: local.to_string_lossy().into_owned(),
            });
        }
    }

    // 2. Auto-discover latest installed Windows 10/11 SDK x64 dxcompiler.dll (unlocks DX12 SM6.5+ & DXR 1.1!)
    let kits_root = std::path::Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_root) {
        let mut versions: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let candidate = dir.join("x64").join("dxcompiler.dll");
            if candidate.is_file() {
                return Some(wgpu::Dx12Compiler::DynamicDxc {
                    dxc_path: candidate.to_string_lossy().into_owned(),
                });
            }
        }
    }

    None
}
