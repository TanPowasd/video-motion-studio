//! User-level Workspace Trust Manager (`%LOCALAPPDATA%\Vmotion\trusted_workspaces.json`
//! with `VMOTION_TRUST_FILE` env override for isolated tests).
//!
//! Untrusted directories default to [`TrustPolicy::SafePreview`], blocking `<PythonLayer>`,
//! `<WebLayer>`, and out-of-tree asset reads until explicitly trusted by the user.

use crate::error::{ServiceError, ServiceResult};
use crate::journal::{atomic_write_text, normalize_slash_path, now_epoch_ms};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use vmotion_runtime::TrustPolicy;

/// Environment variable overriding the user-level trusted workspaces JSON file path.
pub const TRUST_FILE_ENV_VAR: &str = "VMOTION_TRUST_FILE";

/// Persisted trust record for a single workspace directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceTrustRecord {
    /// Canonical normalized directory path.
    pub path: String,
    /// Whether this workspace is trusted.
    pub trusted: bool,
    /// Permit `<PythonLayer>` shared-memory worker execution.
    pub allow_python_layer: bool,
    /// Permit `<WebLayer>` offscreen WebView2 execution.
    pub allow_web_layer: bool,
    /// Permit reading asset files outside the workspace directory tree.
    pub allow_external_reads: bool,
    /// Optional human-readable reason or note.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Last modification timestamp in UNIX epoch milliseconds.
    pub updated_at_ms: u64,
}

/// Studio/CLI/MCP-ready snapshot of trust status for a workspace directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceTrustState {
    /// Effective trust flag (`true` => `TrustPolicy::Trusted`).
    pub trusted: bool,
    /// Normalized workspace directory path.
    pub workspace_path: String,
    /// Whether `<PythonLayer>` is enabled for this workspace.
    pub allow_python_layer: bool,
    /// Whether `<WebLayer>` is enabled for this workspace.
    pub allow_web_layer: bool,
    /// Whether out-of-tree asset reads are allowed.
    pub allow_external_reads: bool,
    /// Optional diagnostic reason explaining sandbox restrictions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TrustStoreFile {
    version: u32,
    workspaces: BTreeMap<String, WorkspaceTrustRecord>,
}

/// Persistent user-level Workspace Trust Manager.
#[derive(Debug, Clone)]
pub struct TrustManager {
    store_path: PathBuf,
}

impl Default for TrustManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TrustManager {
    /// Construct a `TrustManager` resolving `VMOTION_TRUST_FILE` or the OS user config location
    /// (`%LOCALAPPDATA%\Vmotion\trusted_workspaces.json` on Windows).
    pub fn new() -> Self {
        Self {
            store_path: default_trust_file_path(),
        }
    }

    /// Construct a `TrustManager` backed by an explicit JSON file path (ideal for isolated tests).
    pub fn with_file(store_path: impl Into<PathBuf>) -> Self {
        Self {
            store_path: store_path.into(),
        }
    }

    /// Path to the backing `trusted_workspaces.json` file.
    #[inline]
    pub fn store_path(&self) -> &Path {
        &self.store_path
    }

    /// Resolve the effective [`TrustPolicy`] for `dir` (untrusted defaults to [`TrustPolicy::SafePreview`]).
    pub fn policy_for(&self, dir: impl AsRef<Path>) -> TrustPolicy {
        if self.is_trusted(dir) {
            TrustPolicy::Trusted
        } else {
            TrustPolicy::SafePreview
        }
    }

    /// Return `true` if `dir` (or any trusted ancestor directory) is trusted in the user store.
    pub fn is_trusted(&self, dir: impl AsRef<Path>) -> bool {
        self.trust_state_for(dir).trusted
    }

    /// Return the full [`WorkspaceTrustState`] for `dir` (used directly by Studio IPC and CLI/MCP).
    pub fn trust_state_for(&self, dir: impl AsRef<Path>) -> WorkspaceTrustState {
        let canonical_display = canonical_display_dir(dir.as_ref());
        let target_key = normalize_dir_key(dir.as_ref());
        let store = self.load_store().unwrap_or_default();

        if let Some(rec) = find_matching_record(&store, &target_key) {
            return WorkspaceTrustState {
                trusted: rec.trusted,
                workspace_path: canonical_display,
                allow_python_layer: rec.trusted && rec.allow_python_layer,
                allow_web_layer: rec.trusted && rec.allow_web_layer,
                allow_external_reads: rec.trusted && rec.allow_external_reads,
                reason: rec.reason.clone(),
            };
        }

        WorkspaceTrustState {
            trusted: false,
            workspace_path: canonical_display,
            allow_python_layer: false,
            allow_web_layer: false,
            allow_external_reads: false,
            reason: Some(
                "SafePreview sandbox active: untrusted workspace disables <PythonLayer>, <WebLayer>, and out-of-tree asset reads"
                    .to_owned(),
            ),
        }
    }

    /// Mark `dir` as trusted (enabling `<PythonLayer>`, `<WebLayer>`, and out-of-tree reads).
    pub fn trust_workspace(&self, dir: impl AsRef<Path>) -> ServiceResult<WorkspaceTrustState> {
        self.set_workspace_trust(dir, true, true, true, None)
    }

    /// Update fine-grained trust settings for `dir` and persist atomically to disk.
    pub fn set_workspace_trust(
        &self,
        dir: impl AsRef<Path>,
        trusted: bool,
        allow_python_layer: bool,
        allow_web_layer: bool,
        reason: Option<String>,
    ) -> ServiceResult<WorkspaceTrustState> {
        let dir = dir.as_ref();
        let display = canonical_display_dir(dir);
        let key = normalize_dir_key(dir);
        let mut store = self.load_store()?;

        if trusted {
            let rec = WorkspaceTrustRecord {
                path: display.clone(),
                trusted: true,
                allow_python_layer,
                allow_web_layer,
                allow_external_reads: true,
                reason: reason.clone(),
                updated_at_ms: now_epoch_ms(),
            };
            store.workspaces.insert(key, rec);
        } else {
            store.workspaces.remove(&key);
        }
        self.save_store(&store)?;
        Ok(self.trust_state_for(dir))
    }

    /// Revoke trust for `dir` so it reverts to [`TrustPolicy::SafePreview`].
    pub fn revoke_workspace(&self, dir: impl AsRef<Path>) -> ServiceResult<()> {
        let key = normalize_dir_key(dir.as_ref());
        let mut store = self.load_store()?;
        store.workspaces.remove(&key);
        self.save_store(&store)
    }

    /// Return all persisted workspace trust records in deterministic sorted order.
    pub fn list_trusted(&self) -> ServiceResult<Vec<WorkspaceTrustRecord>> {
        let store = self.load_store()?;
        Ok(store.workspaces.into_values().collect())
    }

    /// Guard out-of-tree asset reads under [`TrustPolicy::SafePreview`].
    ///
    /// Returns `Ok(())` when the workspace is trusted OR when `target_path` resolves strictly
    /// inside `project_dir`. Rejects path traversals (`../../...`) or external absolute paths
    /// under `SafePreview` with [`ServiceError::UntrustedWorkspace`].
    pub fn check_asset_read_allowed(
        &self,
        project_dir: impl AsRef<Path>,
        target_path: impl AsRef<Path>,
    ) -> ServiceResult<()> {
        let state = self.trust_state_for(project_dir.as_ref());
        if state.trusted && state.allow_external_reads {
            return Ok(());
        }
        check_path_inside_root(project_dir.as_ref(), target_path.as_ref())
    }

    fn load_store(&self) -> ServiceResult<TrustStoreFile> {
        if !self.store_path.is_file() {
            return Ok(TrustStoreFile {
                version: 1,
                workspaces: BTreeMap::new(),
            });
        }
        let raw = std::fs::read_to_string(&self.store_path)?;
        if raw.trim().is_empty() {
            return Ok(TrustStoreFile {
                version: 1,
                workspaces: BTreeMap::new(),
            });
        }
        Ok(serde_json::from_str(&raw)?)
    }

    fn save_store(&self, store: &TrustStoreFile) -> ServiceResult<()> {
        let mut out = store.clone();
        out.version = 1;
        let json = serde_json::to_string_pretty(&out)?;
        atomic_write_text(&self.store_path, &json)
    }
}

/// Check whether `target_path` resides inside `project_dir` (lexical + canonical containment check).
pub fn check_path_inside_root(project_dir: &Path, target_path: &Path) -> ServiceResult<()> {
    let resolved_target = if target_path.is_absolute() {
        target_path.to_path_buf()
    } else {
        project_dir.join(target_path)
    };

    let root_key = normalize_dir_key(project_dir);
    let target_key = normalize_path_key(&resolved_target);

    let inside = target_key == root_key
        || target_key
            .strip_prefix(&root_key)
            .is_some_and(|rest| rest.starts_with('/'));

    if inside {
        Ok(())
    } else {
        Err(ServiceError::UntrustedWorkspace {
            feature: "external_asset_read".to_owned(),
            path: normalize_slash_path(&resolved_target),
        })
    }
}

/// Resolve the default user-level trust store path, honoring `VMOTION_TRUST_FILE`.
pub fn default_trust_file_path() -> PathBuf {
    if let Some(override_path) = std::env::var_os(TRUST_FILE_ENV_VAR)
        && !override_path.is_empty()
    {
        return PathBuf::from(override_path);
    }

    #[cfg(windows)]
    {
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA")
            && !local_app_data.is_empty()
        {
            return PathBuf::from(local_app_data)
                .join("Vmotion")
                .join("trusted_workspaces.json");
        }
        if let Some(user_profile) = std::env::var_os("USERPROFILE")
            && !user_profile.is_empty()
        {
            return PathBuf::from(user_profile)
                .join("AppData")
                .join("Local")
                .join("Vmotion")
                .join("trusted_workspaces.json");
        }
    }

    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return PathBuf::from(xdg)
                .join("vmotion")
                .join("trusted_workspaces.json");
        }
        if let Some(home) = std::env::var_os("HOME")
            && !home.is_empty()
        {
            return PathBuf::from(home)
                .join(".config")
                .join("vmotion")
                .join("trusted_workspaces.json");
        }
    }

    std::env::temp_dir()
        .join("Vmotion")
        .join("trusted_workspaces.json")
}

fn find_matching_record<'a>(
    store: &'a TrustStoreFile,
    target_key: &str,
) -> Option<&'a WorkspaceTrustRecord> {
    if let Some(exact) = store.workspaces.get(target_key) {
        return Some(exact);
    }
    // Check trusted ancestor directories (longest matching prefix wins).
    let mut best: Option<(&str, &WorkspaceTrustRecord)> = None;
    for (key, rec) in &store.workspaces {
        if !rec.trusted {
            continue;
        }
        if let Some(rest) = target_key.strip_prefix(key.as_str())
            && (rest.is_empty() || rest.starts_with('/'))
            && best.is_none_or(|(best_k, _)| key.len() > best_k.len())
        {
            best = Some((key.as_str(), rec));
        }
    }
    best.map(|(_, r)| r)
}

fn canonical_display_dir(dir: &Path) -> String {
    let resolved = dir
        .canonicalize()
        .unwrap_or_else(|_| lexical_normalize(dir));
    let s = normalize_slash_path(&resolved);
    s.trim_end_matches('/').to_owned()
}

fn normalize_dir_key(dir: &Path) -> String {
    let s = canonical_display_dir(dir);
    if cfg!(windows) {
        s.to_ascii_lowercase()
    } else {
        s
    }
}

fn normalize_path_key(path: &Path) -> String {
    let resolved = if path.exists() {
        path.canonicalize()
            .unwrap_or_else(|_| lexical_normalize(path))
    } else if let Some(parent) = path.parent()
        && let Ok(canon_parent) = parent.canonicalize()
        && let Some(name) = path.file_name()
    {
        canon_parent.join(name)
    } else {
        lexical_normalize(path)
    };
    let s = normalize_slash_path(&resolved);
    let trimmed = s.trim_end_matches('/').to_owned();
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
