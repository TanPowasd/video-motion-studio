//! `oxc` AST literal write-back engine (`WritebackEngine`):
//! parses `.tsx` source with `oxc::parser` + `oxc::ast_visit`, locates target JSX opening elements
//! by static `id` or `__source` line, replaces static literal props with exact byte-span patches,
//! skips dynamic expressions safely (preserving them in `.vmotion/overrides.json`), generates a
//! real Unified Diff, and applies changes atomically through [`ProjectJournal`].

pub use crate::writeback_ast::generate_unified_diff;

use crate::error::ServiceResult;
use crate::journal::{EditActor, ProjectJournal, normalize_slash_path};
use crate::overrides::OverridesStore;
use crate::writeback_ast::{ByteEdit, ParsedJsxNode, apply_byte_edits, parse_tsx_jsx_nodes};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use vmotion_project::load_project;
use vmotion_runtime::SourceLocation;

/// Disposition of a single overridden `(node_id, prop)` in a [`WritebackPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WritebackStatus {
    /// Target attribute or text child is a static literal (or missing attr) and can be patched safely.
    Apply,
    /// Target attribute is driven by a dynamic JS expression (e.g. `clock.seconds * 100`) and kept in overrides.
    SkipDynamic,
    /// Target JSX element or layer was not found in the inspected source file(s).
    NotFound,
}

/// Record of an overridden property intentionally skipped during write-back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedProp {
    /// Target stable node ID.
    pub id: String,
    /// Overridden property name.
    pub prop: String,
    /// Machine-readable reason (`"dynamic_expression"`, `"node_not_found"`, `"unsupported_value"`).
    pub reason: String,
}

/// Individual write-back candidate entry surfaced to CLI, MCP, and Studio's Diff review modal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritebackItem {
    /// Deterministic item identifier (`"<node_id>::<prop>"`).
    pub id: String,
    /// Target stable node ID.
    pub node_id: String,
    /// Property name.
    pub prop: String,
    /// Normalized source file path.
    pub file: String,
    /// 1-based line number of the attribute or element.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Planned action (`apply`, `skip_dynamic`, `not_found`).
    pub status: WritebackStatus,
    /// Optional machine-readable skip reason (`"dynamic_expression"`, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Original source expression snippet.
    pub old_expr: String,
    /// Formatted literal replacement snippet.
    pub new_literal: String,
}

/// Complete dry-run write-back plan including real Unified Diff and per-file patched previews.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritebackPlan {
    /// Planned items (both applicable and skipped).
    pub items: Vec<WritebackItem>,
    /// Compact list of skipped dynamic or unmapped properties that remain in `overrides.json`.
    pub skipped: Vec<SkippedProp>,
    /// Standard Unified Diff (`--- a/...` / `+++ b/...`) across all patched files.
    pub unified_diff: String,
    /// Full post-patch UTF-8 file contents keyed by normalized relative path.
    #[serde(skip_serializing)]
    pub patched_files: BTreeMap<String, String>,
    /// Map of `item.id -> (file_abs_path, byte_span_edit)` retained for filtered apply.
    #[serde(skip_serializing)]
    file_abs_paths: BTreeMap<String, PathBuf>,
}

/// Result returned by [`WritebackEngine::apply_writeback`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WritebackApplyReport {
    /// Count of overrides written back into source files.
    pub applied: usize,
    /// Count of overrides skipped and preserved in `.vmotion/overrides.json`.
    pub skipped: usize,
    /// Normalized paths of source files updated on disk.
    pub modified_files: Vec<String>,
    /// Number of overrides remaining in `.vmotion/overrides.json` after apply.
    pub remaining_overrides: usize,
    /// Unified diff actually applied.
    pub unified_diff: String,
}

/// Stateless `oxc`-powered AST literal write-back engine.
pub struct WritebackEngine;

impl WritebackEngine {
    /// Plan AST literal write-back for `project_path` and `overrides` without modifying disk.
    pub fn plan_writeback(
        project_path: impl AsRef<Path>,
        overrides: &OverridesStore,
    ) -> ServiceResult<WritebackPlan> {
        Self::plan_writeback_with_sources(project_path, overrides, &HashMap::new())
    }

    /// Plan AST literal write-back using optional runtime `node_id -> SourceLocation` metadata
    /// to resolve multi-file TSX components or nodes without an explicit `id="..."` attribute.
    pub fn plan_writeback_with_sources(
        project_path: impl AsRef<Path>,
        overrides: &OverridesStore,
        node_sources: &HashMap<String, SourceLocation>,
    ) -> ServiceResult<WritebackPlan> {
        let project_path = project_path.as_ref();
        let ext = project_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();

        if ext == "json" {
            return plan_json_writeback(project_path, overrides);
        }
        plan_tsx_writeback(project_path, overrides, node_sources)
    }

    /// Apply planned literal write-backs atomically through `journal` (defaulting to [`EditActor::Human`]),
    /// removing applied props from `.vmotion/overrides.json` while keeping skipped dynamic props intact.
    pub fn apply_writeback(
        project_path: impl AsRef<Path>,
        overrides: &mut OverridesStore,
        journal: &ProjectJournal,
    ) -> ServiceResult<WritebackApplyReport> {
        Self::apply_writeback_with_options(
            project_path,
            overrides,
            journal,
            EditActor::Human,
            None,
            &HashMap::new(),
        )
    }

    /// Apply planned write-backs with explicit actor, optional selected `item_ids` filter
    /// (for Studio Diff checkbox selection), and optional runtime `node_sources`.
    pub fn apply_writeback_with_options(
        project_path: impl AsRef<Path>,
        overrides: &mut OverridesStore,
        journal: &ProjectJournal,
        actor: EditActor,
        filter_item_ids: Option<&[String]>,
        node_sources: &HashMap<String, SourceLocation>,
    ) -> ServiceResult<WritebackApplyReport> {
        journal.hold_lock().ensure_writable(actor)?;

        // If the caller selected a subset of item IDs, filter a working copy of overrides first
        // so the resulting patched files & unified diff match ONLY the selected items.
        let working_overrides = if let Some(filter_ids) = filter_item_ids {
            let allow: HashSet<&str> = filter_ids.iter().map(String::as_str).collect();
            let mut sub = OverridesStore::empty(overrides.project_dir());
            for (node_id, props) in overrides.nodes() {
                for (prop, val) in props {
                    let item_id = format!("{node_id}::{prop}");
                    if allow.contains(item_id.as_str()) {
                        sub.set(node_id.clone(), prop.clone(), val.clone());
                    }
                }
            }
            sub
        } else {
            overrides.clone()
        };

        let plan =
            Self::plan_writeback_with_sources(project_path.as_ref(), &working_overrides, node_sources)?;

        let applied_items: Vec<&WritebackItem> = plan
            .items
            .iter()
            .filter(|it| it.status == WritebackStatus::Apply)
            .collect();

        if applied_items.is_empty() || plan.patched_files.is_empty() {
            return Ok(WritebackApplyReport {
                applied: 0,
                skipped: plan.skipped.len(),
                modified_files: Vec::new(),
                remaining_overrides: overrides.total_prop_count(),
                unified_diff: String::new(),
            });
        }

        // Compute updated overrides with applied items removed and skipped dynamic overrides kept.
        let mut next_overrides = overrides.clone();
        for item in &applied_items {
            next_overrides.clear_prop(&item.node_id, &item.prop);
        }

        let mut changes: Vec<(PathBuf, Option<String>)> = Vec::new();
        let mut modified_files = Vec::new();
        for (rel_key, new_text) in &plan.patched_files {
            if let Some(abs_path) = plan.file_abs_paths.get(rel_key) {
                changes.push((abs_path.clone(), Some(new_text.clone())));
                modified_files.push(rel_key.clone());
            }
        }
        changes.push((
            next_overrides.file_path(),
            Some(next_overrides.to_pretty_json()?),
        ));

        let label = format!("Write-back {} override(s) to source", applied_items.len());
        let _ = journal.record_multi_write(actor, label, &changes)?;
        *overrides = next_overrides;

        Ok(WritebackApplyReport {
            applied: applied_items.len(),
            skipped: plan.skipped.len(),
            modified_files,
            remaining_overrides: overrides.total_prop_count(),
            unified_diff: plan.unified_diff,
        })
    }
}

fn format_jsx_attr_value(val: &JsonValue) -> Option<String> {
    match val {
        JsonValue::String(s) => serde_json::to_string(s).ok(),
        JsonValue::Number(n) => Some(format!("{{{n}}}")),
        JsonValue::Bool(b) => Some(format!("{{{b}}}")),
        JsonValue::Null => Some("{null}".to_owned()),
        JsonValue::Array(_) | JsonValue::Object(_) => {
            serde_json::to_string(val).ok().map(|s| format!("{{{s}}}"))
        }
    }
}

fn prop_matches_attr(override_prop: &str, attr_name: &str) -> bool {
    if override_prop == attr_name {
        return true;
    }
    match override_prop {
        "fontSize" | "font_size" => matches!(attr_name, "fontSize" | "font_size"),
        "startSec" | "start_sec" => matches!(attr_name, "startSec" | "start_sec" | "start"),
        "endSec" | "end_sec" => matches!(attr_name, "endSec" | "end_sec" | "end"),
        "rotation" | "rotationRad" | "rotation_rad" => {
            matches!(attr_name, "rotation" | "rotationRad" | "rotation_rad")
        }
        "strokeWidth" | "stroke_width" => matches!(attr_name, "strokeWidth" | "stroke_width"),
        "strokeColor" | "stroke_color" => {
            matches!(attr_name, "strokeColor" | "stroke_color" | "stroke")
        }
        "cornerRadius" | "corner_radius" => {
            matches!(attr_name, "cornerRadius" | "corner_radius" | "radius")
        }
        "color" | "fill" | "fillStart" | "fill_start" => {
            matches!(attr_name, "color" | "fill" | "fillStart" | "fill_start")
        }
        _ => false,
    }
}

fn plan_tsx_writeback(
    project_path: &Path,
    overrides: &OverridesStore,
    node_sources: &HashMap<String, SourceLocation>,
) -> ServiceResult<WritebackPlan> {
    let project_dir = project_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    // Collect candidate files: entry file first, plus any other files referenced by `node_sources`.
    let mut candidate_files: BTreeMap<String, PathBuf> = BTreeMap::new();
    let entry_rel = relative_display(project_dir, project_path);
    candidate_files.insert(entry_rel.clone(), project_path.to_path_buf());

    for loc in node_sources.values() {
        let p = Path::new(&loc.file);
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            project_dir.join(p)
        };
        if abs.is_file() {
            let rel = relative_display(project_dir, &abs);
            candidate_files.entry(rel).or_insert(abs);
        }
    }

    // Parse every candidate TSX file once with `oxc`.
    struct ParsedFile {
        rel: String,
        abs: PathBuf,
        source: String,
        nodes: Vec<ParsedJsxNode>,
        edits: Vec<ByteEdit>,
    }

    let mut parsed_files: Vec<ParsedFile> = Vec::with_capacity(candidate_files.len());
    for (rel, abs) in candidate_files {
        let source = std::fs::read_to_string(&abs)?;
        let nodes = parse_tsx_jsx_nodes(&source, &abs)?;
        parsed_files.push(ParsedFile {
            rel,
            abs,
            source,
            nodes,
            edits: Vec::new(),
        });
    }

    let mut items = Vec::new();
    let mut skipped = Vec::new();

    for (node_id, prop_map) in overrides.nodes() {
        let source_hint = node_sources.get(node_id);

        // Locate matching (file_idx, node_idx): prefer exact static `id="..."`, then `__source` line.
        let matched = find_matching_jsx_node(&parsed_files, node_id, source_hint, |pf| {
            (&pf.rel, &pf.nodes)
        });

        let Some((file_idx, node_idx)) = matched else {
            for (prop, val) in prop_map {
                let new_lit = format_jsx_attr_value(val).unwrap_or_else(|| val.to_string());
                skipped.push(SkippedProp {
                    id: node_id.clone(),
                    prop: prop.clone(),
                    reason: "node_not_found".to_owned(),
                });
                items.push(WritebackItem {
                    id: format!("{node_id}::{prop}"),
                    node_id: node_id.clone(),
                    prop: prop.clone(),
                    file: entry_rel.clone(),
                    line: 1,
                    col: 1,
                    status: WritebackStatus::NotFound,
                    reason: Some("node_not_found".to_owned()),
                    old_expr: String::new(),
                    new_literal: new_lit,
                });
            }
            continue;
        };

        let file_rel = parsed_files[file_idx].rel.clone();
        let node = parsed_files[file_idx].nodes[node_idx].clone();

        for (prop, val) in prop_map {
            let item_id = format!("{node_id}::{prop}");
            let Some(formatted_val) = format_jsx_attr_value(val) else {
                skipped.push(SkippedProp {
                    id: node_id.clone(),
                    prop: prop.clone(),
                    reason: "unsupported_value".to_owned(),
                });
                items.push(WritebackItem {
                    id: item_id,
                    node_id: node_id.clone(),
                    prop: prop.clone(),
                    file: file_rel.clone(),
                    line: node.open_line,
                    col: node.open_col,
                    status: WritebackStatus::SkipDynamic,
                    reason: Some("unsupported_value".to_owned()),
                    old_expr: String::new(),
                    new_literal: val.to_string(),
                });
                continue;
            };

            if let Some(attr) = node.attrs.iter().find(|a| prop_matches_attr(prop, &a.name)) {
                if !attr.is_static {
                    skipped.push(SkippedProp {
                        id: node_id.clone(),
                        prop: prop.clone(),
                        reason: "dynamic_expression".to_owned(),
                    });
                    items.push(WritebackItem {
                        id: item_id,
                        node_id: node_id.clone(),
                        prop: prop.clone(),
                        file: file_rel.clone(),
                        line: attr.line,
                        col: attr.col,
                        status: WritebackStatus::SkipDynamic,
                        reason: Some("dynamic_expression".to_owned()),
                        old_expr: attr.old_expr.clone(),
                        new_literal: formatted_val,
                    });
                } else {
                    let edit = match attr.value_span {
                        Some((vs, ve)) => ByteEdit {
                            start: vs,
                            end: ve,
                            replacement: formatted_val.clone(),
                        },
                        None => ByteEdit {
                            start: attr.attr_start,
                            end: attr.attr_end,
                            replacement: format!("{}={formatted_val}", attr.name),
                        },
                    };
                    parsed_files[file_idx].edits.push(edit);
                    items.push(WritebackItem {
                        id: item_id,
                        node_id: node_id.clone(),
                        prop: prop.clone(),
                        file: file_rel.clone(),
                        line: attr.line,
                        col: attr.col,
                        status: WritebackStatus::Apply,
                        reason: None,
                        old_expr: attr.old_expr.clone(),
                        new_literal: formatted_val,
                    });
                }
            } else if prop == "text"
                && let Some(new_text) = val.as_str()
                && let Some(child) = &node.text_child
            {
                if !child.is_static {
                    skipped.push(SkippedProp {
                        id: node_id.clone(),
                        prop: prop.clone(),
                        reason: "dynamic_expression".to_owned(),
                    });
                    items.push(WritebackItem {
                        id: item_id,
                        node_id: node_id.clone(),
                        prop: prop.clone(),
                        file: file_rel.clone(),
                        line: child.line,
                        col: child.col,
                        status: WritebackStatus::SkipDynamic,
                        reason: Some("dynamic_expression".to_owned()),
                        old_expr: child.old_expr.clone(),
                        new_literal: new_text.to_owned(),
                    });
                } else {
                    parsed_files[file_idx].edits.push(ByteEdit {
                        start: child.start,
                        end: child.end,
                        replacement: new_text.to_owned(),
                    });
                    items.push(WritebackItem {
                        id: item_id,
                        node_id: node_id.clone(),
                        prop: prop.clone(),
                        file: file_rel.clone(),
                        line: child.line,
                        col: child.col,
                        status: WritebackStatus::Apply,
                        reason: None,
                        old_expr: child.old_expr.clone(),
                        new_literal: new_text.to_owned(),
                    });
                }
            } else {
                // Attribute does not exist yet on the JSX opening element -> insert before `>` / `/>`.
                let insert_text = format!(" {prop}={formatted_val}");
                parsed_files[file_idx].edits.push(ByteEdit {
                    start: node.insert_offset,
                    end: node.insert_offset,
                    replacement: insert_text,
                });
                items.push(WritebackItem {
                    id: item_id,
                    node_id: node_id.clone(),
                    prop: prop.clone(),
                    file: file_rel.clone(),
                    line: node.open_line,
                    col: node.open_col,
                    status: WritebackStatus::Apply,
                    reason: None,
                    old_expr: "<unset>".to_owned(),
                    new_literal: formatted_val,
                });
            }
        }
    }

    let mut patched_files = BTreeMap::new();
    let mut file_abs_paths = BTreeMap::new();
    let mut unified_diff = String::new();

    for pf in parsed_files {
        if pf.edits.is_empty() {
            continue;
        }
        let next_src = apply_byte_edits(&pf.source, pf.edits)?;
        if next_src != pf.source {
            let diff_chunk = generate_unified_diff(&pf.rel, &pf.source, &next_src);
            unified_diff.push_str(&diff_chunk);
            patched_files.insert(pf.rel.clone(), next_src);
            file_abs_paths.insert(pf.rel, pf.abs);
        }
    }

    Ok(WritebackPlan {
        items,
        skipped,
        unified_diff,
        patched_files,
        file_abs_paths,
    })
}

fn find_matching_jsx_node<T, F>(
    files: &[T],
    node_id: &str,
    hint: Option<&SourceLocation>,
    extract: F,
) -> Option<(usize, usize)>
where
    F: Fn(&T) -> (&str, &[ParsedJsxNode]),
{
    // Pass 1: exact static `id="..."` match (prefer matching hint file if provided).
    if let Some(loc) = hint {
        for (fi, f) in files.iter().enumerate() {
            let (rel, nodes) = extract(f);
            if path_labels_match(rel, &loc.file)
                && let Some((ni, _)) = nodes
                    .iter()
                    .enumerate()
                    .find(|(_, n)| n.id_literal.as_deref() == Some(node_id))
            {
                return Some((fi, ni));
            }
        }
    }
    for (fi, f) in files.iter().enumerate() {
        let (_rel, nodes) = extract(f);
        if let Some((ni, _)) = nodes
            .iter()
            .enumerate()
            .find(|(_, n)| n.id_literal.as_deref() == Some(node_id))
        {
            return Some((fi, ni));
        }
    }

    // Pass 2: match by `__source` file + 1-based line number.
    if let Some(loc) = hint {
        for (fi, f) in files.iter().enumerate() {
            let (rel, nodes) = extract(f);
            if path_labels_match(rel, &loc.file)
                && let Some((ni, _)) = nodes
                    .iter()
                    .enumerate()
                    .find(|(_, n)| n.open_line == loc.line)
            {
                return Some((fi, ni));
            }
        }
    }

    None
}

fn path_labels_match(a: &str, b: &str) -> bool {
    let na = a.replace('\\', "/");
    let nb = b.replace('\\', "/");
    na == nb || na.ends_with(&format!("/{nb}")) || nb.ends_with(&format!("/{na}"))
}

fn plan_json_writeback(
    project_path: &Path,
    overrides: &OverridesStore,
) -> ServiceResult<WritebackPlan> {
    let project_dir = project_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let rel = relative_display(project_dir, project_path);
    let old_text = std::fs::read_to_string(project_path)?;
    let spec = load_project(project_path)?;
    let next_spec = overrides.apply_to_project_spec(&spec);
    let new_text = serde_json::to_string_pretty(&next_spec)?;

    let known_ids: HashSet<&str> = spec.tracks.iter().map(|t| t.id.as_str()).collect();
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    for (node_id, props) in overrides.nodes() {
        let exists = known_ids.contains(node_id.as_str());
        for (prop, val) in props {
            if exists {
                items.push(WritebackItem {
                    id: format!("{node_id}::{prop}"),
                    node_id: node_id.clone(),
                    prop: prop.clone(),
                    file: rel.clone(),
                    line: 1,
                    col: 1,
                    status: WritebackStatus::Apply,
                    reason: None,
                    old_expr: String::new(),
                    new_literal: val.to_string(),
                });
            } else {
                skipped.push(SkippedProp {
                    id: node_id.clone(),
                    prop: prop.clone(),
                    reason: "node_not_found".to_owned(),
                });
                items.push(WritebackItem {
                    id: format!("{node_id}::{prop}"),
                    node_id: node_id.clone(),
                    prop: prop.clone(),
                    file: rel.clone(),
                    line: 1,
                    col: 1,
                    status: WritebackStatus::NotFound,
                    reason: Some("node_not_found".to_owned()),
                    old_expr: String::new(),
                    new_literal: val.to_string(),
                });
            }
        }
    }

    let mut patched_files = BTreeMap::new();
    let mut file_abs_paths = BTreeMap::new();
    let unified_diff = if new_text != old_text {
        patched_files.insert(rel.clone(), new_text.clone());
        file_abs_paths.insert(rel.clone(), project_path.to_path_buf());
        generate_unified_diff(&rel, &old_text, &new_text)
    } else {
        String::new()
    };

    Ok(WritebackPlan {
        items,
        skipped,
        unified_diff,
        patched_files,
        file_abs_paths,
    })
}

fn relative_display(project_dir: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(project_dir) {
        return normalize_slash_path(rel);
    }
    normalize_slash_path(path)
}
