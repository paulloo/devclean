//! Application facade. IPC commands and the CLI call only these methods;
//! they never reach into the repository layer directly.

use crate::artifacts::{self, ProgressFn};
use crate::clean::{CleanMode, CleanService, ConfirmationRequest};
use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::logging;
use crate::model::{CleanBatch, ProjectProfile, ProjectScanResult, RulePackage, ScanReport};
use crate::platform;
use crate::projects::{self, ProjectService};
use crate::rules::RuleRegistry;
use crate::scan::ScanService;
use crate::telemetry::TelemetryQueue;
use crate::update::{self, UpdateStatus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn default_true() -> bool {
    true
}
fn default_sentinel_threshold_gb() -> u64 {
    20
}
fn default_sentinel_interval_mins() -> u64 {
    60
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentinelSettings {
    #[serde(default = "default_true")]
    pub tray_enabled: bool,
    #[serde(default = "default_true")]
    pub sentinel_enabled: bool,
    #[serde(default = "default_sentinel_threshold_gb")]
    pub threshold_gb: u64,
    #[serde(default = "default_sentinel_interval_mins")]
    pub interval_mins: u64,
}

impl Default for SentinelSettings {
    fn default() -> Self {
        Self {
            tray_enabled: true,
            sentinel_enabled: true,
            threshold_gb: default_sentinel_threshold_gb(),
            interval_mins: default_sentinel_interval_mins(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SentinelAlert {
    pub triggered: bool,
    pub drive: String,
    pub free_bytes: u64,
    pub used_percent: f64,
    pub threshold_gb: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserPrefs {
    #[serde(default = "default_true")]
    include_artifacts: bool,
    #[serde(default)]
    project_roots: Option<Vec<PathBuf>>,
    #[serde(default)]
    model_roots: Vec<PathBuf>,
    #[serde(default)]
    excluded: Vec<PathBuf>,
    #[serde(default)]
    retained: Vec<PathBuf>,
    #[serde(default)]
    sentinel: SentinelSettings,
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            include_artifacts: true,
            project_roots: None,
            model_roots: Vec::new(),
            excluded: Vec::new(),
            retained: Vec::new(),
            sentinel: SentinelSettings::default(),
        }
    }
}

fn load_user_prefs(cfg: &Config) -> UserPrefs {
    let path = cfg.data_dir.join("user-prefs.json");
    let Ok(text) = std::fs::read_to_string(path) else {
        return UserPrefs::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn save_user_prefs(cfg: &Config, prefs: &UserPrefs) {
    let path = cfg.data_dir.join("user-prefs.json");
    if let Ok(text) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::create_dir_all(&cfg.data_dir);
        let _ = std::fs::write(path, text);
    }
}

pub struct AppService {
    pub cfg: Config,
    pub mode: CleanMode,
    /// Include rebuildable artifacts found inside project directories.
    include_artifacts: AtomicBool,
    registry: Mutex<RuleRegistry>,
    last_scan: Mutex<Option<ScanReport>>,
    excluded: Mutex<Vec<PathBuf>>,
    retained: Mutex<Vec<PathBuf>>,
    project_roots: Mutex<Option<Vec<PathBuf>>>,
    model_roots: Mutex<Vec<PathBuf>>,
    /// Last project scan, kept so "open directory" can be whitelisted and a
    /// view reload does not force a re-walk.
    last_projects: Mutex<Option<ProjectScanResult>>,
    /// Only these paths may be revealed in the OS file manager.
    known_project_paths: Mutex<Vec<PathBuf>>,
    /// Guards against overlapping scans from the GUI and the CLI.
    scan_running: Arc<AtomicBool>,
    /// Set by the GUI's cancel button, observed by every long-running walk.
    scan_cancel: Arc<AtomicBool>,
    /// Project discovery walks real directory trees, so it also runs off the
    /// WebView thread and needs its own re-entry guard.
    projects_running: Arc<AtomicBool>,
    /// Independent cancel token: cancelling a project scan must not cancel a
    /// cache scan running at the same time (and vice versa).
    projects_cancel: Arc<AtomicBool>,
    migration_running: Arc<AtomicBool>,
    sentinel: Mutex<SentinelSettings>,
    pub project_threshold_days: i64,
}

impl AppService {
    pub fn boot() -> Result<Self> {
        let cfg = Config::from_env()?;
        logging::init_logging(&cfg)?;
        platform::ensure_dirs(&cfg)?;
        let registry = RuleRegistry::load(&cfg)?;
        let prefs = load_user_prefs(&cfg);
        tracing::info!(
            event = "app_start",
            app_version = crate::APP_VERSION,
            ruleset_version = registry.version(),
            "DevClean started"
        );
        Ok(Self {
            cfg,
            mode: CleanMode::Quarantine,
            include_artifacts: AtomicBool::new(prefs.include_artifacts),
            registry: Mutex::new(registry),
            last_scan: Mutex::new(None),
            excluded: Mutex::new(prefs.excluded),
            retained: Mutex::new(prefs.retained),
            project_roots: Mutex::new(prefs.project_roots),
            model_roots: Mutex::new(prefs.model_roots),
            last_projects: Mutex::new(None),
            known_project_paths: Mutex::new(Vec::new()),
            scan_running: Arc::new(AtomicBool::new(false)),
            scan_cancel: Arc::new(AtomicBool::new(false)),
            projects_running: Arc::new(AtomicBool::new(false)),
            projects_cancel: Arc::new(AtomicBool::new(false)),
            migration_running: Arc::new(AtomicBool::new(false)),
            sentinel: Mutex::new(prefs.sentinel),
            project_threshold_days: 180,
        })
    }

    /// Returns false when another scan is already in progress.
    pub fn try_begin_scan(&self) -> bool {
        self.scan_cancel.store(false, Ordering::SeqCst);
        self.scan_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn is_scanning(&self) -> bool {
        self.scan_running.load(Ordering::SeqCst)
    }

    pub fn request_cancel(&self) {
        self.scan_cancel.store(true, Ordering::SeqCst);
    }

    pub fn cancel_requested(&self) -> bool {
        self.scan_cancel.load(Ordering::SeqCst)
    }

    pub fn cancel_token(&self) -> Arc<AtomicBool> {
        self.scan_cancel.clone()
    }

    pub fn end_scan(&self) {
        self.scan_running.store(false, Ordering::SeqCst);
    }

    pub fn artifacts_enabled(&self) -> bool {
        self.include_artifacts.load(Ordering::Relaxed)
    }

    pub fn set_include_artifacts(&self, enabled: bool) {
        self.include_artifacts.store(enabled, Ordering::Relaxed);
        self.persist_prefs();
    }

    fn persist_prefs(&self) {
        let prefs = UserPrefs {
            include_artifacts: self.include_artifacts.load(Ordering::Relaxed),
            project_roots: self
                .project_roots
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            model_roots: self.model_roots(),
            excluded: self.excluded_snapshot(),
            retained: self
                .retained
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            sentinel: self.sentinel_settings(),
        };
        save_user_prefs(&self.cfg, &prefs);
    }

    pub fn sentinel_settings(&self) -> SentinelSettings {
        self.sentinel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_sentinel_settings(&self, mut settings: SentinelSettings) {
        settings.threshold_gb = settings.threshold_gb.clamp(5, 200);
        settings.interval_mins = settings.interval_mins.clamp(5, 1440);
        *self.sentinel.lock().unwrap_or_else(|e| e.into_inner()) = settings;
        self.persist_prefs();
    }

    /// Read-only low-disk check for the background tray sentinel. Never deletes
    /// or mutates any files.
    pub fn check_disk_sentinel(&self) -> Option<SentinelAlert> {
        let settings = self.sentinel_settings();
        let drives = crate::migrate::list_drives();
        let sys = drives
            .iter()
            .find(|d| d.is_system)
            .or_else(|| drives.first())?;
        Some(evaluate_sentinel_alert(sys, settings.threshold_gb))
    }

    pub fn scan(&self) -> Result<ScanReport> {
        let progress: ProgressFn = Arc::new(|_| {});
        self.scan_with_progress(progress, Arc::new(AtomicBool::new(false)))
    }

    /// Full scan: global caches + (optionally) rebuildable project artifacts.
    /// Safe to call from a blocking thread: all shared state is behind Mutexes.
    pub fn scan_with_progress(
        &self,
        progress: ProgressFn,
        cancel: Arc<AtomicBool>,
    ) -> Result<ScanReport> {
        let registry = self.rules_snapshot();
        let excluded = self.excluded_snapshot();
        let scanner = ScanService::new(&self.cfg, &registry).with_excluded(excluded.clone());
        let mut report = scanner.scan_with_progress(&progress, cancel.as_ref())?;

        if self.artifacts_enabled() {
            let roots = self.project_roots();
            let (mut artifacts, mut warnings) =
                artifacts::scan_artifacts(&self.cfg, &roots, &excluded, &progress, cancel.as_ref());
            if cancel.load(Ordering::Relaxed) {
                return Err(DevcleanError::Scan("scan cancelled by user".into()));
            }
            report.candidates.append(&mut artifacts);
            report.warnings.append(&mut warnings);
            report.candidates.sort_by(|a, b| {
                a.level
                    .cmp(&b.level)
                    .then(b.size_physical.cmp(&a.size_physical))
            });
            report.totals.candidate_count = report.candidates.len();
            report.totals.size_logical = report.candidates.iter().map(|c| c.size_logical).sum();
            report.totals.expected_release = report
                .candidates
                .iter()
                .filter(|c| c.selectable())
                .map(|c| c.size_physical)
                .sum();
        }

        *self.last_scan.lock().unwrap_or_else(|e| e.into_inner()) = Some(report.clone());
        if let Err(e) = crate::history::append_snapshot(&self.cfg, &report) {
            logging::log_error("history_append", &e);
        }
        self.record(
            "scan_complete",
            json!({
                "count": report.totals.candidate_count,
                "ruleset_version": report.ruleset_version,
            }),
        );
        Ok(report)
    }

    pub fn scan_history(&self) -> Result<crate::history::HistoryTrend> {
        crate::history::compute_trend(&self.cfg)
    }

    pub fn drives(&self) -> Vec<crate::migrate::DriveInfo> {
        crate::migrate::list_drives()
    }

    pub fn migration_overview(&self) -> crate::migrate::MigrationOverview {
        crate::migrate::scan_migration_overview(&self.cfg)
    }

    pub fn migration_overview_cached(&self) -> Option<crate::migrate::MigrationOverview> {
        crate::migrate::load_cached_migration_overview(&self.cfg)
    }

    pub fn migration_manifests(&self) -> Vec<crate::migrate::MigrationManifest> {
        crate::migrate::list_manifests(&self.cfg)
    }

    pub fn try_begin_migration(&self) -> bool {
        self.migration_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    pub fn end_migration(&self) {
        self.migration_running.store(false, Ordering::SeqCst);
    }

    pub fn migrate_asset(
        &self,
        asset_id: &str,
        target_drive: &str,
        progress: Option<crate::migrate::MigrateProgressFn>,
    ) -> Result<crate::migrate::MigrationManifest> {
        let manifest = crate::migrate::migrate_asset(&self.cfg, asset_id, target_drive, progress)?;
        self.record(
            "migration_complete",
            json!({
                "asset_id": asset_id,
                "bytes": manifest.bytes_migrated,
            }),
        );
        Ok(manifest)
    }

    pub fn rollback_migration(
        &self,
        migration_id: &str,
        progress: Option<crate::migrate::MigrateProgressFn>,
    ) -> Result<crate::migrate::MigrationManifest> {
        let manifest = crate::migrate::rollback_migration(&self.cfg, migration_id, progress)?;
        self.record(
            "migration_rollback",
            json!({ "asset_id": manifest.asset_id }),
        );
        Ok(manifest)
    }

    pub fn migrate_custom_dir(
        &self,
        source_dir: &Path,
        target_drive: &str,
        progress: Option<crate::migrate::MigrateProgressFn>,
    ) -> Result<crate::migrate::MigrationManifest> {
        if !self.license_status().active {
            return Err(DevcleanError::UnsafeOperation(
                "DevClean Pro license is required for custom directory lossless migration".into(),
            ));
        }
        let manifest =
            crate::migrate::migrate_custom_dir(&self.cfg, source_dir, target_drive, progress)?;
        self.record(
            "migration_custom_complete",
            json!({ "bytes": manifest.bytes_migrated }),
        );
        Ok(manifest)
    }

    pub fn interrupted_migrations(&self) -> Vec<crate::migrate::MigrationManifest> {
        crate::migrate::detect_interrupted_migrations(&self.cfg)
    }

    pub fn recover_migration(
        &self,
        migration_id: &str,
    ) -> Result<crate::migrate::MigrationManifest> {
        crate::migrate::recover_interrupted_migration(&self.cfg, migration_id)
    }

    pub fn check_migration_health(&self) -> crate::migrate::MigrationHealthReport {
        crate::migrate::check_migration_health(&self.cfg)
    }

    pub fn repair_migration_link(
        &self,
        migration_id: &str,
    ) -> Result<crate::migrate::MigrationHealthEntry> {
        let entry = crate::migrate::repair_migration_link(&self.cfg, migration_id)?;
        self.record(
            "migration_link_repaired",
            json!({ "asset_id": entry.asset_id }),
        );
        Ok(entry)
    }

    pub fn model_roots(&self) -> Vec<PathBuf> {
        self.model_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_model_roots(&self, roots: Vec<PathBuf>) {
        *self.model_roots.lock().unwrap_or_else(|e| e.into_inner()) = roots;
        self.persist_prefs();
    }

    pub fn scan_duplicate_models(&self) -> crate::dedup::DuplicateModelsReport {
        let extra = self.model_roots();
        let mut report = crate::dedup::scan_model_duplicates(&self.cfg, &extra);
        if !self.license_status().active {
            crate::dedup::redact_report_for_community(&mut report);
        }
        report
    }

    pub fn deduplicate_model_group(
        &self,
        primary_path: &Path,
        target_paths: &[PathBuf],
        model_label: &str,
    ) -> Result<crate::dedup::DedupManifest> {
        if !self.license_status().active {
            return Err(DevcleanError::UnsafeOperation(
                "DevClean Pro license is required for lossless hardlink model deduplication".into(),
            ));
        }
        let extra = self.model_roots();
        let manifest = crate::dedup::deduplicate_model_group(
            &self.cfg,
            primary_path,
            target_paths,
            model_label,
            &extra,
        )?;
        self.record(
            "dedup_hardlink_complete",
            json!({
                "linked_count": manifest.linked_paths.len(),
                "bytes_reclaimed": manifest.bytes_reclaimed,
            }),
        );
        Ok(manifest)
    }

    pub fn dedup_manifests(&self) -> Vec<crate::dedup::DedupManifest> {
        crate::dedup::list_dedup_manifests(&self.cfg)
    }

    pub fn rollback_dedup(&self, manifest_id: &str) -> Result<crate::dedup::DedupManifest> {
        let manifest = crate::dedup::rollback_dedup(&self.cfg, manifest_id)?;
        self.record(
            "dedup_rollback",
            json!({ "linked_count": manifest.linked_paths.len() }),
        );
        Ok(manifest)
    }

    pub fn license_status(&self) -> crate::license::LicenseStatus {
        crate::license::load_license_status(&self.cfg)
    }

    pub fn activate_license(&self, key: &str) -> Result<crate::license::LicenseStatus> {
        crate::license::activate_license_key(&self.cfg, key)
    }

    pub fn deactivate_license(&self) -> Result<crate::license::LicenseStatus> {
        crate::license::deactivate_license_key(&self.cfg)
    }

    pub fn reveal_model_location(&self, raw: &str) -> Result<()> {
        if !self.license_status().active {
            return Err(DevcleanError::UnsafeOperation(
                "DevClean Pro license is required to reveal duplicate model paths".into(),
            ));
        }
        let path = PathBuf::from(raw);
        let extra = self.model_roots();
        if !crate::dedup::is_known_model_path_with_extras(&path, Some(&self.cfg), &extra) {
            return Err(DevcleanError::UnsafeOperation(
                "path is outside known local AI model directories".into(),
            ));
        }
        let target_dir = if path.is_dir() {
            path
        } else {
            path.parent().map(Path::to_path_buf).ok_or_else(|| {
                DevcleanError::UnsafeOperation("parent directory not found".into())
            })?
        };
        let shown = platform::display_path(&target_dir);
        platform::open_in_file_manager(&shown)
    }

    pub fn last_report(&self) -> Result<ScanReport> {
        self.last_scan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| DevcleanError::Scan("run a scan first".into()))
    }

    fn excluded_snapshot(&self) -> Vec<PathBuf> {
        self.excluded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn rules_snapshot(&self) -> RuleRegistry {
        RuleRegistry {
            package: self.rules(),
        }
    }

    pub fn prepare(&self, ids: &[String]) -> Result<ConfirmationRequest> {
        let report = self.last_report()?;
        let registry = self.rules_snapshot();
        CleanService::new(&self.cfg, &registry)
            .with_mode(self.mode)
            .with_excluded(self.excluded_snapshot())
            .prepare(&report, ids)
    }

    pub fn clean(&self, ids: &[String]) -> Result<CleanBatch> {
        let report = self.last_report()?;
        let registry = self.rules_snapshot();
        let batch = CleanService::new(&self.cfg, &registry)
            .with_mode(self.mode)
            .with_excluded(self.excluded_snapshot())
            .execute(&report, ids)?;
        self.record(
            "clean_batch_complete",
            json!({ "count": batch.totals.succeeded, "failed": batch.totals.failed }),
        );
        Ok(batch)
    }

    pub fn batches(&self) -> Result<Vec<CleanBatch>> {
        let registry = self.rules_snapshot();
        CleanService::new(&self.cfg, &registry)
            .with_mode(self.mode)
            .list_batches()
    }

    pub fn restore(&self, id: &str) -> Result<CleanBatch> {
        let registry = self.rules_snapshot();
        let batch = CleanService::new(&self.cfg, &registry)
            .with_mode(self.mode)
            .restore_batch(id)?;
        self.record("restore", json!({ "count": batch.totals.succeeded }));
        Ok(batch)
    }

    /// Permanently remove the quarantine copy of a batch. This is the only way
    /// to actually reclaim disk space, and the UI requires a typed confirmation.
    pub fn purge_batch(&self, id: &str) -> Result<CleanBatch> {
        let registry = self.rules_snapshot();
        let batch = CleanService::new(&self.cfg, &registry)
            .with_mode(self.mode)
            .purge_batch(id)?;
        self.record("purge_batch", json!({ "count": batch.totals.succeeded }));
        Ok(batch)
    }

    pub fn project_roots(&self) -> Vec<PathBuf> {
        self.project_roots
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(default_project_roots)
    }

    pub fn set_project_roots(&self, roots: Vec<PathBuf>) {
        // An empty list means "go back to auto-detected defaults", not
        // "never scan any project".
        let value = if roots.is_empty() { None } else { Some(roots) };
        *self.project_roots.lock().unwrap_or_else(|e| e.into_inner()) = value;
        self.persist_prefs();
    }

    pub fn try_begin_project_scan(&self) -> bool {
        let started = self
            .projects_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok();
        if started {
            self.projects_cancel.store(false, Ordering::SeqCst);
        }
        started
    }

    pub fn is_scanning_projects(&self) -> bool {
        self.projects_running.load(Ordering::SeqCst)
    }

    pub fn end_project_scan(&self) {
        self.projects_running.store(false, Ordering::SeqCst);
    }

    pub fn request_project_cancel(&self) {
        self.projects_cancel.store(true, Ordering::SeqCst);
    }

    pub fn project_cancel_requested(&self) -> bool {
        self.projects_cancel.load(Ordering::SeqCst)
    }

    pub fn project_cancel_token(&self) -> Arc<AtomicBool> {
        self.projects_cancel.clone()
    }

    /// CLI-compatible synchronous entry point. It still refreshes the cache and
    /// the open-directory whitelist so `devclean open <path>` behaves the same.
    pub fn projects(&self, roots: &[PathBuf]) -> Result<Vec<ProjectProfile>> {
        let noop: ProgressFn = Arc::new(|_| {});
        Ok(self
            .projects_scan(roots, &noop, &AtomicBool::new(false))?
            .projects)
    }

    /// Bounded recursive discovery. Safe to call from a blocking thread.
    pub fn projects_scan(
        &self,
        roots: &[PathBuf],
        progress: &ProgressFn,
        cancel: &AtomicBool,
    ) -> Result<ProjectScanResult> {
        let retained = self
            .retained
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let excluded = self.excluded_snapshot();
        let result = ProjectService::new(&self.cfg)
            .with_threshold(self.project_threshold_days)
            .with_retained(retained)
            .discover(roots, &excluded, progress, cancel)?;

        *self.last_projects.lock().unwrap_or_else(|e| e.into_inner()) = Some(result.clone());
        *self
            .known_project_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner()) =
            result.projects.iter().map(|p| p.path.clone()).collect();
        Ok(result)
    }

    pub fn project_result(&self) -> Result<ProjectScanResult> {
        self.last_projects
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| DevcleanError::Scan("run a project scan first".into()))
    }

    /// Reveal a discovered project in the OS file manager. The path must have
    /// appeared in the most recent project scan: the UI must never be able to
    /// make the app launch an arbitrary location.
    pub fn open_project_location(&self, raw: &str) -> Result<()> {
        let allowed = self
            .known_project_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let known = is_known_project_path(raw, &allowed);
        drop(allowed);
        if !known {
            return Err(DevcleanError::UnsafeOperation(
                "path is not part of the most recent project scan".into(),
            ));
        }
        let path = PathBuf::from(raw);
        let shown = platform::display_path(Path::new(&path));
        if !shown.is_dir() {
            return Err(DevcleanError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "project directory no longer exists",
            )));
        }
        platform::open_in_file_manager(&shown)
    }

    pub fn mark_retained(&self, path: PathBuf) {
        self.retained
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(path);
        self.persist_prefs();
    }

    pub fn set_excluded(&self, paths: Vec<PathBuf>) {
        *self.excluded.lock().unwrap_or_else(|e| e.into_inner()) = paths;
        self.persist_prefs();
    }

    pub fn rules(&self) -> RulePackage {
        self.registry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .package
            .clone()
    }

    /// Read-only probe for heavy runtime environments (WSL2 VHDX & Docker).
    pub fn probe_environments(&self) -> crate::env_probe::EnvironmentReport {
        crate::env_probe::probe_all()
    }

    pub fn update_check(&self) -> Result<UpdateStatus> {
        let registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        update::check_update(&self.cfg, &registry)
    }

    pub fn apply_update(&self, confirmed_ids: &[String]) -> Result<Vec<crate::model::RuleChange>> {
        let mut registry = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        update::apply_update(&self.cfg, &mut registry, confirmed_ids)
    }

    pub fn telemetry_status(&self) -> Value {
        TelemetryQueue::new(self.cfg.clone()).status()
    }

    pub fn clear_telemetry(&self) -> Result<()> {
        TelemetryQueue::new(self.cfg.clone()).clear()
    }

    pub fn app_status(&self) -> Value {
        json!({
            "app_version": crate::APP_VERSION,
            "ruleset_version": self.rules().version,
            "platform": platform::platform_name(),
            "data_dir": self.cfg.data_dir.to_string_lossy(),
            "clean_mode": format!("{:?}", self.mode),
            "include_artifacts": self.artifacts_enabled(),
            "scan_running": self.is_scanning(),
            "projects_running": self.is_scanning_projects(),
            "project_roots": self.project_roots()
                .iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
            "model_roots": self.model_roots()
                .iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
            "excluded_paths": self.excluded_snapshot()
                .iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
            "sentinel": self.sentinel_settings(),
            "license": self.license_status(),
            "project_count": self.last_projects.lock().unwrap_or_else(|e| e.into_inner())
                .as_ref().map(|r| r.projects.len()).unwrap_or(0),
            "quarantine_retention_days": self.cfg.quarantine_retention_days,
            "telemetry": self.telemetry_status(),
        })
    }

    fn record(&self, event: &str, value: Value) {
        let mut props = BTreeMap::new();
        if let Value::Object(map) = value {
            for (k, v) in map {
                props.insert(k, v);
            }
        }
        let queue = TelemetryQueue::new(self.cfg.clone());
        if let Err(e) = queue.record(event, props) {
            logging::log_error("telemetry_record", &e);
        }
    }
}

/// Pure evaluation helper so threshold logic is cleanly unit-testable.
pub fn evaluate_sentinel_alert(
    sys: &crate::migrate::DriveInfo,
    threshold_gb: u64,
) -> SentinelAlert {
    let threshold_bytes = threshold_gb.saturating_mul(1024 * 1024 * 1024);
    let free_gb = sys.free_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let triggered = sys.free_bytes < threshold_bytes || sys.used_percent >= 90.0;
    let message = if triggered {
        format!(
            "系统盘 {} 仅剩 {:.1} GB（已用 {:.1}%），低于 {} GB 警戒线，建议无损搬家或清理缓存",
            sys.letter, free_gb, sys.used_percent, threshold_gb
        )
    } else {
        format!(
            "系统盘 {} 状态正常（可用 {:.1} GB，已用 {:.1}%）",
            sys.letter, free_gb, sys.used_percent
        )
    };
    SentinelAlert {
        triggered,
        drive: sys.letter.clone(),
        free_bytes: sys.free_bytes,
        used_percent: sys.used_percent,
        threshold_gb,
        message,
    }
}

/// Exact-match whitelist for the file-manager action. A prefix match would let
/// the WebView open any sibling directory of a discovered project; only paths
/// that literally appeared in the last discovery result are permitted.
fn is_known_project_path(raw: &str, allowed: &[PathBuf]) -> bool {
    let normalized = projects::normalize(Path::new(raw));
    allowed.iter().any(|p| projects::normalize(p) == normalized)
}

/// Default project roots on a Windows developer machine.
///
/// Only well-known developer folders are probed — never a drive root or the
/// whole user profile, both of which would turn discovery into a full-disk
/// walk. Users can replace this list in 「规则与设置」.
pub fn default_project_roots() -> Vec<PathBuf> {
    const HOME_NAMES: &[&str] = &[
        "Developer",
        "source",
        "Projects",
        "projects",
        "dev",
        "workspace",
        "code",
        "Code",
        "repos",
        "WorkBuddy",
        "src",
        "git",
        "work",
    ];
    let mut out: Vec<PathBuf> = Vec::new();

    if let Some(base) = directories::BaseDirs::new() {
        for name in HOME_NAMES {
            let path = base.home_dir().join(name);
            if path.is_dir() {
                out.push(path);
            }
        }
    }
    #[cfg(windows)]
    {
        const DRIVE_NAMES: &[&str] = &[
            "repos",
            "source",
            "src",
            "Projects",
            "projects",
            "dev",
            "workspace",
            "code",
            "work",
            "git",
        ];
        // Fixed drives only; `is_dir()` on a missing/network drive is cheap and
        // returns false. Bounded to 60 roots as a final guard.
        for letter in b'A'..=b'Z' {
            let drive = PathBuf::from(format!("{}:\\", letter as char));
            if !drive.is_dir() {
                continue;
            }
            for name in DRIVE_NAMES {
                let path = drive.join(name);
                if path.is_dir() {
                    out.push(path);
                }
            }
        }
    }

    let mut seen = BTreeSet::new();
    out.into_iter()
        .filter(|p| seen.insert(projects::normalize(p)))
        .take(60)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_discovered_paths_are_openable() {
        let allowed = vec![
            PathBuf::from(r"C:\repos\app"),
            PathBuf::from(r"C:\repos\api"),
        ];
        assert!(is_known_project_path(r"C:/repos/app/", &allowed));
        assert!(is_known_project_path(r"c:\REPOS\API", &allowed));
        assert!(!is_known_project_path(r"C:\repos\app\secrets", &allowed));
        assert!(!is_known_project_path(r"C:\Windows", &allowed));
        assert!(!is_known_project_path("", &allowed));
    }

    #[test]
    fn empty_whitelist_opens_nothing() {
        assert!(!is_known_project_path(r"C:\repos\app", &[]));
    }

    #[test]
    fn sentinel_triggers_below_threshold_or_above_90_percent() {
        let low = crate::migrate::DriveInfo {
            letter: "C:".into(),
            root: "C:\\".into(),
            total_bytes: 500 * 1024 * 1024 * 1024,
            free_bytes: 12 * 1024 * 1024 * 1024,
            used_bytes: 488 * 1024 * 1024 * 1024,
            used_percent: 97.6,
            is_system: true,
        };
        let alert = evaluate_sentinel_alert(&low, 20);
        assert!(alert.triggered);
        assert!(alert.message.contains("警戒线"));

        let healthy = crate::migrate::DriveInfo {
            free_bytes: 180 * 1024 * 1024 * 1024,
            used_bytes: 320 * 1024 * 1024 * 1024,
            used_percent: 64.0,
            ..low
        };
        assert!(!evaluate_sentinel_alert(&healthy, 20).triggered);
    }
}
