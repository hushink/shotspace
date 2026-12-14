//! 窗口截图与 ROI 裁剪；不涉及 OCR、解析或识别项。
//!
//! 输出统一为 PNG 字节，交给 `ocr::OcrPool` 或其它识别器。

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, RgbaImage};
use legend_coords::Region;

fn parse_handle(handle: &str) -> Result<usize, String> {
    usize::from_str_radix(handle.trim_start_matches("0x"), 16)
        .map_err(|error| format!("窗口句柄无效：{error}"))
}

fn capture_with_xcap(address: usize) -> Result<RgbaImage, String> {
    let windows = xcap::Window::all().map_err(|error| format!("枚举窗口失败：{error}"))?;
    let window = windows
        .into_iter()
        .find(|window| window.id().ok() == Some(address as u32))
        .ok_or_else(|| "匹配窗口已关闭，请重新扫描".to_string())?;
    window
        .capture_image()
        .map_err(|error| format!("截取游戏窗口失败：{error}"))
}

/// 截取指定窗口的原始图像。
pub fn capture_window(handle: &str) -> Result<RgbaImage, String> {
    let address = parse_handle(handle)?;
    #[cfg(windows)]
    if let Ok(image) = crate::persistent_capture::capture_window(address) {
        return Ok(image);
    }
    capture_with_xcap(address)
}

/// 绕过持久 WGC 缓存直接截取一帧，用于录制 OCR 重试时避免复用旧帧/坏帧。
pub fn capture_window_fresh(handle: &str) -> Result<RgbaImage, String> {
    let address = parse_handle(handle)?;
    capture_with_xcap(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_capture_rejects_invalid_handle() {
        let error = capture_window_fresh("not-a-handle").expect_err("无效句柄应失败");
        assert!(error.contains("窗口句柄无效"));
    }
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
