//! IPC controller layer. It only parses arguments, calls the facade and
//! formats responses; no business logic lives here.
//!
//! Scanning is deliberately *not* an awaited IPC call: a pnpm store can hold
//! 800k+ files and blocking the WebView message loop made the whole window
//! appear frozen. `scan` returns immediately, runs on a blocking thread and
//! streams progress through events. Recursive project discovery walks real
//! directory trees, so `scan_projects` uses the same pattern with its own
//! event channel, cancel token and re-entry guard.

use devclean_core::artifacts::ProgressFn;
use devclean_core::error::DevcleanError;
use devclean_core::service::AppService;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

type CmdResult = Result<Value, String>;

/// Every error reaching the UI has the same shape: a stable code plus a safe
/// message. No stack traces, no internal paths in the code field.
fn fail(err: &DevcleanError) -> String {
    json!({
        "code": err.code(),
        "message": err.to_string(),
        "retryable": err.retryable(),
    })
    .to_string()
}

fn ok<T: Serialize>(value: &T) -> CmdResult {
    serde_json::to_value(value)
        .map_err(|e| json!({ "code": "SERIALIZATION_ERROR", "message": e.to_string() }).to_string())
}

fn wrap<T: Serialize>(result: devclean_core::Result<T>) -> CmdResult {
    match result {
        Ok(value) => ok(&value),
        Err(err) => Err(fail(&err)),
    }
}

#[tauri::command]
pub fn status(service: State<'_, AppService>) -> CmdResult {
    ok(&service.app_status())
}

/// Starts a background scan and returns immediately. Results arrive as
/// `scan://progress`, then exactly one of `scan://done`, `scan://error` or
/// `scan://cancelled`.
#[tauri::command]
pub fn scan(app: AppHandle, service: State<'_, AppService>) -> CmdResult {
    if !service.try_begin_scan() {
        return ok(&json!({ "started": false, "reason": "A scan is already in progress" }));
    }
    let cancel = service.cancel_token();
    let app_for_progress = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        let progress: ProgressFn = Arc::new(move |update| {
            let _ = app_for_progress.emit("scan://progress", update);
        });
        let outcome = svc.scan_with_progress(progress, cancel);
        let was_cancelled = svc.cancel_requested();
        svc.end_scan();

        match outcome {
            Ok(report) => {
                let _ = app.emit(
                    "scan://done",
                    &json!({
                        "count": report.totals.candidate_count,
                        "expected_release": report.totals.expected_release,
                    }),
                );
            }
            Err(_) if was_cancelled => {
                let _ = app.emit("scan://cancelled", &json!({}));
            }
            Err(err) => {
                let _ = app.emit(
                    "scan://error",
                    &json!({
                        "code": err.code(),
                        "message": err.to_string(),
                        "retryable": err.retryable(),
                    }),
                );
            }
        }
    });

    ok(&json!({ "started": true }))
}

/// Fetch the completed report. Kept as an IPC call (rather than a huge event
/// payload) so a scan that finishes while a view is reloading is not lost.
#[tauri::command]
pub fn scan_result(service: State<'_, AppService>) -> CmdResult {
    wrap(service.last_report())
}

#[tauri::command]
pub fn cancel_scan(service: State<'_, AppService>) -> CmdResult {
    if !service.is_scanning() {
        return ok(&json!({ "cancelled": false }));
    }
    service.request_cancel();
    ok(&json!({ "cancelled": true }))
}

#[tauri::command]
pub fn prepare(service: State<'_, AppService>, ids: Vec<String>) -> CmdResult {
    wrap(service.prepare(&ids))
}

#[tauri::command]
pub fn clean(service: State<'_, AppService>, ids: Vec<String>) -> CmdResult {
    wrap(service.clean(&ids))
}

#[tauri::command]
pub fn batches(service: State<'_, AppService>) -> CmdResult {
    wrap(service.batches())
}

#[tauri::command]
pub fn restore(service: State<'_, AppService>, batch_id: String) -> CmdResult {
    wrap(service.restore(&batch_id))
}

/// Irreversible: deletes the quarantine copy of a batch to actually free disk.
/// The UI must send the literal typed confirmation "PURGE".
#[tauri::command]
pub fn purge_batch(service: State<'_, AppService>, batch_id: String, confirm: String) -> CmdResult {
    if confirm != "PURGE" {
        return Err(fail(&DevcleanError::UnsafeOperation(
            "typed confirmation is required to purge a batch".into(),
        )));
    }
    wrap(service.purge_batch(&batch_id))
}

/// Synchronous variant kept for compatibility with older front-ends. The GUI
/// must use `scan_projects` instead: recursive discovery walks real directory
/// trees and would otherwise block the WebView message loop.
#[tauri::command]
pub fn projects(service: State<'_, AppService>, roots: Option<Vec<String>>) -> CmdResult {
    let list: Vec<PathBuf> = match roots {
        Some(values) => values.into_iter().map(PathBuf::from).collect(),
        None => service.project_roots(),
    };
    wrap(service.projects(&list))
}

/// Starts bounded, read-only project discovery on a blocking thread. Results
/// arrive as `projects://progress`, then exactly one of `projects://done`,
/// `projects://error` or `projects://cancelled`.
#[tauri::command]
pub fn scan_projects(
    app: AppHandle,
    service: State<'_, AppService>,
    roots: Option<Vec<String>>,
) -> CmdResult {
    if !service.try_begin_project_scan() {
        return ok(&json!({ "started": false, "reason": "A project scan is already in progress" }));
    }
    let list: Vec<PathBuf> = match roots {
        Some(values) if !values.is_empty() => values.into_iter().map(PathBuf::from).collect(),
        _ => service.project_roots(),
    };
    let root_count = list.len();
    let cancel = service.project_cancel_token();
    let app_for_progress = app.clone();

    tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        let progress: ProgressFn = Arc::new(move |update| {
            let _ = app_for_progress.emit("projects://progress", update);
        });
        let outcome = svc.projects_scan(&list, &progress, cancel.as_ref());
        let was_cancelled = svc.project_cancel_requested();
        svc.end_project_scan();

        match outcome {
            Ok(result) => {
                let _ = app.emit(
                    "projects://done",
                    &json!({
                        "count": result.projects.len(),
                        "roots_scanned": result.roots_scanned,
                        "dirs_visited": result.dirs_visited,
                        "truncated": result.truncated,
                        "warnings": result.warnings.len(),
                    }),
                );
            }
            Err(_) if was_cancelled => {
                let _ = app.emit("projects://cancelled", &json!({}));
            }
            Err(err) => {
                let _ = app.emit(
                    "projects://error",
                    &json!({
                        "code": err.code(),
                        "message": err.to_string(),
                        "retryable": err.retryable(),
                    }),
                );
            }
        }
    });

    ok(&json!({ "started": true, "roots": root_count }))
}

/// Fetch the last project scan. Kept as an IPC call so a scan that finishes
/// while a view is reloading is not lost.
#[tauri::command]
pub fn project_result(service: State<'_, AppService>) -> CmdResult {
    wrap(service.project_result())
}

#[tauri::command]
pub fn cancel_project_scan(service: State<'_, AppService>) -> CmdResult {
    if !service.is_scanning_projects() {
        return ok(&json!({ "cancelled": false }));
    }
    service.request_project_cancel();
    ok(&json!({ "cancelled": true }))
}

/// Reveal a project in the OS file manager. `AppService` only permits paths
/// from the most recent project scan, so the WebView cannot open arbitrary
/// locations. No shell is involved and no elevation is requested.
#[tauri::command]
pub fn open_project_location(service: State<'_, AppService>, path: String) -> CmdResult {
    wrap(service.open_project_location(&path))
}

#[tauri::command]
pub fn set_project_roots(service: State<'_, AppService>, roots: Vec<String>) -> CmdResult {
    service.set_project_roots(roots.into_iter().map(PathBuf::from).collect());
    let saved: Vec<String> = service
        .project_roots()
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    ok(&json!({ "updated": true, "roots": saved }))
}

#[tauri::command]
pub fn set_model_roots(service: State<'_, AppService>, roots: Vec<String>) -> CmdResult {
    service.set_model_roots(roots.into_iter().map(PathBuf::from).collect());
    let saved: Vec<String> = service
        .model_roots()
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    ok(&json!({ "updated": true, "roots": saved }))
}

#[tauri::command]
pub fn set_include_artifacts(service: State<'_, AppService>, enabled: bool) -> CmdResult {
    service.set_include_artifacts(enabled);
    ok(&json!({ "updated": true, "include_artifacts": enabled }))
}

#[tauri::command]
pub fn rules(service: State<'_, AppService>) -> CmdResult {
    ok(&service.rules())
}

#[tauri::command]
pub fn update_check(service: State<'_, AppService>) -> CmdResult {
    wrap(service.update_check())
}

#[tauri::command]
pub fn telemetry_status(service: State<'_, AppService>) -> CmdResult {
    ok(&service.telemetry_status())
}

#[tauri::command]
pub fn clear_telemetry(service: State<'_, AppService>) -> CmdResult {
    wrap(service.clear_telemetry())
}

#[tauri::command]
pub fn set_excluded(service: State<'_, AppService>, paths: Vec<String>) -> CmdResult {
    service.set_excluded(paths.into_iter().map(PathBuf::from).collect());
    ok(&json!({ "updated": true }))
}

#[tauri::command]
pub fn mark_retained(service: State<'_, AppService>, path: String) -> CmdResult {
    service.mark_retained(PathBuf::from(path));
    ok(&json!({ "updated": true }))
}

/// Read-only probe of WSL2 VHDX and Docker space usage. Runs on a blocking
/// thread so external `reg.exe` / `docker` calls never stall the WebView loop.
#[tauri::command]
pub async fn probe_environments(service: State<'_, AppService>) -> CmdResult {
    let report = tauri::async_runtime::spawn_blocking(devclean_core::env_probe::probe_all)
        .await
        .map_err(|e| json!({ "code": "PROBE_FAILED", "message": e.to_string() }).to_string())?;
    let _ = service;
    ok(&report)
}

#[tauri::command]
pub fn scan_history(service: State<'_, AppService>) -> CmdResult {
    wrap(service.scan_history())
}

#[tauri::command]
pub fn drives(service: State<'_, AppService>) -> CmdResult {
    ok(&service.drives())
}

#[tauri::command]
pub fn migration_overview_cached(service: State<'_, AppService>) -> CmdResult {
    ok(&service.migration_overview_cached())
}

#[tauri::command]
pub async fn migration_overview(app: AppHandle) -> CmdResult {
    let overview = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        svc.migration_overview()
    })
    .await
    .map_err(|e| json!({ "code": "MIGRATION_FAILED", "message": e.to_string() }).to_string())?;
    ok(&overview)
}

#[tauri::command]
pub fn migration_manifests(service: State<'_, AppService>) -> CmdResult {
    ok(&service.migration_manifests())
}

#[tauri::command]
pub fn migrate_asset(
    app: AppHandle,
    service: State<'_, AppService>,
    asset_id: String,
    target_drive: String,
) -> CmdResult {
    if !service.try_begin_migration() {
        return ok(
            &json!({ "started": false, "reason": "A migration task is already in progress" }),
        );
    }
    let app_for_progress = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        let progress: devclean_core::migrate::MigrateProgressFn = Arc::new(move |update| {
            let _ = app_for_progress.emit("migrate://progress", update);
        });
        let outcome = svc.migrate_asset(&asset_id, &target_drive, Some(progress));
        svc.end_migration();
        match outcome {
            Ok(manifest) => {
                let _ = app.emit("migrate://done", &manifest);
            }
            Err(err) => {
                let _ = app.emit(
                    "migrate://error",
                    &json!({
                        "code": err.code(),
                        "message": err.to_string(),
                        "retryable": err.retryable(),
                    }),
                );
            }
        }
    });
    ok(&json!({ "started": true }))
}

#[tauri::command]
pub fn rollback_migration(
    app: AppHandle,
    service: State<'_, AppService>,
    migration_id: String,
) -> CmdResult {
    if !service.try_begin_migration() {
        return ok(
            &json!({ "started": false, "reason": "A migration task is already in progress" }),
        );
    }
    let app_for_progress = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        let progress: devclean_core::migrate::MigrateProgressFn = Arc::new(move |update| {
            let _ = app_for_progress.emit("migrate://progress", update);
        });
        let outcome = svc.rollback_migration(&migration_id, Some(progress));
        svc.end_migration();
        match outcome {
            Ok(manifest) => {
                let _ = app.emit("migrate://done", &manifest);
            }
            Err(err) => {
                let _ = app.emit(
                    "migrate://error",
                    &json!({
                        "code": err.code(),
                        "message": err.to_string(),
                        "retryable": err.retryable(),
                    }),
                );
            }
        }
    });
    ok(&json!({ "started": true }))
}

#[tauri::command]
pub fn set_sentinel_settings(
    service: State<'_, AppService>,
    tray_enabled: bool,
    sentinel_enabled: bool,
    threshold_gb: u64,
) -> CmdResult {
    let mut current = service.sentinel_settings();
    current.tray_enabled = tray_enabled;
    current.sentinel_enabled = sentinel_enabled;
    current.threshold_gb = threshold_gb;
    service.set_sentinel_settings(current);
    ok(&service.sentinel_settings())
}

#[tauri::command]
pub fn check_sentinel(app: AppHandle, service: State<'_, AppService>) -> CmdResult {
    let alert = service.check_disk_sentinel();
    if let Some(ref a) = alert {
        if a.triggered {
            let _ = app.emit("sentinel://alert", a);
        }
    }
    ok(&alert)
}

#[tauri::command]
pub async fn scan_duplicate_models(app: AppHandle) -> CmdResult {
    let report = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        svc.scan_duplicate_models()
    })
    .await
    .map_err(|e| json!({ "code": "SCAN_FAILED", "message": e.to_string() }).to_string())?;
    ok(&report)
}

#[tauri::command]
pub fn interrupted_migrations(service: State<'_, AppService>) -> CmdResult {
    ok(&service.interrupted_migrations())
}

#[tauri::command]
pub fn recover_migration(service: State<'_, AppService>, migration_id: String) -> CmdResult {
    wrap(service.recover_migration(&migration_id))
}

#[tauri::command]
pub fn migrate_custom_dir(
    app: AppHandle,
    service: State<'_, AppService>,
    source_path: String,
    target_drive: String,
) -> CmdResult {
    if !service.try_begin_migration() {
        return ok(
            &json!({ "started": false, "reason": "A migration task is already in progress" }),
        );
    }
    let app_for_progress = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        let progress: devclean_core::migrate::MigrateProgressFn = Arc::new(move |update| {
            let _ = app_for_progress.emit("migrate://progress", update);
        });
        let outcome =
            svc.migrate_custom_dir(&PathBuf::from(&source_path), &target_drive, Some(progress));
        svc.end_migration();
        match outcome {
            Ok(manifest) => {
                let _ = app.emit("migrate://done", &manifest);
            }
            Err(err) => {
                let _ = app.emit(
                    "migrate://error",
                    &json!({
                        "code": err.code(),
                        "message": err.to_string(),
                        "retryable": err.retryable(),
                    }),
                );
            }
        }
    });
    ok(&json!({ "started": true }))
}

#[tauri::command]
pub fn license_status(service: State<'_, AppService>) -> CmdResult {
    ok(&service.license_status())
}

#[tauri::command]
pub fn activate_license(service: State<'_, AppService>, key: String) -> CmdResult {
    wrap(service.activate_license(&key))
}

#[tauri::command]
pub fn deactivate_license(service: State<'_, AppService>) -> CmdResult {
    wrap(service.deactivate_license())
}

#[tauri::command]
pub fn reveal_model_location(service: State<'_, AppService>, path: String) -> CmdResult {
    wrap(service.reveal_model_location(&path))
}

#[tauri::command]
pub async fn deduplicate_model_group(
    app: AppHandle,
    primary_path: String,
    target_paths: Vec<String>,
    model_label: String,
) -> CmdResult {
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        let targets: Vec<PathBuf> = target_paths.into_iter().map(PathBuf::from).collect();
        svc.deduplicate_model_group(&PathBuf::from(&primary_path), &targets, &model_label)
    })
    .await
    .map_err(|e| json!({ "code": "DEDUP_FAILED", "message": e.to_string() }).to_string())?;
    wrap(outcome)
}

#[tauri::command]
pub fn dedup_manifests(service: State<'_, AppService>) -> CmdResult {
    ok(&service.dedup_manifests())
}

#[tauri::command]
pub async fn rollback_dedup(app: AppHandle, manifest_id: String) -> CmdResult {
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        svc.rollback_dedup(&manifest_id)
    })
    .await
    .map_err(|e| {
        json!({ "code": "DEDUP_ROLLBACK_FAILED", "message": e.to_string() }).to_string()
    })?;
    wrap(outcome)
}

#[tauri::command]
pub async fn check_migration_health(app: AppHandle) -> CmdResult {
    let report = tauri::async_runtime::spawn_blocking(move || {
        let svc = app.state::<AppService>();
        svc.check_migration_health()
    })
    .await
    .map_err(|e| json!({ "code": "HEALTH_CHECK_FAILED", "message": e.to_string() }).to_string())?;
    ok(&report)
}

#[tauri::command]
pub fn repair_migration_link(service: State<'_, AppService>, migration_id: String) -> CmdResult {
    wrap(service.repair_migration_link(&migration_id))
}

/// Open the OS native folder selection dialog without pulling extra UI crates.
#[tauri::command]
pub async fn pick_directory() -> CmdResult {
    let selected = tauri::async_runtime::spawn_blocking(pick_directory_native)
        .await
        .map_err(|e| json!({ "code": "PICK_DIR_FAILED", "message": e.to_string() }).to_string())?;
    ok(&selected)
}

fn pick_directory_native() -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = r#"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Windows.Forms
$dlg = New-Object System.Windows.Forms.FolderBrowserDialog
$dlg.Description = 'Select folder to losslessly migrate with DevClean'
$dlg.ShowNewFolderButton = $false
if ($dlg.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
    [Console]::Write($dlg.SelectedPath)
}
"#;
        let out = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-STA",
                "-WindowStyle",
                "Hidden",
                "-Command",
                script,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!path.is_empty()).then_some(path)
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args([
                "-e",
                r#"POSIX path of (choose folder with prompt "Select folder to losslessly migrate with DevClean")"#,
            ])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&out.stdout)
            .trim()
            .trim_end_matches('/')
            .to_string();
        (!path.is_empty()).then_some(path)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let out = std::process::Command::new("zenity")
            .args([
                "--file-selection",
                "--directory",
                "--title=Select folder to migrate",
            ])
            .output()
            .or_else(|_| {
                std::process::Command::new("kdialog")
                    .args(["--getexistingdirectory"])
                    .output()
            })
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        (!path.is_empty()).then_some(path)
    }
}

#[tauri::command]
pub fn cli_status() -> CmdResult {
    ok(&crate::cli_install::cli_status())
}

#[tauri::command]
pub fn install_cli_to_path() -> CmdResult {
    match crate::cli_install::install_cli_to_path() {
        Ok(st) => ok(&st),
        Err(message) => Err(json!({
            "code": "CLI_INSTALL_FAILED",
            "message": message,
            "retryable": true,
        })
        .to_string()),
    }
}

#[tauri::command]
pub fn uninstall_cli_from_path() -> CmdResult {
    match crate::cli_install::uninstall_cli_from_path() {
        Ok(st) => ok(&st),
        Err(message) => Err(json!({
            "code": "CLI_UNINSTALL_FAILED",
            "message": message,
            "retryable": true,
        })
        .to_string()),
    }
}
