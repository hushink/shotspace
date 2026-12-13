//! OCR 识别管线：整窗截图 → 图像预处理 → 按 ROI 切分 → 并行 OCR → 原始文本 Map。
//!
//! 管线只负责取得每个 ROI 的 OCR 原始文本；解析与类型转换由
//! [`crate::recognition`] / [`crate::plan`] 完成。OCR 引擎仍由
//! [`crate::ocr::OcrPool`] 统一分配和回收。

use std::collections::BTreeMap;

use image::RgbaImage;
use legend_coords::{BaseRect, CaptureGeometry};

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
pub trait OcrText: Sync {
    /// 识别一张 PNG 小图，返回合并后的纯文本。
    fn recognize_png(&self, png: Vec<u8>) -> Result<String, String>;
}

impl OcrText for crate::ocr::OcrPool {
    fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
        crate::ocr::OcrPool::recognize_png(self, png)
    }
}

/// 预处理整张截图：灰度化 + 对比度拉伸。
///
/// 先整图处理再按 ROI 切分，避免同一帧内各 ROI 的灰度/对比度基准不一致。
pub fn preprocess(image: &RgbaImage) -> RgbaImage {
    let (width, height) = image.dimensions();
    let mut output = image.clone();
    if width == 0 || height == 0 {
        return output;
    }

    let mut luma = Vec::with_capacity((width * height) as usize);
    let mut minimum = u8::MAX;
    let mut maximum = u8::MIN;
    for pixel in image.as_raw().chunks_exact(4) {
        let value = grayscale_value(pixel[0], pixel[1], pixel[2]);
        minimum = minimum.min(value);
        maximum = maximum.max(value);
        luma.push(value);
    }

    let span = u32::from(maximum.saturating_sub(minimum));
    let buffer = output.as_mut();
    for (index, value) in luma.into_iter().enumerate() {
        let stretched = if span == 0 {
            value
        } else {
            ((u32::from(value - minimum) * 255 + span / 2) / span) as u8
        };
        let offset = index * 4;
        buffer[offset] = stretched;
        buffer[offset + 1] = stretched;
        buffer[offset + 2] = stretched;
    }
    output
}

/// BT.601 整数灰度：与浮点权重结果一致，debug 构建下明显更快。
fn grayscale_value(red: u8, green: u8, blue: u8) -> u8 {
    ((19_595 * u32::from(red) + 38_470 * u32::from(green) + 7_471 * u32::from(blue) + 32_768) >> 16)
        as u8
}

/// 在预处理后的截图上按 ROI 切分，返回放大的 PNG 小图。
pub fn split_rois(
    image: &RgbaImage,
    geometry: CaptureGeometry,
    rois: &[RoiSpec],
) -> Result<Vec<PreparedRoi>, String> {
    let mut seen = std::collections::HashSet::new();
    let mut prepared = Vec::with_capacity(rois.len());
    for roi in rois {
        if roi.rect.width <= 0.0 || roi.rect.height <= 0.0 {
            return Err(format!("ROI 尺寸无效：{}", roi.id));
        }
        if !seen.insert(roi.id.as_str()) {
            return Err(format!("ROI 标识重复：{}", roi.id));
        }
        let region = geometry.roi_to_region(roi.rect);
        let png = crate::capture::encode_region(image, region)?;
        prepared.push(PreparedRoi {
            id: roi.id.clone(),
            png,
        });
    }
    Ok(prepared)
}

/// 已切分好的小图。
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRoi {
    /// ROI 标识。
    pub id: String,
    /// 放大后的 PNG 小图。
    pub png: Vec<u8>,
}

/// 对整张截图执行完整管线：预处理 → 切分 → 并行 OCR。
pub fn recognize_image<O: OcrText + ?Sized>(
    ocr: &O,
    image: &RgbaImage,
    rois: &[RoiSpec],
) -> Result<OcrTexts, String> {
    if rois.is_empty() {
        return Ok(OcrTexts::new());
    }

    let preprocessed = preprocess(image);
    let geometry = CaptureGeometry::detect(image.width(), image.height());
    let prepared = split_rois(&preprocessed, geometry, rois)?;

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
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Condvar, Mutex};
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
    fn preprocess_converts_color_to_grayscale() {
        let image = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255]));
        let output = preprocess(&image);

        assert_eq!(output.get_pixel(0, 0).0, [76, 76, 76, 255]);
    }

    #[test]
    fn preprocess_stretches_low_contrast_pixels() {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, Rgba([50, 50, 50, 255]));
        image.put_pixel(1, 0, Rgba([150, 150, 150, 255]));

        let output = preprocess(&image);

        assert_eq!(output.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(output.get_pixel(1, 0).0, [255, 255, 255, 255]);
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
}
