//! 窗口扫描与坐标录制命令。

use legend_coords::UiRoi;
use serde::Serialize;
use tauri::State;

use crate::capture;
use crate::db::Database;
use crate::ocr::OcrPool;
use crate::recognition::PlayerCoordinateProcessor;
use crate::window_scan::{self, WindowScanResult, WindowTarget};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepCoordinateResult {
    pub x: u32,
    pub y: u32,
    pub player_x: u32,
    pub player_y: u32,
    pub ocr_text: String,
}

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

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
/// 当前命中窗口的人物坐标锚点。
pub struct PlayerAnchorResult {
    /// 地图格 X。
    pub x: u32,
    /// 地图格 Y。
    pub y: u32,
    /// OCR 原始文本。
    pub ocr_text: String,
}

#[tauri::command]
pub async fn read_player_anchor(
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    id: String,
) -> Result<PlayerAnchorResult, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let pool = (*ocr).clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<PlayerAnchorResult, String> {
        let png = capture::capture_ui_roi(&window.handle, UiRoi::Coordinate)?;
        let raw_text = pool.recognize_png(png)?;
        let anchor = PlayerCoordinateProcessor.parse(&raw_text)?;
        Ok(PlayerAnchorResult {
            x: anchor.point.x,
            y: anchor.point.y,
            ocr_text: anchor.raw_text,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn resolve_step_coordinate(
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    id: String,
    x_ratio: f64,
    y_ratio: f64,
) -> Result<StepCoordinateResult, String> {
    if !x_ratio.is_finite() || !y_ratio.is_finite() {
        return Err("坐标比例无效".to_string());
    }
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let pool = (*ocr).clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<StepCoordinateResult, String> {
        let png = capture::capture_ui_roi(&window.handle, UiRoi::Coordinate)?;
        let raw_text = pool.recognize_png(png)?;
        let anchor = PlayerCoordinateProcessor.parse(&raw_text)?;
        let map = window_scan::map_point_from_ratio(anchor.point, x_ratio, y_ratio);
        Ok(StepCoordinateResult {
            x: map.x,
            y: map.y,
            player_x: anchor.point.x,
            player_y: anchor.point.y,
            ocr_text: anchor.raw_text,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}
