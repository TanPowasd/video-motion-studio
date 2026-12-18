//! GPU Canvas Inbox (`<project_dir>/.vmotion/requests/`):
//! packages human director marquee-box / freehand brush masks (`<id>-mask.png`),
//! optional frame snapshots (`<id>-frame.png`), and exact hit-tested node metadata
//! (`id`, `tag`, `file:line:col`, `props`) into structured `.vmotion/requests/<id>.json`
//! items with full `Open -> Claimed -> Asking -> Done` human-AI co-editing lifecycle.

use crate::error::{ServiceError, ServiceResult};
use crate::journal::{atomic_write_bytes, atomic_write_text, normalize_slash_path, now_epoch_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use vmotion_runtime::EvaluatedNodeMeta;

static INBOX_SEQ: AtomicU64 = AtomicU64::new(1);

/// Lifecycle status of a Canvas Inbox request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxStatus {
    /// Newly created by the human director, awaiting an external AI agent.
    Open,
    /// Claimed by an active AI agent currently working on the edit.
    Claimed,
    /// AI agent posted structured clarifying question(s) for the Studio dialog.
    Asking,
    /// Resolved and summarized by the AI agent (or resolved by human).
    Done,
}

/// Mask geometry authored on the Studio GPU viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxMaskKind {
    /// Axis-aligned rectangular marquee box.
    #[default]
    Box,
    /// Freehand circular brush strokes.
    Brush,
    /// Single click point selection.
    Point,
}

/// Normalized `[0..1]` rectangle on the canvas viewport.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormRect {
    /// Left X in `[0, 1]`.
    pub x: f32,
    /// Top Y in `[0, 1]`.
    pub y: f32,
    /// Width in `[0, 1]`.
    pub w: f32,
    /// Height in `[0, 1]`.
    pub h: f32,
}

/// Normalized `[0..1]` 2D point on the canvas viewport.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormPoint {
    /// Horizontal coordinate in `[0, 1]`.
    pub x: f32,
    /// Vertical coordinate in `[0, 1]`.
    pub y: f32,
}

/// Single option for a multiple-choice clarifying question from an AI agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxQuestionOption {
    /// Machine option identifier.
    pub id: String,
    /// Human-readable label shown in Studio's popup dialog.
    pub label: String,
}

/// Structured clarifying question posted by an AI agent (`inbox_ask`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxQuestion {
    /// Unique question ID within this request.
    pub id: String,
    /// Question prompt shown to the human director.
    pub prompt: String,
    /// Optional quick-pick options (empty allows free-form answer).
    #[serde(default)]
    pub options: Vec<InboxQuestionOption>,
}

/// Human director's answer to an [`InboxQuestion`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxAnswer {
    /// Matching [`InboxQuestion::id`].
    pub question_id: String,
    /// Selected option ID or free-form answer text.
    pub answer: String,
    /// Timestamp in UNIX epoch milliseconds.
    #[serde(default)]
    pub answered_at_ms: u64,
}

/// Hit-tested retained node resolved from `EvaluatedNodeMeta` under the user's mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitNodeInfo {
    /// Stable node ID (explicit `id="..."` or structural path ID).
    pub id: String,
    /// Canonical component/layer tag (`"Text"`, `"Shape2D"`, `"Canvas"`, `"Shader"`, etc.).
    pub tag: String,
    /// Source file path (if available from `oxc` `__source` or `.vmotion.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// 1-based source line number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// 1-based source column number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col: Option<u32>,
    /// Screen-space bounding box `[x, y, width, height]` in canvas pixels.
    pub bbox: [f32; 4],
    /// Evaluated props snapshot for the hit node at this frame.
    pub props: Map<String, JsonValue>,
}

/// Input payload used to create a new GPU Canvas Inbox request.
#[derive(Debug, Clone)]
pub struct CreateInboxInput {
    /// Natural-language director instruction.
    pub prompt: String,
    /// Active timeline frame index.
    pub frame: u64,
    /// Active timeline timestamp in seconds.
    pub seconds: f64,
    /// Optional musical beat index at this frame.
    pub beat_index: Option<f64>,
    /// Optional active `<Section>` ID.
    pub section_id: Option<String>,
    /// Output canvas width in pixels.
    pub canvas_width: u32,
    /// Output canvas height in pixels.
    pub canvas_height: u32,
    /// Selection mask kind (`box`, `brush`, `point`).
    pub mask_kind: InboxMaskKind,
    /// Normalized box bounds when `mask_kind == Box` (or point fallback).
    pub box_norm: Option<NormRect>,
    /// Freehand strokes in normalized `[0..1]` coords when `mask_kind == Brush`.
    pub brush_strokes_norm: Vec<Vec<NormPoint>>,
    /// Brush stroke radius in canvas pixels (default `18.0`).
    pub brush_radius_px: f32,
    /// Evaluated nodes at `frame` used for spatial bbox hit-testing.
    pub nodes: Vec<EvaluatedNodeMeta>,
    /// Optional full-frame RGBA8 pixels to persist alongside as `<id>-frame.png`.
    pub frame_rgba8: Option<Vec<u8>>,
}

/// Persisted Canvas Inbox request stored at `<project_dir>/.vmotion/requests/<id>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InboxRequest {
    /// Unique request identifier (`req-...`).
    pub id: String,
    /// Current lifecycle state (`open`, `claimed`, `asking`, `done`).
    pub status: InboxStatus,
    /// Director's instruction text.
    pub prompt: String,
    /// Frame index where the request was authored.
    pub frame: u64,
    /// Timestamp in seconds where the request was authored.
    pub seconds: f64,
    /// Optional beat index at this timestamp.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beat_index: Option<f64>,
    /// Optional active `<Section>` identifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section_id: Option<String>,
    /// Canvas width in pixels.
    pub canvas_width: u32,
    /// Canvas height in pixels.
    pub canvas_height: u32,
    /// Selection geometry kind (`box`, `brush`, `point`).
    pub mask_kind: InboxMaskKind,
    /// Normalized selection bounding box `[x, y, w, h]` in `[0..1]`.
    pub bbox_norm: [f32; 4],
    /// Relative path to rasterized mask PNG (`.vmotion/requests/<id>-mask.png`).
    pub mask_path: String,
    /// Optional relative path to captured frame PNG (`.vmotion/requests/<id>-frame.png`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_path: Option<String>,
    /// Ranked list of hit-tested nodes intersecting the selection region.
    pub hit_nodes: Vec<HitNodeInfo>,
    /// Clarifying questions asked by the AI agent.
    #[serde(default)]
    pub questions: Vec<InboxQuestion>,
    /// Director's answers to agent questions.
    #[serde(default)]
    pub answers: Vec<InboxAnswer>,
    /// Final completion summary posted by the AI agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Creation timestamp in UNIX epoch milliseconds.
    pub created_at_ms: u64,
    /// Last modification timestamp in UNIX epoch milliseconds.
    pub updated_at_ms: u64,
}

/// Stateless controller managing `<project_dir>/.vmotion/requests/`.
pub struct CanvasInbox;

impl CanvasInbox {
    /// Directory storing Canvas Inbox JSON requests, mask PNGs, and frame captures.
    pub fn requests_dir(project_dir: impl AsRef<Path>) -> PathBuf {
        project_dir.as_ref().join(".vmotion").join("requests")
    }

    /// Create a new Canvas Inbox request:
    /// 1. Rasterizes rectangular marquee box & freehand brush strokes into `<id>-mask.png` via `png`.
    /// 2. Optionally writes `<id>-frame.png` when `frame_rgba8` is provided.
    /// 3. Hit-tests `EvaluatedNodeMeta` bounding boxes against the selection region.
    /// 4. Persists `<id>.json` atomically.
    pub fn create_request(
        project_dir: impl AsRef<Path>,
        input: CreateInboxInput,
    ) -> ServiceResult<InboxRequest> {
        let project_dir = project_dir.as_ref();
        if input.prompt.trim().is_empty() {
            return Err(ServiceError::InvalidInput(
                "inbox request prompt must not be empty".into(),
            ));
        }

        let req_dir = Self::requests_dir(project_dir);
        std::fs::create_dir_all(&req_dir)?;

        let now = now_epoch_ms();
        let seq = INBOX_SEQ.fetch_add(1, Ordering::Relaxed);
        let id = format!("req-{now}-{seq:04}");

        let w = input.canvas_width.clamp(16, 8192);
        let h = input.canvas_height.clamp(16, 8192);
        let brush_radius = if input.brush_radius_px > 0.5 {
            input.brush_radius_px
        } else {
            18.0
        };

        let bbox_norm = compute_selection_bbox_norm(
            input.mask_kind,
            input.box_norm,
            &input.brush_strokes_norm,
            w,
            h,
            brush_radius,
        );

        // 1. Rasterize RGBA mask PNG using the `png` crate
        let mask_rgba = rasterize_mask_rgba8(
            w,
            h,
            input.mask_kind,
            input.box_norm,
            &input.brush_strokes_norm,
            brush_radius,
        );
        let mask_file_name = format!("{id}-mask.png");
        let mask_abs = req_dir.join(&mask_file_name);
        write_rgba8_png(&mask_abs, w, h, &mask_rgba)?;
        let mask_rel = format!(".vmotion/requests/{mask_file_name}");

        // 2. Optional frame PNG capture
        let frame_path = if let Some(rgba) = &input.frame_rgba8 {
            let expected = (w as usize).saturating_mul(h as usize).saturating_mul(4);
            if rgba.len() != expected {
                return Err(ServiceError::InvalidInput(format!(
                    "frame_rgba8 length {} does not match {}x{}x4 ({expected})",
                    rgba.len(),
                    w,
                    h
                )));
            }
            let frame_file_name = format!("{id}-frame.png");
            let frame_abs = req_dir.join(&frame_file_name);
            write_rgba8_png(&frame_abs, w, h, rgba)?;
            Some(format!(".vmotion/requests/{frame_file_name}"))
        } else {
            None
        };

        // 3. Resolve hit nodes intersecting pixel selection rectangle
        let sel_px = [
            bbox_norm[0] * w as f32,
            bbox_norm[1] * h as f32,
            bbox_norm[2] * w as f32,
            bbox_norm[3] * h as f32,
        ];
        let hit_nodes = resolve_hit_nodes(&input.nodes, sel_px, w as f32, h as f32);

        let req = InboxRequest {
            id: id.clone(),
            status: InboxStatus::Open,
            prompt: input.prompt,
            frame: input.frame,
            seconds: input.seconds,
            beat_index: input.beat_index,
            section_id: input.section_id,
            canvas_width: w,
            canvas_height: h,
            mask_kind: input.mask_kind,
            bbox_norm,
            mask_path: mask_rel,
            frame_path,
            hit_nodes,
            questions: Vec::new(),
            answers: Vec::new(),
            summary: None,
            created_at_ms: now,
            updated_at_ms: now,
        };

        save_request_json(project_dir, &req)?;
        Ok(req)
    }

    /// List requests in `<project_dir>/.vmotion/requests/`, optionally filtered by [`InboxStatus`].
    pub fn list_requests(
        project_dir: impl AsRef<Path>,
        status_filter: Option<InboxStatus>,
    ) -> ServiceResult<Vec<InboxRequest>> {
        let req_dir = Self::requests_dir(project_dir);
        if !req_dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for dir_ent in std::fs::read_dir(&req_dir)? {
            let dir_ent = dir_ent?;
            let path = dir_ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(req) = serde_json::from_str::<InboxRequest>(&raw) else {
                continue;
            };
            if status_filter.is_none_or(|f| req.status == f) {
                entries.push(req);
            }
        }
        entries.sort_by(|a, b| {
            a.created_at_ms
                .cmp(&b.created_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(entries)
    }

    /// Fetch a single Canvas Inbox request by `id`.
    pub fn get_request(project_dir: impl AsRef<Path>, id: &str) -> ServiceResult<InboxRequest> {
        let path = request_json_path(project_dir.as_ref(), id)?;
        if !path.is_file() {
            return Err(ServiceError::NotFound(format!(
                "inbox request '{id}' not found at {}",
                normalize_slash_path(&path)
            )));
        }
        let raw = std::fs::read_to_string(&path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Claim an open request (`Open -> Claimed`).
    pub fn claim_request(project_dir: impl AsRef<Path>, id: &str) -> ServiceResult<InboxRequest> {
        let project_dir = project_dir.as_ref();
        let mut req = Self::get_request(project_dir, id)?;
        if req.status == InboxStatus::Done {
            return Err(ServiceError::InvalidInput(format!(
                "cannot claim completed inbox request '{id}'"
            )));
        }
        req.status = InboxStatus::Claimed;
        req.updated_at_ms = now_epoch_ms();
        save_request_json(project_dir, &req)?;
        Ok(req)
    }

    /// Post one or more clarifying questions (`-> Asking`) to be displayed in Studio's popup dialog.
    pub fn ask_questions(
        project_dir: impl AsRef<Path>,
        id: &str,
        questions: Vec<InboxQuestion>,
    ) -> ServiceResult<InboxRequest> {
        if questions.is_empty() {
            return Err(ServiceError::InvalidInput(
                "ask_questions requires at least one question".into(),
            ));
        }
        let project_dir = project_dir.as_ref();
        let mut req = Self::get_request(project_dir, id)?;
        if req.status == InboxStatus::Done {
            return Err(ServiceError::InvalidInput(format!(
                "cannot ask questions on completed inbox request '{id}'"
            )));
        }
        req.questions.extend(questions);
        req.status = InboxStatus::Asking;
        req.updated_at_ms = now_epoch_ms();
        save_request_json(project_dir, &req)?;
        Ok(req)
    }

    /// Submit director answers to pending clarifying questions (`Asking -> Claimed`).
    pub fn answer_questions(
        project_dir: impl AsRef<Path>,
        id: &str,
        answers: Vec<InboxAnswer>,
    ) -> ServiceResult<InboxRequest> {
        if answers.is_empty() {
            return Err(ServiceError::InvalidInput(
                "answer_questions requires at least one answer".into(),
            ));
        }
        let project_dir = project_dir.as_ref();
        let mut req = Self::get_request(project_dir, id)?;
        let now = now_epoch_ms();
        for mut ans in answers {
            if ans.answered_at_ms == 0 {
                ans.answered_at_ms = now;
            }
            if let Some(existing) = req
                .answers
                .iter_mut()
                .find(|a| a.question_id == ans.question_id)
            {
                *existing = ans;
            } else {
                req.answers.push(ans);
            }
        }
        if req.status == InboxStatus::Asking {
            req.status = InboxStatus::Claimed;
        }
        req.updated_at_ms = now;
        save_request_json(project_dir, &req)?;
        Ok(req)
    }

    /// Mark an inbox request as completed (`-> Done`) with a human-readable summary.
    pub fn complete_request(
        project_dir: impl AsRef<Path>,
        id: &str,
        summary: impl Into<String>,
    ) -> ServiceResult<InboxRequest> {
        let project_dir = project_dir.as_ref();
        let mut req = Self::get_request(project_dir, id)?;
        req.status = InboxStatus::Done;
        req.summary = Some(summary.into());
        req.updated_at_ms = now_epoch_ms();
        save_request_json(project_dir, &req)?;
        Ok(req)
    }
}

fn validate_req_id(id: &str) -> ServiceResult<()> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ServiceError::InvalidInput(format!(
            "invalid inbox request id '{id}'"
        )));
    }
    Ok(())
}

fn request_json_path(project_dir: &Path, id: &str) -> ServiceResult<PathBuf> {
    validate_req_id(id)?;
    Ok(CanvasInbox::requests_dir(project_dir).join(format!("{id}.json")))
}

fn save_request_json(project_dir: &Path, req: &InboxRequest) -> ServiceResult<()> {
    let path = request_json_path(project_dir, &req.id)?;
    let json = serde_json::to_string_pretty(req)?;
    atomic_write_text(&path, &json)
}

fn write_rgba8_png(path: &Path, width: u32, height: u32, rgba8: &[u8]) -> ServiceResult<()> {
    let mut encoded = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut encoded, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut writer = enc
            .write_header()
            .map_err(|e| ServiceError::Png(e.to_string()))?;
        writer
            .write_image_data(rgba8)
            .map_err(|e| ServiceError::Png(e.to_string()))?;
    }
    atomic_write_bytes(path, &encoded)
}

fn compute_selection_bbox_norm(
    kind: InboxMaskKind,
    box_norm: Option<NormRect>,
    strokes: &[Vec<NormPoint>],
    width: u32,
    height: u32,
    brush_radius_px: f32,
) -> [f32; 4] {
    let mut min_x = 1.0f32;
    let mut min_y = 1.0f32;
    let mut max_x = 0.0f32;
    let mut max_y = 0.0f32;
    let mut has_any = false;

    if let Some(b) = box_norm {
        let x0 = b.x.clamp(0.0, 1.0);
        let y0 = b.y.clamp(0.0, 1.0);
        let x1 = (b.x + b.w.max(0.0)).clamp(0.0, 1.0);
        let y1 = (b.y + b.h.max(0.0)).clamp(0.0, 1.0);
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
        has_any = true;
    }

    if kind == InboxMaskKind::Brush || !strokes.is_empty() {
        let rx = brush_radius_px / (width.max(1) as f32);
        let ry = brush_radius_px / (height.max(1) as f32);
        for stroke in strokes {
            for pt in stroke {
                min_x = min_x.min((pt.x - rx).clamp(0.0, 1.0));
                min_y = min_y.min((pt.y - ry).clamp(0.0, 1.0));
                max_x = max_x.max((pt.x + rx).clamp(0.0, 1.0));
                max_y = max_y.max((pt.y + ry).clamp(0.0, 1.0));
                has_any = true;
            }
        }
    }

    if !has_any {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let w = (max_x - min_x).max(1.0 / (width.max(1) as f32));
    let h = (max_y - min_y).max(1.0 / (height.max(1) as f32));
    [min_x, min_y, w.min(1.0 - min_x), h.min(1.0 - min_y)]
}

/// Deterministically rasterize rectangular marquee box and/or freehand brush strokes into an RGBA8 mask.
fn rasterize_mask_rgba8(
    width: u32,
    height: u32,
    kind: InboxMaskKind,
    box_norm: Option<NormRect>,
    strokes: &[Vec<NormPoint>],
    brush_radius_px: f32,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut buf = vec![0u8; w.saturating_mul(h).saturating_mul(4)];
    const MASK_COLOR: [u8; 4] = [255, 56, 112, 255];

    if let Some(b) = box_norm
        && (kind == InboxMaskKind::Box || kind == InboxMaskKind::Point || strokes.is_empty())
    {
        let x0 = ((b.x.clamp(0.0, 1.0) * width as f32).floor() as usize).min(w);
        let y0 = ((b.y.clamp(0.0, 1.0) * height as f32).floor() as usize).min(h);
        let x1 = (((b.x + b.w.max(0.0)).clamp(0.0, 1.0) * width as f32).ceil() as usize)
            .max(x0.saturating_add(1))
            .min(w);
        let y1 = (((b.y + b.h.max(0.0)).clamp(0.0, 1.0) * height as f32).ceil() as usize)
            .max(y0.saturating_add(1))
            .min(h);
        for y in y0..y1 {
            let row = y * w;
            for x in x0..x1 {
                let off = (row + x) * 4;
                buf[off..off + 4].copy_from_slice(&MASK_COLOR);
            }
        }
    }

    let r = brush_radius_px.max(1.5);
    let r2 = r * r;
    for stroke in strokes {
        if stroke.is_empty() {
            continue;
        }
        if stroke.len() == 1 {
            let cx = stroke[0].x * width as f32;
            let cy = stroke[0].y * height as f32;
            paint_capsule(&mut buf, w, h, cx, cy, cx, cy, r, r2, MASK_COLOR);
        } else {
            for seg in stroke.windows(2) {
                let ax = seg[0].x * width as f32;
                let ay = seg[0].y * height as f32;
                let bx = seg[1].x * width as f32;
                let by = seg[1].y * height as f32;
                paint_capsule(&mut buf, w, h, ax, ay, bx, by, r, r2, MASK_COLOR);
            }
        }
    }

    buf
}

#[allow(clippy::too_many_arguments)]
fn paint_capsule(
    buf: &mut [u8],
    w: usize,
    h: usize,
    ax: f32,
    ay: f32,
    bx: f32,
    by: f32,
    r: f32,
    r2: f32,
    color: [u8; 4],
) {
    let min_x = ((ax.min(bx) - r).floor().max(0.0) as usize).min(w);
    let max_x = ((ax.max(bx) + r).ceil().max(0.0) as usize).min(w);
    let min_y = ((ay.min(by) - r).floor().max(0.0) as usize).min(h);
    let max_y = ((ay.max(by) + r).ceil().max(0.0) as usize).min(h);
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;

    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        let row = y * w;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let t = if len2 > 1e-6 {
                (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = ax + dx * t;
            let cy = ay + dy * t;
            let dist2 = (px - cx) * (px - cx) + (py - cy) * (py - cy);
            if dist2 <= r2 {
                let off = (row + x) * 4;
                buf[off..off + 4].copy_from_slice(&color);
            }
        }
    }
}

fn resolve_hit_nodes(
    nodes: &[EvaluatedNodeMeta],
    sel_px: [f32; 4],
    canvas_w: f32,
    canvas_h: f32,
) -> Vec<HitNodeInfo> {
    let sx0 = sel_px[0];
    let sy0 = sel_px[1];
    let sx1 = sel_px[0] + sel_px[2].max(1.0);
    let sy1 = sel_px[1] + sel_px[3].max(1.0);
    let canvas_area = (canvas_w * canvas_h).max(1.0);

    let mut ranked: Vec<(u8, f32, HitNodeInfo)> = Vec::new();
    for node in nodes {
        let [nx, ny, nw, nh] = node.bbox;
        if nw <= 0.0 || nh <= 0.0 {
            continue;
        }
        let ix0 = sx0.max(nx);
        let iy0 = sy0.max(ny);
        let ix1 = sx1.min(nx + nw);
        let iy1 = sy1.min(ny + nh);
        if ix1 <= ix0 || iy1 <= iy0 {
            continue;
        }

        let node_area = (nw * nh).max(1.0);
        let is_container = matches!(node.tag.as_str(), "Video" | "Section" | "Scene3D" | "PostFx");
        let is_full_canvas = node_area >= canvas_area * 0.92;
        let tier: u8 = if is_container {
            2
        } else if is_full_canvas {
            1
        } else {
            0
        };

        ranked.push((
            tier,
            node_area,
            HitNodeInfo {
                id: node.id.clone(),
                tag: node.tag.clone(),
                file: node.source.as_ref().map(|s| s.file.clone()),
                line: node.source.as_ref().map(|s| s.line),
                col: node.source.as_ref().map(|s| s.col),
                bbox: node.bbox,
                props: node.props.clone(),
            },
        ));
    }

    // Specific hit elements first (smallest bbox area first), then full-canvas shaders/canvas, then containers.
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.total_cmp(&b.1))
            .then_with(|| a.2.id.cmp(&b.2.id))
    });

    ranked.into_iter().map(|(_, _, info)| info).collect()
}
