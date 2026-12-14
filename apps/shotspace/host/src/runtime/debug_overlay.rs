//! 调试用点击/移动叠加圆圈：在注入键鼠的屏幕坐标处绘制半径 5 的圆圈，
//! 方便开发时确认坐标换算与寻路中间点是否落在预期位置。
//!
//! 本模块使用独立的原生分层窗口（窗口类 `ShotspaceDebugMarker`），与录制坐标 /
//! 圈选 ROI / 屏幕取色的 Tauri 叠加窗口（`coordinate-overlay`、`roi-overlay`、
//! `color-pick-overlay`）互不共享窗口、线程或事件通道，避免职责混用。
//!
//! 叠加层为置顶、鼠标穿透、不抢焦点的分层窗口；仅在调试构建或显式开启
//! `SHOTSPACE_DEBUG_OVERLAY=1` 时启用。

use std::sync::mpsc;
use std::time::Duration;

use legend_coords::ScreenPoint;

/// 圆圈半径（像素）。
pub const MARKER_RADIUS: i32 = 5;
/// 圆圈线宽（像素）。
pub const MARKER_PEN_WIDTH: i32 = 2;
/// 圆圈与窗口边缘的留白（像素）。
pub const MARKER_PADDING: i32 = 3;
/// 叠加窗口边长：容纳半径 5 的圆圈与 2 像素线宽。
pub const MARKER_WINDOW_SIZE: i32 = MARKER_RADIUS * 2 + MARKER_PADDING * 2;
/// 圆心在窗口内的坐标。
pub const MARKER_CENTER: i32 = MARKER_WINDOW_SIZE / 2;
/// 标记显示时长（毫秒）。
pub const MARKER_DURATION_MS: u64 = 1_500;

/// 标记类型：区分左键点击与右键寻路移动。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMarkerKind {
    /// 左键点击。
    Left,
    /// 右键移动。
    Right,
    /// 其他按键/辅助点击。
    Other,
}

impl InputMarkerKind {
    /// RGB 颜色。
    pub const fn rgb(self) -> (u8, u8, u8) {
        match self {
            Self::Left => (255, 59, 48),
            Self::Right => (0, 229, 255),
            Self::Other => (255, 214, 10),
        }
    }
}

/// 解析调试叠加层开关：环境变量优先，未设置时仅调试构建默认开启。
pub fn parse_debug_overlay_flag(value: Option<&str>, debug_build: bool) -> bool {
    match value.map(str::trim) {
        Some(text)
            if !text.is_empty()
                && (text == "0"
                    || text.eq_ignore_ascii_case("false")
                    || text.eq_ignore_ascii_case("off")) =>
        {
            false
        }
        Some(text) if !text.is_empty() => true,
        _ => debug_build,
    }
}

/// 当前是否启用调试叠加层。
pub fn debug_overlay_enabled() -> bool {
    parse_debug_overlay_flag(
        std::env::var("SHOTSPACE_DEBUG_OVERLAY").ok().as_deref(),
        cfg!(debug_assertions),
    )
}

/// 圆心对应的窗口左上角屏幕坐标。
pub const fn marker_window_origin(point: ScreenPoint) -> (i32, i32) {
    (point.x - MARKER_CENTER, point.y - MARKER_CENTER)
}

/// 圆圈在窗口内的 GDI `Ellipse` 包围矩形（直径 2 × 半径）。
pub const fn marker_circle_rect() -> (i32, i32, i32, i32) {
    (
        MARKER_CENTER - MARKER_RADIUS,
        MARKER_CENTER - MARKER_RADIUS,
        MARKER_CENTER + MARKER_RADIUS,
        MARKER_CENTER + MARKER_RADIUS,
    )
}

/// 发送给叠加层线程的标记请求。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MarkerRequest {
    point: ScreenPoint,
    kind: InputMarkerKind,
}

/// 调试叠加层句柄：在指定屏幕坐标短暂显示圆圈。
#[derive(Clone)]
pub struct DebugMarkerOverlay {
    sender: mpsc::Sender<MarkerRequest>,
}

impl DebugMarkerOverlay {
    /// 启动叠加层线程与置顶穿透窗口。
    pub fn start() -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel::<MarkerRequest>();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        std::thread::Builder::new()
            .name("shotspace-debug-overlay".into())
            .spawn(move || overlay_thread(receiver, ready_tx))
            .map_err(|error| error.to_string())?;
        match ready_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(result) => {
                result?;
                Ok(Self { sender })
            }
            Err(_) => Err("调试叠加层启动超时".to_string()),
        }
    }

    /// 在屏幕坐标处显示标记；叠加层线程不可用时静默忽略。
    pub fn mark(&self, point: ScreenPoint, kind: InputMarkerKind) {
        let _ = self.sender.send(MarkerRequest { point, kind });
    }
}

#[cfg(target_os = "windows")]
fn overlay_thread(receiver: mpsc::Receiver<MarkerRequest>, ready: mpsc::SyncSender<Result<(), String>>) {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Instant;

    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreatePen, CreateSolidBrush, DeleteObject, Ellipse, EndPaint, FillRect,
        GetStockObject, InvalidateRect, SelectObject, UpdateWindow, HGDIOBJ, HOLLOW_BRUSH,
        PAINTSTRUCT, PS_SOLID,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassW, SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
        CS_HREDRAW, CS_VREDRAW, HWND_TOPMOST, LWA_COLORKEY, MSG, PM_REMOVE, SWP_NOACTIVATE,
        SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_PAINT, WNDCLASSW, WS_EX_LAYERED,
        WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    const COLOR_KEY_RGB: (u8, u8, u8) = (255, 0, 255);
    static MARKER_COLOR: AtomicU32 = AtomicU32::new(0);

    fn colorref(rgb: (u8, u8, u8)) -> COLORREF {
        COLORREF(
            u32::from(rgb.0) | (u32::from(rgb.1) << 8) | (u32::from(rgb.2) << 16),
        )
    }

    unsafe extern "system" fn marker_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_PAINT {
            unsafe {
                let mut paint = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut paint);
                if !hdc.0.is_null() {
                    let background = CreateSolidBrush(colorref(COLOR_KEY_RGB));
                    let rect = RECT {
                        left: 0,
                        top: 0,
                        right: MARKER_WINDOW_SIZE,
                        bottom: MARKER_WINDOW_SIZE,
                    };
                    FillRect(hdc, &rect, background);
                    let _ = DeleteObject(HGDIOBJ(background.0));

                    let active = MARKER_COLOR.load(Ordering::Relaxed);
                    let color = if active == 0 {
                        colorref(InputMarkerKind::Left.rgb())
                    } else {
                        COLORREF(active)
                    };
                    let pen = CreatePen(PS_SOLID, MARKER_PEN_WIDTH, color);
                    let old_pen = SelectObject(hdc, HGDIOBJ(pen.0));
                    let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                    let (left, top, right, bottom) = marker_circle_rect();
                    let _ = Ellipse(hdc, left, top, right, bottom);
                    SelectObject(hdc, old_brush);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(HGDIOBJ(pen.0));
                }
                let _ = EndPaint(hwnd, &paint);
            }
            return LRESULT(0);
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    let class_name: Vec<u16> = "ShotspaceDebugMarker\0".encode_utf16().collect();
    let hinstance = match unsafe { GetModuleHandleW(None) } {
        Ok(module) => HINSTANCE(module.0),
        Err(error) => {
            let _ = ready.send(Err(format!("获取模块句柄失败：{error}")));
            return;
        }
    };
    let background = unsafe { CreateSolidBrush(colorref(COLOR_KEY_RGB)) };
    let window_class = WNDCLASSW {
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(marker_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: Default::default(),
        hCursor: Default::default(),
        hbrBackground: background,
        lpszMenuName: windows::core::PCWSTR::null(),
        lpszClassName: windows::core::PCWSTR(class_name.as_ptr()),
    };
    if unsafe { RegisterClassW(&window_class) } == 0 {
        let _ = ready.send(Err("注册调试叠加层窗口类失败".to_string()));
        return;
    }
    let ex_style = WS_EX_LAYERED
        | WS_EX_TRANSPARENT
        | WS_EX_TOPMOST
        | WS_EX_TOOLWINDOW
        | WS_EX_NOACTIVATE;
    let hwnd = match unsafe {
        CreateWindowExW(
            ex_style,
            windows::core::PCWSTR(class_name.as_ptr()),
            windows::core::PCWSTR(class_name.as_ptr()),
            WS_POPUP,
            0,
            0,
            MARKER_WINDOW_SIZE,
            MARKER_WINDOW_SIZE,
            None,
            None,
            Some(hinstance),
            None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(error) => {
            let _ = ready.send(Err(format!("创建调试叠加层窗口失败：{error}")));
            return;
        }
    };
    if let Err(error) = unsafe {
        SetLayeredWindowAttributes(hwnd, colorref(COLOR_KEY_RGB), 0, LWA_COLORKEY)
    } {
        let _ = ready.send(Err(format!("设置调试叠加层透明属性失败：{error}")));
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }
    let _ = ready.send(Ok(()));

    let mut visible = false;
    let mut hide_at: Option<Instant> = None;
    let mut closed = false;
    let mut message = MSG::default();
    while !closed {
        loop {
            match receiver.try_recv() {
                Ok(request) => {
                    let (x, y) = marker_window_origin(request.point);
                    MARKER_COLOR.store(colorref(request.kind.rgb()).0, Ordering::Relaxed);
                    if let Err(error) = unsafe {
                        SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            x,
                            y,
                            MARKER_WINDOW_SIZE,
                            MARKER_WINDOW_SIZE,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        )
                    } {
                        eprintln!("调试叠加层移动失败：{error}");
                    }
                    if !visible {
                        unsafe {
                            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        }
                    }
                    visible = true;
                    hide_at = Some(Instant::now() + Duration::from_millis(MARKER_DURATION_MS));
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, true);
                        let _ = UpdateWindow(hwnd);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    closed = true;
                    break;
                }
            }
        }
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if visible && hide_at.is_some_and(|deadline| Instant::now() >= deadline) {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            visible = false;
            hide_at = None;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    // 处理尚未分发的销毁消息，确保窗口资源释放。
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn overlay_thread(receiver: mpsc::Receiver<MarkerRequest>, ready: mpsc::SyncSender<Result<(), String>>) {
    let _ = receiver;
    let _ = ready.send(Err("当前平台不支持调试叠加层".to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_overlay_flag_prefers_env_and_defaults_to_debug_build() {
        assert!(parse_debug_overlay_flag(None, true));
        assert!(!parse_debug_overlay_flag(None, false));
        assert!(!parse_debug_overlay_flag(Some("0"), true));
        assert!(!parse_debug_overlay_flag(Some("false"), true));
        assert!(!parse_debug_overlay_flag(Some("off"), true));
        assert!(parse_debug_overlay_flag(Some("1"), false));
        assert!(parse_debug_overlay_flag(Some("on"), false));
    }

    #[test]
    fn marker_circle_has_radius_five_and_is_centered_on_the_point() {
        let (left, top, right, bottom) = marker_circle_rect();
        assert_eq!(right - left, MARKER_RADIUS * 2);
        assert_eq!(bottom - top, MARKER_RADIUS * 2);
        assert_eq!((left + right) / 2, MARKER_CENTER);
        assert_eq!((top + bottom) / 2, MARKER_CENTER);

        let point = ScreenPoint::new(500, 300);
        let (x, y) = marker_window_origin(point);
        assert_eq!(x + MARKER_CENTER, point.x);
        assert_eq!(y + MARKER_CENTER, point.y);
    }

    #[test]
    fn marker_colors_distinguish_left_and_right_clicks() {
        assert_ne!(InputMarkerKind::Left.rgb(), InputMarkerKind::Right.rgb());
        assert_ne!(InputMarkerKind::Left.rgb(), InputMarkerKind::Other.rgb());
    }
}
