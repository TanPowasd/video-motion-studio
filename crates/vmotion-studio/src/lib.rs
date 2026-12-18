#![deny(missing_docs)]
//! Layer 4: Hybrid Native Desktop Studio (`winit 0.30` + Zero-Copy `wgpu` Viewport +
//! Transparent `wry` WebView2 Embedded `studio-ui` + `cpal` Audio-Master Sync).
//!
//! Architecture:
//! - [`assets`]: `rust-embed` bundle of `v2/studio-ui/dist` served via custom `vmotion://localhost/` protocol (zero TCP port)
//! - [`viewport`]: zero-copy `wgpu::Surface` presentation cropped to `#viewport-slot`, preview scale, 3D orbit, GPU overlays
//! - [`bridge`] & [`ipc_handlers`]: complete 37-command / 9-event IPC protocol matching `v2/studio-ui/IPC_PROTOCOL.md`
//! - [`domain_mutations`]: journal-backed NLE, Music FL DAW, and 3D Forge mutations sharing one `Ctrl+Z` stack
//! - [`export_worker`]: non-blocking background exporter streaming `export_progress`
//! - [`app`]: native desktop shell and automated `--smoke-test [--screenshot <out.png>]` verification gate.

pub mod ae_mutations;
pub mod app;
pub mod assets;
pub mod bridge;
pub mod domain_mutations;
mod domain_mutations_media;
pub mod export_worker;
pub mod ipc_handlers;
mod ipc_handlers_domains;
pub mod ipc_types;
mod ipc_types_domains;
pub mod starter_project;
pub mod state_builder;
mod state_builder_domains;
pub mod viewport;

/// Workspace version of `vmotion-studio`.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use app::{SmokeIpcChecks, SmokeTestSummary, StudioCliArgs, run_studio};
pub use assets::{
    STUDIO_ENTRY_URL, STUDIO_PROTOCOL_SCHEME, SharedViewportFrame, StudioUiAssets,
    ViewportFramePacket, has_embedded_bundle, list_embedded_paths, mime_type_for_path,
    new_shared_viewport_frame, normalize_asset_path, serve_protocol_request,
    serve_protocol_request_with_frame,
};
pub use bridge::StudioBridge;
pub use ipc_handlers::{CANONICAL_IPC_COMMANDS, dispatch_ipc_request};
pub use ipc_types::{
    HostEvent, IpcRequest, IpcResponse, PreviewScale, StudioStateUi, TransportState,
    ViewportBounds, ViewportTool, WorkspaceMode,
};
pub use starter_project::{STARTER_TSX_SOURCE, create_starter_project, default_startup_project};
pub use viewport::{OrbitCameraOffset, ViewportEngine};
