//! 窗口截图与 ROI 裁剪；不涉及 OCR、解析或识别项。
//!
//! 输出统一为 PNG 字节，交给 `ocr::OcrPool` 或其它识别器。

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, RgbaImage};
use legend_coords::{BaseRect, CaptureGeometry, Region, UiRoi};

/// 截取指定窗口的原始图像。
pub fn capture_window(handle: &str) -> Result<RgbaImage, String> {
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

/// 截取窗口并裁剪 1024×768 基准 ROI。
pub fn capture_base_roi(handle: &str, rect: BaseRect) -> Result<Vec<u8>, String> {
    let image = capture_window(handle)?;
    let geometry = CaptureGeometry::detect(image.width(), image.height());
    encode_region(&image, geometry.roi_to_region(rect))
}

/// 截取窗口并裁剪内置 UI 固定区域。
pub fn capture_ui_roi(handle: &str, roi: UiRoi) -> Result<Vec<u8>, String> {
    let image = capture_window(handle)?;
    let geometry = CaptureGeometry::detect(image.width(), image.height());
    encode_region(&image, roi.region(geometry))
}

/// 裁剪截图像素区域，放大后编码为 PNG。
pub fn encode_region(image: &RgbaImage, region: Region) -> Result<Vec<u8>, String> {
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
    Ok(encoded.into_inner())
}
