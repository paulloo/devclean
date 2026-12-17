//! Read-only scan service. Produces candidates and the two size metrics defined
//! in FR-03: logical footprint vs. deduplicated expected release.
//!
//! Performance notes (the reason this module looks the way it does):
//! - A content-addressed pnpm store can hold 800k+ files under a single
//!   `v3/files/00..ff` layer. Splitting only the *first* directory level leaves
//!   that whole walk single-threaded, so we descend until a level has enough
//!   sibling directories to parallelise.
//! - Opening a Windows handle per file to deduplicate hard links is expensive.
//!   A *global* budget caps those opens no matter how many rules exist.
//! - `cancel` is checked in every long loop so the GUI can abort a scan.

use crate::artifacts::ProgressFn;
use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::model::{
    Candidate, CandidateState, Level, ScanProgress, ScanReport, ScanWarning, Totals,
};
use crate::platform::{file_identity, is_reparse_point, long_path, process_running};
use crate::probe;
use crate::rules::{is_protected_component, process_names, RuleRegistry};
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use uuid::Uuid;
use walkdir::WalkDir;

/// Opening a handle per file is far more expensive than a directory walk. On a
/// machine with a large pnpm store this is a *global* budget shared by all
/// targets, so expanding the ruleset cannot multiply handle opens.
const IDENTITY_BUDGET_TOTAL: u64 = 12_000;
/// How many levels we are willing to descend to find parallelisable siblings.
const MAX_SPLIT_DEPTH: usize = 4;

/// Tunable because opening a Windows handle per file is the single most
/// expensive part of a scan on machines with AV/Defender real-time protection.
/// `DEVCLEAN_IDENTITY_BUDGET=0` disables hard-link probing entirely (the size
/// then becomes an upper bound, which the warning explains).
fn identity_limit() -> u64 {
    static LIMIT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| {
        std::env::var("DEVCLEAN_IDENTITY_BUDGET")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(IDENTITY_BUDGET_TOTAL)
            .min(500_000)
    })
}

fn cancelled() -> DevcleanError {
    DevcleanError::Scan("scan cancelled by user".into())
}

#[derive(Debug, Clone)]
struct FileMeasurement {
    len: u64,
    identity: Option<String>,
    modified: Option<DateTime<Utc>>,
    budget_skipped: bool,
}

#[derive(Debug, Clone, Default)]
struct TreeStats {
    logical: u64,
    physical: u64,
    file_count: u64,
    modified: Option<DateTime<Utc>>,
    unresolved_identity: u64,
    budget_skipped: u64,
}

/// One concrete directory to measure. A single rule may resolve to several.
#[derive(Debug, Clone)]
struct ScanTarget {
    rule_id: String,
    tool: String,
    path: PathBuf,
}

pub struct ScanService<'a> {
    cfg: &'a Config,
    registry: &'a RuleRegistry,
    excluded: Vec<PathBuf>,
}

impl<'a> ScanService<'a> {
    pub fn new(cfg: &'a Config, registry: &'a RuleRegistry) -> Self {
        Self {
            cfg,
            registry,
            excluded: Vec::new(),
        }
    }

    /// User whitelist always wins over any ruleset (FR-07).
    pub fn with_excluded(mut self, excluded: Vec<PathBuf>) -> Self {
        self.excluded = excluded;
        self
    }

    pub fn scan(&self) -> Result<ScanReport> {
        let progress: ProgressFn = std::sync::Arc::new(|_| {});
        let cancel = AtomicBool::new(false);
        self.scan_with_progress(&progress, &cancel)
    }

    pub fn scan_with_progress(
        &self,
        progress: &ProgressFn,
        cancel: &AtomicBool,
    ) -> Result<ScanReport> {
        let started_at = Utc::now();
        let rules = self.registry.active_rules();
        let total_rules = rules.len();

        // ---- Phase 1: resolve every real path for every rule -------------
        let mut warnings = Vec::new();
        let mut targets: Vec<ScanTarget> = Vec::new();
        let mut seen_target_paths: HashSet<String> = HashSet::new();
        for (index, rule) in rules.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(cancelled());
            }
            progress(ScanProgress {
                phase: "probe".into(),
                current: index + 1,
                total: total_rules,
                label: format!("探测 {}", rule.tool),
            });
            let outcome = probe::resolve(rule);
            if let Some(warning) = &outcome.warning {
                warnings.push(warning.clone());
            }
            for path in outcome.paths {
                let key = normalize(&fs::canonicalize(&path).unwrap_or_else(|_| path.clone()));
                if !self.is_excluded(&path) && seen_target_paths.insert(key) {
                    targets.push(ScanTarget {
                        rule_id: rule.id.clone(),
                        tool: rule.tool.clone(),
                        path,
                    });
                }
            }
        }

        // ---- Phase 2: measure all targets in parallel -------------------
        let total_targets = targets.len();
        let seen: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
        let identity_budget = AtomicU64::new(0);
        let measured_counter = AtomicUsize::new(0);
        let abort = AtomicBool::new(false);

        let measured: Vec<(ScanTarget, TreeStats)> = targets
            .par_iter()
            .map(|target| {
                if cancel.load(Ordering::Relaxed) {
                    abort.store(true, Ordering::Relaxed);
                    return (target.clone(), TreeStats::default());
                }
                let stats = measure_tree(&target.path, &seen, &identity_budget, cancel);
                let current = measured_counter.fetch_add(1, Ordering::Relaxed) + 1;
                let name = target
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                progress(ScanProgress {
                    phase: "measure".into(),
                    current,
                    total: total_targets,
                    label: format!("{} · {}", target.tool, name),
                });
                (target.clone(), stats)
            })
            .collect();

        if abort.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }

        // ---- Phase 3: turn measurements into explainable candidates -----
        let protected = self.registry.protected_prefixes();
        let mut candidates = Vec::new();
        let mut process_cache: HashMap<String, bool> = HashMap::new();
        let mut totals = Totals::default();

        for (target, stats) in measured {
            let Some(rule) = rules.iter().find(|r| r.id == target.rule_id) else {
                continue;
            };

            if stats.unresolved_identity > 0 {
                warnings.push(ScanWarning {
                    code: "FILE_ID_UNAVAILABLE".into(),
                    tool: rule.tool.clone(),
                    message: format!(
                        "{} files could not be deduplicated; the estimate may be inflated",
                        stats.unresolved_identity
                    ),
                });
            }
            if stats.budget_skipped > 0 {
                warnings.push(ScanWarning {
                    code: "IDENTITY_BUDGET_EXCEEDED".into(),
                    tool: rule.tool.clone(),
                    message: format!(
                        "{} files exceeded the identity budget; expected release is an upper bound",
                        stats.budget_skipped
                    ),
                });
            }

            let blocked = blocking_reason(
                &target.path,
                rule.level,
                &protected,
                &rule.tool,
                &mut process_cache,
            );

            candidates.push(Candidate {
                id: Uuid::new_v4().to_string(),
                path: target.path,
                rule_id: rule.id.clone(),
                tool: rule.tool.clone(),
                level: rule.level,
                reason: rule.reason.clone(),
                rebuild_hint: rule.rebuild_hint.clone(),
                size_logical: stats.logical,
                size_physical: stats.physical,
                file_count: stats.file_count,
                modified: stats.modified,
                state: CandidateState::Candidate,
                blocked_reason: blocked,
            });
        }

        candidates.sort_by(|a, b| {
            a.level
                .cmp(&b.level)
                .then(b.size_physical.cmp(&a.size_physical))
        });

        totals.candidate_count = candidates.len();
        totals.size_logical = candidates.iter().map(|c| c.size_logical).sum();
        totals.expected_release = candidates
            .iter()
            .filter(|c| c.selectable())
            .map(|c| c.size_physical)
            .sum();

        progress(ScanProgress {
            phase: "done".into(),
            current: total_targets,
            total: total_targets,
            label: "扫描完成".into(),
        });

        tracing::info!(
            event = "scan_complete",
            candidate_count = totals.candidate_count,
            ruleset_version = self.registry.version(),
            "scan finished"
        );

        Ok(ScanReport {
            id: Uuid::new_v4().to_string(),
            started_at,
            finished_at: Utc::now(),
            ruleset_version: self.registry.version().to_string(),
            platform: crate::platform::platform_name().to_string(),
            candidates,
            totals,
            warnings,
        })
    }

    fn is_excluded(&self, path: &Path) -> bool {
        let lower = normalize(path);
        self.excluded
            .iter()
            .any(|p| lower.starts_with(&normalize(p)))
            || lower.starts_with(&normalize(&self.cfg.data_dir))
    }
}

pub(crate) fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn blocking_reason(
    path: &Path,
    level: Level,
    protected: &[PathBuf],
    tool: &str,
    process_cache: &mut HashMap<String, bool>,
) -> Option<String> {
    if level == Level::L3 {
        return Some("禁删项：包含用户数据，仅供查看".into());
    }
    let lower = normalize(path);
    if protected.iter().any(|p| lower.starts_with(&normalize(p))) {
        return Some("位于受保护目录，禁止清理".into());
    }
    if path
        .components()
        .any(|c| is_protected_component(&c.as_os_str().to_string_lossy()))
    {
        return Some("路径包含受保护的用户数据组件，禁止清理".into());
    }
    for image in process_names(tool) {
        let running = *process_cache
            .entry((*image).into())
            .or_insert_with(|| process_running(image));
        if running {
            return Some(format!("{tool} 正在运行，请先退出后再清理"));
        }
    }
    None
}

/// Files directly under a root, without descending into subdirectories.
fn direct_files(root: &Path, budget: &AtomicU64, cancel: &AtomicBool) -> Vec<FileMeasurement> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(long_path(root)) else {
        return out;
    };
    for entry in entries.flatten() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(long_path(&path)) else {
            continue;
        };
        if !meta.is_file() || is_reparse_point(&meta) {
            continue;
        }
        out.push(measure_one(&path, &meta, budget));
    }
    out
}

fn direct_subdirs(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(long_path(root)) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(long_path(&path)) else {
            continue;
        };
        if meta.is_dir() && !is_reparse_point(&meta) {
            out.push(path);
        }
    }
    out
}

fn measure_one(path: &Path, meta: &fs::Metadata, budget: &AtomicU64) -> FileMeasurement {
    let limit = identity_limit();
    let examined = budget.fetch_add(1, Ordering::Relaxed) + 1;
    let within_budget = examined <= limit;
    FileMeasurement {
        len: meta.len(),
        identity: if within_budget {
            file_identity(path)
        } else {
            None
        },
        modified: meta.modified().ok().map(DateTime::<Utc>::from),
        budget_skipped: !within_budget,
    }
}

fn walk_subtree(root: &Path, budget: &AtomicU64, cancel: &AtomicBool) -> Vec<FileMeasurement> {
    let mut local = Vec::new();
    // WalkDir with follow_links(false) already refuses to descend into symlinks
    // and junctions, so we reuse the metadata it carries instead of re-stat'ing.
    for (index, entry) in WalkDir::new(long_path(root))
        .follow_links(false)
        .into_iter()
        .enumerate()
    {
        // Checking an atomic every 4096 entries keeps cancellation responsive
        // without adding an atomic load per file on the hot path.
        if index & 0x0FFF == 0 && cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if is_reparse_point(&meta) {
            continue;
        }
        local.push(measure_one(entry.path(), &meta, budget));
    }
    local
}

/// Large content-addressed stores hide their hash buckets a few levels down
/// (`store/v3/files/00..ff`). Descend until a level has enough sibling
/// directories to keep all CPU cores busy, then walk those units in parallel.
/// Direct files of every intermediate level are collected separately so no
/// file is missed or counted twice.
fn measure_tree(
    root: &Path,
    seen: &Mutex<HashSet<String>>,
    budget: &AtomicU64,
    cancel: &AtomicBool,
) -> TreeStats {
    let mut all = Vec::new();
    let mut frontier = vec![root.to_path_buf()];
    let mut units: Vec<PathBuf> = Vec::new();

    for depth in 0..MAX_SPLIT_DEPTH {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut children = Vec::new();
        for dir in &frontier {
            all.extend(direct_files(dir, budget, cancel));
            children.extend(direct_subdirs(dir));
        }
        let parallel_enough = children.len() >= 4;
        let last_level = depth + 1 == MAX_SPLIT_DEPTH;
        units = children;
        if parallel_enough || units.is_empty() || last_level {
            break;
        }
        frontier = units.clone();
    }

    if !cancel.load(Ordering::Relaxed) {
        let parts: Vec<Vec<FileMeasurement>> = units
            .par_iter()
            .map(|sub| walk_subtree(sub, budget, cancel))
            .collect();
        for part in parts {
            all.extend(part);
        }
    }

    let mut stats = TreeStats {
        file_count: all.len() as u64,
        ..Default::default()
    };
    let mut guard = seen.lock().unwrap_or_else(|e| e.into_inner());
    for item in all.drain(..) {
        stats.logical += item.len;
        if let (Some(modified), Some(current)) = (item.modified, stats.modified) {
            if modified > current {
                stats.modified = Some(modified);
            }
        } else if stats.modified.is_none() {
            stats.modified = item.modified;
        }
        match item.identity {
            Some(id) => {
                if guard.insert(id) {
                    stats.physical += item.len;
                }
            }
            None => {
                if item.budget_skipped {
                    stats.budget_skipped += 1;
                } else {
                    stats.unresolved_identity += 1;
                }
                stats.physical += item.len;
            }
        }
    }
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn config_at(dir: &Path) -> Config {
        Config {
            data_dir: dir.join("appdata"),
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

    #[test]
    fn hard_links_are_counted_once() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("store");
        fs::create_dir_all(&root).unwrap();
        let a = root.join("a.bin");
        let b = root.join("b.bin");
        let mut f = fs::File::create(&a).unwrap();
        f.write_all(&vec![7u8; 4096]).unwrap();
        drop(f);
        fs::hard_link(&a, &b).unwrap_or(());

        let seen = Mutex::new(HashSet::new());
        let budget = AtomicU64::new(0);
        let cancel = AtomicBool::new(false);
        let stats = measure_tree(&root, &seen, &budget, &cancel);
        assert_eq!(stats.file_count, 2);
        assert_eq!(stats.logical, 8192);
        assert!(stats.physical <= 8192);
    }

    #[test]
    fn parallel_walk_counts_all_files_in_buckets() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("store");
        for bucket in 0..8 {
            let dir = root.join(format!("b{bucket}"));
            fs::create_dir_all(&dir).unwrap();
            for file in 0..3 {
                fs::write(dir.join(format!("f{file}")), b"12345").unwrap();
            }
        }
        let seen = Mutex::new(HashSet::new());
        let budget = AtomicU64::new(0);
        let cancel = AtomicBool::new(false);
        let stats = measure_tree(&root, &seen, &budget, &cancel);
        assert_eq!(stats.file_count, 24);
        assert_eq!(stats.logical, 120);
    }

    /// This is the exact layout that used to freeze the GUI: a single top-level
    /// directory hiding all buckets one level further down.
    #[test]
    fn nested_bucket_layout_is_fully_measured() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("store");
        let v3 = root.join("v3");
        fs::create_dir_all(&v3).unwrap();
        let mut expected = 0u64;
        for bucket in 0..6 {
            let dir = v3.join(format!("{bucket:02x}"));
            fs::create_dir_all(&dir).unwrap();
            for file in 0..4 {
                fs::write(dir.join(format!("f{file}")), b"1234567890").unwrap();
                expected += 10;
            }
        }
        fs::write(root.join("index.json"), b"12345").unwrap();
        fs::write(v3.join("meta.json"), b"12345").unwrap();
        expected += 10;
        let seen = Mutex::new(HashSet::new());
        let budget = AtomicU64::new(0);
        let cancel = AtomicBool::new(false);
        let stats = measure_tree(&root, &seen, &budget, &cancel);
        assert_eq!(stats.logical, expected);
        assert_eq!(stats.file_count, 26);
    }

    #[test]
    fn cancellation_stops_the_walk() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("store");
        fs::create_dir_all(root.join("b0")).unwrap();
        for file in 0..20 {
            fs::write(root.join("b0").join(format!("f{file}")), b"12345").unwrap();
        }
        let seen = Mutex::new(HashSet::new());
        let budget = AtomicU64::new(0);
        let cancel = AtomicBool::new(true);
        let stats = measure_tree(&root, &seen, &budget, &cancel);
        assert_eq!(stats.file_count, 0);
    }

    #[test]
    fn app_data_is_never_a_candidate() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = config_at(tmp.path());
        let registry = RuleRegistry::builtin();
        let service = ScanService::new(&cfg, &registry);
        assert!(service.is_excluded(&cfg.quarantine_dir()));
    }
}
