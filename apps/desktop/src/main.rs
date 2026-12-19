#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli_install;
mod commands;

use devclean_core::service::AppService;
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, WindowEvent};

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn main() {
    let service = match AppService::boot() {
        Ok(service) => service,
        Err(err) => {
            eprintln!("DevClean startup failed [{}]: {}", err.code(), err);
            std::process::exit(1);
        }
    };

    tauri::Builder::default()
        .manage(service)
        .setup(|app| {
            // System Tray with quick read-only check & restore window actions
            let show_item =
                MenuItem::with_id(app, "show", "Open DevClean Cockpit", true, None::<&str>)?;
            let check_item = MenuItem::with_id(
                app,
                "check",
                "Check Disk Level Now (Read-Only)",
                true,
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit DevClean", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &check_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id("devclean-tray")
                .menu(&menu)
                .tooltip("DevClean · Safe Disk Governance Sentinel")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_main_window(app),
                    "check" => {
                        let svc = app.state::<AppService>();
                        if let Some(alert) = svc.check_disk_sentinel() {
                            if let Some(tray) = app.tray_by_id("devclean-tray") {
                                let _ = tray.set_tooltip(Some(&alert.message));
                            }
                            let _ = app.emit("sentinel://alert", &alert);
                            if alert.triggered {
                                show_main_window(app);
                            }
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            // Lightweight background read-only low-disk sentinel loop
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                // Initial gentle check shortly after startup
                std::thread::sleep(Duration::from_secs(4));
                loop {
                    let (enabled, interval_mins) = {
                        let svc = handle.state::<AppService>();
                        let cfg = svc.sentinel_settings();
                        (cfg.sentinel_enabled, cfg.interval_mins)
                    };
                    if enabled {
                        let svc = handle.state::<AppService>();
                        if let Some(alert) = svc.check_disk_sentinel() {
                            if let Some(tray) = handle.tray_by_id("devclean-tray") {
                                let _ = tray.set_tooltip(Some(&alert.message));
                            }
                            if alert.triggered {
                                let _ = handle.emit("sentinel://alert", &alert);
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_secs(interval_mins.max(5) * 60));
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let svc = window.app_handle().state::<AppService>();
                if svc.sentinel_settings().tray_enabled {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::scan,
            commands::scan_result,
            commands::cancel_scan,
            commands::prepare,
            commands::clean,
            commands::batches,
            commands::restore,
            commands::purge_batch,
            commands::projects,
            commands::scan_projects,
            commands::project_result,
            commands::cancel_project_scan,
            commands::open_project_location,
            commands::set_project_roots,
            commands::set_model_roots,
            commands::set_include_artifacts,
            commands::rules,
            commands::update_check,
            commands::telemetry_status,
            commands::clear_telemetry,
            commands::set_excluded,
            commands::mark_retained,
            commands::probe_environments,
            commands::scan_history,
            commands::drives,
            commands::migration_overview_cached,
            commands::migration_overview,
            commands::migration_manifests,
            commands::migrate_asset,
            commands::rollback_migration,
            commands::set_sentinel_settings,
            commands::check_sentinel,
            commands::scan_duplicate_models,
            commands::interrupted_migrations,
            commands::recover_migration,
            commands::migrate_custom_dir,
            commands::license_status,
            commands::activate_license,
            commands::deactivate_license,
            commands::reveal_model_location,
            commands::deduplicate_model_group,
            commands::dedup_manifests,
            commands::rollback_dedup,
            commands::check_migration_health,
            commands::repair_migration_link,
            commands::pick_directory,
            commands::cli_status,
            commands::install_cli_to_path,
            commands::uninstall_cli_from_path,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DevClean");
}
