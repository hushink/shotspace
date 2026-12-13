//! 窗口扫描命令。

use tauri::State;

use crate::db::Database;
use crate::window_scan::{self, WindowScanResult, WindowTarget};

#[tauri::command]
pub async fn scan_plan_windows(
    db: State<'_, Database>,
    id: String,
) -> Result<WindowScanResult, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    tauri::async_runtime::spawn_blocking(move || window_scan::scan(&plan.window_binding))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn focus_matched_window(
    db: State<'_, Database>,
    id: String,
) -> Result<Option<WindowTarget>, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        window_scan::focus_first_matched(&plan.window_binding)
    })
    .await
    .map_err(|error| error.to_string())
}
