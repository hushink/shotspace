//! 地图模板命令。

use legend_coords::BaseRect;
use tauri::State;

use crate::capture;
use crate::db::Database;
use crate::ocr::OcrPool;
use crate::plan::{MapTemplate, RecognitionConfig, Rect};
use crate::recognition::{ConfiguredItemProcessor, RecognitionOutcome};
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
    ocr: State<'_, OcrPool>,
    id: String,
    roi: Rect,
) -> Result<String, String> {
    if roi.width == 0 || roi.height == 0 {
        return Err("ROI 不能为空".to_string());
    }
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let pool = (*ocr).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let png = capture::capture_base_roi(
            &window.handle,
            BaseRect::new(
                roi.x as f32,
                roi.y as f32,
                roi.width as f32,
                roi.height as f32,
            ),
        )?;
        pool.recognize_png(png)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn evaluate_recognition(
    config: RecognitionConfig,
    text: String,
) -> Result<RecognitionOutcome, String> {
    ConfiguredItemProcessor.evaluate(&config, &text)
}
