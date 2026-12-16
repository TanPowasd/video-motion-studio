//! Unified visual + audio + video-scope + determinism audit (`audit_project`)
//! and 3-panel GPU frame comparison (`diff_frames`: `Left | Right | 4x Error Heatmap`).

use crate::error::{ServiceError, ServiceResult};
use crate::journal::normalize_slash_path;
use crate::session::ProjectSession;
use serde::{Deserialize, Serialize};
use std::path::Path;
use vmotion_gpu::GpuRenderer;
use vmotion_media::{resize_rgba8_bilinear, write_png};
use vmotion_native_cpp::diff_rgba8;
use vmotion_nle::{NleFrameScopes, compute_frame_scopes};

/// Severity tag for an audit finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditSeverity {
    /// Informational telemetry note.
    Info,
    /// Visual/audio quality warning (e.g. black frame, clipped highlights, text overflow).
    Warn,
    /// Hard correctness failure (e.g. non-zero determinism drift).
    Error,
}

/// Structured anomaly reported by [`audit_project`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditAnomaly {
    /// Deterministic anomaly identifier.
    pub id: String,
    /// Severity level (`info`, `warn`, `error`).
    pub severity: AuditSeverity,
    /// Machine-readable diagnostic code.
    pub code: String,
    /// Human- and AI-readable explanation.
    pub message: String,
    /// Optional frame index where the anomaly occurred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
}

/// Per-frame GPU scope and node-bounds telemetry sampled during [`audit_project`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameAuditSample {
    /// Sampled frame index.
    pub frame: u64,
    /// Timestamp in seconds.
    pub seconds: f64,
    /// AI-readable BT.709 luma/RGB/saturation/skin scopes from `vmotion-nle`.
    pub scopes: NleFrameScopes,
    /// IDs of evaluated nodes whose bounding boxes extend outside the canvas viewport.
    pub out_of_bounds_nodes: Vec<String>,
    /// Total GPU+CPU frame render latency in microseconds.
    pub profile_total_micros: u64,
}

/// Complete visual, audio, scope, and determinism inspection report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VisualAuditReport {
    /// `true` when zero `Error`-severity anomalies occurred (`determinism_max_diff == 0`).
    pub passed: bool,
    /// Number of evenly-spaced frames sampled on GPU.
    pub sample_count: usize,
    /// Per-frame video scopes and layout checks.
    pub samples: Vec<FrameAuditSample>,
    /// All anomalies discovered across frames, layout, audio, and determinism checks.
    pub anomalies: Vec<AuditAnomaly>,
    /// Integrated loudness before mastering (LUFS).
    pub audio_pre_lufs: f32,
    /// Integrated loudness after mastering (LUFS).
    pub audio_post_lufs: f32,
    /// Mastered true peak linear amplitude (`<= 1.0`).
    pub audio_true_peak: f32,
    /// Whether audio meets true-peak (`<= 0.99`) and loudness compliance checks.
    pub audio_compliant: bool,
    /// Midpoint frame index verified twice for bit-exact determinism.
    pub determinism_frame: u64,
    /// Maximum per-channel pixel drift across repeated GPU renders (`0` = bit-exact).
    pub determinism_max_diff: u32,
    /// Active GPU adapter name.
    pub adapter: String,
}

/// Quantitative & visual diff summary returned by [`diff_frames`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameDiffReport {
    /// Normalized path to the written 3-panel PNG (`Left | Right | 4x Error Heatmap`).
    pub output_path: String,
    /// Single-panel width in pixels (output PNG width is `width * 3 + 8`).
    pub width: u32,
    /// Single-panel height in pixels.
    pub height: u32,
    /// Evaluated timestamp in seconds.
    pub time_sec: f64,
    /// Maximum per-channel absolute difference across RGBA8 (`0..=255`).
    pub max_channel_diff: u32,
    /// Mean absolute per-channel difference across all channels.
    pub mean_abs_diff: f64,
    /// Number of pixels where any RGBA channel differed.
    pub changed_pixels: u64,
    /// Total pixels compared (`width * height`).
    pub total_pixels: u64,
    /// Percentage of changed pixels in `[0.0, 100.0]`.
    pub changed_pixel_pct: f64,
}

/// Run a full GPU visual, video-scope, node-clipping, audio LUFS/TruePeak, and midpoint
/// bit-exact determinism audit on `session`.
pub fn audit_project(
    session: &mut ProjectSession,
    renderer: &mut GpuRenderer,
    sample_count: usize,
) -> ServiceResult<VisualAuditReport> {
    let base_clock = session.active().base_clock()?;
    let total_frames = session.active().total_frames().max(1);
    let n = sample_count.clamp(1, 24).min(total_frames as usize);

    let mut frame_indices = Vec::with_capacity(n);
    if n == 1 {
        frame_indices.push(total_frames / 2);
    } else {
        for i in 0..n {
            let f = ((i as u64) * total_frames.saturating_sub(1)) / ((n - 1) as u64);
            if !frame_indices.contains(&f) {
                frame_indices.push(f);
            }
        }
    }

    let mut samples = Vec::with_capacity(frame_indices.len());
    let mut anomalies = Vec::new();
    let mut anomaly_seq = 1u32;

    let mut push_anomaly = |severity: AuditSeverity,
                            code: &str,
                            message: String,
                            frame: Option<u64>| {
        anomalies.push(AuditAnomaly {
            id: format!("aud-{anomaly_seq:03}"),
            severity,
            code: code.to_owned(),
            message,
            frame,
        });
        anomaly_seq += 1;
    };

    let cw = base_clock.width as f32;
    let ch = base_clock.height as f32;

    for &frame_idx in &frame_indices {
        let clock = base_clock.at_frame(frame_idx);
        let audio = *session.active().audio_timeline().frame_at(frame_idx);
        let (plan, nodes) = session.eval_frame(clock)?;
        let rendered = renderer.render_frame(clock, &audio, &plan)?;
        let scopes = compute_frame_scopes(rendered.width, rendered.height, &rendered.rgba8);

        if scopes.luma_max < 0.02 || scopes.black_clip_ratio > 0.99 {
            push_anomaly(
                AuditSeverity::Warn,
                "black_frame",
                format!(
                    "Frame {frame_idx} ({:.2}s) appears nearly black (luma_max={:.3}, black_clip={:.1}%)",
                    clock.seconds(),
                    scopes.luma_max,
                    scopes.black_clip_ratio * 100.0
                ),
                Some(frame_idx),
            );
        }
        if scopes.highlight_clip_ratio > 0.12 {
            push_anomaly(
                AuditSeverity::Warn,
                "highlight_clip",
                format!(
                    "Frame {frame_idx} ({:.2}s) clips {:.1}% highlights above IRE 98%",
                    clock.seconds(),
                    scopes.highlight_clip_ratio * 100.0
                ),
                Some(frame_idx),
            );
        }

        let mut oob_nodes = Vec::new();
        for node in &nodes {
            let checkable = matches!(
                node.tag.as_str(),
                "Text" | "Shape2D" | "Image2D" | "GlassPanel"
            );
            if !checkable {
                continue;
            }
            let [nx, ny, nw, nh] = node.bbox;
            if nw <= 0.5 || nh <= 0.5 {
                continue;
            }
            let margin = 4.0;
            if nx < -margin || ny < -margin || (nx + nw) > (cw + margin) || (ny + nh) > (ch + margin)
            {
                oob_nodes.push(node.id.clone());
                push_anomaly(
                    AuditSeverity::Warn,
                    "node_out_of_bounds",
                    format!(
                        "Node '{}' ({}) bbox [{:.1}, {:.1}, {:.1}, {:.1}] extends outside {}x{} canvas",
                        node.id, node.tag, nx, ny, nw, nh, base_clock.width, base_clock.height
                    ),
                    Some(frame_idx),
                );
            }
        }

        samples.push(FrameAuditSample {
            frame: frame_idx,
            seconds: clock.seconds(),
            scopes,
            out_of_bounds_nodes: oob_nodes,
            profile_total_micros: rendered.profile.total_micros,
        });
    }

    // Audio LUFS & True Peak compliance check
    let loudness = *session.active().loudness();
    let mut audio_compliant = true;
    if loudness.true_peak > 0.99 {
        audio_compliant = false;
        push_anomaly(
            AuditSeverity::Warn,
            "audio_true_peak_exceeded",
            format!(
                "Master audio true peak {:.3} exceeds safe 0.99 ceiling",
                loudness.true_peak
            ),
            None,
        );
    }
    if loudness.true_peak > 0.01 && (loudness.post_lufs > -8.0 || loudness.post_lufs < -28.0) {
        audio_compliant = false;
        push_anomaly(
            AuditSeverity::Warn,
            "audio_lufs_out_of_range",
            format!(
                "Master audio loudness {:.2} LUFS falls outside broadcast target band [-28, -8] LUFS",
                loudness.post_lufs
            ),
            None,
        );
    }

    // Midpoint bit-exact determinism double-render check
    let det_frame = total_frames / 2;
    let det_clock = base_clock.at_frame(det_frame);
    let det_audio = *session.active().audio_timeline().frame_at(det_frame);
    let (plan_a, _) = session.eval_frame(det_clock)?;
    let (plan_b, _) = session.eval_frame(det_clock)?;
    let render_a = renderer.render_frame(det_clock, &det_audio, &plan_a)?;
    let render_b = renderer.render_frame(det_clock, &det_audio, &plan_b)?;
    let diff = diff_rgba8(&render_a.rgba8, &render_b.rgba8)?;
    let determinism_max_diff = diff.max_channel_diff;

    if determinism_max_diff != 0 {
        push_anomaly(
            AuditSeverity::Error,
            "determinism_drift",
            format!(
                "Midpoint frame {det_frame} double-render drifted by {determinism_max_diff} LSB (expected 0)"
            ),
            Some(det_frame),
        );
    }

    let passed = !anomalies.iter().any(|a| a.severity == AuditSeverity::Error);
    let adapter = renderer.ctx.report.name.clone();

    Ok(VisualAuditReport {
        passed,
        sample_count: samples.len(),
        samples,
        anomalies,
        audio_pre_lufs: loudness.pre_lufs,
        audio_post_lufs: loudness.post_lufs,
        audio_true_peak: loudness.true_peak,
        audio_compliant,
        determinism_frame: det_frame,
        determinism_max_diff,
        adapter,
    })
}

/// Render `proj_a` and `proj_b` at `time_sec` on GPU and write a 3-panel comparison PNG
/// (`Left | Right | 4x Error Heatmap`) to `out_png` along with exact pixel-diff metrics.
pub fn diff_frames(
    proj_a: &mut ProjectSession,
    proj_b: &mut ProjectSession,
    time_sec: f64,
    out_png: impl AsRef<Path>,
    renderer: &mut GpuRenderer,
) -> ServiceResult<FrameDiffReport> {
    let t = time_sec.max(0.0);

    let base_a = proj_a.active().base_clock()?;
    let frame_a = base_a
        .fps
        .seconds_to_frame(t)
        .min(proj_a.active().total_frames().saturating_sub(1));
    let clock_a = base_a.at_frame(frame_a);
    let audio_a = *proj_a.active().audio_timeline().frame_at(frame_a);
    let (plan_a, _) = proj_a.eval_frame(clock_a)?;
    let rendered_a = renderer.render_frame(clock_a, &audio_a, &plan_a)?;

    let base_b = proj_b.active().base_clock()?;
    let frame_b = base_b
        .fps
        .seconds_to_frame(t)
        .min(proj_b.active().total_frames().saturating_sub(1));
    let clock_b = base_b.at_frame(frame_b);
    let audio_b = *proj_b.active().audio_timeline().frame_at(frame_b);
    let (plan_b, _) = proj_b.eval_frame(clock_b)?;
    let rendered_b = renderer.render_frame(clock_b, &audio_b, &plan_b)?;

    let w = rendered_a.width;
    let h = rendered_a.height;
    let rgba_b = if rendered_b.width == w && rendered_b.height == h {
        rendered_b.rgba8
    } else {
        resize_rgba8_bilinear(&rendered_b.rgba8, rendered_b.width, rendered_b.height, w, h)
    };

    if rendered_a.rgba8.len() != rgba_b.len() {
        return Err(ServiceError::InvalidInput(
            "compared frames have mismatched RGBA8 buffer lengths".into(),
        ));
    }

    let diff_stats = diff_rgba8(&rendered_a.rgba8, &rgba_b)?;
    let total_pixels = u64::from(w).saturating_mul(u64::from(h));
    let mut changed_pixels = 0u64;
    let mut heatmap = vec![0u8; rendered_a.rgba8.len()];

    for (idx, (pa, pb)) in rendered_a
        .rgba8
        .chunks_exact(4)
        .zip(rgba_b.chunks_exact(4))
        .enumerate()
    {
        let dr = pa[0].abs_diff(pb[0]);
        let dg = pa[1].abs_diff(pb[1]);
        let db = pa[2].abs_diff(pb[2]);
        let da = pa[3].abs_diff(pb[3]);
        let max_d = dr.max(dg).max(db).max(da);
        if max_d > 0 {
            changed_pixels += 1;
        }
        let amplified = (u32::from(max_d) * 4).min(255) as u8;
        let heat = heatmap_ramp(amplified);
        let off = idx * 4;
        heatmap[off..off + 4].copy_from_slice(&heat);
    }

    let gap = 4u32;
    let panel_w = w;
    let out_w = panel_w * 3 + gap * 2;
    let out_h = h;
    let mut canvas = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    for px in canvas.chunks_exact_mut(4) {
        px.copy_from_slice(&[24, 28, 38, 255]);
    }

    blit_panel(&mut canvas, out_w, 0, &rendered_a.rgba8, panel_w, h);
    blit_panel(&mut canvas, out_w, panel_w + gap, &rgba_b, panel_w, h);
    blit_panel(
        &mut canvas,
        out_w,
        (panel_w + gap) * 2,
        &heatmap,
        panel_w,
        h,
    );

    let out_png = out_png.as_ref();
    write_png(out_png, out_w, out_h, &canvas)?;

    let changed_pixel_pct = if total_pixels > 0 {
        (changed_pixels as f64 / total_pixels as f64) * 100.0
    } else {
        0.0
    };

    Ok(FrameDiffReport {
        output_path: normalize_slash_path(out_png),
        width: w,
        height: h,
        time_sec: t,
        max_channel_diff: diff_stats.max_channel_diff,
        mean_abs_diff: diff_stats.mean_abs_diff,
        changed_pixels,
        total_pixels,
        changed_pixel_pct,
    })
}

fn blit_panel(dst: &mut [u8], dst_w: u32, dst_x: u32, src: &[u8], src_w: u32, src_h: u32) {
    let row_bytes = (src_w as usize) * 4;
    for y in 0..src_h {
        let src_off = (y as usize) * row_bytes;
        let dst_off = ((y * dst_w + dst_x) as usize) * 4;
        if src_off + row_bytes <= src.len() && dst_off + row_bytes <= dst.len() {
            dst[dst_off..dst_off + row_bytes].copy_from_slice(&src[src_off..src_off + row_bytes]);
        }
    }
}

fn heatmap_ramp(v: u8) -> [u8; 4] {
    if v == 0 {
        return [10, 14, 24, 255];
    }
    let t = f32::from(v) / 255.0;
    let (r, g, b) = if t < 0.33 {
        let k = t / 0.33;
        (16.0, 60.0 + 180.0 * k, 120.0 + 135.0 * k)
    } else if t < 0.66 {
        let k = (t - 0.33) / 0.33;
        (16.0 + 239.0 * k, 240.0, 255.0 * (1.0 - k))
    } else {
        let k = (t - 0.66) / 0.34;
        (255.0, 240.0 * (1.0 - k * 0.82), 32.0 * k)
    };
    [
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        255,
    ]
}
