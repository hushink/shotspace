//! 地图模板命令。

use std::collections::HashSet;

use legend_coords::BaseRect;
use tauri::State;

use crate::db::Database;
use crate::ocr::OcrPool;
use crate::plan::{
    BooleanRecognition, BooleanRecognitionMethod, MapTemplate, Plan, RecognitionConfig,
    RecognitionItemId, Rect, TemplateId,
};
use crate::recognition::{ConfiguredItemProcessor, RecognitionOutcome};
use crate::roi_pipeline::{self, OcrRecognizer, Recognitions, RoiSpec, RoiTask};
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
        let rois = [RoiSpec::new(
            "roi",
            BaseRect::new(
                roi.x as f32,
                roi.y as f32,
                roi.width as f32,
                roi.height as f32,
            ),
        )];
        roi_pipeline::capture_and_recognize(&window.handle, &rois, &pool)?
            .remove("roi")
            .ok_or_else(|| "ROI 识别结果缺失".to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// 从模板的有效配置生成 OCR 待识别 ROI；跳过禁用、未配置与模板匹配项。
fn template_roi_specs(
    plan: &Plan,
    template_id: &str,
    items: &[RecognitionItemId],
) -> Result<Vec<RoiSpec>, String> {
    let template_id = TemplateId::from(template_id);
    if plan.template(&template_id).is_none() {
        return Err("地图模板不存在".to_string());
    }

    let mut seen = HashSet::new();
    let mut rois = Vec::new();
    for item in items.iter().copied().filter(|item| seen.insert(*item)) {
        let Some(effective) = plan.effective_config(&template_id, item) else {
            continue;
        };
        if matches!(
            effective.config.config,
            RecognitionConfig::Boolean(BooleanRecognition {
                method: BooleanRecognitionMethod::TemplateMatch(_),
                ..
            })
        ) {
            // 模板匹配不占用 OCR 池；模板图上传/存储接入后再加入任务。
            continue;
        }
        let roi = effective.config.roi();
        rois.push(RoiSpec::new(
            item.key(),
            BaseRect::new(
                roi.x as f32,
                roi.y as f32,
                roi.width as f32,
                roi.height as f32,
            ),
        ));
    }
    Ok(rois)
}

/// 一次截图识别多个识别项；返回 ROI 标识（camelCase）到原始识别结果的 Map。
#[tauri::command]
pub async fn recognize_template_rois(
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    id: String,
    template_id: String,
    items: Vec<RecognitionItemId>,
) -> Result<Recognitions, String> {
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let rois = template_roi_specs(&plan, &template_id, &items)?;
    if rois.is_empty() {
        return Ok(Recognitions::new());
    }
    let window = window_scan::first_matched_window(&plan.window_binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let pool = (*ocr).clone();
    tauri::async_runtime::spawn_blocking(move || {
        let tasks = rois
            .into_iter()
            .map(|roi| RoiTask::new(roi.id, roi.rect, OcrRecognizer::new(pool.clone())))
            .collect::<Vec<_>>();
        roi_pipeline::capture_and_recognize_tasks(&window.handle, &tasks)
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

#[cfg(test)]
mod tests {
    use crate::plan::{
        BooleanRecognition, BooleanRecognitionMethod, FailureFallback, MapTemplate,
        NumberParseRule, NumberRecognition, RecognitionItemConfig, TemplateMatch, TextParseRule,
        TextRecognition,
    };

    use super::*;

    fn text_config(item: RecognitionItemId, x: u32) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Text(TextRecognition {
                roi: Rect {
                    x,
                    y: 12,
                    width: 180,
                    height: 24,
                },
                parse: TextParseRule::Whole {
                    trim: true,
                    strip_wrapper: None,
                    max_chars: None,
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn number_config(item: RecognitionItemId, x: u32) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Number(NumberRecognition {
                roi: Rect {
                    x,
                    y: 812,
                    width: 100,
                    height: 28,
                },
                parse: NumberParseRule::Segment {
                    delimiter: "/".into(),
                    segment: 1,
                    strip_prefix: None,
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn template_match_config(item: RecognitionItemId) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Boolean(BooleanRecognition {
                roi: Rect {
                    x: 300,
                    y: 660,
                    width: 44,
                    height: 44,
                },
                method: BooleanRecognitionMethod::TemplateMatch(TemplateMatch {
                    template_image: "auto_on.png".into(),
                    similarity_threshold: 0.85,
                    color_fallback: None,
                }),
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn plan_with_templates() -> Plan {
        let mut plan = Plan::new("plan-1", "测试方案");
        plan.map_templates[0]
            .recognition_items
            .push(text_config(RecognitionItemId::CurrentMap, 18));
        plan.map_templates[0]
            .recognition_items
            .push(number_config(RecognitionItemId::Hp, 18));
        plan.map_templates[0]
            .recognition_items
            .push(template_match_config(RecognitionItemId::AutoGrind));
        plan.map_templates.push(MapTemplate {
            id: TemplateId::from("other"),
            name: "其他模板".into(),
            is_default: false,
            recognition_items: Vec::new(),
            disabled_items: vec![RecognitionItemId::Hp],
        });
        plan
    }

    #[test]
    fn builds_roi_specs_from_the_effective_template_config() {
        let plan = plan_with_templates();
        let rois = template_roi_specs(
            &plan,
            "other",
            &[
                RecognitionItemId::CurrentMap,
                RecognitionItemId::Hp,
                RecognitionItemId::CurrentMap,
            ],
        )
        .expect("模板存在");

        assert_eq!(
            rois,
            vec![RoiSpec::new(
                "currentMap",
                BaseRect::new(18.0, 12.0, 180.0, 24.0)
            )]
        );
    }

    #[test]
    fn includes_own_overrides_and_skips_unconfigured_items() {
        let plan = plan_with_templates();
        let rois = template_roi_specs(
            &plan,
            "default",
            &[
                RecognitionItemId::CurrentMap,
                RecognitionItemId::Hp,
                RecognitionItemId::Mp,
            ],
        )
        .expect("模板存在");

        assert_eq!(
            rois,
            vec![
                RoiSpec::new("currentMap", BaseRect::new(18.0, 12.0, 180.0, 24.0)),
                RoiSpec::new("hp", BaseRect::new(18.0, 812.0, 100.0, 28.0)),
            ]
        );
    }

    #[test]
    fn skips_template_match_items_until_template_images_are_available() {
        let plan = plan_with_templates();
        let rois = template_roi_specs(
            &plan,
            "default",
            &[RecognitionItemId::AutoGrind, RecognitionItemId::CurrentMap],
        )
        .expect("模板存在");

        assert_eq!(
            rois,
            vec![RoiSpec::new(
                "currentMap",
                BaseRect::new(18.0, 12.0, 180.0, 24.0)
            )]
        );
    }

    #[test]
    fn rejects_an_unknown_template() {
        let plan = plan_with_templates();

        assert_eq!(
            template_roi_specs(&plan, "missing", &[RecognitionItemId::Hp]),
            Err("地图模板不存在".to_string())
        );
    }
}
