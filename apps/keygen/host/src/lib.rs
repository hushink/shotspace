mod commands;
mod db;
mod entity;
mod models;

use tauri::Manager;

use db::Database;

// 了解 Tauri 命令的更多用法：https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            std::fs::create_dir_all(&data_dir)?;
            let database =
                tauri::async_runtime::block_on(Database::open(&data_dir.join("keygen.sqlite3")))
                    .map_err(std::io::Error::other)?;
            app.manage(database);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::store::load_store,
            commands::store::save_store,
            commands::license::issue_license,
            commands::license::delete_license,
            commands::customer::delete_customer,
            commands::store::export_store,
            commands::store::import_store,
            commands::license::verify_license
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
