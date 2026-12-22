//! 地图模板命令。

use std::collections::HashSet;

use legend_coords::BaseRect;
use serde::Deserialize;
use tauri::State;

use crate::db::Database;
use crate::license::LicenseStore;
use crate::ocr::OcrPool;
use crate::plan::{
    BooleanRecognition, BooleanRecognitionMethod, MapTemplate, Plan, RecognitionConfig,
    RecognitionItemId, Rect, TemplateId, TemplateMatch, WindowBinding,
};
use crate::recognition::{ConfiguredItemProcessor, RecognitionOutcome};
use crate::recognition_cache::RecognitionCache;
use crate::roi_pipeline::{
    self, OcrRecognizer, Recognitions, RoiSpec, RoiTask, TemplateMatchRecognizer,
};
use crate::template_store::{self, TemplateImageInfo};
use crate::window_scan;

#[tauri::command]
pub async fn load_global_templates(db: State<'_, Database>) -> Result<Vec<MapTemplate>, String> {
    db.load_global_templates()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_global_template(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    template: MapTemplate,
) -> Result<(), String> {
    license.require_active()?;
    db.save_global_template(&template)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_global_template(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    template_id: String,
) -> Result<(), String> {
    license.require_active()?;
    db.delete_global_template(&template_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn set_plan_templates(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    template_ids: Vec<String>,
) -> Result<(), String> {
    license.require_active()?;
    db.set_plan_templates(&id, &template_ids)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_template(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    template: MapTemplate,
) -> Result<(), String> {
    license.require_active()?;
    db.save_template(&id, &template)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_template(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    template_id: String,
) -> Result<(), String> {
    license.require_active()?;
    db.delete_template(&id, &template_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn ocr_region(
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    cache: State<'_, RecognitionCache>,
    id: String,
    roi: Rect,
    window_binding: Option<WindowBinding>,
) -> Result<String, String> {
    if roi.width == 0 || roi.height == 0 {
        return Err("ROI 不能为空".to_string());
    }
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let binding = window_binding.as_ref().unwrap_or(&plan.window_binding);
    binding.validate().map_err(|error| error.to_string())?;
    let window = window_scan::first_matched_window(binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let pool = (*ocr).clone();
    let cache = (*cache).clone();
    let window_handle = window.handle.clone();
    let key = region_cache_key(&id, &window_handle, roi);
    tauri::async_runtime::spawn_blocking(move || {
        let task = RoiTask::new(
            "roi",
            base_rect(roi),
            OcrRecognizer::with_cache(pool, cache, key),
        );
        roi_pipeline::capture_and_recognize_tasks(&window_handle, &[task])?
            .remove("roi")
            .and_then(|result| result.text().map(str::to_string))
            .ok_or_else(|| "ROI 识别结果缺失".to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn base_rect(roi: Rect) -> BaseRect {
    BaseRect::new(
        roi.x as f32,
        roi.y as f32,
        roi.width as f32,
        roi.height as f32,
    )
}

fn region_cache_key(plan_id: &str, handle: &str, roi: Rect) -> String {
    format!(
        "ocr-region:{plan_id}:{handle}:{}:{}:{}:{}",
        roi.x, roi.y, roi.width, roi.height
    )
}

/// 草稿 ROI 覆盖：识别测试使用未保存的 ROI，而不是模板里的已保存配置。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecognitionRoiOverride {
    /// 识别项。
    pub item: RecognitionItemId,
    /// 1024×768 基准矩形。
    pub roi: Rect,
}

fn override_roi_specs(overrides: Vec<RecognitionRoiOverride>) -> Result<Vec<RoiSpec>, String> {
    let mut seen = HashSet::new();
    let mut specs = Vec::with_capacity(overrides.len());
    for entry in overrides {
        let key = entry.item.key();
        if entry.roi.width == 0 || entry.roi.height == 0 {
            return Err(format!("{key} 的 ROI 不能为空"));
        }
        if !seen.insert(key) {
            return Err(format!("识别项重复：{key}"));
        }
        specs.push(RoiSpec::new(key, base_rect(entry.roi)));
    }
    Ok(specs)
}

fn items_without_overrides(
    items: &[RecognitionItemId],
    overrides: &[RecognitionRoiOverride],
) -> Vec<RecognitionItemId> {
    let overridden = overrides
        .iter()
        .map(|entry| entry.item)
        .collect::<HashSet<_>>();
    items
        .iter()
        .copied()
        .filter(|item| !overridden.contains(item))
        .collect()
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
            continue;
        }
        rois.push(RoiSpec::new(item.key(), base_rect(effective.config.roi())));
    }
    Ok(rois)
}

/// 模板匹配待识别项：ROI + 模板匹配配置。
struct TemplateMatchSpec {
    item: RecognitionItemId,
    roi: RoiSpec,
    config: TemplateMatch,
}

fn template_match_specs(
    plan: &Plan,
    template_id: &str,
    items: &[RecognitionItemId],
) -> Result<Vec<TemplateMatchSpec>, String> {
    let template_id = TemplateId::from(template_id);
    if plan.template(&template_id).is_none() {
        return Err("地图模板不存在".to_string());
    }

    let mut seen = HashSet::new();
    let mut specs = Vec::new();
    for item in items.iter().copied().filter(|item| seen.insert(*item)) {
        let Some(effective) = plan.effective_config(&template_id, item) else {
            continue;
        };
        let RecognitionConfig::Boolean(BooleanRecognition {
            roi,
            method: BooleanRecognitionMethod::TemplateMatch(config),
        }) = &effective.config.config
        else {
            continue;
        };
        specs.push(TemplateMatchSpec {
            item,
            roi: RoiSpec::new(item.key(), base_rect(*roi)),
            config: config.clone(),
        });
    }
    Ok(specs)
}

/// 弹系统文件选择框并导入模板图；取消时返回 `None`。
#[tauri::command]
pub async fn choose_template_image(
    app: tauri::AppHandle,
    license: State<'_, LicenseStore>,
) -> Result<Option<TemplateImageInfo>, String> {
    license.require_active()?;
    let dialog_app = app.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::DialogExt;
        dialog_app
            .dialog()
            .file()
            .add_filter("图片", &["png", "jpg", "jpeg", "bmp"])
            .blocking_pick_file()
    })
    .await
    .map_err(|error| error.to_string())?;

    let Some(file) = selected else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|error| error.to_string())?;
    template_store::import(&app, &path).map(Some)
}

/// 读取已保存的模板图 PNG 字节，供前端预览。
#[tauri::command]
pub fn read_template_image(app: tauri::AppHandle, name: String) -> Result<Vec<u8>, String> {
    template_store::read(&app, &name)
}

/// 模板匹配的测试结果。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateMatchTestResult {
    /// 是否命中。
    pub matched: bool,
    /// 与模板图的相似度（0–1）。
    pub similarity: f32,
    /// 颜色命中占比；未启用颜色兜底时为 `None`。
    pub color_ratio: Option<f32>,
    /// 命中来源：`similarity` / `color` / `none`。
    pub matched_by: &'static str,
}

/// 在当前匹配窗口的 ROI 上测试模板匹配。
#[tauri::command]
pub async fn test_template_match(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    id: String,
    roi: Rect,
    method: TemplateMatch,
    window_binding: Option<WindowBinding>,
) -> Result<TemplateMatchTestResult, String> {
    if roi.width == 0 || roi.height == 0 {
        return Err("请先在实例窗口圈选 ROI".to_string());
    }
    let plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    let binding = window_binding.as_ref().unwrap_or(&plan.window_binding);
    binding.validate().map_err(|error| error.to_string())?;
    let window = window_scan::first_matched_window(binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let template = template_store::load(&app, &method.template_image)?;
    tauri::async_runtime::spawn_blocking(move || {
        let crop = roi_pipeline::capture_roi(&window.handle, base_rect(roi))?;
        let recognizer = TemplateMatchRecognizer::from_config(template, &method)?;
        let evaluation = recognizer.evaluate(&crop);
        Ok(TemplateMatchTestResult {
            matched: evaluation.matched,
            similarity: evaluation.similarity,
            color_ratio: evaluation.color_ratio,
            matched_by: evaluation.source.as_str(),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

/// 一次截图识别多个识别项；返回 ROI 标识（camelCase）到原始识别结果的 Map。
#[tauri::command]
pub async fn recognize_template_rois(
    app: tauri::AppHandle,
    db: State<'_, Database>,
    ocr: State<'_, OcrPool>,
    cache: State<'_, RecognitionCache>,
    id: String,
    template_id: String,
    items: Vec<RecognitionItemId>,
    rois: Option<Vec<RecognitionRoiOverride>>,
    window_binding: Option<WindowBinding>,
) -> Result<Recognitions, String> {
    let mut plan = db
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "方案不存在".to_string())?;
    plan.map_templates = db
        .load_global_templates()
        .await
        .map_err(|error| error.to_string())?;
    let match_items = items_without_overrides(&items, rois.as_deref().unwrap_or(&[]));
    let ocr_rois = match rois {
        Some(overrides) => override_roi_specs(overrides)?,
        None => template_roi_specs(&plan, &template_id, &items)?,
    };
    let match_specs = template_match_specs(&plan, &template_id, &match_items)?;
    if ocr_rois.is_empty() && match_specs.is_empty() {
        return Ok(Recognitions::new());
    }
    let binding = window_binding.as_ref().unwrap_or(&plan.window_binding);
    binding.validate().map_err(|error| error.to_string())?;
    let window = window_scan::first_matched_window(binding)
        .ok_or_else(|| "未找到匹配窗口，请先启动游戏并检查匹配规则".to_string())?;
    let pool = (*ocr).clone();
    let cache = (*cache).clone();
    let window_handle = window.handle.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut tasks = ocr_rois
            .into_iter()
            .map(|roi| {
                let key = format!(
                    "{id}:{template_id}:{window_handle}:{}:{}:{}:{}:{}",
                    roi.id, roi.rect.x, roi.rect.y, roi.rect.width, roi.rect.height
                );
                RoiTask::new(
                    roi.id,
                    roi.rect,
                    OcrRecognizer::with_cache(pool.clone(), cache.clone(), key),
                )
            })
            .collect::<Vec<_>>();
        for spec in match_specs {
            let template = template_store::load(&app, &spec.config.template_image)?;
            let recognizer = TemplateMatchRecognizer::from_config(template, &spec.config)?;
            tasks.push(RoiTask::new(spec.item.key(), spec.roi.rect, recognizer));
        }
        roi_pipeline::capture_and_recognize_tasks(&window_handle, &tasks)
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
            inherit_default: true,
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
    fn ocr_specs_exclude_template_match_items() {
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
    fn builds_template_match_specs_with_roi_and_config() {
        let plan = plan_with_templates();
        let specs = template_match_specs(
            &plan,
            "default",
            &[RecognitionItemId::AutoGrind, RecognitionItemId::CurrentMap],
        )
        .expect("模板存在");

        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].item, RecognitionItemId::AutoGrind);
        assert_eq!(
            specs[0].roi,
            RoiSpec::new("autoGrind", BaseRect::new(300.0, 660.0, 44.0, 44.0))
        );
        assert_eq!(specs[0].config.template_image, "auto_on.png");
        assert_eq!(specs[0].config.similarity_threshold, 0.85);
    }

    #[test]
    fn rejects_an_unknown_template() {
        let plan = plan_with_templates();

        assert_eq!(
            template_roi_specs(&plan, "missing", &[RecognitionItemId::Hp]),
            Err("地图模板不存在".to_string())
        );
    }

    #[test]
    fn builds_ocr_specs_from_draft_roi_overrides() {
        let specs = override_roi_specs(vec![
            RecognitionRoiOverride {
                item: RecognitionItemId::CurrentMap,
                roi: Rect {
                    x: 10,
                    y: 20,
                    width: 30,
                    height: 40,
                },
            },
            RecognitionRoiOverride {
                item: RecognitionItemId::Hp,
                roi: Rect {
                    x: 50,
                    y: 60,
                    width: 70,
                    height: 80,
                },
            },
        ])
        .expect("ROI 有效");

        assert_eq!(
            specs,
            vec![
                RoiSpec::new("currentMap", BaseRect::new(10.0, 20.0, 30.0, 40.0)),
                RoiSpec::new("hp", BaseRect::new(50.0, 60.0, 70.0, 80.0)),
            ]
        );
    }

    #[test]
    fn draft_roi_overrides_reject_empty_or_duplicate_items() {
        let empty = RecognitionRoiOverride {
            item: RecognitionItemId::CurrentMap,
            roi: Rect {
                x: 0,
                y: 0,
                width: 0,
                height: 10,
            },
        };
        assert_eq!(
            override_roi_specs(vec![empty]),
            Err("currentMap 的 ROI 不能为空".to_string())
        );

        let duplicate = RecognitionItemId::Hp;
        let roi = Rect {
            x: 1,
            y: 2,
            width: 3,
            height: 4,
        };
        assert_eq!(
            override_roi_specs(vec![
                RecognitionRoiOverride {
                    item: duplicate,
                    roi,
                },
                RecognitionRoiOverride {
                    item: duplicate,
                    roi,
                },
            ]),
            Err("识别项重复：hp".to_string())
        );
    }

    #[test]
    fn deserializes_draft_roi_overrides_from_the_frontend_payload() {
        let overrides: Vec<RecognitionRoiOverride> = serde_json::from_value(serde_json::json!([
            {
                "item": "hp",
                "roi": { "x": 18, "y": 812, "width": 100, "height": 28 }
            }
        ]))
        .expect("草稿 ROI 应可反序列化");

        assert_eq!(overrides.len(), 1);
        assert_eq!(overrides[0].item, RecognitionItemId::Hp);
        assert_eq!(
            overrides[0].roi,
            Rect {
                x: 18,
                y: 812,
                width: 100,
                height: 28,
            }
        );
    }

    #[test]
    fn draft_roi_overrides_exclude_saved_template_match_items() {
        let override_roi = RecognitionRoiOverride {
            item: RecognitionItemId::AutoGrind,
            roi: Rect {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            },
        };

        assert_eq!(
            items_without_overrides(
                &[
                    RecognitionItemId::CurrentMap,
                    RecognitionItemId::AutoGrind,
                    RecognitionItemId::Hp,
                ],
                &[override_roi],
            ),
            vec![RecognitionItemId::CurrentMap, RecognitionItemId::Hp]
        );
    }

    #[test]
    fn region_cache_key_separates_plan_window_and_roi() {
        let roi = Rect {
            x: 18,
            y: 812,
            width: 100,
            height: 28,
        };
        let key = region_cache_key("plan-1", "0x1", roi);
        assert!(key.contains("ocr-region:plan-1:0x1:18:812:100:28"));
        assert_ne!(key, region_cache_key("plan-2", "0x1", roi));
        assert_ne!(key, region_cache_key("plan-1", "0x2", roi));
        assert_ne!(
            key,
            region_cache_key("plan-1", "0x1", Rect { x: 19, ..roi })
        );
    }
}
