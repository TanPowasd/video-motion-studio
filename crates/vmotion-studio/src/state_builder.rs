//! Authoritative `vmotion-service` → `StudioStateUi` state hydration & telemetry builders.

pub use crate::state_builder_domains::{
    build_forge3d_state, build_forge3d_state_from_spec, build_music_state,
    build_music_state_from_song,
};

use crate::ae_mutations::{
    blend_mode_to_str, extract_ae_layers_and_postfx, extract_clip_keyframes,
    extract_clip_transition,
};
use crate::ipc_types::{
    AeLayerUi, AuditWarningUi, ChromaKeyStateUi, ClipTransformEffect, ColorGrade3WayUi,
    CompPostFxUi, CurveChannelsUi, CurvePointUi, DiagnosticsStateUi, EditInspectorState,
    HotReloadErrorUi, InboxQuestionOptionUi, InboxQuestionUi, InboxRequestUi, MediaPoolItemUi,
    MotionNodeUi, OverrideEntryUi, ProjectMeta, TimelineClip, TimelineMarker, TimelineState,
    TimelineTrack, TrackKind, TransportState, VectorMaskStateUi, VideoScopesUi, WaveformData,
    WritebackItemUi, WritebackPlanUi,
};
use crate::state_builder_domains::{CHANNEL_PALETTE, rgb_to_hex};
use crate::viewport::ViewportEngine;
use serde_json::Map;
use vmotion_audio::AudioMasterClock;
use vmotion_core::VectorMaskShape;
use vmotion_nle::{NleFrameScopes, NleSequenceSpec};
use vmotion_runtime::EvaluatedNodeMeta;
use vmotion_service::{
    AuditSeverity, InboxRequest, InboxStatus, JournalStatus, ProjectSession, ReloadDiagnostic,
    VisualAuditReport, WritebackPlan, WritebackStatus, normalize_slash_path, now_epoch_ms,
};

/// Build [`ProjectMeta`] for the active [`ProjectSession`].
pub fn build_project_meta(session: &ProjectSession) -> ProjectMeta {
    let active = session.active();
    let (width, height) = active.dimensions();
    let entry_file = active
        .entry_path()
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project.vmotion.json")
        .to_owned();
    let title = active.title();
    let name = if title.trim().is_empty() {
        session
            .project_dir()
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Vmotion Project")
            .to_owned()
    } else {
        title
    };
    ProjectMeta {
        name,
        path: normalize_slash_path(session.project_dir()),
        entry_file,
        kind: active.kind().as_str().to_owned(),
        width,
        height,
        fps: active.fps().as_f64(),
        duration_sec: active.duration_sec(),
    }
}

/// Build high-frequency [`TransportState`] driven directly by `AudioMasterClock` and `ProjectJournal`.
pub fn build_transport_state(
    session: &ProjectSession,
    audio_clock: &AudioMasterClock,
    viewport: &ViewportEngine,
    journal: &JournalStatus,
) -> TransportState {
    let active = session.active();
    let fps = active.fps().as_f64().max(1.0);
    let total_frames = active.total_frames().max(1);
    let bpm = active.bpm().max(1.0);
    let raw_sec = audio_clock
        .current_seconds()
        .clamp(0.0, active.duration_sec().max(0.0));
    let frame = ((raw_sec * fps).round() as u64).min(total_frames.saturating_sub(1));
    let seconds = frame as f64 / fps;
    let beat = seconds * (bpm / 60.0);
    let (peak_l, peak_r) = sample_live_audio_peaks(
        active.audio_track(),
        seconds,
        audio_clock.is_playing(),
        audio_clock.is_muted(),
        audio_clock.volume(),
    );

    TransportState {
        playing: audio_clock.is_playing(),
        looping: audio_clock.is_looping(),
        frame,
        total_frames,
        fps,
        seconds,
        bpm,
        beat,
        preview_scale: viewport.preview_scale(),
        agent_on_hold: journal.agent_on_hold,
        can_undo: journal.can_undo,
        can_redo: journal.can_redo,
        undo_label: journal.undo_label.clone(),
        redo_label: journal.redo_label.clone(),
        peak_l,
        peak_r,
    }
}

fn sample_live_audio_peaks(
    track: &vmotion_audio::AudioTrack,
    seconds: f64,
    playing: bool,
    muted: bool,
    volume: f32,
) -> (f32, f32) {
    if !playing || muted || volume <= 0.0 || track.samples.is_empty() || track.sample_rate == 0 {
        return (0.0, 0.0);
    }
    let ch = (track.channels as usize).max(1);
    let total_frames = track.samples.len() / ch;
    if total_frames == 0 {
        return (0.0, 0.0);
    }
    let start_frame = ((seconds.max(0.0) * track.sample_rate as f64) as usize).min(total_frames - 1);
    let window = ((track.sample_rate as usize) / 30).clamp(64, 2048);
    let end_frame = (start_frame + window).min(total_frames);
    let mut pl = 0.0f32;
    let mut pr = 0.0f32;
    for f in start_frame..end_frame {
        let base = f * ch;
        let l = track.samples[base].abs();
        let r = if ch >= 2 { track.samples[base + 1].abs() } else { l };
        if l > pl {
            pl = l;
        }
        if r > pr {
            pr = r;
        }
    }
    ((pl * volume).clamp(0.0, 1.0), (pr * volume).clamp(0.0, 1.0))
}

/// Convert [`ReloadDiagnostic`] into [`HotReloadErrorUi`].
pub fn build_hot_reload_error(diag: &ReloadDiagnostic) -> HotReloadErrorUi {
    HotReloadErrorUi {
        file: diag.file.clone(),
        line: diag.line,
        col: diag.col,
        message: diag.message.clone(),
        snippet: diag.snippet.clone(),
    }
}

/// Convert [`VisualAuditReport`] into [`DiagnosticsStateUi`].
pub fn build_diagnostics_from_audit(
    report: &VisualAuditReport,
    hot_reload_error: Option<HotReloadErrorUi>,
) -> DiagnosticsStateUi {
    let mut warnings: Vec<AuditWarningUi> = report
        .anomalies
        .iter()
        .map(|a| AuditWarningUi {
            id: a.id.clone(),
            severity: match a.severity {
                AuditSeverity::Info => "info",
                AuditSeverity::Warn => "warn",
                AuditSeverity::Error => "error",
            }
            .to_owned(),
            code: a.code.clone(),
            message: a.message.clone(),
            frame: a.frame,
        })
        .collect();

    if report.determinism_max_diff == 0 {
        warnings.insert(
            0,
            AuditWarningUi {
                id: "aud-det-ok".to_owned(),
                severity: "info".to_owned(),
                code: "DETERMINISM_OK".to_owned(),
                message: format!(
                    "Dual-render verification passed on frame {} (determinism_max_diff = 0, {:.1} LUFS)",
                    report.determinism_frame, report.audio_post_lufs
                ),
                frame: Some(report.determinism_frame),
            },
        );
    }

    DiagnosticsStateUi {
        hot_reload_error,
        audit_warnings: warnings,
        last_determinism_diff: Some(report.determinism_max_diff),
    }
}

/// Convert `vmotion_nle::NleFrameScopes` into compact [`VideoScopesUi`].
pub fn build_video_scopes_ui(scopes: &NleFrameScopes) -> VideoScopesUi {
    let mut bars = vec![0.0f32; 16];
    let step = (scopes.luma_histogram.len() / 16).max(1);
    let mut max_bin = 0.001f32;
    for (i, slot) in bars.iter_mut().enumerate() {
        let start = i * step;
        let end = (start + step).min(scopes.luma_histogram.len());
        let sum: f32 = scopes.luma_histogram[start..end].iter().copied().sum();
        *slot = sum;
        if sum > max_bin {
            max_bin = sum;
        }
    }
    for b in &mut bars {
        *b = ((*b / max_bin) * 100.0).clamp(0.0, 100.0);
    }

    VideoScopesUi {
        luma_mean: scopes.luma_mean,
        r_mean: scopes.rgb_means[0],
        g_mean: scopes.rgb_means[1],
        b_mean: scopes.rgb_means[2],
        black_clip_pct: scopes.black_clip_ratio * 100.0,
        white_clip_pct: scopes.highlight_clip_ratio * 100.0,
        skin_deviation_deg: scopes.skin_tone_deviation_deg.unwrap_or(0.0),
        histogram_luma: bars,
    }
}

/// Convert a `vmotion-service` [`InboxRequest`] into [`InboxRequestUi`].
pub fn build_inbox_request_ui(req: &InboxRequest) -> InboxRequestUi {
    let status = match req.status {
        InboxStatus::Open => "pending",
        InboxStatus::Claimed => "claimed",
        InboxStatus::Asking => "question",
        InboxStatus::Done => "done",
    }
    .to_owned();

    let hit = req.hit_nodes.first();
    let hit_node_id = hit.map(|h| h.id.clone());
    let source_ref = hit.and_then(|h| {
        h.file
            .as_ref()
            .map(|f| format!("{f}:{}", h.line.unwrap_or(1)))
    });

    let mask_kind = match req.mask_kind {
        vmotion_service::InboxMaskKind::Box => "box",
        vmotion_service::InboxMaskKind::Brush => "brush",
        vmotion_service::InboxMaskKind::Point => "point",
    }
    .to_owned();

    let answered_ids: std::collections::HashSet<&str> = req
        .answers
        .iter()
        .map(|a| a.question_id.as_str())
        .collect();
    let question = req
        .questions
        .iter()
        .find(|q| !answered_ids.contains(q.id.as_str()))
        .map(|q| InboxQuestionUi {
            id: q.id.clone(),
            prompt: q.prompt.clone(),
            options: q
                .options
                .iter()
                .map(|o| InboxQuestionOptionUi {
                    id: o.id.clone(),
                    label: o.label.clone(),
                })
                .collect(),
        });

    InboxRequestUi {
        id: req.id.clone(),
        status,
        prompt: req.prompt.clone(),
        frame: req.frame,
        seconds: (req.seconds * 1000.0).round() / 1000.0,
        hit_node_id,
        source_ref,
        mask_kind,
        question,
        summary: req.summary.clone(),
        created_at: format_relative_age(req.created_at_ms),
    }
}

/// Convert `vmotion-service` [`WritebackPlan`] into [`WritebackPlanUi`].
pub fn build_writeback_plan_ui(plan: &WritebackPlan) -> WritebackPlanUi {
    WritebackPlanUi {
        items: plan
            .items
            .iter()
            .map(|it| WritebackItemUi {
                id: it.id.clone(),
                node_id: it.node_id.clone(),
                prop: it.prop.clone(),
                file: it.file.clone(),
                line: it.line,
                status: match it.status {
                    WritebackStatus::Apply => "apply".to_owned(),
                    WritebackStatus::SkipDynamic | WritebackStatus::NotFound => {
                        "skip_dynamic".to_owned()
                    }
                },
                reason: it.reason.clone(),
                old_expr: it.old_expr.clone(),
                new_literal: it.new_literal.clone(),
            })
            .collect(),
        unified_diff: plan.unified_diff.clone(),
    }
}

/// Build retained motion node list and override entries for the Motion workspace.
pub fn build_motion_nodes_and_overrides(
    session: &ProjectSession,
    nodes: &[EvaluatedNodeMeta],
) -> (Vec<MotionNodeUi>, Vec<OverrideEntryUi>) {
    let ov_store = session.overrides();
    let default_file = session
        .entry_path()
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video.tsx")
        .to_owned();

    let mut motion_nodes = Vec::with_capacity(nodes.len());
    for n in nodes {
        let mut scalar_props = Map::new();
        for (k, v) in &n.props {
            if !k.starts_with("__") && (v.is_number() || v.is_string() || v.is_boolean()) {
                scalar_props.insert(k.clone(), v.clone());
            }
        }
        let has_override = ov_store.nodes().contains_key(&n.id);
        let source_file = n
            .source
            .as_ref()
            .map(|s| s.file.clone())
            .unwrap_or_else(|| default_file.clone());
        let source_line = n.source.as_ref().map(|s| s.line).unwrap_or(1);
        let depth = u32::from(n.id.contains('/') || n.id.contains(':'));
        let label = n
            .id
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&n.id)
            .to_owned();

        motion_nodes.push(MotionNodeUi {
            id: n.id.clone(),
            label,
            kind: n.tag.clone(),
            depth,
            source_file,
            source_line,
            has_override,
            props: scalar_props,
        });
    }

    let overrides = ov_store
        .entries()
        .into_iter()
        .map(|e| OverrideEntryUi {
            node_id: e.node_id,
            prop: e.prop,
            value: e.value,
            original_value: None,
            dynamic: Some(false),
        })
        .collect();

    (motion_nodes, overrides)
}

/// Build multi-track [`TimelineState`] and [`EditInspectorState`] from `NleSequenceSpec` (or fallback layers).
pub fn build_timeline_and_edit_inspector(
    session: &ProjectSession,
    nle_override: Option<&NleSequenceSpec>,
    selected_clip_id: Option<&str>,
    current_sec: f64,
    scopes: VideoScopesUi,
    fallback_inspector: Option<&EditInspectorState>,
) -> (TimelineState, EditInspectorState) {
    let active = session.active();
    let duration_sec = active.duration_sec().max(1.0);
    let waveform = build_waveform_data(active.waveform_peaks());
    let (ae_layers, post_fx) = active
        .project_spec()
        .map(|spec| extract_ae_layers_and_postfx(spec, current_sec))
        .unwrap_or_else(|| (Vec::new(), CompPostFxUi::default()));

    let seq_owned = if nle_override.is_none() {
        active.resolve_nle_sequence().ok().flatten()
    } else {
        None
    };
    let seq_ref = nle_override.or(seq_owned.as_ref());

    if let Some(seq) = seq_ref {
        return build_timeline_from_nle(
            seq,
            duration_sec,
            waveform,
            selected_clip_id,
            current_sec,
            scopes,
            ae_layers,
            post_fx,
        );
    }

    let mut tracks = Vec::new();
    let mut clips = Vec::new();

    if let Some(spec) = active.project_spec() {
        tracks.push(TimelineTrack {
            id: "mot1".to_owned(),
            name: "MOT · Layers".to_owned(),
            kind: TrackKind::Motion,
            muted: false,
            solo: false,
            locked: false,
            visible: true,
        });
        for (idx, layer) in spec.tracks.iter().enumerate() {
            let end = if layer.end_sec > layer.start_sec {
                layer.end_sec
            } else {
                duration_sec
            };
            let has_ov = session.overrides().nodes().contains_key(&layer.id);
            clips.push(TimelineClip {
                id: layer.id.clone(),
                track_id: "mot1".to_owned(),
                label: layer.id.clone(),
                start_sec: layer.start_sec,
                duration_sec: (end - layer.start_sec).max(0.1),
                source_in_sec: 0.0,
                color: CHANNEL_PALETTE[idx % CHANNEL_PALETTE.len()].to_owned(),
                has_override: Some(has_ov),
                transition_in: None,
                waveform: None,
            });
        }
    } else {
        tracks.push(TimelineTrack {
            id: "mot1".to_owned(),
            name: "MOT · video.tsx".to_owned(),
            kind: TrackKind::Motion,
            muted: false,
            solo: false,
            locked: false,
            visible: true,
        });
        clips.push(TimelineClip {
            id: "tsx-main".to_owned(),
            track_id: "mot1".to_owned(),
            label: active.title(),
            start_sec: 0.0,
            duration_sec,
            source_in_sec: 0.0,
            color: "#e11d48".to_owned(),
            has_override: Some(!session.overrides().is_empty()),
            transition_in: None,
            waveform: None,
        });
    }

    tracks.push(TimelineTrack {
        id: "a1".to_owned(),
        name: "A1 · Master Audio".to_owned(),
        kind: TrackKind::Audio,
        muted: false,
        solo: false,
        locked: false,
        visible: true,
    });
    clips.push(TimelineClip {
        id: "audio-master".to_owned(),
        track_id: "a1".to_owned(),
        label: format!("Master Audio ({:.0} BPM)", active.bpm()),
        start_sec: 0.0,
        duration_sec,
        source_in_sec: 0.0,
        color: "#14b8a6".to_owned(),
        has_override: None,
        transition_in: None,
        waveform: Some(waveform),
    });

    let markers = active
        .beat_peaks()
        .iter()
        .take(12)
        .enumerate()
        .map(|(i, p)| TimelineMarker {
            id: format!("beat-{i}"),
            time_sec: p.seconds,
            label: format!("Beat {}", i + 1),
            color: "#38bdf8".to_owned(),
        })
        .collect();

    let resolved_selected = selected_clip_id
        .map(str::to_owned)
        .filter(|id| clips.iter().any(|c| &c.id == id))
        .or_else(|| clips.first().map(|c| c.id.clone()));

    let mut inspector = fallback_inspector.cloned().unwrap_or_default();
    inspector.scopes = scopes;
    inspector.ae_layers = ae_layers;
    inspector.post_fx = post_fx;

    (
        TimelineState {
            tracks,
            clips,
            markers,
            media_pool: Vec::new(),
            selected_clip_id: resolved_selected,
            in_sec: 0.0,
            out_sec: duration_sec,
        },
        inspector,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_timeline_from_nle(
    seq: &NleSequenceSpec,
    duration_sec: f64,
    waveform: WaveformData,
    selected_clip_id: Option<&str>,
    current_sec: f64,
    scopes: VideoScopesUi,
    ae_layers: Vec<AeLayerUi>,
    post_fx: CompPostFxUi,
) -> (TimelineState, EditInspectorState) {
    let mut tracks = Vec::new();
    let mut clips = Vec::new();

    if !ae_layers.is_empty() {
        tracks.push(TimelineTrack {
            id: "AE1".to_owned(),
            name: "AE1 · 动效层".to_owned(),
            kind: TrackKind::Motion,
            muted: false,
            solo: false,
            locked: false,
            visible: true,
        });
        for layer in &ae_layers {
            clips.push(TimelineClip {
                id: layer.id.clone(),
                track_id: "AE1".to_owned(),
                label: layer.name.clone(),
                start_sec: layer.start_sec,
                duration_sec: (layer.end_sec - layer.start_sec).max(0.1),
                source_in_sec: 0.0,
                color: match layer.kind.as_str() {
                    "text" => "#8b5cf6".to_owned(),
                    "glass" => "#0ea5e9".to_owned(),
                    _ => "#ec4899".to_owned(),
                },
                has_override: Some(!layer.keyframes.values().all(Vec::is_empty)),
                transition_in: None,
                waveform: None,
            });
        }
    }

    for (ti, vt) in seq.video_tracks.iter().enumerate() {
        tracks.push(TimelineTrack {
            id: vt.id.clone(),
            name: if vt.name.is_empty() {
                vt.id.clone()
            } else {
                vt.name.clone()
            },
            kind: TrackKind::Video,
            muted: !vt.enabled,
            solo: vt.solo,
            locked: vt.locked,
            visible: vt.enabled,
        });
        for c in &vt.clips {
            clips.push(TimelineClip {
                id: c.id.clone(),
                track_id: vt.id.clone(),
                label: if c.label.is_empty() {
                    c.id.clone()
                } else {
                    c.label.clone()
                },
                start_sec: c.timeline_start,
                duration_sec: c.duration.max(0.05),
                source_in_sec: c.source_in,
                color: if ti % 2 == 0 {
                    "#2563eb".to_owned()
                } else {
                    "#7c3aed".to_owned()
                },
                has_override: None,
                transition_in: c.transition_in.map(|t| format!("{:?}", t.kind)),
                waveform: None,
            });
        }
    }

    for at in &seq.adjustment_tracks {
        tracks.push(TimelineTrack {
            id: at.id.clone(),
            name: if at.name.is_empty() {
                at.id.clone()
            } else {
                at.name.clone()
            },
            kind: TrackKind::Adjustment,
            muted: !at.enabled,
            solo: false,
            locked: at.locked,
            visible: at.enabled,
        });
        for c in &at.clips {
            clips.push(TimelineClip {
                id: c.id.clone(),
                track_id: at.id.clone(),
                label: c.lut_id.clone().unwrap_or_else(|| c.id.clone()),
                start_sec: c.timeline_start,
                duration_sec: c.duration.max(0.05),
                source_in_sec: 0.0,
                color: "#d97706".to_owned(),
                has_override: None,
                transition_in: None,
                waveform: None,
            });
        }
    }

    for st in &seq.subtitle_tracks {
        tracks.push(TimelineTrack {
            id: st.id.clone(),
            name: if st.name.is_empty() {
                st.id.clone()
            } else {
                st.name.clone()
            },
            kind: TrackKind::Subtitle,
            muted: !st.enabled,
            solo: false,
            locked: false,
            visible: st.enabled,
        });
        for (idx, cue) in st.cues.iter().enumerate() {
            clips.push(TimelineClip {
                id: format!("{}-cue-{idx}", st.id),
                track_id: st.id.clone(),
                label: cue.text.clone(),
                start_sec: cue.start_sec,
                duration_sec: (cue.end_sec - cue.start_sec).max(0.1),
                source_in_sec: 0.0,
                color: "#059669".to_owned(),
                has_override: None,
                transition_in: None,
                waveform: None,
            });
        }
    }

    for at in &seq.audio_tracks {
        tracks.push(TimelineTrack {
            id: at.id.clone(),
            name: if at.name.is_empty() {
                at.id.clone()
            } else {
                at.name.clone()
            },
            kind: TrackKind::Audio,
            muted: at.mute,
            solo: at.solo,
            locked: at.locked,
            visible: true,
        });
        for c in &at.clips {
            clips.push(TimelineClip {
                id: c.id.clone(),
                track_id: at.id.clone(),
                label: if c.label.is_empty() {
                    c.id.clone()
                } else {
                    c.label.clone()
                },
                start_sec: c.timeline_start,
                duration_sec: c.duration.max(0.05),
                source_in_sec: c.source_in,
                color: "#14b8a6".to_owned(),
                has_override: None,
                transition_in: None,
                waveform: Some(waveform.clone()),
            });
        }
    }

    let markers = seq
        .markers
        .iter()
        .map(|m| TimelineMarker {
            id: m.id.clone(),
            time_sec: m.time_sec,
            label: m.name.clone(),
            color: m.color.clone(),
        })
        .collect();

    let resolved_selected = selected_clip_id
        .map(str::to_owned)
        .filter(|id| clips.iter().any(|c| &c.id == id))
        .or_else(|| clips.first().map(|c| c.id.clone()));

    let inspector = extract_edit_inspector_from_nle(
        seq,
        resolved_selected.as_deref(),
        current_sec,
        scopes,
        ae_layers,
        post_fx,
    );

    let mut media_pool: Vec<MediaPoolItemUi> = seq
        .media_pool
        .values()
        .map(|item| {
            let name = std::path::Path::new(&item.path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&item.id)
                .to_owned();
            let kind = match item.kind {
                vmotion_nle::MediaKind::Video => "video",
                vmotion_nle::MediaKind::Audio => "audio",
                vmotion_nle::MediaKind::Image => "image",
                vmotion_nle::MediaKind::Lut => "lut",
            }
            .to_owned();
            MediaPoolItemUi {
                id: item.id.clone(),
                name,
                kind,
                path: item.path.clone(),
                duration_sec: item.duration_sec,
                width: item.width,
                height: item.height,
                has_audio: item.has_audio,
            }
        })
        .collect();
    media_pool.sort_by(|a, b| a.id.cmp(&b.id));

    (
        TimelineState {
            tracks,
            clips,
            markers,
            media_pool,
            selected_clip_id: resolved_selected,
            in_sec: 0.0,
            out_sec: seq.duration_sec().max(duration_sec),
        },
        inspector,
    )
}

fn extract_edit_inspector_from_nle(
    seq: &NleSequenceSpec,
    clip_id: Option<&str>,
    current_sec: f64,
    scopes: VideoScopesUi,
    ae_layers: Vec<AeLayerUi>,
    post_fx: CompPostFxUi,
) -> EditInspectorState {
    let clip = clip_id
        .and_then(|id| {
            seq.video_tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id == id)
        })
        .or_else(|| seq.video_tracks.first().and_then(|t| t.clips.first()));

    let Some(c) = clip else {
        return EditInspectorState {
            scopes,
            ae_layers,
            post_fx,
            ..Default::default()
        };
    };

    let local_t = (current_sec - c.timeline_start).clamp(0.0, c.duration.max(0.05));
    let tf = c.transform.evaluate(local_t);
    let speed = c.speed_ramp.first().map(|k| k.speed as f32).unwrap_or(1.0);
    let ck = &c.effect.chroma_key;
    let mask = &c.effect.mask;
    let curves = c
        .curve_knots
        .as_ref()
        .map(|k| CurveChannelsUi {
            luma: knots_or_default(&k.luma),
            r: knots_or_default(&k.red),
            g: knots_or_default(&k.green),
            b: knots_or_default(&k.blue),
        })
        .unwrap_or_default();

    EditInspectorState {
        transform: ClipTransformEffect {
            x: tf.x,
            y: tf.y,
            scale: tf.scale_x,
            rotation_deg: tf.rotation_rad.to_degrees(),
            opacity: tf.opacity,
            crop_left: tf.crop_ltrb[0],
            crop_top: tf.crop_ltrb[1],
            crop_right: tf.crop_ltrb[2],
            crop_bottom: tf.crop_ltrb[3],
            speed,
        },
        grade: ColorGrade3WayUi {
            lift: c.grade.lift,
            gamma: c.grade.gamma,
            gain: c.grade.gain,
            contrast: c.grade.contrast,
            saturation: c.grade.saturation,
            temperature: c.grade.temperature,
            tint: c.grade.tint,
        },
        curves,
        chroma_key: ChromaKeyStateUi {
            enabled: ck.enabled,
            key_color: rgb_to_hex(ck.key_color),
            similarity: ck.similarity,
            smoothness: ck.smoothness,
            spill_suppress: ck.spill_suppress,
        },
        vector_mask: VectorMaskStateUi {
            shape: match mask.shape {
                VectorMaskShape::None => "none",
                VectorMaskShape::Rect => "rect",
                VectorMaskShape::Ellipse => "ellipse",
            }
            .to_owned(),
            feather_px: mask.feather * 400.0,
            invert: mask.invert,
            cx: mask.center[0],
            cy: mask.center[1],
            rx: mask.size[0] * 0.5,
            ry: mask.size[1] * 0.5,
        },
        scopes,
        clip_start_sec: c.timeline_start,
        clip_duration_sec: c.duration.max(0.05),
        blend_mode: blend_mode_to_str(c.blend).to_owned(),
        transition_in: extract_clip_transition(c),
        keyframes: extract_clip_keyframes(c),
        ae_layers,
        post_fx,
    }
}

fn build_waveform_data(peaks: &[(f32, f32)]) -> WaveformData {
    let target = 160usize;
    if peaks.is_empty() {
        return WaveformData {
            left: vec![0.05; target],
            right: vec![0.05; target],
        };
    }
    let mut left = Vec::with_capacity(target);
    let mut right = Vec::with_capacity(target);
    let len = peaks.len();
    for i in 0..target {
        let start = (i * len) / target;
        let end = (((i + 1) * len) / target).max(start + 1).min(len);
        let mut mag = 0.0f32;
        for &(lo, hi) in &peaks[start..end] {
            mag = mag.max(lo.abs()).max(hi.abs());
        }
        let v = mag.clamp(0.02, 1.0);
        left.push(v);
        right.push((v * 0.94).clamp(0.02, 1.0));
    }
    WaveformData { left, right }
}

fn knots_or_default(pts: &[[f32; 2]]) -> Vec<CurvePointUi> {
    if pts.is_empty() {
        vec![
            CurvePointUi { x: 0.0, y: 0.0 },
            CurvePointUi { x: 0.5, y: 0.5 },
            CurvePointUi { x: 1.0, y: 1.0 },
        ]
    } else {
        pts.iter().map(|p| CurvePointUi { x: p[0], y: p[1] }).collect()
    }
}

fn format_relative_age(created_at_ms: u64) -> String {
    let now = now_epoch_ms();
    let diff_sec = now.saturating_sub(created_at_ms) / 1000;
    if diff_sec < 10 {
        "just now".to_owned()
    } else if diff_sec < 60 {
        format!("{diff_sec}s ago")
    } else if diff_sec < 3600 {
        format!("{}m ago", diff_sec / 60)
    } else {
        format!("{}h ago", diff_sec / 3600)
    }
}
