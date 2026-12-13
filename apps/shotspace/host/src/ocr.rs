//! 临时 OCR 服务：坐标录制与模板识别测试。
//!
//! 截取命中窗口的指定 ROI，使用随包携带的 PP-OCRv6 模型识别文字。
//! 该服务不参与运行时识别调度。

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use image::{DynamicImage, ImageFormat};
use legend_coords::{BaseRect, CaptureGeometry, MapPoint, Region, player_coord_ocr_region};
use rusto::{
    DetectTextResult, ImageSource, InitializeConfig, OcrRunOptions, RustO, ensure_rten_registered,
};

/// OCR 读出的玩家坐标锚点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerAnchor {
    /// 人物所在的真实地图格。
    pub point: MapPoint,
    /// OCR 原始文本，便于错误提示与调试。
    pub raw_text: String,
}

/// 临时 OCR 服务；引擎首次调用时初始化并复用。
#[derive(Clone)]
pub struct OcrService {
    inner: Arc<OcrInner>,
}

struct OcrInner {
    det: PathBuf,
    rec: PathBuf,
    dict: PathBuf,
    engine: Mutex<Option<RustO>>,
}

impl OcrService {
    /// 使用随包模型路径创建服务。
    pub fn new(det: PathBuf, rec: PathBuf, dict: PathBuf) -> Self {
        Self {
            inner: Arc::new(OcrInner {
                det,
                rec,
                dict,
                engine: Mutex::new(None),
            }),
        }
    }

    /// 截取指定窗口并识别人物坐标。
    pub fn read_player_anchor(&self, handle: &str) -> Result<PlayerAnchor, String> {
        let image = capture_window(handle)?;
        let geometry = CaptureGeometry::detect(image.width(), image.height());
        let region = player_coord_ocr_region(geometry);
        let text = self.recognize_region(&image, region)?;
        let point = parse_player_coordinate(&text).ok_or_else(|| {
            format!(
                "未识别人物坐标，请确认坐标条可见。OCR 文本：{}",
                text.trim()
            )
        })?;
        Ok(PlayerAnchor {
            point,
            raw_text: text,
        })
    }

    /// 截取指定窗口并识别 1024×768 基准 ROI 内的文字。
    pub fn read_region_text(&self, handle: &str, rect: BaseRect) -> Result<String, String> {
        let image = capture_window(handle)?;
        let geometry = CaptureGeometry::detect(image.width(), image.height());
        let region = geometry.roi_to_region(rect);
        self.recognize_region(&image, region)
    }

    fn recognize_region(&self, image: &image::RgbaImage, region: Region) -> Result<String, String> {
        let x = region.x.min(image.width().saturating_sub(1));
        let y = region.y.min(image.height().saturating_sub(1));
        let width = region.width.min(image.width().saturating_sub(x)).max(1);
        let height = region.height.min(image.height().saturating_sub(y)).max(1);
        let cropped = image::imageops::crop_imm(image, x, y, width, height).to_image();
        let enlarged = image::imageops::resize(
            &cropped,
            width.saturating_mul(2).max(2),
            height.saturating_mul(2).max(2),
            image::imageops::FilterType::Lanczos3,
        );
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(enlarged)
            .write_to(&mut encoded, ImageFormat::Png)
            .map_err(|error| format!("编码 OCR 图像失败：{error}"))?;
        self.recognize(encoded.into_inner())
    }

    fn recognize(&self, png: Vec<u8>) -> Result<String, String> {
        let mut guard = self
            .inner
            .engine
            .lock()
            .map_err(|_| "OCR 引擎锁不可用".to_string())?;
        if guard.is_none() {
            for path in [&self.inner.det, &self.inner.rec, &self.inner.dict] {
                if !path.exists() {
                    return Err(format!("OCR 模型缺失：{}", path.display()));
                }
            }
            ensure_rten_registered();
            let config = InitializeConfig::ppv6(
                self.inner.det.clone(),
                self.inner.rec.clone(),
                self.inner.dict.clone(),
            );
            *guard = Some(
                RustO::initialize(config).map_err(|error| format!("OCR 初始化失败：{error}"))?,
            );
        }
        let engine = guard
            .as_mut()
            .ok_or_else(|| "OCR 引擎未初始化".to_string())?;
        let result = engine
            .detect_text(
                &ImageSource::Bytes(png),
                &OcrRunOptions {
                    ..Default::default()
                },
            )
            .map_err(|error| format!("OCR 识别失败：{error}"))?;
        Ok(match result {
            DetectTextResult::Structured(lines) => lines
                .into_iter()
                .map(|line| line.text)
                .collect::<Vec<_>>()
                .join(" "),
            DetectTextResult::Spatial(text) => text,
        })
    }
}

fn capture_window(handle: &str) -> Result<image::RgbaImage, String> {
    let address = usize::from_str_radix(handle.trim_start_matches("0x"), 16)
        .map_err(|error| format!("窗口句柄无效：{error}"))?;
    let windows = xcap::Window::all().map_err(|error| format!("枚举窗口失败：{error}"))?;
    let window = windows
        .into_iter()
        .find(|window| window.id().ok() == Some(address as u32))
        .ok_or_else(|| "匹配窗口已关闭，请重新扫描".to_string())?;
    window
        .capture_image()
        .map_err(|error| format!("截取游戏窗口失败：{error}"))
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
    use super::*;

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

    #[test]
    fn bundled_models_initialize() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("ocr");
        let service = OcrService::new(
            root.join("ppocrv6_tiny_det.rten"),
            root.join("ppocrv6_tiny_rec.rten"),
            root.join("ppocrv6_dict.txt"),
        );
        let image = image::RgbaImage::from_pixel(120, 48, image::Rgba([255, 255, 255, 255]));
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut encoded, ImageFormat::Png)
            .unwrap();
        assert!(service.recognize(encoded.into_inner()).is_ok());
    }
}
