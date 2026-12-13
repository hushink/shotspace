//! 系统颜色选择命令。

/// 调起系统颜色选择器；取消时返回 `None`。
#[tauri::command]
pub fn pick_color(initial: Option<String>) -> Result<Option<String>, String> {
    #[cfg(target_os = "windows")]
    {
        pick_color_windows(initial)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = initial;
        Err("当前系统不支持颜色选择".to_string())
    }
}

#[cfg(target_os = "windows")]
fn pick_color_windows(initial: Option<String>) -> Result<Option<String>, String> {
    use std::mem::size_of;

    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::Controls::Dialogs::{
        CC_ANYCOLOR, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let current = initial
        .as_deref()
        .and_then(parse_hex_color)
        .unwrap_or([0x80, 0x80, 0x80]);
    let mut custom = [COLORREF(0); 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: unsafe { GetForegroundWindow() },
        rgbResult: COLORREF(rgb_to_colorref(current)),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN | CC_ANYCOLOR,
        ..Default::default()
    };

    if !unsafe { ChooseColorW(&mut dialog) }.as_bool() {
        return Ok(None);
    }
    let color = dialog.rgbResult.0;
    Ok(Some(format!(
        "#{:02X}{:02X}{:02X}",
        color & 0xFF,
        (color >> 8) & 0xFF,
        (color >> 16) & 0xFF
    )))
}

#[cfg(target_os = "windows")]
fn parse_hex_color(value: &str) -> Option<[u8; 3]> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some([
        u8::from_str_radix(&hex[0..2], 16).ok()?,
        u8::from_str_radix(&hex[2..4], 16).ok()?,
        u8::from_str_radix(&hex[4..6], 16).ok()?,
    ])
}

#[cfg(target_os = "windows")]
fn rgb_to_colorref(rgb: [u8; 3]) -> u32 {
    u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16)
}
