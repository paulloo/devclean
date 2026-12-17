//! Safe execution and recovery. The manifest is written *before* the first
//! move; if it cannot be written, nothing is touched (PRD E-07).

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::model::{
    BatchItem, BatchStatus, BatchTotals, CandidateState, CleanBatch, ConfirmItem, ItemStatus,
    Level, ScanReport,
};
use crate::platform::{long_path, same_volume, volume_root};
use crate::rules::{is_protected_component, RuleRegistry};
use crate::scan::normalize;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

/// Per-volume quarantine directory name created at the root of non-system
/// volumes (e.g. `D:\.devclean-quarantine\<batch_id>`) so cross-volume items
/// can still be moved atomically via `fs::rename` without copying.
pub const VOLUME_QUARANTINE_DIR: &str = ".devclean-quarantine";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CleanMode {
    /// Move into the app quarantine: fully restorable via manifest (default).
    #[default]
    Quarantine,
    /// Move into the Windows Recycle Bin. Recovery then relies on the OS.
    RecycleBin,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmationRequest {
    pub batch_id: String,
    pub items: Vec<ConfirmItem>,
    pub expected_release: u64,
    pub l3_excluded: usize,
    pub notes: Vec<String>,
}

pub struct CleanService<'a> {
    cfg: &'a Config,
    registry: &'a RuleRegistry,
    mode: CleanMode,
    excluded: Vec<PathBuf>,
}

impl<'a> CleanService<'a> {
    pub fn new(cfg: &'a Config, registry: &'a RuleRegistry) -> Self {
        Self {
            cfg,
            registry,
            mode: CleanMode::Quarantine,
            excluded: Vec::new(),
        }
    }

    pub fn with_mode(mut self, mode: CleanMode) -> Self {
        self.mode = mode;
        self
    }

    pub fn with_excluded(mut self, excluded: Vec<PathBuf>) -> Self {
        self.excluded = excluded;
        self
    }

    /// Build the confirmation payload shown to the user before any write occurs.
    pub fn prepare(&self, report: &ScanReport, ids: &[String]) -> Result<ConfirmationRequest> {
        let selected = self.collect(report, ids)?;
        let l3_excluded = report
            .candidates
            .iter()
            .filter(|c| c.level == Level::L3)
            .count();
        let items = selected
            .iter()
            .map(|c| ConfirmItem {
                candidate_id: c.id.clone(),
                path: c.path.clone(),
                size: c.size_physical,
                level: c.level,
                rule_id: c.rule_id.clone(),
                reason: c.reason.clone(),
                rebuild_hint: c.rebuild_hint.clone(),
            })
            .collect();
        let mut notes = vec![
            "扫描结果只是候选；只有勾选并二次确认的项才会被处理，L3 用户数据永远不可选".into(),
            format!(
                "执行方式：{}；清理前先写批次清单，绝大多数项可整批撤销",
                match self.mode {
                    CleanMode::Quarantine => "移动到应用隔离区（可完整恢复）",
                    CleanMode::RecycleBin => "移动到 Windows 回收站（需手动从回收站恢复）",
                }
            ),
            "注意：移动文件不等于腾出磁盘空间。隔离区/回收站仍占用原磁盘，确认无误后需在「清理记录」中彻底清除该批次才会真正释放".into(),
            "清理后首次 install / build 可能重新下载依赖或全量编译，请留意各条目右侧的清理后果".into(),
        ];
        if selected.iter().any(|c| c.level == Level::L2) {
            notes.push("本次包含 L2 可重建产物，请确认其中没有手工修改过的文件".into());
        }
        Ok(ConfirmationRequest {
            batch_id: Uuid::new_v4().to_string(),
            items,
            expected_release: selected.iter().map(|c| c.size_physical).sum(),
            l3_excluded,
            notes,
        })
    }

    pub fn execute(&self, report: &ScanReport, ids: &[String]) -> Result<CleanBatch> {
        if self.cfg.allow_permanent_delete {
            return Err(DevcleanError::UnsafeOperation(
                "permanent deletion is forbidden".into(),
            ));
        }
        let selected = self.collect(report, ids)?;
        if selected.is_empty() {
            return Err(DevcleanError::UnsafeOperation(
                "no eligible candidates selected".into(),
            ));
        }

        let batch_id = Uuid::new_v4().to_string();
        let mut batch = CleanBatch {
            batch_id: batch_id.clone(),
            created_at: Utc::now(),
            app_version: crate::APP_VERSION.into(),
            ruleset_version: self.registry.version().to_string(),
            platform: crate::platform::platform_name().to_string(),
            items: Vec::new(),
            totals: BatchTotals {
                items: selected.len(),
                ..Default::default()
            },
            status: BatchStatus::Failed,
        };

        // Write the manifest first. If this fails, no file is ever moved.
        self.save_batch(&batch)?;

        for (index, candidate) in selected.iter().enumerate() {
            let mut item = BatchItem {
                candidate_id: candidate.id.clone(),
                original_path: candidate.path.clone(),
                quarantined_path: None,
                size: candidate.size_physical,
                rule_id: candidate.rule_id.clone(),
                level: candidate.level,
                status: ItemStatus::Skipped,
                failure_reason: None,
            };

            match self.revalidate(candidate.path.as_path()) {
                Ok(()) => match self.move_one(candidate.path.as_path(), &batch_id, index) {
                    Ok(dest) => {
                        item.quarantined_path = dest;
                        item.status = ItemStatus::Trashed;
                        batch.totals.succeeded += 1;
                        batch.totals.expected_release += candidate.size_physical;
                    }
                    Err(e) => {
                        item.failure_reason = Some(e.to_string());
                        batch.totals.failed += 1;
                        tracing::warn!(event = "clean_item_failed", error_code = e.code());
                    }
                },
                Err(e) => {
                    item.failure_reason = Some(e.to_string());
                    batch.totals.failed += 1;
                }
            }
            batch.items.push(item);
        }

        batch.status = if batch.totals.failed == 0 {
            BatchStatus::Completed
        } else if batch.totals.succeeded > 0 {
            BatchStatus::PartiallyCompleted
        } else {
            BatchStatus::Failed
        };
        self.save_batch(&batch)?;

        tracing::info!(
            event = "clean_batch_complete",
            succeeded = batch.totals.succeeded,
            failed = batch.totals.failed,
            "cleanup finished"
        );
        Ok(batch)
    }

    fn collect<'r>(
        &self,
        report: &'r ScanReport,
        ids: &[String],
    ) -> Result<Vec<&'r crate::model::Candidate>> {
        let mut out = Vec::new();
        for id in ids {
            let candidate = report.candidates.iter().find(|c| c.id == *id);
            match candidate {
                None => {
                    return Err(DevcleanError::UnsafeOperation(format!(
                        "unknown candidate id {id}"
                    )))
                }
                Some(c) if !c.selectable() => {
                    return Err(DevcleanError::UnsafeOperation(format!(
                        "candidate {} is not selectable (level {} or blocked)",
                        c.id,
                        c.level.as_str()
                    )))
                }
                Some(c) => out.push(c),
            }
        }
        Ok(out)
    }

    /// Re-check immediately before moving: the scan may be minutes old (E-13/E-14).
    fn revalidate(&self, path: &Path) -> Result<()> {
        if !path.exists() {
            return Err(DevcleanError::Cleanup("path no longer exists".into()));
        }
        let lower = normalize(path);
        if lower.starts_with(&normalize(&self.cfg.data_dir)) {
            return Err(DevcleanError::UnsafeOperation(
                "application data is protected".into(),
            ));
        }
        if self
            .excluded
            .iter()
            .any(|p| lower.starts_with(&normalize(p)))
        {
            return Err(DevcleanError::UnsafeOperation(
                "path is on the user whitelist".into(),
            ));
        }
        if path
            .components()
            .any(|c| is_protected_component(&c.as_os_str().to_string_lossy()))
        {
            return Err(DevcleanError::UnsafeOperation(
                "path contains protected user data".into(),
            ));
        }
        for prefix in self.registry.protected_prefixes() {
            if lower.starts_with(&normalize(&prefix)) {
                return Err(DevcleanError::UnsafeOperation(
                    "path is inside a protected directory".into(),
                ));
            }
        }
        Ok(())
    }

    /// Resolve the batch quarantine directory that lives on the *same* volume
    /// as `src`. Same-volume targets use the app's default quarantine directory;
    /// targets on another volume (e.g. `D:\repos\...` while `data_dir` is on
    /// `C:\`) use `<volume_root>\.devclean-quarantine\<batch_id>` so `fs::rename`
    /// remains atomic and zero-copy.
    pub fn quarantine_root_for(&self, src: &Path, batch_id: &str) -> Result<PathBuf> {
        if !is_safe_id(batch_id) {
            return Err(DevcleanError::Manifest("invalid batch id".into()));
        }
        let default_base = self.cfg.quarantine_dir();
        if same_volume(src, &default_base) {
            Ok(default_base.join(batch_id))
        } else {
            let vol = volume_root(src).ok_or_else(|| {
                DevcleanError::Cleanup(
                    "cannot determine target volume root for same-volume quarantine".into(),
                )
            })?;
            Ok(vol.join(VOLUME_QUARANTINE_DIR).join(batch_id))
        }
    }

    /// Safety gate: verify that `path` is strictly inside an allowed quarantine
    /// directory for `batch_id` (either the app's default quarantine root or a
    /// per-volume `.devclean-quarantine\<batch_id>` root).
    pub fn is_valid_quarantine_path(&self, path: &Path, batch_id: &str) -> bool {
        if !is_safe_id(batch_id) {
            return false;
        }
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        let default_root = self.cfg.quarantine_dir().join(batch_id);
        if is_strict_child(path, &default_root) {
            return true;
        }
        if let Some(vol) = volume_root(path) {
            let vol_root = vol.join(VOLUME_QUARANTINE_DIR).join(batch_id);
            if is_strict_child(path, &vol_root) {
                return true;
            }
        }
        false
    }

    fn move_one(&self, src: &Path, batch_id: &str, index: usize) -> Result<Option<PathBuf>> {
        match self.mode {
            CleanMode::Quarantine => {
                let root = self.quarantine_root_for(src, batch_id)?;
                fs::create_dir_all(long_path(&root)).map_err(|e| {
                    DevcleanError::Cleanup(format!(
                        "cannot create same-volume quarantine at {} (consider RecycleBin mode if this volume is read-only): {e}",
                        root.display()
                    ))
                })?;
                let name = src
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "item".into());
                let dest = root.join(format!("{index:04}_{name}"));
                fs::rename(long_path(src), long_path(&dest)).map_err(|e| {
                    DevcleanError::Cleanup(format!(
                        "cannot move to same-volume quarantine {}: {e}",
                        root.display()
                    ))
                })?;
                Ok(Some(dest))
            }
            CleanMode::RecycleBin => {
                trash::delete(long_path(src)).map_err(|e| {
                    DevcleanError::Cleanup(format!("recycle bin operation failed: {e}"))
                })?;
                Ok(None)
            }
        }
    }

    pub fn save_batch(&self, batch: &CleanBatch) -> Result<()> {
        let dir = self.cfg.batches_dir();
        fs::create_dir_all(long_path(&dir))?;
        let path = dir.join(format!("{}.json", batch.batch_id));
        let text = serde_json::to_string_pretty(batch)?;
        fs::write(long_path(&path), &text)?;
        let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
        fs::write(
            long_path(&dir.join(format!("{}.sha256", batch.batch_id))),
            digest,
        )?;
        Ok(())
    }

    pub fn load_batch(&self, id: &str) -> Result<CleanBatch> {
        if !is_safe_id(id) {
            return Err(DevcleanError::Manifest("invalid batch id".into()));
        }
        let dir = self.cfg.batches_dir();
        let text = fs::read_to_string(long_path(&dir.join(format!("{id}.json"))))?;
        if let Ok(expected) = fs::read_to_string(long_path(&dir.join(format!("{id}.sha256")))) {
            let actual = format!("{:x}", Sha256::digest(text.as_bytes()));
            if expected.trim() != actual {
                return Err(DevcleanError::Manifest(
                    "manifest integrity check failed".into(),
                ));
            }
        }
        Ok(serde_json::from_str(&text)?)
    }

    pub fn list_batches(&self) -> Result<Vec<CleanBatch>> {
        let dir = self.cfg.batches_dir();
        let mut out = Vec::new();
        let Ok(entries) = fs::read_dir(long_path(&dir)) else {
            return Ok(out);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Some(id) = path.file_stem().and_then(|s| s.to_str()) {
                match self.load_batch(id) {
                    Ok(batch) => out.push(batch),
                    Err(e) => tracing::warn!(
                        event = "manifest_unreadable",
                        error_code = e.code(),
                        "skipping batch"
                    ),
                }
            }
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        Ok(out)
    }

    /// Restore a whole batch. Never overwrites an existing path (PRD E-06).
    pub fn restore_batch(&self, id: &str) -> Result<CleanBatch> {
        let mut batch = self.load_batch(id)?;
        if batch.status == BatchStatus::Purged {
            return Err(DevcleanError::Restore(
                "this batch was purged permanently; it can no longer be restored".into(),
            ));
        }
        let mut restored = 0usize;
        let mut failures = 0usize;
        let batch_id = batch.batch_id.clone();
        for item in &mut batch.items {
            if item.status != ItemStatus::Trashed {
                continue;
            }
            match self.restore_one(&batch_id, item) {
                Ok(()) => {
                    item.status = ItemStatus::Restored;
                    restored += 1;
                }
                Err(e) => {
                    item.failure_reason = Some(e.to_string());
                    failures += 1;
                }
            }
        }
        if restored > 0 && failures == 0 {
            batch.status = BatchStatus::RolledBack;
        }
        self.save_batch(&batch)?;
        tracing::info!(event = "restore", restored = restored, failures = failures);
        Ok(batch)
    }

    fn restore_one(&self, batch_id: &str, item: &mut BatchItem) -> Result<()> {
        let Some(quarantined) = item.quarantined_path.clone() else {
            return Err(DevcleanError::Restore(
                "item is in the OS recycle bin; restore it manually".into(),
            ));
        };
        if !self.is_valid_quarantine_path(&quarantined, batch_id) {
            return Err(DevcleanError::UnsafeOperation(
                "manifest contains a quarantine path outside allowed quarantine roots".into(),
            ));
        }
        if !quarantined.exists() {
            item.status = ItemStatus::PurgedByOs;
            return Err(DevcleanError::Restore(
                "quarantined item no longer exists".into(),
            ));
        }
        if item.original_path.exists() {
            return Err(DevcleanError::Restore(
                "original path is occupied; refusing to overwrite".into(),
            ));
        }
        let parent = item.original_path.parent().ok_or_else(|| {
            DevcleanError::Restore("original path has no parent directory".into())
        })?;
        if !parent.exists() {
            return Err(DevcleanError::Restore(
                "original parent directory no longer exists".into(),
            ));
        }
        fs::rename(long_path(&quarantined), long_path(&item.original_path))?;
        item.quarantined_path = None;
        Ok(())
    }

    /// Permanently delete the quarantine copy of a batch. This is the only
    /// operation that actually frees disk space, and it is irreversible.
    ///
    /// Safety gates:
    /// - the batch id is validated (no path traversal);
    /// - rolled-back or already-purged batches are rejected;
    /// - every quarantined path in the manifest must live under this batch's
    ///   own quarantine directory, so a tampered manifest cannot delete an
    ///   arbitrary directory;
    /// - the manifest is updated afterwards, making the change auditable.
    pub fn purge_batch(&self, id: &str) -> Result<CleanBatch> {
        if !is_safe_id(id) {
            return Err(DevcleanError::Manifest("invalid batch id".into()));
        }
        let mut batch = self.load_batch(id)?;
        if matches!(batch.status, BatchStatus::RolledBack | BatchStatus::Purged) {
            return Err(DevcleanError::UnsafeOperation(
                "batch is already restored or purged".into(),
            ));
        }

        if !batch.items.iter().any(|i| i.quarantined_path.is_some()) {
            return Err(DevcleanError::UnsafeOperation(
                "this batch was moved to the OS Recycle Bin; empty the Recycle Bin manually".into(),
            ));
        }

        let mut batch_roots: BTreeSet<PathBuf> = BTreeSet::new();
        let default_root = self.cfg.quarantine_dir().join(id);
        batch_roots.insert(default_root.clone());

        for item in &batch.items {
            if let Some(path) = &item.quarantined_path {
                if !self.is_valid_quarantine_path(path, id) {
                    return Err(DevcleanError::UnsafeOperation(
                        "manifest contains a quarantine path outside allowed quarantine roots"
                            .into(),
                    ));
                }
                if is_strict_child(path, &default_root) {
                    batch_roots.insert(default_root.clone());
                } else if let Some(vol) = volume_root(path) {
                    batch_roots.insert(vol.join(VOLUME_QUARANTINE_DIR).join(id));
                }
            }
        }

        for root in &batch_roots {
            if root.exists() {
                fs::remove_dir_all(long_path(root))?;
            }
            // Best-effort cleanup of an empty per-volume `.devclean-quarantine` folder.
            if root != &default_root {
                if let Some(vol_q) = root.parent() {
                    let _ = fs::remove_dir(long_path(vol_q));
                }
            }
        }
        for item in &mut batch.items {
            if item.status == ItemStatus::Trashed {
                item.status = ItemStatus::PurgedByOs;
            }
        }
        batch.status = BatchStatus::Purged;
        self.save_batch(&batch)?;
        tracing::info!(event = "batch_purged", items = batch.items.len());
        Ok(batch)
    }

    /// Clear quarantined files for a rolled-back batch. Only runs after a
    /// successful restore, and only inside our own quarantine directory.
    pub fn purge_quarantine(&self, id: &str) -> Result<usize> {
        if !is_safe_id(id) {
            return Err(DevcleanError::Manifest("invalid batch id".into()));
        }
        let root = self.cfg.quarantine_dir().join(id);
        if !root.exists() {
            return Ok(0);
        }
        let count = fs::read_dir(long_path(&root))
            .map(|it| it.count())
            .unwrap_or(0);
        fs::remove_dir_all(long_path(&root))?;
        Ok(count)
    }
}

fn is_strict_child(path: &Path, root: &Path) -> bool {
    let candidate = normalize(path);
    let root_lower = normalize(root);
    candidate.len() > root_lower.len()
        && candidate.starts_with(&root_lower)
        && candidate.as_bytes()[root_lower.len()] == b'\\'
}

fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Mark candidates as selected in an in-memory report (UI state only).
pub fn mark_selected(report: &mut ScanReport, ids: &[String]) {
    for candidate in &mut report.candidates {
        if ids.contains(&candidate.id) && candidate.selectable() {
            candidate.state = CandidateState::Selected;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::model::{Candidate, CandidateState, ScanReport, Totals};
    use crate::rules::RuleRegistry;
    use chrono::Utc;

    #[test]
    fn unsafe_ids_are_rejected() {
        assert!(is_safe_id("abc-123"));
        assert!(!is_safe_id("../secrets"));
        assert!(!is_safe_id(""));
    }

    fn test_config(root: &std::path::Path) -> Config {
        Config {
            data_dir: root.join("appdata"),
            log_level: "info".into(),
            log_json: true,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: false,
            telemetry_url: None,
            allow_permanent_delete: false,
            quarantine_retention_days: 90,
        }
    }

    /// Full safety loop on a temporary directory: nothing outside tempdir is touched.
    #[test]
    fn end_to_end_clean_and_restore() -> Result<()> {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = test_config(tmp.path());
        crate::platform::ensure_dirs(&cfg)?;
        let registry = RuleRegistry::builtin();

        let cache = tmp.path().join("fake-cache");
        fs::create_dir_all(&cache)?;
        fs::write(cache.join("payload.bin"), b"developer cache payload")?;

        let candidate = Candidate {
            id: "c1".into(),
            path: cache.clone(),
            rule_id: "test.rule".into(),
            tool: "test".into(),
            level: Level::L1,
            reason: "temporary test cache".into(),
            rebuild_hint: "".into(),
            size_logical: 23,
            size_physical: 23,
            file_count: 1,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        };
        let report = ScanReport {
            id: "s1".into(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
            ruleset_version: "1.0.0".into(),
            platform: "windows".into(),
            candidates: vec![candidate],
            totals: Totals::default(),
            warnings: Vec::new(),
        };

        let service = CleanService::new(&cfg, &registry);
        let confirmation = service.prepare(&report, &["c1".into()])?;
        assert_eq!(confirmation.items.len(), 1);

        let batch = service.execute(&report, &["c1".into()])?;
        assert_eq!(batch.totals.succeeded, 1);
        assert!(!cache.exists(), "source must be moved out of place");
        assert!(batch.items[0].quarantined_path.is_some());

        let restored = service.restore_batch(&batch.batch_id)?;
        assert_eq!(restored.status, BatchStatus::RolledBack);
        assert_eq!(restored.items[0].status, ItemStatus::Restored);
        assert!(
            cache.join("payload.bin").exists(),
            "original file must be back at its original path"
        );
        Ok(())
    }

    #[test]
    fn l3_candidates_cannot_be_cleaned() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = test_config(tmp.path());
        let registry = RuleRegistry::builtin();
        let candidate = Candidate {
            id: "l3".into(),
            path: tmp.path().join("session"),
            rule_id: "ai.session-data".into(),
            tool: "AI".into(),
            level: Level::L3,
            reason: "protected".into(),
            rebuild_hint: "".into(),
            size_logical: 1,
            size_physical: 1,
            file_count: 1,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        };
        let report = ScanReport {
            id: "s2".into(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
            ruleset_version: "1.0.0".into(),
            platform: "windows".into(),
            candidates: vec![candidate],
            totals: Totals::default(),
            warnings: Vec::new(),
        };
        let service = CleanService::new(&cfg, &registry);
        assert!(matches!(
            service.execute(&report, &["l3".into()]),
            Err(DevcleanError::UnsafeOperation(_))
        ));
    }

    #[test]
    fn purging_removes_quarantine_and_blocks_restore() -> Result<()> {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = test_config(tmp.path());
        crate::platform::ensure_dirs(&cfg)?;
        let registry = RuleRegistry::builtin();
        let cache = tmp.path().join("cache");
        fs::create_dir_all(&cache)?;
        fs::write(cache.join("payload.bin"), b"payload")?;

        let candidate = Candidate {
            id: "p1".into(),
            path: cache,
            rule_id: "test.rule".into(),
            tool: "test".into(),
            level: Level::L1,
            reason: "temporary cache".into(),
            rebuild_hint: "reinstall".into(),
            size_logical: 7,
            size_physical: 7,
            file_count: 1,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        };
        let report = ScanReport {
            id: "s3".into(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
            ruleset_version: "1.0.0".into(),
            platform: "windows".into(),
            candidates: vec![candidate],
            totals: Totals::default(),
            warnings: Vec::new(),
        };
        let service = CleanService::new(&cfg, &registry);
        let batch = service.execute(&report, &["p1".into()])?;
        let quarantined = batch.items[0].quarantined_path.clone().unwrap();
        assert!(
            quarantined.exists(),
            "quarantine holds the data before purge"
        );

        let purged = service.purge_batch(&batch.batch_id)?;
        assert_eq!(purged.status, BatchStatus::Purged);
        assert!(!quarantined.exists(), "purge really frees the disk space");
        assert!(
            service.purge_batch(&batch.batch_id).is_err(),
            "no double purge"
        );
        assert!(
            service.restore_batch(&batch.batch_id).is_err(),
            "no restore after purge"
        );
        Ok(())
    }

    #[test]
    fn tampered_manifest_cannot_delete_an_arbitrary_directory() -> Result<()> {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = test_config(tmp.path());
        crate::platform::ensure_dirs(&cfg)?;
        let registry = RuleRegistry::builtin();
        let cache = tmp.path().join("cache");
        fs::create_dir_all(&cache)?;
        fs::write(cache.join("payload.bin"), b"payload")?;
        let outside = tmp.path().join("important");
        fs::create_dir_all(&outside)?;
        fs::write(outside.join("keep.txt"), b"do not delete")?;

        let candidate = Candidate {
            id: "t1".into(),
            path: cache,
            rule_id: "test.rule".into(),
            tool: "test".into(),
            level: Level::L1,
            reason: "temporary cache".into(),
            rebuild_hint: "".into(),
            size_logical: 7,
            size_physical: 7,
            file_count: 1,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        };
        let report = ScanReport {
            id: "s4".into(),
            started_at: Utc::now(),
            finished_at: Utc::now(),
            ruleset_version: "1.0.0".into(),
            platform: "windows".into(),
            candidates: vec![candidate],
            totals: Totals::default(),
            warnings: Vec::new(),
        };
        let service = CleanService::new(&cfg, &registry);
        let batch = service.execute(&report, &["t1".into()])?;

        let mut tampered = batch.clone();
        tampered.items[0].quarantined_path = Some(outside.clone());
        service.save_batch(&tampered)?;
        assert!(service.purge_batch(&batch.batch_id).is_err());
        assert!(
            outside.join("keep.txt").exists(),
            "unrelated data must survive"
        );
        Ok(())
    }

    #[test]
    #[cfg(windows)]
    fn per_volume_quarantine_resolves_same_and_cross_volume_roots() {
        let cfg = Config {
            data_dir: PathBuf::from(r"C:\Users\dev\AppData\Local\DevClean"),
            log_level: "info".into(),
            log_json: true,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: false,
            telemetry_url: None,
            allow_permanent_delete: false,
            quarantine_retention_days: 90,
        };
        let registry = RuleRegistry::builtin();
        let service = CleanService::new(&cfg, &registry);

        let same = service
            .quarantine_root_for(Path::new(r"C:\Users\dev\npm-cache"), "batch-01")
            .unwrap();
        assert_eq!(same, cfg.quarantine_dir().join("batch-01"));

        let cross = service
            .quarantine_root_for(Path::new(r"D:\repos\demo\node_modules"), "batch-01")
            .unwrap();
        assert_eq!(cross, PathBuf::from(r"D:\.devclean-quarantine\batch-01"));

        // Security gate checks for both default and per-volume quarantine roots.
        assert!(service.is_valid_quarantine_path(
            Path::new(r"C:\Users\dev\AppData\Local\DevClean\quarantine\batch-01\0000_cache"),
            "batch-01"
        ));
        assert!(service.is_valid_quarantine_path(
            Path::new(r"D:\.devclean-quarantine\batch-01\0000_node_modules"),
            "batch-01"
        ));
        // Reject sibling batch id prefix tricks, path traversal, and arbitrary dirs.
        assert!(!service.is_valid_quarantine_path(
            Path::new(r"D:\.devclean-quarantine\batch-01evil\0000_node_modules"),
            "batch-01"
        ));
        assert!(!service.is_valid_quarantine_path(
            Path::new(r"D:\.devclean-quarantine\batch-01\..\important"),
            "batch-01"
        ));
        assert!(!service.is_valid_quarantine_path(Path::new(r"D:\important\keep"), "batch-01"));
    }
}
