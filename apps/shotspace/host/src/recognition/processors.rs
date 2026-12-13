//! 识别处理器：按识别项 + 识别方式组合截图、OCR 与解析。
//!
//! OCR 池只提供文字识别能力；本模块决定截取哪个 ROI、如何解析。

use legend_coords::{BaseRect, CaptureGeometry, MapPoint, player_coord_ocr_region};
use serde::Serialize;

use crate::ocr::OcrPool;
use crate::plan::{BooleanRecognitionMethod, RecognitionConfig, Rect};

use super::capture;

/// 默认 OCR 池容量；识别测试与坐标录制共用。
pub const DEFAULT_OCR_POOL_SIZE: usize = 2;

/// OCR 读出的玩家坐标锚点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerAnchor {
    /// 人物所在的真实地图格。
    pub point: MapPoint,
    /// OCR 原始文本，便于错误提示与调试。
    pub raw_text: String,
}

/// 模板配置页的识别测试结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecognitionOutcome {
    /// OCR 原始文本。
    pub raw_text: String,
    /// 按当前解析方式得到的显示值。
    pub value: String,
    /// 布尔项的判定结果；数值 / 文本为 `None`。
    pub matched: Option<bool>,
}

/// 配置页测试识别：按配置 ROI 截图、OCR，再按解析规则求值。
#[derive(Clone)]
pub struct ConfiguredItemProcessor {
    ocr: OcrPool,
}

impl ConfiguredItemProcessor {
    /// 使用共享 OCR 池创建处理器。
    pub const fn new(ocr: OcrPool) -> Self {
        Self { ocr }
    }

    /// 只对指定 ROI 做 OCR，返回原始文本；不解析识别项。
    pub fn read_text(&self, handle: &str, roi: Rect) -> Result<String, String> {
        if roi.width == 0 || roi.height == 0 {
            return Err("ROI 不能为空".to_string());
        }
        let image = capture::capture_window(handle)?;
        let geometry = CaptureGeometry::detect(image.width(), image.height());
        let region = geometry.roi_to_region(BaseRect::new(
            roi.x as f32,
            roi.y as f32,
            roi.width as f32,
            roi.height as f32,
        ));
        let png = capture::encode_region(&image, region)?;
        self.ocr.recognize_png(png)
    }

    /// 识别并解析指定窗口的配置 ROI。
    pub fn recognize(
        &self,
        handle: &str,
        config: &RecognitionConfig,
    ) -> Result<RecognitionOutcome, String> {
        config.validate().map_err(|error| error.to_string())?;
        let raw_text = self.read_text(handle, config.roi())?;
        evaluate_config(config, &raw_text)
    }
}

/// 用识别配置解析一段 OCR 文本；不涉及截图或 OCR。
pub fn evaluate_config(
    config: &RecognitionConfig,
    text: &str,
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
    let value = crate::plan::evaluate(config, text).map_err(|error| error.to_string())?;
    Ok(RecognitionOutcome {
        raw_text: text.to_string(),
        value: value.display(),
        matched: value.boolean(),
    })
}

/// 步骤坐标录制：识别人物坐标条。
#[derive(Clone)]
pub struct PlayerCoordinateProcessor {
    ocr: OcrPool,
}

impl PlayerCoordinateProcessor {
    /// 使用共享 OCR 池创建处理器。
    pub const fn new(ocr: OcrPool) -> Self {
        Self { ocr }
    }

    /// 读取指定窗口的人物坐标锚点。
    pub fn recognize(&self, handle: &str) -> Result<PlayerAnchor, String> {
        let image = capture::capture_window(handle)?;
        let geometry = CaptureGeometry::detect(image.width(), image.height());
        let region = player_coord_ocr_region(geometry);
        let png = capture::encode_region(&image, region)?;
        let raw_text = self.ocr.recognize_png(png)?;
        let point = parse_player_coordinate(&raw_text).ok_or_else(|| {
            format!(
                "未识别人物坐标，请确认坐标条可见。OCR 文本：{}",
                raw_text.trim()
            )
        })?;
        Ok(PlayerAnchor { point, raw_text })
    }
}

/// 配置页使用的识别处理器集合；共享同一个 OCR 池。
#[derive(Clone)]
pub struct RecognitionService {
    player_coordinate: PlayerCoordinateProcessor,
    configured_item: ConfiguredItemProcessor,
}

impl RecognitionService {
    /// 用随包模型路径创建默认容量的处理器集合。
    pub fn new(det: std::path::PathBuf, rec: std::path::PathBuf, dict: std::path::PathBuf) -> Self {
        Self::with_capacity(det, rec, dict, DEFAULT_OCR_POOL_SIZE)
    }

    /// 用指定 OCR 池容量创建处理器集合。
    pub fn with_capacity(
        det: std::path::PathBuf,
        rec: std::path::PathBuf,
        dict: std::path::PathBuf,
        capacity: usize,
    ) -> Self {
        let pool = OcrPool::new(det, rec, dict, capacity);
        Self {
            player_coordinate: PlayerCoordinateProcessor::new(pool.clone()),
            configured_item: ConfiguredItemProcessor::new(pool),
        }
    }

    /// 人物坐标处理器。
    pub const fn player_coordinate(&self) -> &PlayerCoordinateProcessor {
        &self.player_coordinate
    }

    /// 配置识别测试处理器。
    pub const fn configured_item(&self) -> &ConfiguredItemProcessor {
        &self.configured_item
    }
}

fn parse_player_coordinate(text: &str) -> Option<MapPoint> {
    let numbers: Vec<u32> = text
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u32>().ok())
        .collect();
    if numbers.len() >= 2 {
        let x = numbers[numbers.len() - 2];
        let y = numbers[numbers.len() - 1];
        return Some(MapPoint::new(x, y));
    }
    let digits: String = text
        .chars()
        .filter(|character| character.is_ascii_digit())
        .collect();
    let (x, y) = match digits.len() {
        6 => (&digits[..3], &digits[3..]),
        8 => (&digits[..4], &digits[4..]),
        _ => return None,
    };
    Some(MapPoint::new(x.parse().ok()?, y.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use crate::plan::{TextParseRule, TextRecognition};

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

        assert_eq!(
            evaluate_config(&config, "盟重省 133:172")
                .expect("中文正则应可解析")
                .value,
            "盟重省"
        );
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
    fn rejects_an_empty_roi_before_capturing() {
        let processor = ConfiguredItemProcessor::new(OcrPool::new(
            "det.rten".into(),
            "rec.rten".into(),
            "dict.txt".into(),
            1,
        ));
        assert_eq!(
            processor.read_text(
                "0x1",
                Rect {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 10,
                }
            ),
            Err("ROI 不能为空".to_string())
        );
    }

    #[test]
    fn parses_colon_separated_player_coordinates() {
        assert_eq!(
            parse_player_coordinate("坐标 333:333"),
            Some(MapPoint::new(333, 333))
        );
    }

    #[test]
    fn parses_concatenated_player_coordinates() {
        assert_eq!(
            parse_player_coordinate("334337"),
            Some(MapPoint::new(334, 337))
        );
    }
}
