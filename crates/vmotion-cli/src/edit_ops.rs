//! Unified atomic edit execution for `project_edit` across `.vmotion.json`, `video.tsx`,
//! `.vmmusic.json`, `.vm3d.json`, `.otio`, `.fcpxml`, and `.vmotion/overrides.json`.
//!
//! Every write flows through `vmotion-service`'s [`UnifiedProjectService`], [`ProjectJournal`],
//! and [`OverridesStore`] so `AGENT_ON_HOLD`, candidate validation, and shared `Ctrl+Z` undo
//! are strictly enforced without duplicating business logic.

use serde_json::{Value, json};
use std::path::Path;
use vmotion_model3d::{Model3DSpec, compile_model3d};
use vmotion_music::MusicSongSpec;
use vmotion_nle::{NleEditOp, apply_nle_op, export_fcpxml, export_otio};
use vmotion_project::{
    LayerKindSpec, ProjectPatch, load_model3d_file, load_music_song_file, load_nle_sequence_file,
    load_project,
};
use vmotion_service::{
    EditActor, OverridesStore, ProjectJournal, ProjectKind, ServiceError, UnifiedProjectService,
    classify_entry_kind, discover_project_entry,
};

/// Structured tool error distinguishing `AGENT_ON_HOLD` from general validation/input failures.
#[derive(Debug)]
pub(crate) struct EditToolError {
    /// Optional machine-readable error code (e.g. `"AGENT_ON_HOLD"`).
    pub code: Option<&'static str>,
    /// Human- and AI-readable error description.
    pub message: String,
}

impl EditToolError {
    pub(crate) fn from_service(err: ServiceError) -> Self {
        match err {
            ServiceError::AgentOnHold { reason } => Self {
                code: Some("AGENT_ON_HOLD"),
                message: format!("AGENT_ON_HOLD: external agent writes are paused ({reason})"),
            },
            other => Self {
                code: None,
                message: other.to_string(),
            },
        }
    }

    pub(crate) fn msg(message: impl Into<String>) -> Self {
        Self {
            code: None,
            message: message.into(),
        }
    }
}

/// Apply atomic mutations (`patches`, `overrides`, `clear_overrides`, `nle_op`, `music_song`,
/// or `model3d`) to any Vmotion v2 project through `vmotion-service`.
pub(crate) fn execute_project_edit(
    service: &mut UnifiedProjectService,
    project_path: &Path,
    args: &Value,
    actor: EditActor,
) -> Result<Value, EditToolError> {
    let entry = discover_project_entry(project_path).map_err(EditToolError::from_service)?;
    let project_dir = entry
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let kind = classify_entry_kind(&entry);
    let label = args
        .get("label")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Agent project_edit");

    let has_patches = args.get("patches").is_some();
    let has_overrides = args.get("overrides").is_some();
    let has_clear_overrides = args.get("clear_overrides").is_some();
    let has_nle_op = args.get("nle_op").is_some();
    let has_music_song = args.get("music_song").is_some();
    let has_model3d = args.get("model3d").is_some();

    if !has_patches
        && !has_overrides
        && !has_clear_overrides
        && !has_nle_op
        && !has_music_song
        && !has_model3d
    {
        return Err(EditToolError::msg(
            "project_edit requires at least one of `patches`, `overrides`, `clear_overrides`, `nle_op`, `music_song`, or `model3d`",
        ));
    }

    let mut summary = serde_json::Map::new();
    summary.insert("ok".into(), Value::Bool(true));

    // 1. Atomic overrides / clear_overrides via OverridesStore + ProjectJournal (works on ALL project kinds!)
    if has_overrides || has_clear_overrides {
        let ov_summary = apply_overrides_batch(service, project_dir, args, actor, label)?;
        summary.insert("overrides".into(), ov_summary);
    }

    // 2. Direct standalone domain mutations (`.vmmusic.json`, `.vm3d.json`, `.otio`/`.fcpxml`)
    if has_music_song && kind == ProjectKind::Music {
        let song_val = args
            .get("music_song")
            .cloned()
            .ok_or_else(|| EditToolError::msg("missing `music_song` object"))?;
        let song: MusicSongSpec = serde_json::from_value(song_val)
            .map_err(|e| EditToolError::msg(format!("invalid `music_song`: {e}")))?;
        let pretty = serde_json::to_string_pretty(&song)
            .map_err(|e| EditToolError::msg(e.to_string()))?;
        let journal = ProjectJournal::new(project_dir);
        let entry_rec = journal
            .record_write(actor, label, &entry, &pretty)
            .map_err(EditToolError::from_service)?;
        summary.insert("journal_entry".into(), Value::String(entry_rec.id));
    }

    if has_model3d && kind == ProjectKind::Model3d {
        let model_val = args
            .get("model3d")
            .cloned()
            .ok_or_else(|| EditToolError::msg("missing `model3d` object"))?;
        let spec: Model3DSpec = serde_json::from_value(model_val)
            .map_err(|e| EditToolError::msg(format!("invalid `model3d`: {e}")))?;
        // Candidate-compile before writing to guarantee valid manifold/rig geometry
        let _ = compile_model3d(&spec)
            .map_err(|e| EditToolError::msg(format!("model3d candidate failed: {e}")))?;
        let pretty = serde_json::to_string_pretty(&spec)
            .map_err(|e| EditToolError::msg(e.to_string()))?;
        let journal = ProjectJournal::new(project_dir);
        let entry_rec = journal
            .record_write(actor, label, &entry, &pretty)
            .map_err(EditToolError::from_service)?;
        summary.insert("journal_entry".into(), Value::String(entry_rec.id));
    }

    if has_nle_op {
        let nle_val = args
            .get("nle_op")
            .cloned()
            .ok_or_else(|| EditToolError::msg("missing `nle_op` object"))?;
        let op: NleEditOp = serde_json::from_value(nle_val)
            .map_err(|e| EditToolError::msg(format!("invalid `nle_op`: {e}")))?;
        if kind == ProjectKind::Nle {
            let mut seq = load_nle_sequence_file(&entry)
                .map_err(|e| EditToolError::msg(e.to_string()))?;
            let op_rep = apply_nle_op(&mut seq, &op)
                .map_err(|e| EditToolError::msg(e.to_string()))?;
            let ext = entry
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let serialized = if ext == "fcpxml" || ext == "xml" {
                export_fcpxml(&seq).map_err(|e| EditToolError::msg(e.to_string()))?
            } else {
                export_otio(&seq).map_err(|e| EditToolError::msg(e.to_string()))?
            };
            let journal = ProjectJournal::new(project_dir);
            let _ = journal
                .record_write(actor, label, &entry, &serialized)
                .map_err(EditToolError::from_service)?;
            summary.insert(
                "nle_op".into(),
                serde_json::to_value(op_rep).map_err(|e| EditToolError::msg(e.to_string()))?,
            );
        } else if kind == ProjectKind::VmotionJson {
            let layer_id = args
                .get("layer_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
                .or_else(|| find_first_nle_layer_id(&entry))
                .ok_or_else(|| {
                    EditToolError::msg("no `nle_sequence` layer found; provide `layer_id`")
                })?;
            let rep = service
                .apply_project_patches(
                    &entry,
                    actor,
                    label,
                    &[ProjectPatch::ApplyNleOp { layer_id, op }],
                )
                .map_err(EditToolError::from_service)?;
            summary.insert(
                "validation".into(),
                serde_json::to_value(rep).map_err(|e| EditToolError::msg(e.to_string()))?,
            );
        } else {
            return Err(EditToolError::msg(
                "`nle_op` requires a `.vmotion.json`, `.otio`, or `.fcpxml` project",
            ));
        }
    }

    // 3. Atomic `patches` array
    if let Some(patches_val) = args.get("patches") {
        let arr = patches_val
            .as_array()
            .ok_or_else(|| EditToolError::msg("`patches` must be an array of patch objects"))?;
        if arr.is_empty() {
            return Err(EditToolError::msg("`patches` array must not be empty"));
        }

        match kind {
            ProjectKind::VmotionJson => {
                let normalized = normalize_patches(&entry, arr)?;
                let patches: Vec<ProjectPatch> = serde_json::from_value(Value::Array(normalized))
                    .map_err(|e| EditToolError::msg(format!("invalid patches payload: {e}")))?;
                let report = service
                    .apply_project_patches(&entry, actor, label, &patches)
                    .map_err(EditToolError::from_service)?;
                summary.insert(
                    "validation".into(),
                    serde_json::to_value(report).map_err(|e| EditToolError::msg(e.to_string()))?,
                );
            }
            ProjectKind::Music => {
                let res = apply_music_patches(&entry, project_dir, arr, actor, label)?;
                summary.insert("music".into(), res);
            }
            ProjectKind::Model3d => {
                let res = apply_model3d_patches(&entry, project_dir, arr, actor, label)?;
                summary.insert("model3d".into(), res);
            }
            ProjectKind::Tsx | ProjectKind::Nle => {
                return Err(EditToolError::msg(format!(
                    "`patches` applies to `.vmotion.json`/`.vmmusic.json`/`.vm3d.json`; for `{}` projects use `overrides` (then `project_writeback`) or `nle_op`",
                    kind.as_str()
                )));
            }
        }
    }

    Ok(Value::Object(summary))
}

fn apply_overrides_batch(
    service: &mut UnifiedProjectService,
    project_dir: &Path,
    args: &Value,
    actor: EditActor,
    label: &str,
) -> Result<Value, EditToolError> {
    let journal = ProjectJournal::new(project_dir);
    journal
        .hold_lock()
        .ensure_writable(actor)
        .map_err(EditToolError::from_service)?;

    let mut store = OverridesStore::load(project_dir).map_err(EditToolError::from_service)?;
    let mut updated = 0usize;
    let mut cleared = 0usize;

    if let Some(ov_val) = args.get("overrides") {
        let obj = ov_val.as_object().ok_or_else(|| {
            EditToolError::msg(
                "`overrides` must be an object mapping node_id -> { prop: value }",
            )
        })?;
        for (node_id, props_val) in obj {
            let props = props_val.as_object().ok_or_else(|| {
                EditToolError::msg(format!(
                    "`overrides.{node_id}` must be an object of property overrides"
                ))
            })?;
            for (prop, val) in props {
                store.set(node_id.clone(), prop.clone(), val.clone());
                updated += 1;
            }
        }
    }

    if let Some(clr_val) = args.get("clear_overrides") {
        let arr = clr_val
            .as_array()
            .ok_or_else(|| EditToolError::msg("`clear_overrides` must be an array"))?;
        for item in arr {
            let node_id = item
                .get("node_id")
                .and_then(Value::as_str)
                .ok_or_else(|| EditToolError::msg("clear_overrides item missing `node_id`"))?;
            let prop = item.get("prop").and_then(Value::as_str);
            let did = match prop {
                Some(p) => store.clear_prop(node_id, p),
                None => store.clear_node(node_id),
            };
            if did {
                cleared += 1;
            }
        }
    }

    store
        .save_with_journal(&journal, actor, label)
        .map_err(EditToolError::from_service)?;

    if let Some(sess) = service.session_mut()
        && sess.project_dir() == project_dir
    {
        let _ = sess.reload_overrides();
    }

    Ok(json!({
        "updated": updated,
        "cleared": cleared,
        "total_overrides": store.total_prop_count(),
    }))
}

/// Normalize agent-friendly patch aliases (`"op": "nle_op"` -> `"apply_nle_op"`, optional `layer_id`).
fn normalize_patches(entry: &Path, raw: &[Value]) -> Result<Vec<Value>, EditToolError> {
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let Some(mut obj) = item.as_object().cloned() else {
            return Err(EditToolError::msg("each patch entry must be a JSON object"));
        };
        if obj.get("op").and_then(Value::as_str) == Some("nle_op") {
            obj.insert("op".into(), Value::String("apply_nle_op".into()));
            if !obj.contains_key("layer_id")
                && let Some(lid) = find_first_nle_layer_id(entry)
            {
                obj.insert("layer_id".into(), Value::String(lid));
            }
        }
        out.push(Value::Object(obj));
    }
    Ok(out)
}

fn find_first_nle_layer_id(entry: &Path) -> Option<String> {
    let spec = load_project(entry).ok()?;
    spec.tracks.into_iter().find_map(|layer| {
        if matches!(layer.kind, LayerKindSpec::NleSequence { .. }) {
            Some(layer.id)
        } else {
            None
        }
    })
}

fn apply_music_patches(
    entry: &Path,
    project_dir: &Path,
    patches: &[Value],
    actor: EditActor,
    label: &str,
) -> Result<Value, EditToolError> {
    let journal = ProjectJournal::new(project_dir);
    journal
        .hold_lock()
        .ensure_writable(actor)
        .map_err(EditToolError::from_service)?;

    let mut song = load_music_song_file(entry).map_err(|e| EditToolError::msg(e.to_string()))?;
    for p in patches {
        let op = p.get("op").and_then(Value::as_str).unwrap_or("");
        match op {
            "set_meta" => {
                if let Some(title) = p.get("title").and_then(Value::as_str) {
                    song.title = title.to_owned();
                }
                if let Some(bpm) = p.get("bpm").and_then(Value::as_f64) {
                    if !bpm.is_finite() || !(20.0..=300.0).contains(&bpm) {
                        return Err(EditToolError::msg(format!("invalid bpm {bpm}")));
                    }
                    song.bpm = bpm;
                }
            }
            "set_music_song" => {
                let s_val = p
                    .get("song")
                    .cloned()
                    .ok_or_else(|| EditToolError::msg("set_music_song patch missing `song`"))?;
                song = serde_json::from_value(s_val)
                    .map_err(|e| EditToolError::msg(format!("invalid song: {e}")))?;
            }
            other => {
                return Err(EditToolError::msg(format!(
                    "unsupported patch op '{other}' on standalone .vmmusic.json"
                )));
            }
        }
    }
    let pretty =
        serde_json::to_string_pretty(&song).map_err(|e| EditToolError::msg(e.to_string()))?;
    let rec = journal
        .record_write(actor, label, entry, &pretty)
        .map_err(EditToolError::from_service)?;
    Ok(json!({ "title": song.title, "bpm": song.bpm, "journal_entry": rec.id }))
}

fn apply_model3d_patches(
    entry: &Path,
    project_dir: &Path,
    patches: &[Value],
    actor: EditActor,
    label: &str,
) -> Result<Value, EditToolError> {
    let journal = ProjectJournal::new(project_dir);
    journal
        .hold_lock()
        .ensure_writable(actor)
        .map_err(EditToolError::from_service)?;

    let mut model = load_model3d_file(entry).map_err(|e| EditToolError::msg(e.to_string()))?;
    for p in patches {
        let op = p.get("op").and_then(Value::as_str).unwrap_or("");
        match op {
            "set_meta" => {
                if let Some(name) = p
                    .get("name")
                    .or_else(|| p.get("title"))
                    .and_then(Value::as_str)
                {
                    model.name = name.to_owned();
                }
            }
            other => {
                return Err(EditToolError::msg(format!(
                    "unsupported patch op '{other}' on standalone .vm3d.json"
                )));
            }
        }
    }
    let _ = compile_model3d(&model)
        .map_err(|e| EditToolError::msg(format!("model3d compile check failed: {e}")))?;
    let pretty =
        serde_json::to_string_pretty(&model).map_err(|e| EditToolError::msg(e.to_string()))?;
    let rec = journal
        .record_write(actor, label, entry, &pretty)
        .map_err(EditToolError::from_service)?;
    Ok(json!({ "name": model.name, "journal_entry": rec.id }))
}
