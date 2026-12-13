//! 地图模板命令。

use tauri::State;

use crate::db::Database;
use crate::plan::{MapTemplate, RecognitionConfig, Rect};
use crate::recognition::{RecognitionOutcome, RecognitionService, evaluate_config};
use crate::window_scan;

#[tauri::command]
pub async fn save_template(
    db: State<'_, Database>,
    id: String,
    template: MapTemplate,
) -> Result<(), String> {
    db.save_template(&id, &template)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_template(
    db: State<'_, Database>,
    id: String,
    template_id: String,
) -> Result<(), String> {
    db.delete_template(&id, &template_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn ocr_region(
    db: State<'_, Database>,
    recognition: State<'_, RecognitionService>,
    id: String,
    roi: Rect,
) -> Result<String, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let service = (*recognition).clone();
    tauri::async_runtime::spawn_blocking(move || {
        service.configured_item().read_text(&window.handle, roi)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn evaluate_recognition(
    config: RecognitionConfig,
    text: String,
) -> Result<RecognitionOutcome, String> {
    evaluate_config(&config, &text)
}
