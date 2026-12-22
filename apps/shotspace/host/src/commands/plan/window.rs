//! 窗口扫描与坐标录制命令。

use legend_coords::{BaseRect, MapPoint};
use serde::Serialize;
use tauri::State;

use crate::db::Database;
use crate::license::LicenseStore;
use crate::ocr::OcrPool;
use crate::plan::{Plan, RecognitionConfig, RecognitionItemId, Rect, TemplateId, WindowBinding, parse_value};
use crate::recognition::PlayerCoordinateProcessor;
use crate::recognition_cache::RecognitionCache;
use crate::roi_pipeline::{self, OcrRecognizer, RoiSpec, RoiTask};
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
    window_binding: Option<WindowBinding>,
) -> Result<WindowScanResult, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let binding = window_binding.unwrap_or(plan.window_binding);
    binding.validate().map_err(|error| error.to_string())?;
    let result =
        tauri::async_runtime::spawn_blocking(move || window_scan::scan(&binding))
            .await
            .map_err(|error| error.to_string())?;
    if let Some(window) = result.matched.iter().find(|window| !window.minimized) {
        prewarm_handle(&window.handle);
    }
    Ok(result)
}

#[tauri::command]
pub async fn focus_matched_window(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    window_binding: Option<WindowBinding>,
) -> Result<Option<WindowTarget>, String> {
    license.require_active()?;
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let binding = window_binding.unwrap_or(plan.window_binding);
    binding.validate().map_err(|error| error.to_string())?;
    let target = tauri::async_runtime::spawn_blocking(move || {
        window_scan::focus_first_matched(&binding)
    })
    .await
    .map_err(|error| error.to_string())?;
    if let Some(window) = &target {
        prewarm_handle(&window.handle);
    }
    Ok(target)
}

fn parse_handle(handle: &str) -> Option<usize> {
    usize::from_str_radix(handle.trim_start_matches("0x"), 16).ok()
}

#[cfg(windows)]
fn prewarm_handle(handle: &str) {
    let Some(address) = parse_handle(handle) else {
        return;
    };
    std::thread::spawn(move || {
        let _ = crate::persistent_capture::prewarm_window(address);
    });
}

#[cfg(not(windows))]
fn prewarm_handle(_handle: &str) {}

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

/// 从方案模板中取「人物坐标」识别项的有效配置（自身覆盖优先，否则继承默认模板）。
fn character_position_config(plan: &Plan, template_id: &str) -> Result<RecognitionConfig, String> {
    plan.effective_config(
        &TemplateId::from(template_id),
        RecognitionItemId::CharacterPosition,
    )
    .map(|effective| effective.config.config.clone())
    .ok_or_else(|| "所选模板未配置「人物坐标」识别项".to_string())
}

/// 按模板的解析规则把 OCR 原文转成坐标文本，再转换为地图格坐标。
fn resolve_player_anchor(config: &RecognitionConfig, raw_text: &str) -> Result<MapPoint, String> {
    let parsed_text = parse_value(config, raw_text).map_err(|error| error.to_string())?;
    PlayerCoordinateProcessor.convert(&parsed_text)
}

fn coordinate_cache_key(plan_id: &str, template_id: &str, handle: &str, roi: Rect) -> String {
    format!(
        "player-anchor:{plan_id}:{template_id}:{handle}:{}:{}:{}:{}",
        roi.x, roi.y, roi.width, roi.height
    )
}

const OCR_RECORDING_ATTEMPTS: usize = 3;
const OCR_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(80);

#[allow(clippy::too_many_arguments)]
fn recognize_coordinate(
    pool: &OcrPool,
    cache: &RecognitionCache,
    plan_id: &str,
    template_id: &str,
    handle: &str,
    config: &RecognitionConfig,
    use_cache: bool,
    fresh_capture: bool,
) -> Result<String, String> {
    let roi = config.roi();
    let spec = RoiSpec::new(
        "coordinate",
        BaseRect::new(
            roi.x as f32,
            roi.y as f32,
            roi.width as f32,
            roi.height as f32,
        ),
    );
    let recognizer = if use_cache {
        let key = coordinate_cache_key(plan_id, template_id, handle, roi);
        OcrRecognizer::with_cache(pool.clone(), cache.clone(), key)
    } else {
        OcrRecognizer::new(pool.clone())
    };
    let task = RoiTask::new(spec.id, spec.rect, recognizer);
    let mut recognitions = if fresh_capture {
        let image = crate::capture::capture_window_fresh(handle)?;
        roi_pipeline::recognize_tasks(&image, &[task])?
    } else {
        roi_pipeline::capture_and_recognize_tasks(handle, &[task])?
    };
    recognitions
        .remove("coordinate")
        .and_then(|result| result.text().map(str::to_string))
        .ok_or_else(|| "人物坐标识别结果缺失".to_string())
}

/// 识别人物坐标并在解析失败或瞬时 OCR 错误时重试；重试会绕过缓存并强制抓取新帧。
fn recognize_anchor_with_retries<F>(
    config: &RecognitionConfig,
    retry_delay: std::time::Duration,
    mut recognize_once: F,
) -> Result<(String, MapPoint), String>
where
    F: FnMut(bool) -> Result<String, String>,
{
    let mut last_error = String::new();
    for attempt in 0..OCR_RECORDING_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(retry_delay);
        }
        match recognize_once(attempt == 0) {
            Ok(raw_text) => match resolve_player_anchor(config, &raw_text) {
                Ok(point) => return Ok((raw_text, point)),
                Err(error) => {
                    last_error = format!("人物坐标解析失败（OCR 原文：{raw_text}）：{error}");
                }
            },
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

#[tauri::command]
pub async fn read_player_anchor(
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    cache: State<'_, RecognitionCache>,
    id: String,
    template_id: String,
) -> Result<PlayerAnchorResult, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let config = character_position_config(&plan, &template_id)?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let plan_id = id.clone();
    let pool = (*ocr).clone();
    let cache = (*cache).clone();
    let handle = window.handle;
    tauri::async_runtime::spawn_blocking(move || -> Result<PlayerAnchorResult, String> {
        let (raw_text, point) =
            recognize_anchor_with_retries(&config, OCR_RETRY_DELAY, |use_cache| {
                recognize_coordinate(
                    &pool,
                    &cache,
                    &plan_id,
                    &template_id,
                    &handle,
                    &config,
                    use_cache,
                    !use_cache,
                )
            })?;
        Ok(PlayerAnchorResult {
            x: point.x,
            y: point.y,
            ocr_text: raw_text,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn resolve_step_coordinate(
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    cache: State<'_, RecognitionCache>,
    id: String,
    template_id: String,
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
    let config = character_position_config(&plan, &template_id)?;
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let plan_id = id.clone();
    let pool = (*ocr).clone();
    let cache = (*cache).clone();
    let handle = window.handle;
    tauri::async_runtime::spawn_blocking(move || -> Result<StepCoordinateResult, String> {
        let (raw_text, anchor) =
            recognize_anchor_with_retries(&config, OCR_RETRY_DELAY, |use_cache| {
                recognize_coordinate(
                    &pool,
                    &cache,
                    &plan_id,
                    &template_id,
                    &handle,
                    &config,
                    use_cache,
                    !use_cache,
                )
            })?;
        let map = window_scan::map_point_from_ratio(anchor, x_ratio, y_ratio);
        Ok(StepCoordinateResult {
            x: map.x,
            y: map.y,
            player_x: anchor.x,
            player_y: anchor.y,
            ocr_text: raw_text,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use crate::plan::{
        FailureFallback, MapTemplate, RecognitionItemConfig, Rect, TextParseRule, TextRecognition,
    };

    use super::*;

    fn text_config(parse: TextParseRule) -> RecognitionConfig {
        RecognitionConfig::Text(TextRecognition {
            roi: Rect {
                x: 700,
                y: 8,
                width: 120,
                height: 24,
            },
            parse,
        })
    }

    fn coordinates_regex() -> RecognitionConfig {
        text_config(TextParseRule::Regex {
            pattern: r"(\d+:\d+)".into(),
            capture_group: 1,
            trim: true,
        })
    }

    #[test]
    fn resolves_the_anchor_through_the_template_parse_rule() {
        assert_eq!(
            resolve_player_anchor(&coordinates_regex(), "坐标 333:337"),
            Ok(MapPoint::new(333, 337))
        );
    }

    #[test]
    fn reports_a_parse_failure_instead_of_guessing_coordinates() {
        let config = text_config(TextParseRule::Whole {
            trim: true,
            strip_wrapper: None,
            max_chars: None,
        });
        assert_eq!(
            resolve_player_anchor(&config, "坐标 333:337"),
            Err("人物坐标格式应为 X:Y，实际：坐标 333:337".to_string())
        );
    }

    #[test]
    fn uses_the_selected_template_and_falls_back_to_the_default() {
        let mut plan = Plan::new("plan-1", "测试方案");
        let config = coordinates_regex();
        plan.map_templates[0]
            .recognition_items
            .push(RecognitionItemConfig {
                item: RecognitionItemId::CharacterPosition,
                config: config.clone(),
                fallback: FailureFallback::default(),
            });
        plan.map_templates.push(MapTemplate {
            id: TemplateId::from("other"),
            name: "其他模板".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        });

        assert_eq!(
            character_position_config(&plan, "default"),
            Ok(config.clone())
        );
        assert_eq!(character_position_config(&plan, "other"), Ok(config));
        assert_eq!(
            character_position_config(&plan, "missing"),
            Err("所选模板未配置「人物坐标」识别项".to_string())
        );
    }

    #[test]
    fn parses_hex_window_handles() {
        assert_eq!(parse_handle("0x230074"), Some(0x230074));
        assert_eq!(parse_handle("230074"), Some(0x230074));
        assert_eq!(parse_handle("not-a-handle"), None);
    }

    #[test]
    fn coordinate_cache_key_separates_plan_template_window_and_roi() {
        let roi = Rect {
            x: 700,
            y: 8,
            width: 120,
            height: 24,
        };
        let key = coordinate_cache_key("plan-1", "default", "0x1", roi);
        assert!(key.contains("player-anchor:plan-1:default:0x1:700:8:120:24"));
        assert_ne!(key, coordinate_cache_key("plan-2", "default", "0x1", roi));
        assert_ne!(key, coordinate_cache_key("plan-1", "other", "0x1", roi));
        assert_ne!(key, coordinate_cache_key("plan-1", "default", "0x2", roi));
        assert_ne!(
            key,
            coordinate_cache_key("plan-1", "default", "0x1", Rect { y: 9, ..roi })
        );
    }

    #[test]
    fn retries_anchor_recognition_without_cache_after_parse_failure() {
        let config = coordinates_regex();
        let mut seen_cache_flags = Vec::new();
        let (raw, point) =
            recognize_anchor_with_retries(&config, std::time::Duration::ZERO, |use_cache| {
                seen_cache_flags.push(use_cache);
                if seen_cache_flags.len() == 1 {
                    Ok("无法识别".to_string())
                } else {
                    Ok("坐标 333:337".to_string())
                }
            })
            .expect("第二次识别应成功");

        assert_eq!(raw, "坐标 333:337");
        assert_eq!(point, MapPoint::new(333, 337));
        assert_eq!(seen_cache_flags, vec![true, false]);
    }

    #[test]
    fn reports_the_last_anchor_error_after_retries_are_exhausted() {
        let config = coordinates_regex();
        let mut attempts = 0;
        let error = recognize_anchor_with_retries(&config, std::time::Duration::ZERO, |_| {
            attempts += 1;
            Ok("无坐标文本".to_string())
        })
        .expect_err("三次都应失败");

        assert_eq!(attempts, 3);
        assert!(error.contains("无坐标文本"));
    }
}
