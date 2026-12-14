//! 识别处理器：只处理已经取得的 OCR 原始文本。
//!
//! 截图由 `capture` 模块负责，OCR 由 `ocr::OcrPool` 负责；本模块不做截图或 OCR。

use legend_coords::MapPoint;
use serde::Serialize;

use crate::plan::{BooleanRecognitionMethod, RecognitionConfig};

/// 模板配置页的识别测试结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecognitionOutcome {
    /// OCR 原始文本。
    pub raw_text: String,
    /// 按解析规则得到的中间字符串。
    pub parsed_text: String,
    /// 转换为目标数据类型后的显示值。
    pub value: String,
    /// 布尔项的判定结果；数值 / 文本为 `None`。
    pub matched: Option<bool>,
}

/// 配置项解析处理器：原始文本 → 解析字符串 → 目标类型。
#[derive(Debug, Clone, Copy, Default)]
pub struct ConfiguredItemProcessor;

impl ConfiguredItemProcessor {
    /// 用识别配置解析 OCR 文本。
    pub fn evaluate(
        &self,
        config: &RecognitionConfig,
        raw_text: &str,
    ) -> Result<RecognitionOutcome, String> {
        evaluate_config(config, raw_text)
    }
}

/// 用识别配置解析一段 OCR 原始文本；不涉及截图或 OCR。
pub fn evaluate_config(
    config: &RecognitionConfig,
    raw_text: &str,
) -> Result<RecognitionOutcome, String> {
    config.validate().map_err(|error| error.to_string())?;
    if matches!(
        config,
        RecognitionConfig::Boolean(recognition)
            if matches!(
                recognition.method,
                BooleanRecognitionMethod::TemplateMatch(_)
            )
    ) {
        return Err("模板匹配测试尚未接入".to_string());
    }
    let parsed_text =
        crate::plan::parse_value(config, raw_text).map_err(|error| error.to_string())?;
    let value = crate::plan::convert_value(config.data_type(), &parsed_text)
        .map_err(|error| error.to_string())?;
    Ok(RecognitionOutcome {
        raw_text: raw_text.to_string(),
        parsed_text,
        value: value.display(),
        matched: value.boolean(),
    })
}

/// 人物坐标处理器：把模板解析出的坐标文本转换为地图格坐标。
///
/// 识别与解析由模板的「人物坐标」识别项负责；本处理器只做最后一步转换。
#[derive(Debug, Clone, Copy, Default)]
pub struct PlayerCoordinateProcessor;

impl PlayerCoordinateProcessor {
    /// 转换 `X:Y` 格式的坐标文本。
    pub fn convert(&self, parsed_text: &str) -> Result<MapPoint, String> {
        let trimmed = parsed_text.trim();
        let mut parts = trimmed.split([':', '：', ',', '，']);
        let x = parts.next().and_then(parse_coordinate_number);
        let y = parts.next().and_then(parse_coordinate_number);
        match (x, y, parts.next()) {
            (Some(x), Some(y), None) => Ok(MapPoint::new(x, y)),
            _ => Err(format!("人物坐标格式应为 X:Y，实际：{trimmed}")),
        }
    }
}

fn parse_coordinate_number(part: &str) -> Option<u32> {
    let trimmed = part.trim();
    if trimmed.is_empty() || !trimmed.chars().all(|character| character.is_ascii_digit()) {
        return None;
    }
    // OCR 偶尔会在三位坐标后多粘一位数字；四位数按前三位截断。
    let normalized = if trimmed.len() >= 4 {
        &trimmed[..3]
    } else {
        trimmed
    };
    normalized.parse().ok()
}

#[cfg(test)]
mod tests {
    use crate::plan::{BooleanRecognition, Rect, TemplateMatch, TextParseRule, TextRecognition};

    use super::*;

    #[test]
    fn evaluates_a_test_value_without_ocr() {
        let config = RecognitionConfig::Text(TextRecognition {
            roi: Rect {
                x: 10,
                y: 20,
                width: 30,
                height: 40,
            },
            parse: TextParseRule::Whole {
                trim: true,
                strip_wrapper: Some("★".into()),
                max_chars: None,
            },
        });

        assert_eq!(
            evaluate_config(&config, "★元素王座★"),
            Ok(RecognitionOutcome {
                raw_text: "★元素王座★".into(),
                parsed_text: "元素王座".into(),
                value: "元素王座".into(),
                matched: None,
            })
        );
    }

    #[test]
    fn accepts_the_frontend_text_regex_config() {
        let config: RecognitionConfig = serde_json::from_str(
            r#"{
                "dataType": "text",
                "roi": { "x": 0, "y": 550, "width": 125, "height": 23 },
                "parse": {
                    "method": "regex",
                    "pattern": "([\\u4e00-\\u9fa5]+)",
                    "captureGroup": 1,
                    "trim": true
                }
            }"#,
        )
        .expect("前端 camelCase 配置应能反序列化");

        let outcome = evaluate_config(&config, "盟重省 133:172").expect("中文正则应可解析");
        assert_eq!(outcome.parsed_text, "盟重省");
        assert_eq!(outcome.value, "盟重省");
    }

    #[test]
    fn reports_a_missing_capture_group_for_the_frontend_pattern() {
        let config: RecognitionConfig = serde_json::from_str(
            r#"{
                "dataType": "text",
                "roi": { "x": 0, "y": 550, "width": 125, "height": 23 },
                "parse": {
                    "method": "regex",
                    "pattern": "[\\u4e00-\\u9fa5]+",
                    "captureGroup": 1,
                    "trim": true
                }
            }"#,
        )
        .expect("前端 camelCase 配置应能反序列化");

        assert_eq!(
            evaluate_config(&config, "盟重省 133:172"),
            Err("正则没有第 1 个捕获组，请用括号分组或把捕获组改为 0".to_string())
        );
    }

    #[test]
    fn template_match_is_rejected_before_parsing() {
        let config = RecognitionConfig::Boolean(BooleanRecognition {
            roi: Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            method: BooleanRecognitionMethod::TemplateMatch(TemplateMatch {
                template_image: "auto_on.png".into(),
                similarity_threshold: 0.85,
                color_fallback: None,
            }),
        });
        assert_eq!(
            evaluate_config(&config, "anything"),
            Err("模板匹配测试尚未接入".to_string())
        );
    }

    #[test]
    fn converts_colon_separated_player_coordinates() {
        assert_eq!(
            PlayerCoordinateProcessor.convert("333:333"),
            Ok(MapPoint::new(333, 333))
        );
    }

    #[test]
    fn converts_full_width_colon_and_surrounding_spaces() {
        assert_eq!(
            PlayerCoordinateProcessor.convert(" 333 ： 337 "),
            Ok(MapPoint::new(333, 337))
        );
    }

    #[test]
    fn truncates_four_digit_coordinate_components_to_first_three_digits() {
        assert_eq!(
            PlayerCoordinateProcessor.convert("129:1682"),
            Ok(MapPoint::new(129, 168))
        );
        assert_eq!(
            PlayerCoordinateProcessor.convert("1682:158"),
            Ok(MapPoint::new(168, 158))
        );
        assert_eq!(
            PlayerCoordinateProcessor.convert("1682:1585"),
            Ok(MapPoint::new(168, 158))
        );
    }

    #[test]
    fn rejects_coordinate_text_without_xy_pair() {
        assert_eq!(
            PlayerCoordinateProcessor.convert("334337"),
            Err("人物坐标格式应为 X:Y，实际：334337".to_string())
        );
        assert_eq!(
            PlayerCoordinateProcessor.convert("坐标 333:333"),
            Err("人物坐标格式应为 X:Y，实际：坐标 333:333".to_string())
        );
    }
}
