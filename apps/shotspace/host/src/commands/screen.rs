//! 屏幕取色命令（EyeDropper 不可用时的降级方案）。

/// 读取当前鼠标位置下的屏幕像素颜色，返回 `#RRGGBB`。
#[tauri::command]
pub async fn pick_screen_color() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(pick_screen_color_blocking)
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(target_os = "windows")]
fn pick_screen_color_blocking() -> Result<String, String> {
    use std::time::Duration;

    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    // 叠层窗口先隐藏，给桌面一帧时间恢复游戏画面。
    std::thread::sleep(Duration::from_millis(180));

    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point) }.map_err(|error| format!("读取鼠标位置失败：{error}"))?;

    let dc = unsafe { GetDC(None) };
    if dc.0.is_null() {
        return Err("无法获取屏幕绘图上下文".to_string());
    }
    let value = unsafe { GetPixel(dc, point.x, point.y) };
    unsafe { ReleaseDC(None, dc) };

    let color = value.0;
    if color == u32::MAX {
        return Err("无法读取屏幕像素".to_string());
    }
    Ok(format!(
        "#{:02X}{:02X}{:02X}",
        color & 0xFF,
        (color >> 8) & 0xFF,
        (color >> 16) & 0xFF
    ))
}

#[cfg(not(target_os = "windows"))]
fn pick_screen_color_blocking() -> Result<String, String> {
    Err("当前系统不支持屏幕取色".to_string())
}
