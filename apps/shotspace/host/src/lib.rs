pub mod capture;
pub mod commands;
pub mod db;
pub mod entity;
#[cfg(windows)]
mod gdi_capture;
pub mod license;
pub mod ocr;
#[cfg(windows)]
pub mod persistent_capture;
pub mod plan;
pub mod recognition;
pub mod recognition_cache;
pub mod roi_pipeline;
pub mod runtime;
pub mod storage;
pub mod template_store;
pub mod tray;
pub mod window_scan;

use tauri::Manager;
use tauri_plugin_log::{Target, TargetKind};

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let log_builder = tauri_plugin_log::Builder::new()
        .clear_targets()
        .target(Target::new(TargetKind::LogDir { file_name: None }))
        .level(log::LevelFilter::Info)
        .level_for("shotspace::runtime", log::LevelFilter::Debug)
        .max_file_size(20_000_000)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(5));
    #[cfg(debug_assertions)]
    let log_builder = log_builder.target(
        Target::new(TargetKind::Stdout).filter(|metadata| metadata.level() <= log::Level::Info),
    );

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_store::Builder::default().build())
        .plugin(log_builder.build())
        .setup(|app| {
            let install_dir = storage::install_dir(app.handle()).map_err(std::io::Error::other)?;
            let shared_dir = app.path().app_data_dir().ok();
            if let Some(legacy_dir) = shared_dir.as_deref() {
                storage::migrate_legacy_data(&legacy_dir, &install_dir)
                    .map_err(std::io::Error::other)?;
            }
            let resources_dir = storage::resources_dir(&install_dir);
            let license = if let Some(shared_dir) = shared_dir.as_deref() {
                license::LicenseStore::with_shared(&install_dir, shared_dir)
            } else {
                license::LicenseStore::new(&install_dir)
            };
            app.manage(license);
            std::fs::create_dir_all(&resources_dir)?;
            let template_dir = storage::template_images_dir(&install_dir);
            std::fs::create_dir_all(&template_dir)?;
            let live_database =
                storage::prepare_live_database(&install_dir).map_err(std::io::Error::other)?;
            let database = tauri::async_runtime::block_on(db::Database::open(&live_database))
                .map_err(std::io::Error::other)?;
            app.manage(database.clone());
            let manifest_ocr = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("resources")
                .join("ocr");
            let ocr_candidate = resources_dir.join("ocr");
            let ocr_dir = if ocr::has_ocr_models(&ocr_candidate) {
                ocr_candidate
            } else {
                manifest_ocr
            };
            let (det_model, rec_model, dict_model) = ocr::select_model_paths(&ocr_dir);
            let ocr_pool =
                ocr::OcrPool::new(det_model, rec_model, dict_model, ocr::DEFAULT_POOL_SIZE);
            app.manage(ocr_pool.clone());
            let cache = recognition_cache::RecognitionCache::default();
            app.manage(cache.clone());
            let runtime = runtime::start_runtime(
                app.handle().clone(),
                database,
                ocr_pool,
                cache,
                &template_dir,
            )
            .map_err(std::io::Error::other)?;
            app.manage(runtime);
            tray::create(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    if tray::is_exiting() {
                        return;
                    }
                    api.prevent_close();
                    let _ = window.hide();
                }
            } else if window.label() == tray::TRAY_WINDOW_LABEL {
                if let tauri::WindowEvent::Focused(false) = event {
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            license::license_status,
            license::license_activate,
            tray::sync_tray_state,
            tray::tray_menu_state,
            tray::tray_menu_action,
            commands::plan::library::load_plan_library,
            commands::plan::library::create_plan,
            commands::plan::library::load_plan,
            commands::plan::library::save_plan,
            commands::plan::library::delete_plan,
            commands::plan::meta::update_plan_meta,
            commands::plan::meta::save_window_binding,
            commands::plan::meta::save_rotation,
            commands::plan::template::save_template,
            commands::plan::template::delete_template,
            commands::plan::template::load_global_templates,
            commands::plan::template::save_global_template,
            commands::plan::template::delete_global_template,
            commands::plan::template::set_plan_templates,
            commands::plan::template::ocr_region,
            commands::plan::template::recognize_template_rois,
            commands::plan::template::choose_template_image,
            commands::plan::template::read_template_image,
            commands::plan::template::test_template_match,
            commands::plan::template::evaluate_recognition,
            commands::screen::pick_screen_color,
            commands::plan::route::save_route,
            commands::plan::route::delete_route,
            commands::plan::stage::save_stage,
            commands::plan::stage::delete_stage,
            commands::plan::stage::save_step,
            commands::plan::stage::delete_step,
            commands::plan::window::scan_plan_windows,
            commands::plan::window::focus_matched_window,
            commands::plan::window::read_player_anchor,
            commands::plan::window::resolve_step_coordinate,
            commands::runtime::runtime_rescan,
            commands::runtime::runtime_status,
            commands::runtime::runtime_events,
            commands::runtime::runtime_snapshot,
            commands::runtime::runtime_set_master_switch,
            commands::runtime::runtime_pause,
            commands::runtime::runtime_resume,
            commands::runtime::runtime_start_instance,
            commands::runtime::runtime_freeze_instance,
            commands::runtime::runtime_unfreeze_instance,
            commands::runtime::runtime_stop_instance,
            commands::runtime::runtime_restart_instance
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
