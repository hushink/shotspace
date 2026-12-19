mod commands;
mod db;
mod entity;
mod models;

use tauri::Manager;

use db::Database;

fn portable_database_path() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| std::io::Error::other("无法确定注册机目录"))?;
    Ok(dir.join("resources").join("data").join("keygen.sqlite3"))
}

// 了解 Tauri 命令的更多用法：https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if std::env::args_os().any(|arg| arg == "--init-data") {
        let path = portable_database_path().expect("无法确定注册机数据目录");
        std::fs::create_dir_all(path.parent().expect("注册机数据路径无效"))
            .expect("无法创建注册机数据目录");
        tauri::async_runtime::block_on(Database::open(&path)).expect("无法初始化注册机数据库");
        return;
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let database_path = portable_database_path()?;
            std::fs::create_dir_all(database_path.parent().expect("注册机数据路径无效"))?;
            if !database_path.exists() {
                if let Ok(legacy_dir) = app.path().app_data_dir() {
                    let legacy_path = legacy_dir.join("keygen.sqlite3");
                    if legacy_path.is_file() {
                        std::fs::copy(&legacy_path, &database_path)?;
                        for suffix in ["-wal", "-shm"] {
                            let source = legacy_path.with_file_name(format!("keygen.sqlite3{suffix}"));
                            if source.is_file() {
                                let target = database_path.with_file_name(format!("keygen.sqlite3{suffix}"));
                                std::fs::copy(source, target)?;
                            }
                        }
                    }
                }
            }
            let database = tauri::async_runtime::block_on(Database::open(&database_path))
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
