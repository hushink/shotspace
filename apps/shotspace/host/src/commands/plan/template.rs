//! 地图模板命令。

use legend_coords::BaseRect;
use serde::Serialize;
use tauri::State;

use crate::db::Database;
use crate::ocr::OcrService;
use crate::plan::{MapTemplate, RecognitionConfig};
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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
/// 模板识别测试结果。
pub struct RecognitionTestResult {
    /// OCR 原始文本。
    pub raw_text: String,
    /// 按当前解析方式得到的显示值。
    pub value: String,
    /// 布尔项的判定结果；数值 / 文本为 `None`。
    pub matched: Option<bool>,
}

#[tauri::command]
pub async fn test_recognition(
    db: State<'_, Database>,
    ocr: State<'_, OcrService>,
    id: String,
    config: RecognitionConfig,
) -> Result<RecognitionTestResult, String> {
    config.validate().map_err(|error| error.to_string())?;
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let roi = config.roi();
    let service = (*ocr).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let raw_text = service.read_region_text(
            &window.handle,
            BaseRect::new(
                roi.x as f32,
                roi.y as f32,
                roi.width as f32,
                roi.height as f32,
            ),
        )?;
        let value = crate::plan::evaluate(&config, &raw_text).map_err(|error| error.to_string())?;
        Ok(RecognitionTestResult {
            raw_text,
            value: value.display(),
            matched: value.boolean(),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}
