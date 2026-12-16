#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use devclean_core::service::AppService;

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
        ])
        .run(tauri::generate_context!())
        .expect("error while running DevClean");
}
