//! Non-destructive stable-ID overrides store (`<project_dir>/.vmotion/overrides.json`).
//!
//! Stores per-node property overrides keyed by stable node ID (`id -> { prop -> value }`),
//! converts directly into [`vmotion_runtime::OverridesMap`] for `video.tsx`, and applies
//! non-destructively to `.vmotion.json` [`ProjectSpec`] layers without mutating authored source files.

use crate::error::ServiceResult;
use crate::journal::{EditActor, ProjectJournal, atomic_write_text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vmotion_project::{AnimScalar, AnimVec3, ColorSpec, LayerKindSpec, ProjectSpec};
use vmotion_runtime::OverridesMap;

/// Flattened single override item matching Studio UI's `OverrideEntry` representation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideEntryView {
    /// Target stable node / layer identifier.
    pub node_id: String,
    /// Overridden property name (e.g. `"x"`, `"fontSize"`, `"color"`, `"text"`).
    pub prop: String,
    /// Active override JSON value.
    pub value: JsonValue,
}

/// On-disk schema of `<project_dir>/.vmotion/overrides.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct PersistedOverrides {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    nodes: BTreeMap<String, BTreeMap<String, JsonValue>>,
}

fn default_version() -> u32 {
    1
}

/// Stable-ID non-destructive overrides store backed by `<project_dir>/.vmotion/overrides.json`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverridesStore {
    project_dir: PathBuf,
    nodes: BTreeMap<String, BTreeMap<String, JsonValue>>,
}

impl OverridesStore {
    /// Construct an empty in-memory `OverridesStore` associated with `project_dir`.
    pub fn empty(project_dir: impl AsRef<Path>) -> Self {
        Self {
            project_dir: project_dir.as_ref().to_path_buf(),
            nodes: BTreeMap::new(),
        }
    }

    /// Resolve `<project_dir>/.vmotion/overrides.json`.
    pub fn overrides_path(project_dir: impl AsRef<Path>) -> PathBuf {
        project_dir.as_ref().join(".vmotion").join("overrides.json")
    }

    /// Load `<project_dir>/.vmotion/overrides.json` (returning an empty store if the file does not exist).
    ///
    /// Accepts both the versioned envelope `{ "version": 1, "nodes": { ... } }` and a flat
    /// `{ "<node_id>": { "<prop>": value } }` JSON object for seamless external editing.
    pub fn load(project_dir: impl AsRef<Path>) -> ServiceResult<Self> {
        let project_dir = project_dir.as_ref().to_path_buf();
        let path = Self::overrides_path(&project_dir);
        if !path.is_file() {
            return Ok(Self {
                project_dir,
                nodes: BTreeMap::new(),
            });
        }
        let raw = std::fs::read_to_string(&path)?;
        if raw.trim().is_empty() {
            return Ok(Self {
                project_dir,
                nodes: BTreeMap::new(),
            });
        }
        let parsed: JsonValue = serde_json::from_str(&raw)?;
        let nodes = parse_overrides_json(&parsed);
        Ok(Self { project_dir, nodes })
    }

    /// Borrow the project root directory.
    #[inline]
    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    /// Path to `<project_dir>/.vmotion/overrides.json`.
    pub fn file_path(&self) -> PathBuf {
        Self::overrides_path(&self.project_dir)
    }

    /// Serialize this store into deterministic pretty-printed JSON.
    pub fn to_pretty_json(&self) -> ServiceResult<String> {
        let doc = PersistedOverrides {
            version: 1,
            nodes: self.nodes.clone(),
        };
        Ok(serde_json::to_string_pretty(&doc)?)
    }

    /// Atomically write `<project_dir>/.vmotion/overrides.json` directly.
    pub fn save(&self) -> ServiceResult<()> {
        let json = self.to_pretty_json()?;
        atomic_write_text(self.file_path(), &json)
    }

    /// Atomically write `<project_dir>/.vmotion/overrides.json` through [`ProjectJournal`]
    /// (enforcing `AGENT_ON_HOLD` and enabling 1-click `Ctrl+Z` undo).
    pub fn save_with_journal(
        &self,
        journal: &ProjectJournal,
        actor: EditActor,
        label: impl Into<String>,
    ) -> ServiceResult<()> {
        let json = self.to_pretty_json()?;
        let _ = journal.record_write(actor, label, self.file_path(), &json)?;
        Ok(())
    }

    /// Borrow the deterministic map of `node_id -> (prop -> value)`.
    #[inline]
    pub fn nodes(&self) -> &BTreeMap<String, BTreeMap<String, JsonValue>> {
        &self.nodes
    }

    /// Return `true` when there are no active overrides.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Total number of individual `(node_id, prop)` overrides stored.
    pub fn total_prop_count(&self) -> usize {
        self.nodes.values().map(BTreeMap::len).sum()
    }

    /// Set or replace a single property override on `node_id`.
    pub fn set(&mut self, node_id: impl Into<String>, prop: impl Into<String>, value: JsonValue) {
        self.nodes
            .entry(node_id.into())
            .or_default()
            .insert(prop.into(), value);
    }

    /// Set multiple property overrides on `node_id` at once.
    pub fn set_many<I>(&mut self, node_id: impl Into<String>, props: I)
    where
        I: IntoIterator<Item = (String, JsonValue)>,
    {
        let entry = self.nodes.entry(node_id.into()).or_default();
        for (k, v) in props {
            entry.insert(k, v);
        }
        if entry.is_empty() {
            // Avoid keeping empty node buckets
            let keys_to_prune: Vec<String> = self
                .nodes
                .iter()
                .filter(|(_, m)| m.is_empty())
                .map(|(k, _)| k.clone())
                .collect();
            for k in keys_to_prune {
                self.nodes.remove(&k);
            }
        }
    }

    /// Remove a single property override from `node_id`, pruning empty node buckets.
    pub fn clear_prop(&mut self, node_id: &str, prop: &str) -> bool {
        let mut removed = false;
        let mut empty_after = false;
        if let Some(map) = self.nodes.get_mut(node_id) {
            removed = map.remove(prop).is_some();
            empty_after = map.is_empty();
        }
        if empty_after {
            self.nodes.remove(node_id);
        }
        removed
    }

    /// Remove all overrides for `node_id`.
    pub fn clear_node(&mut self, node_id: &str) -> bool {
        self.nodes.remove(node_id).is_some()
    }

    /// Clear all stored overrides.
    pub fn clear_all(&mut self) {
        self.nodes.clear();
    }

    /// Return flattened deterministic entries for Studio Inspector & MCP inspection.
    pub fn entries(&self) -> Vec<OverrideEntryView> {
        let mut out = Vec::new();
        for (node_id, props) in &self.nodes {
            for (prop, value) in props {
                out.push(OverrideEntryView {
                    node_id: node_id.clone(),
                    prop: prop.clone(),
                    value: value.clone(),
                });
            }
        }
        out
    }

    /// Convert directly into [`vmotion_runtime::OverridesMap`] consumed by `TsxProjectRuntime`.
    pub fn to_runtime_overrides(&self) -> OverridesMap {
        let mut out = OverridesMap::with_capacity(self.nodes.len());
        for (node_id, props) in &self.nodes {
            let mut obj = Map::with_capacity(props.len());
            for (k, v) in props {
                obj.insert(k.clone(), v.clone());
            }
            out.insert(node_id.clone(), JsonValue::Object(obj));
        }
        out
    }

    /// Non-destructively apply all matching overrides to a cloned `.vmotion.json` [`ProjectSpec`].
    pub fn apply_to_project_spec(&self, spec: &ProjectSpec) -> ProjectSpec {
        if self.nodes.is_empty() {
            return spec.clone();
        }
        let mut out = spec.clone();
        for layer in &mut out.tracks {
            let Some(ov) = self.nodes.get(&layer.id) else {
                continue;
            };
            apply_overrides_to_layer(layer, ov);
        }
        out
    }
}

fn parse_overrides_json(val: &JsonValue) -> BTreeMap<String, BTreeMap<String, JsonValue>> {
    let Some(root) = val.as_object() else {
        return BTreeMap::new();
    };
    let source_map = root
        .get("nodes")
        .and_then(JsonValue::as_object)
        .unwrap_or(root);

    let mut out = BTreeMap::new();
    for (node_id, props_val) in source_map {
        if node_id == "version" && props_val.is_number() {
            continue;
        }
        if let Some(props_obj) = props_val.as_object() {
            let mut props = BTreeMap::new();
            for (k, v) in props_obj {
                props.insert(k.clone(), v.clone());
            }
            if !props.is_empty() {
                out.insert(node_id.clone(), props);
            }
        }
    }
    out
}

fn apply_overrides_to_layer(
    layer: &mut vmotion_project::LayerItemSpec,
    ov: &BTreeMap<String, JsonValue>,
) {
    if let Some(s) = get_f64_any(ov, &["startSec", "start_sec", "start"]) {
        layer.start_sec = s.max(0.0);
    }
    if let Some(e) = get_f64_any(ov, &["endSec", "end_sec", "end"]) {
        layer.end_sec = e.max(0.0);
    }
    if let Some(en) = get_bool_any(ov, &["enabled"]) {
        layer.enabled = en;
    }

    match &mut layer.kind {
        LayerKindSpec::Text2D {
            text,
            x,
            y,
            width,
            height,
            font_size,
            family,
            weight,
            align,
            color,
            accent_color,
            typo,
            ..
        } => {
            if let Some(t) = get_str_any(ov, &["text"]) {
                *text = t.to_owned();
            }
            if let Some(v) = get_f32_any(ov, &["x"]) {
                *x = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["y"]) {
                *y = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["width"]) {
                *width = v.max(1.0);
            }
            if let Some(v) = get_f32_any(ov, &["height"]) {
                *height = v.max(1.0);
            }
            if let Some(v) = get_f32_any(ov, &["fontSize", "font_size"]) {
                *font_size = v.max(4.0);
            }
            if let Some(f) = get_str_any(ov, &["family", "fontFamily"]) {
                *family = f.to_owned();
            }
            if let Some(w) = get_f64_any(ov, &["weight", "fontWeight"]) {
                *weight = (w.round() as i64).clamp(100, 900) as u16;
            }
            if let Some(a) = get_str_any(ov, &["align"]) {
                *align = a.to_owned();
            }
            if let Some(c) = get_color_any(ov, &["color"]) {
                *color = c;
            }
            if let Some(c) = get_color_any(ov, &["accentColor", "accent_color"]) {
                *accent_color = Some(c);
            }
            if let Some(op) = get_f32_any(ov, &["opacity"]) {
                *color = apply_alpha_to_color(color, op);
            }
            if let Some(rot) = get_f32_any(ov, &["rotation", "rotationRad", "rotation_rad"]) {
                typo.rotation_rad = AnimScalar::Const(rot);
            }
            if let Some(scale) = get_f32_any(ov, &["scale"])
                && scale.is_finite()
                && scale > 0.01
            {
                *font_size = (*font_size * scale).clamp(4.0, 2000.0);
            }
        }
        LayerKindSpec::Shape2D(shape) => {
            if let Some(v) = get_f32_any(ov, &["x", "cx"]) {
                shape.cx = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["y", "cy"]) {
                shape.cy = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["width"]) {
                shape.width = AnimScalar::Const(v.max(1.0));
            }
            if let Some(v) = get_f32_any(ov, &["height"]) {
                shape.height = AnimScalar::Const(v.max(0.0));
            }
            if let Some(scale) = get_f32_any(ov, &["scale"])
                && scale.is_finite()
                && scale > 0.01
            {
                if let AnimScalar::Const(w) = shape.width {
                    shape.width = AnimScalar::Const(w * scale);
                }
                if let AnimScalar::Const(h) = shape.height
                    && h > 0.0
                {
                    shape.height = AnimScalar::Const(h * scale);
                }
            }
            if let Some(rot) = get_f32_any(ov, &["rotation", "rotationRad", "rotation_rad"]) {
                shape.rotation_rad = AnimScalar::Const(rot);
            }
            if let Some(c) = get_color_any(ov, &["color", "fill", "fillStart", "fill_start"]) {
                shape.fill_start = c;
            }
            if let Some(c) = get_color_any(ov, &["stroke", "strokeColor", "stroke_color"]) {
                shape.stroke_color = Some(c);
            }
            if let Some(sw) = get_f32_any(ov, &["strokeWidth", "stroke_width"]) {
                shape.stroke_width = AnimScalar::Const(sw.max(0.0));
            }
            if let Some(op) = get_f32_any(ov, &["opacity"]) {
                shape.fill_start = apply_alpha_to_color(&shape.fill_start, op);
            }
        }
        LayerKindSpec::Image2D {
            x,
            y,
            width,
            height,
            radius,
            tint,
            ..
        } => {
            if let Some(v) = get_f32_any(ov, &["x"]) {
                *x = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["y"]) {
                *y = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["width"]) {
                *width = AnimScalar::Const(v.max(1.0));
            }
            if let Some(v) = get_f32_any(ov, &["height"]) {
                *height = AnimScalar::Const(v.max(1.0));
            }
            if let Some(r) = get_f32_any(ov, &["radius", "cornerRadius"]) {
                *radius = r.max(0.0);
            }
            if let Some(c) = get_color_any(ov, &["tint", "color"]) {
                *tint = c;
            }
            if let Some(op) = get_f32_any(ov, &["opacity"]) {
                *tint = apply_alpha_to_color(tint, op);
            }
        }
        LayerKindSpec::GlassPanel {
            cx,
            cy,
            width,
            height,
            rotation_rad,
            blur_radius_px,
            refraction_px,
            tint,
            ..
        } => {
            if let Some(v) = get_f32_any(ov, &["x", "cx"]) {
                *cx = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["y", "cy"]) {
                *cy = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["width"]) {
                *width = AnimScalar::Const(v.max(1.0));
            }
            if let Some(v) = get_f32_any(ov, &["height"]) {
                *height = AnimScalar::Const(v.max(1.0));
            }
            if let Some(rot) = get_f32_any(ov, &["rotation", "rotationRad", "rotation_rad"]) {
                *rotation_rad = AnimScalar::Const(rot);
            }
            if let Some(b) = get_f32_any(ov, &["blur", "blurRadiusPx", "blur_radius_px"]) {
                *blur_radius_px = b.max(0.0);
            }
            if let Some(r) = get_f32_any(ov, &["refractionPx", "refraction_px"]) {
                *refraction_px = r.max(0.0);
            }
            if let Some(c) = get_color_any(ov, &["tint", "color"]) {
                *tint = c;
            }
            if let Some(op) = get_f32_any(ov, &["opacity"]) {
                *tint = apply_alpha_to_color(tint, op);
            }
        }
        LayerKindSpec::Model3D {
            clip,
            position,
            rotation,
            scale,
            ..
        } => {
            if let Some(c) = get_str_any(ov, &["clip", "animation"]) {
                *clip = Some(c.to_owned());
            }
            if let Some(v) = get_f32_any(ov, &["x"]) {
                position.0[0] = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["y"]) {
                position.0[1] = AnimScalar::Const(v);
            }
            if let Some(v) = get_f32_any(ov, &["z"]) {
                position.0[2] = AnimScalar::Const(v);
            }
            if let Some(s) = get_f32_any(ov, &["scale"]) {
                *scale = AnimVec3::constant(s, s, s);
            }
            if let Some(rot) = get_f32_any(ov, &["rotation", "rotationY"]) {
                rotation.0[1] = AnimScalar::Const(rot);
            }
        }
        LayerKindSpec::PostFx {
            clear_color,
            bloom_intensity,
            exposure,
            vignette,
            scanlines,
            ..
        } => {
            if let Some(c) = get_color_any(ov, &["clearColor", "clear_color", "color"]) {
                *clear_color = Some(c);
            }
            if let Some(b) = get_f32_any(ov, &["bloom", "bloomIntensity", "bloom_intensity"]) {
                *bloom_intensity = Some(AnimScalar::Const(b.max(0.0)));
            }
            if let Some(e) = get_f32_any(ov, &["exposure"]) {
                *exposure = Some(AnimScalar::Const(e.max(0.01)));
            }
            if let Some(v) = get_f32_any(ov, &["vignette"]) {
                *vignette = Some(v.clamp(0.0, 2.0));
            }
            if let Some(s) = get_f32_any(ov, &["scanlines"]) {
                *scanlines = Some(s.clamp(0.0, 1.0));
            }
        }
        _ => {}
    }
}

fn get_f64_any(ov: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<f64> {
    keys.iter()
        .find_map(|k| ov.get(*k).and_then(JsonValue::as_f64))
        .filter(|v| v.is_finite())
}

fn get_f32_any(ov: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<f32> {
    get_f64_any(ov, keys).map(|v| v as f32)
}

fn get_bool_any(ov: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<bool> {
    keys.iter()
        .find_map(|k| ov.get(*k).and_then(JsonValue::as_bool))
}

fn get_str_any<'a>(ov: &'a BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| ov.get(*k).and_then(JsonValue::as_str))
}

fn get_color_any(ov: &BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<ColorSpec> {
    let val = keys.iter().find_map(|k| ov.get(*k))?;
    if let Some(hex) = val.as_str() {
        return Some(ColorSpec::Hex(hex.to_owned()));
    }
    if let Some(arr) = val.as_array() {
        let nums: Vec<f32> = arr
            .iter()
            .filter_map(JsonValue::as_f64)
            .map(|n| n as f32)
            .collect();
        if nums.len() >= 4 {
            return Some(ColorSpec::Rgba([nums[0], nums[1], nums[2], nums[3]]));
        }
        if nums.len() == 3 {
            return Some(ColorSpec::Rgb([nums[0], nums[1], nums[2]]));
        }
    }
    None
}

fn apply_alpha_to_color(color: &ColorSpec, opacity: f32) -> ColorSpec {
    let hdr = color.to_hdr();
    ColorSpec::Rgba([hdr.r, hdr.g, hdr.b, opacity.clamp(0.0, 1.0)])
}
