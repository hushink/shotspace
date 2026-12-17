//! 生产适配器：把核心运行时的可 mock 端口接到真实的窗口 / 截图 / 模板 / 输入。

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use enigo::{Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use image::RgbaImage;
use legend_coords::ScreenPoint;

use crate::plan::MouseButton;
use crate::window_scan;

use super::debug_overlay::{debug_overlay_enabled, DebugMarkerOverlay, InputMarkerKind};
use super::driver::{ForegroundGuard, InputDriver};
use super::logging;
use super::recognizer::{FrameSource, TemplateSource};
use super::scanner::{RuntimeWindow, WindowSource};
use super::world::WindowView;

/// 生产帧来源：复用 `capture::capture_window`（持久 WGC 会话 + xcap 兜底）。
#[derive(Debug, Clone, Copy, Default)]
pub struct CaptureFrameSource;

impl FrameSource for CaptureFrameSource {
    fn capture_frame(&self, handle: &str) -> Result<RgbaImage, String> {
        crate::capture::capture_window(handle)
    }

    fn recover_capture(&self, handle: &str) -> bool {
        match crate::capture::reset_window_capture(handle) {
            Ok(()) => true,
            Err(error) => {
                logging::warn(
                    None,
                    format!("重置窗口截图失败：handle={handle} error={error}"),
                );
                false
            }
        }
    }
}

/// 生产模板图来源：从安装目录 `resources/template-images/` 目录按文件名读取。
#[derive(Debug, Clone)]
pub struct DirectoryTemplateSource {
    dir: PathBuf,
}

impl DirectoryTemplateSource {
    /// 绑定模板图目录。
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// 模板图目录。
    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl TemplateSource for DirectoryTemplateSource {
    fn load_template(&self, name: &str) -> Result<RgbaImage, String> {
        crate::template_store::load_from(&self.dir, name)
    }
}

/// 生产窗口来源：枚举桌面窗口并附带客户区屏幕原点。
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopWindowSource;

impl WindowSource for DesktopWindowSource {
    fn scan_windows(&self) -> Vec<RuntimeWindow> {
        window_scan::runtime_scanned_windows()
            .into_iter()
            .filter_map(|scanned| {
                let (origin_x, origin_y) = window_scan::client_origin(&scanned.handle)?;
                Some(RuntimeWindow {
                    view: WindowView {
                        width: scanned.width,
                        height: scanned.height,
                        origin_x,
                        origin_y,
                    },
                    scanned,
                })
            })
            .collect()
    }

    fn prewarm_window(&self, handle: &str) -> Result<(), String> {
        crate::capture::capture_window(handle).map(|_| ())
    }
}

/// 生产前台保护：目标窗口必须是系统当前前台窗口。
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsForegroundGuard;

impl ForegroundGuard for WindowsForegroundGuard {
    fn is_foreground(&self, window_handle: &str) -> bool {
        window_scan::is_foreground(window_handle)
    }

    fn ensure_foreground(&self, window_handle: &str) -> Result<(), String> {
        if window_scan::is_foreground(window_handle) {
            return Ok(());
        }
        logging::debug(
            None,
            format!("目标窗口不在前台，尝试激活：handle={window_handle}"),
        );
        #[cfg(target_os = "windows")]
        {
            use std::ffi::c_void;
            use std::time::Duration;
            use windows::Win32::Foundation::HWND;
            use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
            use windows::Win32::UI::WindowsAndMessaging::{
                BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
                SW_RESTORE, SetForegroundWindow, ShowWindow,
            };

            let address = usize::from_str_radix(window_handle.trim_start_matches("0x"), 16)
                .map_err(|_| "窗口句柄无效".to_string())?;
            if address == 0 {
                return Err("窗口句柄无效".to_string());
            }
            let target = HWND(address as *mut c_void);
            let target_thread = unsafe { GetWindowThreadProcessId(target, None) };

            for _ in 0..3 {
                unsafe {
                    if IsIconic(target).as_bool() {
                        let _ = ShowWindow(target, SW_RESTORE);
                    }
                    let current_thread = GetCurrentThreadId();
                    let foreground = GetForegroundWindow();
                    let foreground_thread = if foreground.0.is_null() {
                        0
                    } else {
                        GetWindowThreadProcessId(foreground, None)
                    };
                    let attach_foreground =
                        foreground_thread != 0 && foreground_thread != current_thread;
                    let attach_target = target_thread != 0 && target_thread != current_thread;
                    if attach_foreground {
                        let _ = AttachThreadInput(current_thread, foreground_thread, true);
                    }
                    if attach_target {
                        let _ = AttachThreadInput(current_thread, target_thread, true);
                    }
                    let _ = BringWindowToTop(target);
                    let _ = SetForegroundWindow(target);
                    if attach_target {
                        let _ = AttachThreadInput(current_thread, target_thread, false);
                    }
                    if attach_foreground {
                        let _ = AttachThreadInput(current_thread, foreground_thread, false);
                    }
                }
                if window_scan::is_foreground(window_handle) {
                    logging::info(
                        None,
                        format!("目标窗口已激活到前台：handle={window_handle}"),
                    );
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            logging::warn(
                None,
                format!("多次尝试后仍无法将目标窗口切到前台：handle={window_handle}"),
            );
            Err("无法将目标窗口切到前台".to_string())
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err("目标窗口不在前台".to_string())
        }
    }

    fn ensure_input_allowed(&self, window_handle: &str) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            use std::ffi::c_void;
            use windows::Win32::Foundation::HWND;
            use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

            let address = usize::from_str_radix(window_handle.trim_start_matches("0x"), 16)
                .map_err(|_| "窗口句柄无效".to_string())?;
            if address == 0 {
                return Err("窗口句柄无效".to_string());
            }
            let target = HWND(address as *mut c_void);
            let mut pid = 0u32;
            unsafe {
                GetWindowThreadProcessId(target, Some(&mut pid));
            }
            if pid == 0 {
                return Err("无法获取目标窗口进程".to_string());
            }
            let Some(self_level) = super::elevation::current_process_integrity_level() else {
                return Ok(());
            };
            let Some(target_level) = super::elevation::process_integrity_level(pid) else {
                return Ok(());
            };
            if super::elevation::integrity_requires_elevation(self_level, target_level) {
                return Err(
                    "目标游戏以管理员权限运行，当前传奇助手权限不足，无法注入键鼠；请以管理员身份重新启动传奇助手（右击程序选择“以管理员身份运行”）"
                        .to_string(),
                );
            }
            Ok(())
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = window_handle;
            Ok(())
        }
    }
}

/// 普通点击按住时长（毫秒），避免游戏漏掉同一批 SendInput 里的瞬时按下/抬起。
pub const CLICK_HOLD_MS: u64 = 30;
/// 光标移动到目标点后到按下鼠标前的停稳时间（毫秒），确保游戏先处理光标位置。
pub const CURSOR_SETTLE_MS: u64 = 50;
/// 传送寻路长按鼠标右键的时长（毫秒）：按下保持后再释放。
pub const TRANSFER_MOVE_HOLD_MS: u64 = 50;
/// 传送寻路双击右键：单次按下保持时长（毫秒）。
pub const TRANSFER_MOVE_CLICK_HOLD_MS: u64 = 30;
/// 传送寻路双击右键：两次点击之间的间隔（毫秒）。
pub const TRANSFER_MOVE_DOUBLE_CLICK_GAP_MS: u64 = 50;

/// 长按点击的步骤：移动/标记 → 按下 → 等待 → 松开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeldClickStep {
    Move,
    Press,
    Release,
}

/// 执行一次长按点击序列，便于单元测试验证时序。
#[cfg(test)]
pub(crate) fn run_held_click(
    hold_ms: u64,
    action: impl FnMut(HeldClickStep) -> Result<(), String>,
    wait: impl FnMut(u64),
) -> Result<(), String> {
    run_held_click_with_settle(0, hold_ms, action, wait)
}

/// 执行一次长按点击序列：先让光标落位，再按下、保持、松开。
pub(crate) fn run_held_click_with_settle(
    settle_ms: u64,
    hold_ms: u64,
    mut action: impl FnMut(HeldClickStep) -> Result<(), String>,
    mut wait: impl FnMut(u64),
) -> Result<(), String> {
    action(HeldClickStep::Move)?;
    if settle_ms > 0 {
        wait(settle_ms);
    }
    action(HeldClickStep::Press)?;
    wait(hold_ms);
    action(HeldClickStep::Release)
}

/// 执行一次双击序列：光标落位后连续按下/松开两次，用于寻路移动。
pub(crate) fn run_double_click_with_settle(
    settle_ms: u64,
    hold_ms: u64,
    gap_ms: u64,
    mut action: impl FnMut(HeldClickStep) -> Result<(), String>,
    mut wait: impl FnMut(u64),
) -> Result<(), String> {
    action(HeldClickStep::Move)?;
    if settle_ms > 0 {
        wait(settle_ms);
    }
    for click_index in 0..2 {
        action(HeldClickStep::Press)?;
        wait(hold_ms);
        action(HeldClickStep::Release)?;
        if click_index == 0 {
            wait(gap_ms);
        }
    }
    Ok(())
}

/// 生产输入注入：基于 enigo（SendInput），并跟踪按下未抬起的按键以便急停释放。
pub struct EnigoInputDriver {
    enigo: Mutex<Enigo>,
    pressed_keys: Mutex<Vec<Key>>,
    pressed_buttons: Mutex<Vec<Button>>,
    debug_overlay: Option<DebugMarkerOverlay>,
}

impl EnigoInputDriver {
    /// 构造输入驱动。
    pub fn new() -> Result<Self, String> {
        let enigo = Enigo::new(&Settings::default()).map_err(|error| error.to_string())?;
        let debug_overlay = if debug_overlay_enabled() {
            match DebugMarkerOverlay::start() {
                Ok(overlay) => Some(overlay),
                Err(error) => {
                    eprintln!("调试叠加圆圈启动失败：{error}");
                    None
                }
            }
        } else {
            None
        };
        Ok(Self {
            enigo: Mutex::new(enigo),
            pressed_keys: Mutex::new(Vec::new()),
            pressed_buttons: Mutex::new(Vec::new()),
            debug_overlay,
        })
    }

    fn click_button(&self, point: ScreenPoint, button: Button) -> Result<(), String> {
        let kind = match button {
            Button::Left => InputMarkerKind::Left,
            Button::Right => InputMarkerKind::Right,
            _ => InputMarkerKind::Other,
        };
        self.click_button_with_marker(point, button, kind)
    }

    fn click_button_with_marker(
        &self,
        point: ScreenPoint,
        button: Button,
        marker_kind: InputMarkerKind,
    ) -> Result<(), String> {
        self.click_button_with_hold(point, button, marker_kind, CLICK_HOLD_MS)
    }

    fn click_button_with_hold(
        &self,
        point: ScreenPoint,
        button: Button,
        marker_kind: InputMarkerKind,
        hold_ms: u64,
    ) -> Result<(), String> {
        let mut enigo = self
            .enigo
            .lock()
            .map_err(|_| "输入驱动锁不可用".to_string())?;
        let debug_overlay = self.debug_overlay.as_ref();
        let pressed_buttons = &self.pressed_buttons;
        run_held_click_with_settle(
            CURSOR_SETTLE_MS,
            hold_ms,
            |step| match step {
                HeldClickStep::Move => {
                    enigo
                        .move_mouse(point.x, point.y, Coordinate::Abs)
                        .map_err(|error| error.to_string())?;
                    if let Some(overlay) = debug_overlay {
                        overlay.mark(point, marker_kind);
                    }
                    Ok(())
                }
                HeldClickStep::Press => {
                    enigo
                        .button(button, Direction::Press)
                        .map_err(|error| error.to_string())?;
                    if let Ok(mut held) = pressed_buttons.lock()
                        && !held.contains(&button)
                    {
                        held.push(button);
                    }
                    Ok(())
                }
                HeldClickStep::Release => {
                    let result = enigo
                        .button(button, Direction::Release)
                        .map_err(|error| error.to_string());
                    if result.is_ok()
                        && let Ok(mut held) = pressed_buttons.lock()
                    {
                        held.retain(|held_button| held_button != &button);
                    }
                    result
                }
            },
            |milliseconds| std::thread::sleep(Duration::from_millis(milliseconds)),
        )
    }

    fn double_click_button_with_hold(
        &self,
        point: ScreenPoint,
        button: Button,
        marker_kind: InputMarkerKind,
        hold_ms: u64,
        gap_ms: u64,
    ) -> Result<(), String> {
        let mut enigo = self
            .enigo
            .lock()
            .map_err(|_| "输入驱动锁不可用".to_string())?;
        let debug_overlay = self.debug_overlay.as_ref();
        let pressed_buttons = &self.pressed_buttons;
        run_double_click_with_settle(
            CURSOR_SETTLE_MS,
            hold_ms,
            gap_ms,
            |step| match step {
                HeldClickStep::Move => {
                    enigo
                        .move_mouse(point.x, point.y, Coordinate::Abs)
                        .map_err(|error| error.to_string())?;
                    if let Some(overlay) = debug_overlay {
                        overlay.mark(point, marker_kind);
                    }
                    Ok(())
                }
                HeldClickStep::Press => {
                    enigo
                        .button(button, Direction::Press)
                        .map_err(|error| error.to_string())?;
                    if let Ok(mut held) = pressed_buttons.lock()
                        && !held.contains(&button)
                    {
                        held.push(button);
                    }
                    Ok(())
                }
                HeldClickStep::Release => {
                    let result = enigo
                        .button(button, Direction::Release)
                        .map_err(|error| error.to_string());
                    if result.is_ok()
                        && let Ok(mut held) = pressed_buttons.lock()
                    {
                        held.retain(|held_button| held_button != &button);
                    }
                    result
                }
            },
            |milliseconds| std::thread::sleep(Duration::from_millis(milliseconds)),
        )
    }
}

impl InputDriver for EnigoInputDriver {
    fn click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click_button(point, Button::Left)
    }

    fn move_pointer(&self, point: ScreenPoint) -> Result<(), String> {
        let mut enigo = self
            .enigo
            .lock()
            .map_err(|_| "输入驱动锁不可用".to_string())?;
        enigo
            .move_mouse(point.x, point.y, Coordinate::Abs)
            .map_err(|error| error.to_string())?;
        if let Some(overlay) = &self.debug_overlay {
            overlay.mark(point, InputMarkerKind::Other);
        }
        Ok(())
    }

    fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click_button(point, Button::Right)
    }

    fn transfer_move_click(&self, point: ScreenPoint) -> Result<(), String> {
        // 远距离寻路移动：改为双击鼠标右键一次（长按 50ms 走得太快不可控）。
        self.double_click_button_with_hold(
            point,
            Button::Right,
            InputMarkerKind::Right,
            TRANSFER_MOVE_CLICK_HOLD_MS,
            TRANSFER_MOVE_DOUBLE_CLICK_GAP_MS,
        )
    }

    fn mark_target(&self, point: ScreenPoint) {
        if let Some(overlay) = &self.debug_overlay {
            overlay.mark_target(point);
        }
    }

    fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
        let parsed = parse_key(key)?;
        let direction = if pressed {
            Direction::Press
        } else {
            Direction::Release
        };
        {
            let mut enigo = self
                .enigo
                .lock()
                .map_err(|_| "输入驱动锁不可用".to_string())?;
            enigo
                .key(parsed, direction)
                .map_err(|error| error.to_string())?;
        }
        if let Ok(mut held) = self.pressed_keys.lock() {
            if pressed {
                if !held.contains(&parsed) {
                    held.push(parsed);
                }
            } else {
                held.retain(|held_key| held_key != &parsed);
            }
        }
        Ok(())
    }

    fn mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), String> {
        let button = match button {
            MouseButton::Left => Button::Left,
            MouseButton::Middle => Button::Middle,
            MouseButton::Right => Button::Right,
        };
        let direction = if pressed {
            Direction::Press
        } else {
            Direction::Release
        };
        {
            let mut enigo = self
                .enigo
                .lock()
                .map_err(|_| "输入驱动锁不可用".to_string())?;
            enigo
                .button(button, direction)
                .map_err(|error| error.to_string())?;
        }
        if let Ok(mut held) = self.pressed_buttons.lock() {
            if pressed {
                if !held.contains(&button) {
                    held.push(button);
                }
            } else {
                held.retain(|held_button| held_button != &button);
            }
        }
        Ok(())
    }

    fn release_all(&self) -> Result<(), String> {
        let mut first_error = None;
        if let Ok(mut enigo) = self.enigo.lock() {
            if let Ok(mut keys) = self.pressed_keys.lock() {
                for key in keys.drain(..) {
                    if let Err(error) = enigo.key(key, Direction::Release) {
                        first_error.get_or_insert(error.to_string());
                    }
                }
            }
            if let Ok(mut buttons) = self.pressed_buttons.lock() {
                for button in buttons.drain(..) {
                    if let Err(error) = enigo.button(button, Direction::Release) {
                        first_error.get_or_insert(error.to_string());
                    }
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for EnigoInputDriver {
    fn drop(&mut self) {
        let _ = self.release_all();
    }
}

/// 把录制保存的键名映射为 enigo 按键。
pub fn parse_key(name: &str) -> Result<Key, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return if name == " " {
            Ok(Key::Space)
        } else {
            Err("按键名为空".to_string())
        };
    }
    let lower = trimmed.to_lowercase();
    let key = match lower.as_str() {
        "control" | "ctrl" => Key::Control,
        "shift" => Key::Shift,
        "alt" => Key::Alt,
        "altgraph" | "altgr" => Key::Alt,
        "meta" | "win" | "super" | "command" | "cmd" => Key::Meta,
        "enter" | "return" => Key::Return,
        "escape" | "esc" => Key::Escape,
        "space" | " " => Key::Space,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "delete" | "del" => Key::Delete,
        "insert" | "ins" => Key::Insert,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        "up" | "arrowup" => Key::UpArrow,
        "down" | "arrowdown" => Key::DownArrow,
        "left" | "arrowleft" => Key::LeftArrow,
        "right" | "arrowright" => Key::RightArrow,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => {
            let mut chars = trimmed.chars();
            match (chars.next(), chars.next()) {
                (Some(character), None) => Key::Unicode(character),
                _ => return Err(format!("不支持的按键：{trimmed}")),
            }
        }
    };
    Ok(key)
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    #[test]
    fn parse_key_maps_recorded_key_names() {
        assert_eq!(parse_key("F2"), Ok(Key::F2));
        assert_eq!(parse_key(" f12 "), Ok(Key::F12));
        assert_eq!(parse_key("Ctrl"), Ok(Key::Control));
        assert_eq!(parse_key("Control"), Ok(Key::Control));
        assert_eq!(parse_key("Shift"), Ok(Key::Shift));
        assert_eq!(parse_key("Meta"), Ok(Key::Meta));
        assert_eq!(parse_key("Enter"), Ok(Key::Return));
        assert_eq!(parse_key("Esc"), Ok(Key::Escape));
        assert_eq!(parse_key("ArrowUp"), Ok(Key::UpArrow));
        assert_eq!(parse_key("a"), Ok(Key::Unicode('a')));
        assert_eq!(parse_key("1"), Ok(Key::Unicode('1')));
        assert_eq!(parse_key(" "), Ok(Key::Space));
        assert!(parse_key("UnknownKey").is_err());
        assert!(parse_key("").is_err());
    }

    #[test]
    fn directory_template_source_loads_saved_images_and_reports_missing() {
        let directory =
            std::env::temp_dir().join(format!("shotspace-template-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let source_path = directory.join("源图.png");
        RgbaImage::from_pixel(2, 2, Rgba([10, 20, 30, 255]))
            .save(&source_path)
            .unwrap();
        let imported = crate::template_store::import_into(&directory, &source_path).unwrap();
        let source = DirectoryTemplateSource::new(&directory);

        let image = source.load_template(&imported.name).expect("应加载模板图");
        assert_eq!(image.dimensions(), (2, 2));
        assert!(source.load_template("../missing.png").is_err());
        assert!(source.load_template("missing.png").is_err());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn capture_frame_source_rejects_an_invalid_handle() {
        assert!(CaptureFrameSource.capture_frame("not-a-handle").is_err());
    }

    #[test]
    fn foreground_guard_rejects_an_invalid_handle() {
        assert!(
            WindowsForegroundGuard
                .ensure_foreground("not-a-handle")
                .is_err()
        );
    }

    #[test]
    fn foreground_guard_rejects_an_invalid_handle_for_input_checks() {
        assert!(
            WindowsForegroundGuard
                .ensure_input_allowed("not-a-handle")
                .is_err()
        );
    }

    #[test]
    fn held_click_presses_for_configured_duration_then_releases() {
        let events = std::cell::RefCell::new(Vec::<String>::new());
        let result = run_held_click(
            TRANSFER_MOVE_HOLD_MS,
            |step| {
                events.borrow_mut().push(
                    match step {
                        HeldClickStep::Move => "move",
                        HeldClickStep::Press => "press",
                        HeldClickStep::Release => "release",
                    }
                    .to_string(),
                );
                Ok(())
            },
            |hold_ms| events.borrow_mut().push(format!("hold:{hold_ms}")),
        );
        assert!(result.is_ok());
        assert_eq!(TRANSFER_MOVE_HOLD_MS, 50);
        assert_eq!(
            *events.borrow(),
            vec!["move", "press", "hold:50", "release"]
        );
    }

    #[test]
    fn transfer_move_double_clicks_right_after_cursor_settle() {
        let events = std::cell::RefCell::new(Vec::<String>::new());
        let result = run_double_click_with_settle(
            CURSOR_SETTLE_MS,
            TRANSFER_MOVE_CLICK_HOLD_MS,
            TRANSFER_MOVE_DOUBLE_CLICK_GAP_MS,
            |step| {
                events.borrow_mut().push(
                    match step {
                        HeldClickStep::Move => "move",
                        HeldClickStep::Press => "press",
                        HeldClickStep::Release => "release",
                    }
                    .to_string(),
                );
                Ok(())
            },
            |milliseconds| events.borrow_mut().push(format!("wait:{milliseconds}")),
        );
        assert!(result.is_ok());
        assert_eq!(
            *events.borrow(),
            vec![
                "move",
                "wait:50",
                "press",
                "wait:30",
                "release",
                "wait:50",
                "press",
                "wait:30",
                "release",
            ]
        );
    }

    #[test]
    fn held_click_settles_cursor_before_pressing_button() {
        let events = std::cell::RefCell::new(Vec::<String>::new());
        let result = run_held_click_with_settle(
            CURSOR_SETTLE_MS,
            TRANSFER_MOVE_HOLD_MS,
            |step| {
                events.borrow_mut().push(
                    match step {
                        HeldClickStep::Move => "move",
                        HeldClickStep::Press => "press",
                        HeldClickStep::Release => "release",
                    }
                    .to_string(),
                );
                Ok(())
            },
            |milliseconds| events.borrow_mut().push(format!("wait:{milliseconds}")),
        );
        assert!(result.is_ok());
        assert!(CURSOR_SETTLE_MS >= 50);
        assert_eq!(
            *events.borrow(),
            vec!["move", "wait:50", "press", "wait:50", "release"]
        );
    }
}
