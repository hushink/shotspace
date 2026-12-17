//! WGC 无法捕获部分旧游戏窗口时，使用 Win32 GDI 截取客户区。

use std::{ffi::c_void, mem};

use image::RgbaImage;
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
    },
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    UI::WindowsAndMessaging::{GetClientRect, IsIconic, IsWindow},
};

pub fn capture_window(address: usize) -> Result<RgbaImage, String> {
    let hwnd = HWND(address as *mut c_void);
    if address == 0 || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err("游戏窗口已关闭".into());
    }
    if unsafe { IsIconic(hwnd) }.as_bool() {
        return Err("游戏窗口已最小化".into());
    }
    let mut rect = Default::default();
    unsafe { GetClientRect(hwnd, &mut rect) }
        .map_err(|error| format!("读取游戏窗口客户区失败：{error}"))?;
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let bytes = i64::from(width) * i64::from(height) * 4;
    if width <= 0 || height <= 0 || bytes > 256 * 1024 * 1024 {
        return Err(format!("游戏窗口客户区尺寸无效：{width}×{height}"));
    }

    // PrintWindow 由目标窗口绘制客户区，窗口被主界面遮挡时仍可工作。
    // 对不响应 PrintWindow 的旧程序再尝试从其客户区 DC 复制。
    unsafe {
        let source = GetDC(Some(hwnd));
        if source.0.is_null() {
            return Err(format!(
                "获取游戏窗口 DC 失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        let memory = CreateCompatibleDC(Some(source));
        if memory.0.is_null() {
            ReleaseDC(Some(hwnd), source);
            return Err(format!(
                "创建截图 DC 失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        let bitmap = CreateCompatibleBitmap(source, width, height);
        if bitmap.0.is_null() {
            let _ = DeleteDC(memory);
            ReleaseDC(Some(hwnd), source);
            return Err(format!(
                "创建截图位图失败：{}",
                std::io::Error::last_os_error()
            ));
        }
        let previous = SelectObject(memory, bitmap.into());
        let result = (|| {
            if previous.0.is_null() {
                return Err("选择截图位图失败".to_string());
            }
            let printed = PrintWindow(hwnd, memory, PRINT_WINDOW_FLAGS(3)).as_bool()
                || PrintWindow(hwnd, memory, PRINT_WINDOW_FLAGS(1)).as_bool();
            if !printed {
                BitBlt(memory, 0, 0, width, height, Some(source), 0, 0, SRCCOPY)
                    .map_err(|error| format!("复制游戏窗口客户区失败：{error}"))?;
            }
            SelectObject(memory, previous);
            let mut pixels = vec![0u8; bytes as usize];
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: bytes as u32,
                    ..Default::default()
                },
                ..Default::default()
            };
            if GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            ) != height
            {
                return Err(format!(
                    "读取截图位图失败：{}",
                    std::io::Error::last_os_error()
                ));
            }
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
                pixel[3] = 255;
            }
            RgbaImage::from_raw(width as u32, height as u32, pixels)
                .ok_or_else(|| "截图像素尺寸无效".to_string())
        })();
        if !previous.0.is_null() {
            // 成功读取时已经恢复；失败时仍需恢复，确保位图可以释放。
            SelectObject(memory, previous);
        }
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(Some(hwnd), source);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_window() {
        assert_eq!(capture_window(0), Err("游戏窗口已关闭".into()));
    }
}
