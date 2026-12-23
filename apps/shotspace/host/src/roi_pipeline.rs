//! ROI 识别管线：整窗截图 → 按 ROI 切分 → 并行识别。
//!
//! 每个 ROI 携带自己的 [`RoiRecognizer`] 实现：OCR 使用共享的
//! [`crate::ocr::OcrPool`]，模板匹配则使用各自的模板图与阈值。
//! 管线只负责切分与并行调度；解析与类型转换由 [`crate::recognition`] /
//! [`crate::plan`] 完成。

use std::collections::BTreeMap;

use image::{DynamicImage, RgbaImage};
use legend_coords::{BaseRect, CaptureGeometry};
use serde::Serialize;

use crate::plan::{ColorFallback, TemplateMatch};

/// 一个待识别区域：稳定标识 + 1024×768 基准矩形。
#[derive(Debug, Clone, PartialEq)]
pub struct RoiSpec {
    /// ROI 标识；回传结果时作为 Map 键。
    pub id: String,
    /// 1024×768 基准矩形。
    pub rect: BaseRect,
}

impl RoiSpec {
    /// 构造 ROI。
    pub fn new(id: impl Into<String>, rect: BaseRect) -> Self {
        Self {
            id: id.into(),
            rect,
        }
    }
}

/// 一次批量识别的结果：ROI 标识 → OCR 原始文本。
pub type OcrTexts = BTreeMap<String, String>;

/// OCR 文本识别抽象；生产环境由 [`crate::ocr::OcrPool`] 实现。
pub trait OcrText: Send + Sync {
    /// 识别一张 PNG 小图，返回合并后的纯文本。
    fn recognize_png(&self, png: Vec<u8>) -> Result<String, String>;
}

impl OcrText for crate::ocr::OcrPool {
    fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
        crate::ocr::OcrPool::recognize_png(self, png)
    }
}

/// 单个 ROI 的原始识别结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RawRecognition {
    /// OCR 原始文本。
    Text {
        /// OCR 合并后的文本。
        text: String,
    },
    /// 模板匹配等布尔识别结果。
    Boolean {
        /// 是否命中。
        matched: bool,
    },
}

impl RawRecognition {
    /// 文本结果；非文本返回 `None`。
    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            Self::Boolean { .. } => None,
        }
    }

    /// 布尔结果；非布尔返回 `None`。
    pub const fn matched(&self) -> Option<bool> {
        match self {
            Self::Boolean { matched } => Some(*matched),
            Self::Text { .. } => None,
        }
    }
}

/// ROI 识别抽象：OCR、模板匹配等各自实现。
pub trait RoiRecognizer: Send + Sync {
    /// 识别一张原始彩色 ROI 小图。
    fn recognize(&self, crop: &RgbaImage) -> Result<RawRecognition, String>;
}

/// 一个 ROI 识别任务：切分参数 + 该 ROI 使用的识别实现。
pub struct RoiTask {
    /// ROI 标识；结果 Map 的键。
    pub id: String,
    /// 1024×768 基准矩形。
    pub rect: BaseRect,
    /// 该 ROI 的识别实现。
    pub recognizer: Box<dyn RoiRecognizer>,
}

impl RoiTask {
    /// 构造识别任务。
    pub fn new(
        id: impl Into<String>,
        rect: BaseRect,
        recognizer: impl RoiRecognizer + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            rect,
            recognizer: Box::new(recognizer),
        }
    }
}

/// OCR 识别实现：逐 ROI 放大编码后交给共享 OCR 池。
pub struct OcrRecognizer<O: OcrText> {
    ocr: O,
    cache: Option<(crate::recognition_cache::RecognitionCache, String)>,
    contrast_enhanced: bool,
}

impl<O: OcrText> OcrRecognizer<O> {
    /// 包装一个 OCR 服务（通常是 [`crate::ocr::OcrPool`] 的克隆）。
    pub fn new(ocr: O) -> Self {
        Self {
            ocr,
            cache: None,
            contrast_enhanced: false,
        }
    }

    /// 带识别缓存的构造；相同像素再次识别时直接复用文本。
    pub fn with_cache(
        ocr: O,
        cache: crate::recognition_cache::RecognitionCache,
        key: impl Into<String>,
    ) -> Self {
        Self {
            ocr,
            cache: Some((cache, key.into())),
            contrast_enhanced: false,
        }
    }

    /// 识别前拉伸 RGB 对比度，避免浅色小字被 OCR 误读。
    pub fn with_contrast_enhancement(mut self) -> Self {
        self.contrast_enhanced = true;
        self
    }
}

fn stretch_contrast(image: &RgbaImage, low: u8, high: u8) -> RgbaImage {
    let span = u16::from(high - low).max(1);
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let pixel = image.get_pixel(x, y);
        let stretch = |channel: u8| -> u8 {
            if channel <= low {
                0
            } else if channel >= high {
                255
            } else {
                ((u16::from(channel - low) * 255) / span) as u8
            }
        };
        image::Rgba([
            stretch(pixel[0]),
            stretch(pixel[1]),
            stretch(pixel[2]),
            255,
        ])
    })
}

impl<O: OcrText> RoiRecognizer for OcrRecognizer<O> {
    fn recognize(&self, crop: &RgbaImage) -> Result<RawRecognition, String> {
        let fingerprint = self
            .cache
            .as_ref()
            .map(|_| crate::recognition_cache::image_fingerprint(crop));
        if let (Some((cache, key)), Some(fingerprint)) = (&self.cache, fingerprint)
            && let Some(text) = cache.get(key, fingerprint)
        {
            return Ok(RawRecognition::Text { text });
        }

        let png = if self.contrast_enhanced {
            encode_image(&stretch_contrast(crop, 90, 230))?
        } else {
            encode_image(crop)?
        };
        let text = self.ocr.recognize_png(png)?;
        if !text.trim().is_empty()
            && let (Some((cache, key)), Some(fingerprint)) = (&self.cache, fingerprint)
        {
            cache.put(key.clone(), fingerprint, text.clone());
        }
        Ok(RawRecognition::Text { text })
    }
}

/// 模板匹配实现：模板图与阈值随配置独立持有，不占用 OCR 池。
pub struct TemplateMatchRecognizer {
    template: RgbaImage,
    similarity_threshold: f32,
    color_fallback: Option<ColorFallback>,
}

impl TemplateMatchRecognizer {
    /// 用已加载的模板图构造识别器。
    pub fn new(
        template: RgbaImage,
        similarity_threshold: f32,
        color_fallback: Option<ColorFallback>,
    ) -> Result<Self, String> {
        if template.width() == 0 || template.height() == 0 {
            return Err("模板图为空".to_string());
        }
        if !(0.0..=1.0).contains(&similarity_threshold) {
            return Err("相似度阈值需在 0 到 1 之间".to_string());
        }
        if let Some(fallback) = &color_fallback {
            parse_hex_color(&fallback.target_color)?;
            if !(0.0..=1.0).contains(&fallback.min_pixel_ratio) {
                return Err("颜色命中比例需在 0 到 1 之间".to_string());
            }
        }
        Ok(Self {
            template,
            similarity_threshold,
            color_fallback,
        })
    }

    /// 用模板匹配配置与已加载的模板图构造识别器。
    pub fn from_config(template: RgbaImage, config: &TemplateMatch) -> Result<Self, String> {
        Self::new(
            template,
            config.similarity_threshold,
            config.color_fallback.clone(),
        )
    }

    /// 与模板图的相似度（0–1），用于测试面板展示。
    pub fn similarity(&self, crop: &RgbaImage) -> f32 {
        template_similarity(crop, &self.template)
    }

    /// 完整评估：模板相似度 + 颜色兜底，并给出命中来源。
    pub fn evaluate(&self, crop: &RgbaImage) -> TemplateMatchEvaluation {
        let similarity = template_similarity(crop, &self.template);
        if similarity >= self.similarity_threshold {
            return TemplateMatchEvaluation {
                matched: true,
                similarity,
                color_ratio: None,
                source: MatchSource::Similarity,
            };
        }
        if let Some(fallback) = &self.color_fallback {
            let ratio = color_ratio(crop, fallback);
            if ratio > 0.0 && ratio >= fallback.min_pixel_ratio {
                return TemplateMatchEvaluation {
                    matched: true,
                    similarity,
                    color_ratio: Some(ratio),
                    source: MatchSource::Color,
                };
            }
            return TemplateMatchEvaluation {
                matched: false,
                similarity,
                color_ratio: Some(ratio),
                source: MatchSource::None,
            };
        }
        TemplateMatchEvaluation {
            matched: false,
            similarity,
            color_ratio: None,
            source: MatchSource::None,
        }
    }
}

/// 模板匹配的命中来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchSource {
    /// 模板相似度达到阈值。
    Similarity,
    /// 相似度不足，但颜色兜底命中。
    Color,
    /// 两者都未命中。
    None,
}

impl MatchSource {
    /// 稳定的字符串标识。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Similarity => "similarity",
            Self::Color => "color",
            Self::None => "none",
        }
    }
}

/// 模板匹配的完整评估结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TemplateMatchEvaluation {
    /// 最终是否命中。
    pub matched: bool,
    /// 模板相似度（0–1）。
    pub similarity: f32,
    /// 颜色命中占比；未启用颜色兜底时为 `None`。
    pub color_ratio: Option<f32>,
    /// 命中来源。
    pub source: MatchSource,
}

impl RoiRecognizer for TemplateMatchRecognizer {
    fn recognize(&self, crop: &RgbaImage) -> Result<RawRecognition, String> {
        Ok(RawRecognition::Boolean {
            matched: self.evaluate(crop).matched,
        })
    }
}

fn template_similarity(crop: &RgbaImage, template: &RgbaImage) -> f32 {
    let resized;
    let template = if template.dimensions() == crop.dimensions() {
        template
    } else {
        resized = image::imageops::resize(
            template,
            crop.width(),
            crop.height(),
            image::imageops::FilterType::Triangle,
        );
        &resized
    };

    let mut difference = 0u64;
    for (left, right) in crop.pixels().zip(template.pixels()) {
        difference += u64::from(left[0].abs_diff(right[0]));
        difference += u64::from(left[1].abs_diff(right[1]));
        difference += u64::from(left[2].abs_diff(right[2]));
    }
    let maximum = u64::from(crop.width())
        .saturating_mul(u64::from(crop.height()))
        .saturating_mul(3)
        .saturating_mul(255);
    if maximum == 0 {
        0.0
    } else {
        1.0 - difference as f32 / maximum as f32
    }
}

fn color_ratio(crop: &RgbaImage, fallback: &ColorFallback) -> f32 {
    let Ok(target) = parse_hex_color(&fallback.target_color) else {
        return 0.0;
    };
    let total = u64::from(crop.width()) * u64::from(crop.height());
    if total == 0 {
        return 0.0;
    }
    let tolerance = i32::from(fallback.tolerance);
    let hits = crop
        .pixels()
        .filter(|pixel| {
            (0..3).all(|index| {
                (i32::from(pixel[index]) - i32::from(target[index])).abs() <= tolerance
            })
        })
        .count();
    hits as f32 / total as f32
}

fn parse_hex_color(value: &str) -> Result<[u8; 3], String> {
    let hex = value
        .strip_prefix('#')
        .ok_or_else(|| format!("颜色格式应为 #RRGGBB：{value}"))?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("颜色格式应为 #RRGGBB：{value}"));
    }
    Ok([
        u8::from_str_radix(&hex[0..2], 16).map_err(|_| value.to_string())?,
        u8::from_str_radix(&hex[2..4], 16).map_err(|_| value.to_string())?,
        u8::from_str_radix(&hex[4..6], 16).map_err(|_| value.to_string())?,
    ])
}

/// 预处理一张图像：转为灰度，降低背景色对 OCR 的干扰。
///
/// 管线在切分后对每个 ROI 小图调用；灰度转换使用 image 的优化实现，
/// 避免 debug 构建下逐像素循环带来的额外耗时。
pub fn preprocess(image: &RgbaImage) -> RgbaImage {
    let gray = DynamicImage::ImageRgba8(image.clone()).to_luma8();
    DynamicImage::ImageLuma8(gray).to_rgba8()
}

/// 切分出的原始 ROI 小图（尚未预处理）。
struct RoiCrop {
    id: String,
    image: RgbaImage,
}

fn crop_rois(
    image: &RgbaImage,
    geometry: CaptureGeometry,
    rois: &[RoiSpec],
) -> Result<Vec<RoiCrop>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut crops = Vec::with_capacity(rois.len());
    for roi in rois {
        if roi.rect.width <= 0.0 || roi.rect.height <= 0.0 {
            return Err(format!("ROI 尺寸无效：{}", roi.id));
        }
        if !seen.insert(roi.id.as_str()) {
            return Err(format!("ROI 标识重复：{}", roi.id));
        }
        let region = geometry.roi_to_region(roi.rect);
        crops.push(RoiCrop {
            id: roi.id.clone(),
            image: crop_region(image, region),
        });
    }
    Ok(crops)
}

fn crop_region(image: &RgbaImage, region: legend_coords::Region) -> RgbaImage {
    let x = region.x.min(image.width().saturating_sub(1));
    let y = region.y.min(image.height().saturating_sub(1));
    let width = region.width.min(image.width().saturating_sub(x)).max(1);
    let height = region.height.min(image.height().saturating_sub(y)).max(1);
    image::imageops::crop_imm(image, x, y, width, height).to_image()
}

/// 截取窗口并按基准矩形取一张 ROI 彩色小图。
pub fn capture_roi(handle: &str, rect: BaseRect) -> Result<RgbaImage, String> {
    let image = crate::capture::capture_window(handle)?;
    let geometry = CaptureGeometry::detect(image.width(), image.height());
    Ok(crop_region(&image, geometry.roi_to_region(rect)))
}

fn encode_image(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let region = legend_coords::Region::new(0, 0, image.width(), image.height());
    crate::capture::encode_region(image, region)
}

fn encode_crop(id: String, image: &RgbaImage) -> Result<PreparedRoi, String> {
    Ok(PreparedRoi {
        id,
        png: encode_image(image)?,
    })
}

/// 按 ROI 切分并放大编码，不做预处理（用于需要原始小图的场景）。
pub fn split_rois(
    image: &RgbaImage,
    geometry: CaptureGeometry,
    rois: &[RoiSpec],
) -> Result<Vec<PreparedRoi>, String> {
    crop_rois(image, geometry, rois)?
        .into_iter()
        .map(|crop| encode_crop(crop.id, &crop.image))
        .collect()
}

/// 按 ROI 切分，再逐个 ROI 灰度化、放大编码。
pub fn prepare_rois(
    image: &RgbaImage,
    geometry: CaptureGeometry,
    rois: &[RoiSpec],
) -> Result<Vec<PreparedRoi>, String> {
    crop_rois(image, geometry, rois)?
        .into_iter()
        .map(|crop| encode_crop(crop.id, &preprocess(&crop.image)))
        .collect()
}

/// 一次批量识别的结果：ROI 标识 → 原始识别结果。
pub type Recognitions = BTreeMap<String, RawRecognition>;

/// 按 ROI 切分，并把每个 ROI 交给它自己的识别实现并行处理。
pub fn recognize_tasks(image: &RgbaImage, tasks: &[RoiTask]) -> Result<Recognitions, String> {
    let (outputs, failures) = recognize_tasks_tolerant(image, tasks)?;
    if let Some(error) = failures.into_iter().next() {
        return Err(error);
    }
    Ok(outputs)
}

/// 与 [`recognize_tasks`] 相同，但单项识别失败不会丢弃同批次其他成功结果；
/// 返回成功结果与失败项错误列表，供调用方仅重试失败项。
pub fn recognize_tasks_tolerant(
    image: &RgbaImage,
    tasks: &[RoiTask],
) -> Result<(Recognitions, Vec<String>), String> {
    if tasks.is_empty() {
        return Ok((Recognitions::new(), Vec::new()));
    }

    let geometry = CaptureGeometry::detect(image.width(), image.height());
    let specs = tasks
        .iter()
        .map(|task| RoiSpec::new(task.id.clone(), task.rect))
        .collect::<Vec<_>>();
    let crops = crop_rois(image, geometry, &specs)?;

    std::thread::scope(|scope| {
        let handles = crops
            .into_iter()
            .zip(tasks)
            .map(|(crop, task)| {
                let recognizer = task.recognizer.as_ref();
                scope.spawn(move || (crop.id, recognizer.recognize(&crop.image)))
            })
            .collect::<Vec<_>>();

        let mut outputs = Recognitions::new();
        let mut failures = Vec::new();
        for handle in handles {
            match handle.join() {
                Ok((id, Ok(output))) => {
                    outputs.insert(id, output);
                }
                Ok((id, Err(error))) => failures.push(format!("{id} 识别失败：{error}")),
                Err(_) => failures.push("识别线程异常退出".to_string()),
            }
        }
        Ok((outputs, failures))
    })
}

/// 截取窗口并执行任务式识别；没有 ROI 时不截图。
pub fn capture_and_recognize_tasks(
    handle: &str,
    tasks: &[RoiTask],
) -> Result<Recognitions, String> {
    if tasks.is_empty() {
        return Ok(Recognitions::new());
    }
    let image = crate::capture::capture_window(handle)?;
    recognize_tasks(&image, tasks)
}

/// 已切分好的小图。
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRoi {
    /// ROI 标识。
    pub id: String,
    /// 放大后的 PNG 小图。
    pub png: Vec<u8>,
}

/// 对整张截图执行完整管线：按 ROI 切分 → 逐 ROI 灰度 → 并行 OCR。
pub fn recognize_image<O: OcrText + ?Sized>(
    ocr: &O,
    image: &RgbaImage,
    rois: &[RoiSpec],
) -> Result<OcrTexts, String> {
    if rois.is_empty() {
        return Ok(OcrTexts::new());
    }

    let geometry = CaptureGeometry::detect(image.width(), image.height());
    let prepared = prepare_rois(image, geometry, rois)?;

    std::thread::scope(|scope| {
        let handles = prepared
            .into_iter()
            .map(|roi| {
                let id = roi.id;
                let png = roi.png;
                scope.spawn(move || (id, ocr.recognize_png(png)))
            })
            .collect::<Vec<_>>();

        let mut texts = OcrTexts::new();
        for handle in handles {
            let (id, result) = handle.join().map_err(|_| "OCR 线程异常退出".to_string())?;
            let text = result.map_err(|error| format!("{id} 识别失败：{error}"))?;
            texts.insert(id, text);
        }
        Ok(texts)
    })
}

/// 截取窗口并执行完整管线；没有 ROI 时不截图。
pub fn capture_and_recognize<O: OcrText + ?Sized>(
    handle: &str,
    rois: &[RoiSpec],
    ocr: &O,
) -> Result<OcrTexts, String> {
    if rois.is_empty() {
        return Ok(OcrTexts::new());
    }
    let image = crate::capture::capture_window(handle)?;
    recognize_image(ocr, &image, rois)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};

    use image::Rgba;

    use super::*;

    fn identity_geometry() -> CaptureGeometry {
        CaptureGeometry {
            image_width: 1024,
            image_height: 768,
            internal_width: 1024,
            internal_height: 768,
            scale: 1.0,
            canvas_top: 0,
        }
    }

    fn white_image() -> RgbaImage {
        RgbaImage::from_pixel(1024, 768, Rgba([255, 255, 255, 255]))
    }

    fn roi(id: &str, x: f32, y: f32, width: f32, height: f32) -> RoiSpec {
        RoiSpec::new(id, BaseRect::new(x, y, width, height))
    }

    fn png_size(png: &[u8]) -> (u32, u32) {
        image::load_from_memory(png)
            .expect("应能解码 PNG")
            .to_rgba8()
            .dimensions()
    }

    #[test]
    fn preprocess_converts_to_srgb_grayscale() {
        let image = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]));

        let output = preprocess(&image);

        assert_eq!(output.get_pixel(0, 0).0, [54, 54, 54, 255]);
    }

    #[test]
    fn preprocess_keeps_a_uniform_area_unchanged() {
        let image = RgbaImage::from_pixel(2, 2, Rgba([120, 120, 120, 255]));

        let output = preprocess(&image);

        for pixel in output.pixels() {
            assert_eq!(pixel.0, [120, 120, 120, 255]);
        }
    }

    #[test]
    fn split_rois_crops_and_enlarges_each_region() {
        let mut image = white_image();
        for y in 0..20 {
            for x in 0..20 {
                image.put_pixel(x, y, Rgba([255, 0, 0, 255]));
            }
        }

        let prepared = split_rois(
            &image,
            identity_geometry(),
            &[
                roi("left", 0.0, 0.0, 10.0, 10.0),
                roi("wide", 20.0, 0.0, 30.0, 5.0),
            ],
        )
        .expect("切分应成功");

        assert_eq!(prepared.len(), 2);
        assert_eq!(prepared[0].id, "left");
        assert_eq!(png_size(&prepared[0].png), (20, 20));
        assert_eq!(prepared[1].id, "wide");
        assert_eq!(png_size(&prepared[1].png), (60, 10));
        let first = image::load_from_memory(&prepared[0].png)
            .expect("应能解码 PNG")
            .to_rgba8();
        assert_eq!(first.get_pixel(0, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn split_rois_rejects_duplicate_ids() {
        let result = split_rois(
            &white_image(),
            identity_geometry(),
            &[
                roi("hp", 0.0, 0.0, 10.0, 10.0),
                roi("hp", 20.0, 0.0, 10.0, 10.0),
            ],
        );

        assert_eq!(result, Err("ROI 标识重复：hp".to_string()));
    }

    #[test]
    fn split_rois_rejects_empty_rectangles() {
        let result = split_rois(
            &white_image(),
            identity_geometry(),
            &[roi("hp", 0.0, 0.0, 0.0, 10.0)],
        );

        assert_eq!(result, Err("ROI 尺寸无效：hp".to_string()));
    }

    #[test]
    fn prepare_rois_grayscales_each_crop() {
        let mut image = white_image();
        for y in 0..10 {
            for x in 0..10 {
                image.put_pixel(x, y, Rgba([255, 0, 0, 255]));
                image.put_pixel(x + 20, y, Rgba([0, 0, 255, 255]));
            }
        }

        let prepared = prepare_rois(
            &image,
            identity_geometry(),
            &[
                roi("red", 0.0, 0.0, 10.0, 10.0),
                roi("blue", 20.0, 0.0, 10.0, 10.0),
            ],
        )
        .expect("预处理应成功");

        for item in prepared {
            let crop = image::load_from_memory(&item.png)
                .expect("应能解码 PNG")
                .to_rgba8();
            assert!(
                crop.pixels()
                    .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]),
                "{} 应为灰度图",
                item.id
            );
        }
    }

    struct SizeOcr;

    impl OcrText for SizeOcr {
        fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
            let (width, height) = png_size(&png);
            Ok(format!("{width}x{height}"))
        }
    }

    #[test]
    fn recognize_image_keys_results_by_roi_id() {
        let texts = recognize_image(
            &SizeOcr,
            &white_image(),
            &[
                roi("small", 0.0, 0.0, 10.0, 10.0),
                roi("wide", 20.0, 0.0, 30.0, 5.0),
            ],
        )
        .expect("识别应成功");

        assert_eq!(texts.get("small"), Some(&"20x20".to_string()));
        assert_eq!(texts.get("wide"), Some(&"60x10".to_string()));
    }

    #[test]
    fn recognize_image_does_nothing_for_an_empty_roi_list() {
        let texts = recognize_image(&SizeOcr, &white_image(), &[]).expect("空批次应成功");

        assert!(texts.is_empty());
    }

    struct ParallelProbe {
        started: Mutex<usize>,
        released: Condvar,
        timed_out: AtomicBool,
    }

    impl OcrText for ParallelProbe {
        fn recognize_png(&self, _png: Vec<u8>) -> Result<String, String> {
            let mut started = self.started.lock().expect("锁可用");
            *started += 1;
            self.released.notify_all();
            let deadline = Instant::now() + Duration::from_millis(1_500);
            while *started < 2 {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    self.timed_out.store(true, Ordering::SeqCst);
                    break;
                }
                let (guard, _) = self
                    .released
                    .wait_timeout(started, remaining)
                    .expect("等待可用");
                started = guard;
            }
            Ok("ok".to_string())
        }
    }

    #[test]
    fn recognize_image_runs_roi_ocr_in_parallel() {
        let probe = ParallelProbe {
            started: Mutex::new(0),
            released: Condvar::new(),
            timed_out: AtomicBool::new(false),
        };

        let texts = recognize_image(
            &probe,
            &white_image(),
            &[
                roi("a", 0.0, 0.0, 10.0, 10.0),
                roi("b", 20.0, 0.0, 10.0, 10.0),
            ],
        )
        .expect("识别应成功");

        assert_eq!(texts.len(), 2);
        assert!(
            !probe.timed_out.load(Ordering::SeqCst),
            "多个 ROI 应并行 OCR"
        );
    }

    struct FixedRecognizer(RawRecognition);

    impl RoiRecognizer for FixedRecognizer {
        fn recognize(&self, _crop: &RgbaImage) -> Result<RawRecognition, String> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn recognize_tasks_dispatches_each_roi_to_its_own_recognizer() {
        let tasks = [
            RoiTask::new(
                "text",
                BaseRect::new(0.0, 0.0, 10.0, 10.0),
                FixedRecognizer(RawRecognition::Text { text: "ocr".into() }),
            ),
            RoiTask::new(
                "flag",
                BaseRect::new(20.0, 0.0, 10.0, 10.0),
                FixedRecognizer(RawRecognition::Boolean { matched: true }),
            ),
        ];

        let outputs = recognize_tasks(&white_image(), &tasks).expect("识别应成功");

        assert_eq!(
            outputs.get("text"),
            Some(&RawRecognition::Text { text: "ocr".into() })
        );
        assert_eq!(
            outputs.get("flag"),
            Some(&RawRecognition::Boolean { matched: true })
        );
    }

    #[test]
    fn ocr_recognizer_returns_text_output() {
        let tasks = [RoiTask::new(
            "a",
            BaseRect::new(0.0, 0.0, 10.0, 10.0),
            OcrRecognizer::new(SizeOcr),
        )];

        let outputs = recognize_tasks(&white_image(), &tasks).expect("识别应成功");

        assert_eq!(
            outputs.get("a"),
            Some(&RawRecognition::Text {
                text: "20x20".into()
            })
        );
    }

    #[derive(Clone)]
    struct CountingOcr {
        calls: Arc<AtomicUsize>,
    }

    impl OcrText for CountingOcr {
        fn recognize_png(&self, _png: Vec<u8>) -> Result<String, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok("138".into())
        }
    }

    #[test]
    fn ocr_recognizer_reuses_cached_text_for_unchanged_pixels() {
        let calls = Arc::new(AtomicUsize::new(0));
        let recognizer = OcrRecognizer::with_cache(
            CountingOcr {
                calls: calls.clone(),
            },
            crate::recognition_cache::RecognitionCache::default(),
            "plan:template:window:characterPosition",
        );
        let crop = solid_image([30, 40, 50, 255]);

        let first = recognizer.recognize(&crop).expect("首次识别");
        let second = recognizer.recognize(&crop).expect("缓存命中");
        assert_eq!(first, second);
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let changed = solid_image([30, 40, 51, 255]);
        recognizer.recognize(&changed).expect("像素变化后重新识别");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[derive(Clone)]
    struct ScriptedTextOcr {
        responses: Arc<Mutex<Vec<String>>>,
        calls: Arc<AtomicUsize>,
    }

    impl OcrText for ScriptedTextOcr {
        fn recognize_png(&self, _png: Vec<u8>) -> Result<String, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mut responses = self.responses.lock().expect("锁可用");
            if responses.is_empty() {
                Ok(String::new())
            } else {
                Ok(responses.remove(0))
            }
        }
    }

    #[derive(Clone)]
    struct PixelInspectOcr;

    impl OcrText for PixelInspectOcr {
        fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
            let image = image::load_from_memory(&png)
                .map_err(|error| error.to_string())?
                .to_rgba8();
            let pixel = image.get_pixel(image.width() / 2, image.height() / 2);
            Ok(format!("{},{}", pixel[0], pixel[1]))
        }
    }

    #[test]
    fn ocr_recognizer_keeps_color_channels_for_recognition() {
        let recognizer = OcrRecognizer::new(PixelInspectOcr);
        let crop = solid_image([200, 100, 20, 255]);

        let result = recognizer.recognize(&crop).expect("识别应成功");

        assert_eq!(
            result,
            RawRecognition::Text {
                text: "200,100".into()
            },
            "OCR 应接收彩色图像，灰度化会让彩色文字与背景混在一起"
        );
    }

    #[test]
    fn ocr_recognizer_does_not_cache_blank_results() {
        let calls = Arc::new(AtomicUsize::new(0));
        let recognizer = OcrRecognizer::with_cache(
            ScriptedTextOcr {
                responses: Arc::new(Mutex::new(vec![String::new(), "138".into()])),
                calls: calls.clone(),
            },
            crate::recognition_cache::RecognitionCache::default(),
            "player-anchor:plan:template:window:coordinate",
        );
        let crop = solid_image([30, 40, 50, 255]);

        let first = recognizer.recognize(&crop).expect("首次识别");
        let second = recognizer
            .recognize(&crop)
            .expect("空结果不缓存，应重新识别");
        assert_eq!(
            first,
            RawRecognition::Text {
                text: String::new()
            }
        );
        assert_eq!(second, RawRecognition::Text { text: "138".into() });
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    fn solid_image(color: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(4, 4, Rgba(color))
    }

    #[test]
    fn template_match_recognizer_matches_an_identical_crop() {
        let template = solid_image([10, 200, 30, 255]);
        let recognizer =
            TemplateMatchRecognizer::new(template.clone(), 0.95, None).expect("模板配置有效");

        assert_eq!(
            recognizer.recognize(&template),
            Ok(RawRecognition::Boolean { matched: true })
        );
        let evaluation = recognizer.evaluate(&template);
        assert!(evaluation.matched);
        assert_eq!(evaluation.source, MatchSource::Similarity);
        assert_eq!(evaluation.color_ratio, None);
    }

    #[test]
    fn template_match_recognizer_rejects_a_different_crop() {
        let recognizer = TemplateMatchRecognizer::new(solid_image([0, 0, 0, 255]), 0.95, None)
            .expect("模板配置有效");

        assert_eq!(
            recognizer.recognize(&solid_image([255, 255, 255, 255])),
            Ok(RawRecognition::Boolean { matched: false })
        );
        let evaluation = recognizer.evaluate(&solid_image([255, 255, 255, 255]));
        assert!(!evaluation.matched);
        assert_eq!(evaluation.source, MatchSource::None);
        assert_eq!(evaluation.color_ratio, None);
    }

    #[test]
    fn template_match_recognizer_uses_color_fallback() {
        let recognizer = TemplateMatchRecognizer::new(
            solid_image([0, 0, 0, 255]),
            0.99,
            Some(ColorFallback {
                target_color: "#C80A0A".into(),
                tolerance: 0,
                min_pixel_ratio: 0.5,
            }),
        )
        .expect("模板配置有效");
        let crop = solid_image([200, 10, 10, 255]);

        assert_eq!(
            recognizer.recognize(&crop),
            Ok(RawRecognition::Boolean { matched: true })
        );
        let evaluation = recognizer.evaluate(&crop);
        assert!(evaluation.matched);
        assert_eq!(evaluation.source, MatchSource::Color);
        assert_eq!(evaluation.color_ratio, Some(1.0));
    }

    #[test]
    fn color_fallback_respects_minimum_pixel_ratio() {
        let recognizer = TemplateMatchRecognizer::new(
            solid_image([0, 200, 0, 255]),
            0.99,
            Some(ColorFallback {
                target_color: "#C80A0A".into(),
                tolerance: 0,
                min_pixel_ratio: 0.5,
            }),
        )
        .expect("模板配置有效");
        let mut crop = RgbaImage::from_pixel(100, 100, Rgba([0, 0, 0, 255]));
        crop.put_pixel(50, 50, Rgba([200, 10, 10, 255]));

        let evaluation = recognizer.evaluate(&crop);

        assert!(!evaluation.matched);
        assert_eq!(evaluation.source, MatchSource::None);
        assert_eq!(evaluation.color_ratio, Some(0.0001));
    }
}
