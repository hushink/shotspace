pub mod plan;
pub mod runtime;
pub mod tray;

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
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
            tray::sync_tray_state,
            tray::tray_menu_state,
            tray::tray_menu_action
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
