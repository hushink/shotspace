//! OCR 识别管线：整窗截图 → 按 ROI 切分 → 逐 ROI 灰度 → 并行 OCR → 原始文本 Map。
//!
//! 管线只负责取得每个 ROI 的 OCR 原始文本；解析与类型转换由
//! [`crate::recognition`] / [`crate::plan`] 完成。OCR 引擎仍由
//! [`crate::ocr::OcrPool`] 统一分配和回收。

use std::collections::BTreeMap;

use image::{DynamicImage, RgbaImage};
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
        let x = region.x.min(image.width().saturating_sub(1));
        let y = region.y.min(image.height().saturating_sub(1));
        let width = region.width.min(image.width().saturating_sub(x)).max(1);
        let height = region.height.min(image.height().saturating_sub(y)).max(1);
        crops.push(RoiCrop {
            id: roi.id.clone(),
            image: image::imageops::crop_imm(image, x, y, width, height).to_image(),
        });
    }
    Ok(crops)
}

fn encode_crop(id: String, image: &RgbaImage) -> Result<PreparedRoi, String> {
    let region = legend_coords::Region::new(0, 0, image.width(), image.height());
    Ok(PreparedRoi {
        id,
        png: crate::capture::encode_region(image, region)?,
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
}
