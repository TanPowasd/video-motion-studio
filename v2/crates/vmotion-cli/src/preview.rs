//! Native Real-Time Interactive GPU Preview Window (`vmotion preview <project.vmotion.json>`).
//!
//! Powered by `winit 0.30` + `wgpu 31` Swapchain surface presenting directly from `GpuRenderer::render_frame_to_view`
//! with ZERO CPU readback, live JSON hot-reload on file save, keyboard transport (`Space` play/pause,
//! `Left`/`Right` step frame, `Home` jump to 0, `S` instant PNG snapshot, `Esc` quit).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};
use vmotion_gpu::{GpuPreference, GpuRenderer, ViewportPresentOptions};
use vmotion_media::write_png;
use vmotion_project::{PreparedProject, load_project};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

struct PreviewApp {
    project_path: PathBuf,
    last_modified: Option<SystemTime>,
    prepared: PreparedProject,
    renderer: GpuRenderer,
    window: Option<Arc<Window>>,
    surface: Option<wgpu::Surface<'static>>,
    surface_config: Option<wgpu::SurfaceConfiguration>,
    playing: bool,
    cur_frame: u64,
    play_anchor_frame: u64,
    play_anchor_time: Instant,
    last_reload_check: Instant,
    fps_window_start: Instant,
    fps_frames: u32,
    measured_fps: f64,
}

impl PreviewApp {
    fn new(project_path: PathBuf) -> Result<Self, Box<dyn std::error::Error>> {
        let spec = load_project(&project_path)?;
        let base_dir = project_path.parent().unwrap_or_else(|| Path::new("."));
        let prepared = PreparedProject::prepare(spec, base_dir, None)?;
        let renderer = GpuRenderer::new(GpuPreference::HighPerformance)?;
        let last_modified = std::fs::metadata(&project_path)
            .and_then(|m| m.modified())
            .ok();
        let now = Instant::now();
        Ok(Self {
            project_path,
            last_modified,
            prepared,
            renderer,
            window: None,
            surface: None,
            surface_config: None,
            playing: true,
            cur_frame: 0,
            play_anchor_frame: 0,
            play_anchor_time: now,
            last_reload_check: now,
            fps_window_start: now,
            fps_frames: 0,
            measured_fps: 0.0,
        })
    }

    fn maybe_hot_reload(&mut self) {
        if self.last_reload_check.elapsed().as_millis() < 350 {
            return;
        }
        self.last_reload_check = Instant::now();
        let Ok(mtime) = std::fs::metadata(&self.project_path).and_then(|m| m.modified()) else {
            return;
        };
        if Some(mtime) == self.last_modified {
            return;
        }
        self.last_modified = Some(mtime);
        let base_dir = self.project_path.parent().unwrap_or_else(|| Path::new("."));
        if let Ok(spec) = load_project(&self.project_path)
            && let Ok(prep) = PreparedProject::prepare(spec, base_dir, None)
        {
            self.prepared = prep;
            self.cur_frame = self
                .cur_frame
                .min(self.prepared.total_frames.saturating_sub(1));
            self.play_anchor_frame = self.cur_frame;
            self.play_anchor_time = Instant::now();
            eprintln!("[vmotion-preview] Hot-reloaded {}", self.project_path.display());
        }
    }

    fn save_instant_snapshot(&mut self) {
        let Ok(base) = self.prepared.base_clock() else {
            return;
        };
        let clk = base.at_frame(self.cur_frame);
        let audio = *self.prepared.audio_timeline.frame_at(self.cur_frame);
        let plan = self.prepared.eval_frame(clk);
        if let Ok(frame) = self.renderer.render_frame(clk, &audio, &plan) {
            let snap_path = self
                .project_path
                .with_file_name(format!("preview-frame-{:04}.png", self.cur_frame));
            if write_png(&snap_path, frame.width, frame.height, &frame.rgba8).is_ok() {
                eprintln!("[vmotion-preview] Saved snapshot -> {}", snap_path.display());
            }
        }
    }

    fn render_current_frame(&mut self) {
        self.maybe_hot_reload();

        if self.playing {
            let elapsed = self.play_anchor_time.elapsed().as_secs_f64();
            let advance = (elapsed * self.prepared.fps.as_f64()).floor() as u64;
            let total = self.prepared.total_frames.max(1);
            self.cur_frame = (self.play_anchor_frame + advance) % total;
        }

        let (Some(surface), Some(cfg)) = (self.surface.as_ref(), self.surface_config.as_ref())
        else {
            return;
        };
        let frame_tex = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(tex)
            | wgpu::CurrentSurfaceTexture::Suboptimal(tex) => tex,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                surface.configure(&self.renderer.ctx.device, cfg);
                return;
            }
            _ => return,
        };

        let non_srgb_fmt = cfg.format.remove_srgb_suffix();
        let view = frame_tex.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(non_srgb_fmt),
            ..Default::default()
        });

        let Ok(base) = self.prepared.base_clock() else {
            return;
        };
        let clk = base.at_frame(self.cur_frame);
        let audio = *self.prepared.audio_timeline.frame_at(self.cur_frame);
        let plan = self.prepared.eval_frame(clk);

        let _ = self.renderer.render_frame_to_view(
            &view,
            non_srgb_fmt,
            Some(ViewportPresentOptions::full_surface(cfg.width, cfg.height)),
            clk,
            &audio,
            &plan,
        );
        self.renderer.ctx.queue.present(frame_tex);

        self.fps_frames += 1;
        let dt = self.fps_window_start.elapsed().as_secs_f64();
        if dt >= 0.4 {
            self.measured_fps = f64::from(self.fps_frames) / dt;
            self.fps_frames = 0;
            self.fps_window_start = Instant::now();
            if let Some(win) = &self.window {
                let state = if self.playing { "PLAY" } else { "PAUSE" };
                win.set_title(&format!(
                    "Vmotion v2 Preview | {} | {state} {:04}/{} ({:.2}s) | {:.1} FPS | [Space/Arrows/S]",
                    self.prepared.spec.title,
                    self.cur_frame,
                    self.prepared.total_frames,
                    clk.seconds(),
                    self.measured_fps
                ));
            }
        }
    }
}

impl ApplicationHandler for PreviewApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!("Vmotion v2 Preview | {}", self.prepared.spec.title))
            .with_inner_size(LogicalSize::new(1280.0, 720.0));
        let Ok(win) = event_loop.create_window(attrs) else {
            event_loop.exit();
            return;
        };
        let win = Arc::new(win);
        let Ok(surface) = self.renderer.ctx.instance.create_surface(win.clone()) else {
            event_loop.exit();
            return;
        };
        let caps = surface.get_capabilities(&self.renderer.ctx.adapter);
        let preferred_fmt = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .unwrap_or(caps.formats[0]);
        let size = win.inner_size();
        let non_srgb = preferred_fmt.remove_srgb_suffix();
        let view_formats = if non_srgb != preferred_fmt {
            vec![non_srgb]
        } else {
            vec![]
        };
        let cfg = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: preferred_fmt,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: size.width.max(2),
            height: size.height.max(2),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats,
        };
        surface.configure(&self.renderer.ctx.device, &cfg);
        self.window = Some(win);
        self.surface = Some(surface);
        self.surface_config = Some(cfg);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if new_size.width >= 2
                    && new_size.height >= 2
                    && let (Some(surface), Some(cfg)) =
                        (self.surface.as_ref(), self.surface_config.as_mut())
                {
                    cfg.width = new_size.width;
                    cfg.height = new_size.height;
                    surface.configure(&self.renderer.ctx.device, cfg);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let total = self.prepared.total_frames.max(1);
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::Escape) => event_loop.exit(),
                    PhysicalKey::Code(KeyCode::Space) => {
                        self.playing = !self.playing;
                        self.play_anchor_frame = self.cur_frame;
                        self.play_anchor_time = Instant::now();
                    }
                    PhysicalKey::Code(KeyCode::ArrowRight) => {
                        self.playing = false;
                        self.cur_frame = (self.cur_frame + 1) % total;
                    }
                    PhysicalKey::Code(KeyCode::ArrowLeft) => {
                        self.playing = false;
                        self.cur_frame = if self.cur_frame == 0 {
                            total - 1
                        } else {
                            self.cur_frame - 1
                        };
                    }
                    PhysicalKey::Code(KeyCode::Home) | PhysicalKey::Code(KeyCode::Digit0) => {
                        self.cur_frame = 0;
                        self.play_anchor_frame = 0;
                        self.play_anchor_time = Instant::now();
                    }
                    PhysicalKey::Code(KeyCode::KeyS) => self.save_instant_snapshot(),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_current_frame();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }
}

/// Launch the interactive native OS preview window for `<project_path>`.
pub(crate) fn run_preview_window(project_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = PreviewApp::new(project_path)?;
    event_loop.run_app(&mut app)?;
    Ok(())
}
