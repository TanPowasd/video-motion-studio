//! Windows-safe atomic file persistence, disk-backed shared undo/redo journal
//! (`.vmotion/journal.json`), and `AGENT_ON_HOLD` write-protection lock (`.vmotion/hold.lock`).

use crate::error::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Maximum number of undo/redo entries persisted in `.vmotion/journal.json`.
pub const MAX_JOURNAL_ENTRIES: usize = 64;

/// Maximum retry attempts when Windows raises `AccessDenied` / sharing violations during atomic rename.
const WINDOWS_RENAME_RETRIES: usize = 5;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Return current UNIX epoch milliseconds (never panics even if system clock predates 1970).
pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Normalize any path into a forward-slash UTF-8 display string.
pub fn normalize_slash_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("//?/").unwrap_or(&raw).to_owned()
}

/// Atomically write UTF-8 text to `path` using a PID+counter sibling temp file and
/// Windows retry-on-`AccessDenied` rename (up to 5 retries with exponential backoff).
pub fn atomic_write_text(path: impl AsRef<Path>, content: &str) -> ServiceResult<()> {
    atomic_write_bytes(path, content.as_bytes())
}

/// Atomically write raw bytes to `path` using a PID+counter sibling temp file and
/// Windows retry-on-`AccessDenied` rename (up to 5 retries with exponential backoff).
pub fn atomic_write_bytes(path: impl AsRef<Path>, bytes: &[u8]) -> ServiceResult<()> {
    let path = path.as_ref();
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let pid = std::process::id();
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{file_name}.{pid}.{seq}.vmotion.tmp"));

    let write_res = (|| -> std::io::Result<()> {
        let mut f = File::create(&tmp_path)?;
        f.write_all(bytes)?;
        f.flush()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(ServiceError::Io(err));
    }

    let mut last_err: Option<std::io::Error> = None;
    for attempt in 0..=WINDOWS_RENAME_RETRIES {
        match std::fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = is_retryable_rename_error(&err);
                last_err = Some(err);
                if !retryable || attempt == WINDOWS_RENAME_RETRIES {
                    break;
                }
                let backoff_ms = 15u64.saturating_mul(1u64 << attempt.min(4));
                std::thread::sleep(Duration::from_millis(backoff_ms));
            }
        }
    }

    let _ = std::fs::remove_file(&tmp_path);
    Err(ServiceError::Io(last_err.unwrap_or_else(|| {
        std::io::Error::new(ErrorKind::PermissionDenied, "atomic rename failed")
    })))
}

fn is_retryable_rename_error(err: &std::io::Error) -> bool {
    if matches!(
        err.kind(),
        ErrorKind::PermissionDenied | ErrorKind::WouldBlock
    ) {
        return true;
    }
    // Windows ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33)
    matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

/// Actor initiating a project mutation or undo/redo step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditActor {
    /// Interactive human director operating Studio or local CLI.
    #[default]
    Human,
    /// External AI coding agent operating CLI or Compact MCP.
    Agent,
}

impl EditActor {
    /// Canonical lowercase label (`"human"` or `"agent"`).
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Agent => "agent",
        }
    }
}

/// Serialized lock file persisted at `<project_dir>/.vmotion/hold.lock`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentHoldState {
    /// Whether external AI agent writes are currently paused.
    pub held: bool,
    /// Human-readable reason for the hold.
    pub reason: String,
    /// Last modification timestamp in UNIX epoch milliseconds.
    pub updated_at_ms: u64,
}

/// Disk-backed `AGENT_ON_HOLD` lock manager (`<project_dir>/.vmotion/hold.lock`).
///
/// When held, all writes attributed to [`EditActor::Agent`] fail immediately with
/// [`ServiceError::AgentOnHold`], while [`EditActor::Human`] writes continue unimpeded.
#[derive(Debug, Clone)]
pub struct AgentHoldLock {
    lock_path: PathBuf,
}

impl AgentHoldLock {
    /// Create a hold-lock controller for `project_dir`.
    pub fn new(project_dir: impl AsRef<Path>) -> Self {
        Self {
            lock_path: project_dir.as_ref().join(".vmotion").join("hold.lock"),
        }
    }

    /// Path to the underlying `.vmotion/hold.lock` file.
    #[inline]
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }

    /// Read the current persisted [`AgentHoldState`] (defaults to unheld if absent).
    pub fn state(&self) -> AgentHoldState {
        let Ok(raw) = std::fs::read_to_string(&self.lock_path) else {
            return AgentHoldState::default();
        };
        serde_json::from_str::<AgentHoldState>(&raw).unwrap_or_else(|_| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                AgentHoldState::default()
            } else {
                AgentHoldState {
                    held: true,
                    reason: trimmed.to_owned(),
                    updated_at_ms: 0,
                }
            }
        })
    }

    /// Returns `true` when `AGENT_ON_HOLD` is active.
    pub fn is_on_hold(&self) -> bool {
        self.state().held
    }

    /// Return the active hold reason if currently held.
    pub fn hold_reason(&self) -> Option<String> {
        let st = self.state();
        if st.held {
            Some(if st.reason.is_empty() {
                "Paused by human director".to_owned()
            } else {
                st.reason
            })
        } else {
            None
        }
    }

    /// Enable or disable `AGENT_ON_HOLD` atomically on disk.
    pub fn set_hold(&self, held: bool, reason: impl Into<String>) -> ServiceResult<AgentHoldState> {
        let state = AgentHoldState {
            held,
            reason: if held {
                let r = reason.into();
                if r.trim().is_empty() {
                    "Paused by human director".to_owned()
                } else {
                    r
                }
            } else {
                String::new()
            },
            updated_at_ms: now_epoch_ms(),
        };
        if held {
            let json = serde_json::to_string_pretty(&state)?;
            atomic_write_text(&self.lock_path, &json)?;
        } else if self.lock_path.exists() {
            // Persist explicit held=false so watchers/readers see clean transition without races
            let json = serde_json::to_string_pretty(&state)?;
            atomic_write_text(&self.lock_path, &json)?;
        }
        Ok(state)
    }

    /// Enforce `AGENT_ON_HOLD`: blocks [`EditActor::Agent`] when held, always allows [`EditActor::Human`].
    pub fn ensure_writable(&self, actor: EditActor) -> ServiceResult<()> {
        if actor == EditActor::Agent
            && let Some(reason) = self.hold_reason()
        {
            return Err(ServiceError::AgentOnHold { reason });
        }
        Ok(())
    }
}

/// Pre-change and post-change UTF-8 snapshots of a single file within a journal transaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSnapshot {
    /// Relative forward-slash path within `project_dir` (or absolute path if outside).
    pub path: String,
    /// Full UTF-8 content before the change (`None` if the file did not exist yet).
    pub before: Option<String>,
    /// Full UTF-8 content after the change (`None` if the file was deleted).
    pub after: Option<String>,
}

/// Single atomic undo/redo entry stored in `<project_dir>/.vmotion/journal.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// Deterministic unique entry identifier.
    pub id: String,
    /// Timestamp in UNIX epoch milliseconds.
    pub timestamp_ms: u64,
    /// Actor that created this mutation (`"human"` or `"agent"`).
    pub actor: EditActor,
    /// Human-readable operation summary (displayed in Studio undo tooltip & CLI/MCP output).
    pub label: String,
    /// Optional coalescing key used to merge rapid continuous UI drags into one undo step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coalesce_key: Option<String>,
    /// One or more files atomically changed in this step.
    pub files: Vec<FileSnapshot>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedJournal {
    version: u32,
    next_seq: u64,
    undo_stack: Vec<JournalEntry>,
    redo_stack: Vec<JournalEntry>,
}

/// Compact summary of the shared undo/redo stack & hold lock (for Studio `TransportState` and MCP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalStatus {
    /// Whether at least one undo entry is available.
    pub can_undo: bool,
    /// Whether at least one redo entry is available.
    pub can_redo: bool,
    /// Number of entries currently on the undo stack.
    pub undo_depth: usize,
    /// Number of entries currently on the redo stack.
    pub redo_depth: usize,
    /// Label of the next undo entry, if any.
    pub undo_label: Option<String>,
    /// Label of the next redo entry, if any.
    pub redo_label: Option<String>,
    /// Whether `AGENT_ON_HOLD` is currently active.
    pub agent_on_hold: bool,
    /// Active hold reason when `agent_on_hold` is true.
    pub hold_reason: Option<String>,
}

/// Result returned by [`ProjectJournal::undo`] and [`ProjectJournal::redo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoRedoResult {
    /// Entry that was undone or redone.
    pub entry_id: String,
    /// Human-readable label of the entry.
    pub label: String,
    /// Actor that originally authored the entry.
    pub original_actor: EditActor,
    /// Files restored on disk.
    pub restored_files: Vec<String>,
    /// Remaining undo depth after this operation.
    pub undo_depth: usize,
    /// Remaining redo depth after this operation.
    pub redo_depth: usize,
}

/// Disk-backed shared undo/redo journal persisted at `<project_dir>/.vmotion/journal.json`.
///
/// Survives across CLI invocations, MCP server restarts, and Studio restarts so humans
/// and external AI agents always share one authoritative `Ctrl+Z` / `Ctrl+Y` timeline.
#[derive(Debug, Clone)]
pub struct ProjectJournal {
    project_dir: PathBuf,
    journal_path: PathBuf,
    hold_lock: AgentHoldLock,
}

impl ProjectJournal {
    /// Open or prepare a shared undo journal rooted at `project_dir`.
    pub fn new(project_dir: impl AsRef<Path>) -> Self {
        let project_dir = project_dir.as_ref().to_path_buf();
        let journal_path = project_dir.join(".vmotion").join("journal.json");
        let hold_lock = AgentHoldLock::new(&project_dir);
        Self {
            project_dir,
            journal_path,
            hold_lock,
        }
    }

    /// Borrow the project root directory.
    #[inline]
    pub fn project_dir(&self) -> &Path {
        &self.project_dir
    }

    /// Path to `.vmotion/journal.json`.
    #[inline]
    pub fn journal_path(&self) -> &Path {
        &self.journal_path
    }

    /// Borrow the paired [`AgentHoldLock`].
    #[inline]
    pub fn hold_lock(&self) -> &AgentHoldLock {
        &self.hold_lock
    }

    /// Atomically write a single UTF-8 file and record an undoable entry in `.vmotion/journal.json`.
    pub fn record_write(
        &self,
        actor: EditActor,
        label: impl Into<String>,
        file_path: impl AsRef<Path>,
        new_content: &str,
    ) -> ServiceResult<JournalEntry> {
        self.record_multi_write(
            actor,
            label,
            &[(file_path.as_ref().to_path_buf(), Some(new_content.to_owned()))],
        )
    }

    /// Atomically write a single UTF-8 file and coalesce rapid consecutive drags that share the
    /// same `coalesce_key` within `window_ms` into a single undo entry preserving the original
    /// pre-drag `before` snapshot.
    pub fn record_write_coalesced(
        &self,
        actor: EditActor,
        label: impl Into<String>,
        file_path: impl AsRef<Path>,
        new_content: &str,
        coalesce_key: Option<&str>,
        window_ms: u64,
    ) -> ServiceResult<JournalEntry> {
        let Some(key) = coalesce_key.filter(|k| !k.is_empty()) else {
            return self.record_write(actor, label, file_path, new_content);
        };
        self.hold_lock.ensure_writable(actor)?;
        let abs = self.resolve_abs_path(file_path.as_ref());
        let stored_path = self.encode_stored_path(&abs);
        let now = now_epoch_ms();
        let label_str = label.into();

        let mut data = self.load_persisted()?;
        if let Some(top) = data.undo_stack.last_mut()
            && top.actor == actor
            && top.coalesce_key.as_deref() == Some(key)
            && top.files.len() == 1
            && top.files[0].path == stored_path
            && now.saturating_sub(top.timestamp_ms) <= window_ms
        {
            atomic_write_text(&abs, new_content)?;
            top.timestamp_ms = now;
            top.label = label_str;
            top.files[0].after = Some(new_content.to_owned());
            let updated = top.clone();
            data.redo_stack.clear();
            self.save_persisted(&data)?;
            return Ok(updated);
        }

        let before = if abs.is_file() {
            Some(std::fs::read_to_string(&abs)?)
        } else {
            None
        };
        atomic_write_text(&abs, new_content)?;
        data.next_seq = data.next_seq.saturating_add(1);
        let entry = JournalEntry {
            id: format!("jrn-{:06}", data.next_seq),
            timestamp_ms: now,
            actor,
            label: label_str,
            coalesce_key: Some(key.to_owned()),
            files: vec![FileSnapshot {
                path: stored_path,
                before,
                after: Some(new_content.to_owned()),
            }],
        };
        data.undo_stack.push(entry.clone());
        if data.undo_stack.len() > MAX_JOURNAL_ENTRIES {
            let excess = data.undo_stack.len() - MAX_JOURNAL_ENTRIES;
            data.undo_stack.drain(0..excess);
        }
        data.redo_stack.clear();
        self.save_persisted(&data)?;
        Ok(entry)
    }

    /// Atomically write/delete multiple UTF-8 files in one undoable journal step
    /// (e.g. writing patched `video.tsx` and updated `.vmotion/overrides.json` together).
    pub fn record_multi_write(
        &self,
        actor: EditActor,
        label: impl Into<String>,
        changes: &[(PathBuf, Option<String>)],
    ) -> ServiceResult<JournalEntry> {
        self.hold_lock.ensure_writable(actor)?;
        if changes.is_empty() {
            return Err(ServiceError::InvalidInput(
                "journal transaction requires at least one file change".into(),
            ));
        }

        let mut snapshots = Vec::with_capacity(changes.len());
        for (target_path, after_opt) in changes {
            let abs = self.resolve_abs_path(target_path);
            let before = if abs.is_file() {
                Some(std::fs::read_to_string(&abs)?)
            } else {
                None
            };
            match after_opt {
                Some(content) => atomic_write_text(&abs, content)?,
                None => {
                    if abs.is_file() {
                        std::fs::remove_file(&abs)?;
                    }
                }
            }
            snapshots.push(FileSnapshot {
                path: self.encode_stored_path(&abs),
                before,
                after: after_opt.clone(),
            });
        }

        let mut data = self.load_persisted()?;
        data.next_seq = data.next_seq.saturating_add(1);
        let entry = JournalEntry {
            id: format!("jrn-{:06}", data.next_seq),
            timestamp_ms: now_epoch_ms(),
            actor,
            label: label.into(),
            coalesce_key: None,
            files: snapshots,
        };
        data.undo_stack.push(entry.clone());
        if data.undo_stack.len() > MAX_JOURNAL_ENTRIES {
            let excess = data.undo_stack.len() - MAX_JOURNAL_ENTRIES;
            data.undo_stack.drain(0..excess);
        }
        data.redo_stack.clear();
        self.save_persisted(&data)?;
        Ok(entry)
    }

    /// Undo the most recent journal entry, restoring every recorded file byte-for-byte.
    pub fn undo(&self, actor: EditActor) -> ServiceResult<UndoRedoResult> {
        self.hold_lock.ensure_writable(actor)?;
        let mut data = self.load_persisted()?;
        let entry = data
            .undo_stack
            .pop()
            .ok_or_else(|| ServiceError::NotFound("undo journal is empty".into()))?;

        let mut restored = Vec::with_capacity(entry.files.len());
        // Restore in reverse order to mirror multi-file writes cleanly
        for snap in entry.files.iter().rev() {
            let abs = self.resolve_stored_path(&snap.path);
            match &snap.before {
                Some(content) => atomic_write_text(&abs, content)?,
                None => {
                    if abs.is_file() {
                        std::fs::remove_file(&abs)?;
                    }
                }
            }
            restored.push(snap.path.clone());
        }

        let res = UndoRedoResult {
            entry_id: entry.id.clone(),
            label: entry.label.clone(),
            original_actor: entry.actor,
            restored_files: restored,
            undo_depth: data.undo_stack.len(),
            redo_depth: data.redo_stack.len() + 1,
        };
        data.redo_stack.push(entry);
        if data.redo_stack.len() > MAX_JOURNAL_ENTRIES {
            let excess = data.redo_stack.len() - MAX_JOURNAL_ENTRIES;
            data.redo_stack.drain(0..excess);
        }
        self.save_persisted(&data)?;
        Ok(res)
    }

    /// Redo the most recently undone journal entry.
    pub fn redo(&self, actor: EditActor) -> ServiceResult<UndoRedoResult> {
        self.hold_lock.ensure_writable(actor)?;
        let mut data = self.load_persisted()?;
        let entry = data
            .redo_stack
            .pop()
            .ok_or_else(|| ServiceError::NotFound("redo stack is empty".into()))?;

        let mut restored = Vec::with_capacity(entry.files.len());
        for snap in &entry.files {
            let abs = self.resolve_stored_path(&snap.path);
            match &snap.after {
                Some(content) => atomic_write_text(&abs, content)?,
                None => {
                    if abs.is_file() {
                        std::fs::remove_file(&abs)?;
                    }
                }
            }
            restored.push(snap.path.clone());
        }

        let res = UndoRedoResult {
            entry_id: entry.id.clone(),
            label: entry.label.clone(),
            original_actor: entry.actor,
            restored_files: restored,
            undo_depth: data.undo_stack.len() + 1,
            redo_depth: data.redo_stack.len(),
        };
        data.undo_stack.push(entry);
        if data.undo_stack.len() > MAX_JOURNAL_ENTRIES {
            let excess = data.undo_stack.len() - MAX_JOURNAL_ENTRIES;
            data.undo_stack.drain(0..excess);
        }
        self.save_persisted(&data)?;
        Ok(res)
    }

    /// Inspect current undo/redo depth, top labels, and `AGENT_ON_HOLD` status.
    pub fn status(&self) -> ServiceResult<JournalStatus> {
        let data = self.load_persisted()?;
        let hold = self.hold_lock.state();
        Ok(JournalStatus {
            can_undo: !data.undo_stack.is_empty(),
            can_redo: !data.redo_stack.is_empty(),
            undo_depth: data.undo_stack.len(),
            redo_depth: data.redo_stack.len(),
            undo_label: data.undo_stack.last().map(|e| e.label.clone()),
            redo_label: data.redo_stack.last().map(|e| e.label.clone()),
            agent_on_hold: hold.held,
            hold_reason: if hold.held { Some(hold.reason) } else { None },
        })
    }

    /// Return recent undo history entries (most recent last).
    pub fn entries(&self) -> ServiceResult<Vec<JournalEntry>> {
        Ok(self.load_persisted()?.undo_stack)
    }

    fn load_persisted(&self) -> ServiceResult<PersistedJournal> {
        if !self.journal_path.is_file() {
            return Ok(PersistedJournal {
                version: 1,
                next_seq: 0,
                undo_stack: Vec::new(),
                redo_stack: Vec::new(),
            });
        }
        let raw = std::fs::read_to_string(&self.journal_path)?;
        if raw.trim().is_empty() {
            return Ok(PersistedJournal {
                version: 1,
                next_seq: 0,
                undo_stack: Vec::new(),
                redo_stack: Vec::new(),
            });
        }
        Ok(serde_json::from_str(&raw)?)
    }

    fn save_persisted(&self, data: &PersistedJournal) -> ServiceResult<()> {
        let json = serde_json::to_string_pretty(data)?;
        atomic_write_text(&self.journal_path, &json)
    }

    fn resolve_abs_path(&self, p: &Path) -> PathBuf {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.project_dir.join(p)
        }
    }

    fn encode_stored_path(&self, abs: &Path) -> String {
        if let Ok(rel) = abs.strip_prefix(&self.project_dir) {
            return normalize_slash_path(rel);
        }
        if let (Ok(c_abs), Ok(c_root)) = (abs.canonicalize(), self.project_dir.canonicalize())
            && let Ok(rel) = c_abs.strip_prefix(&c_root)
        {
            return normalize_slash_path(rel);
        }
        normalize_slash_path(abs)
    }

    fn resolve_stored_path(&self, stored: &str) -> PathBuf {
        let p = Path::new(stored);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.project_dir.join(p)
        }
    }
}

#[cfg(test)]
mod coalesce_tests {
    use super::*;

    #[test]
    fn coalesced_drag_writes_merge_into_single_undo_step() {
        let dir = std::env::temp_dir().join(format!("vmotion-jrn-coalesce-{}", now_epoch_ms()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("project.vmotion.json");
        std::fs::write(&target, "{\"x\":0}").unwrap();

        let journal = ProjectJournal::new(&dir);
        journal
            .record_write_coalesced(
                EditActor::Human,
                "Drag X -> 10",
                &target,
                "{\"x\":10}",
                Some("gizmo:clip"),
                5_000,
            )
            .unwrap();
        journal
            .record_write_coalesced(
                EditActor::Human,
                "Drag X -> 42",
                &target,
                "{\"x\":42}",
                Some("gizmo:clip"),
                5_000,
            )
            .unwrap();

        let status = journal.status().unwrap();
        assert_eq!(status.undo_depth, 1);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\"x\":42}");

        journal.undo(EditActor::Human).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{\"x\":0}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
