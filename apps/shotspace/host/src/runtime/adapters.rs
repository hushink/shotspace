//! 生产适配器：把核心运行时的可 mock 端口接到真实的窗口 / 截图 / 模板 / 输入。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use enigo::{Button, Direction, Enigo, Key, Keyboard, Settings};
#[cfg(not(target_os = "windows"))]
use enigo::{Coordinate, Mouse};
use image::RgbaImage;
use legend_coords::ScreenPoint;

use crate::plan::MouseButton;
use crate::window_scan;

use super::driver::{ForegroundGuard, InputDriver};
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
}

/// 生产模板图来源：从应用数据的 `template-images/` 目录按文件名读取。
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
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err("无法将目标窗口切到前台".to_string())
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err("目标窗口不在前台".to_string())
        }
    }
}

/// 生产输入注入：基于 enigo（SendInput），并跟踪按下未抬起的按键以便急停释放。
pub struct EnigoInputDriver {
    enigo: Mutex<Enigo>,
    pressed_keys: Mutex<Vec<Key>>,
    pressed_buttons: Mutex<Vec<Button>>,
}

impl EnigoInputDriver {
    /// 构造输入驱动。
    pub fn new() -> Result<Self, String> {
        let enigo = Enigo::new(&Settings::default()).map_err(|error| error.to_string())?;
        Ok(Self {
            enigo: Mutex::new(enigo),
            pressed_keys: Mutex::new(Vec::new()),
            pressed_buttons: Mutex::new(Vec::new()),
        })
    }

    fn click_button(&self, point: ScreenPoint, button: Button) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            let _ = &self.enigo;
            send_mouse_click(point, button)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let mut enigo = self
                .enigo
                .lock()
                .map_err(|_| "输入驱动锁不可用".to_string())?;
            enigo
                .move_mouse(point.x, point.y, Coordinate::Abs)
                .map_err(|error| error.to_string())?;
            enigo
                .button(button, Direction::Click)
                .map_err(|error| error.to_string())
        }
    }
}

/// 在 Windows 上通过 SendInput 把全局屏幕坐标换算到整个虚拟桌面并注入移动/点击，
/// 支持副屏、负坐标与 DPI 缩放，避免 enigo 只按主屏尺寸归一化导致点击偏移。
#[cfg(target_os = "windows")]
fn send_mouse_click(point: ScreenPoint, button: Button) -> Result<(), String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    let left = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
    let top = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let width = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
    let height = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
    let dx = normalize_virtual_axis(point.x.saturating_sub(left), width);
    let dy = normalize_virtual_axis(point.y.saturating_sub(top), height);
    let move_flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    send_mouse_inputs(&[mouse_input(dx, dy, move_flags)])?;
    let (down, up) = mouse_button_flags(button)?;
    send_mouse_inputs(&[mouse_input(0, 0, down), mouse_input(0, 0, up)])
}

#[cfg(target_os = "windows")]
fn send_mouse_button(button: Button, pressed: bool) -> Result<(), String> {
    let (down, up) = mouse_button_flags(button)?;
    send_mouse_inputs(&[mouse_input(0, 0, if pressed { down } else { up })])
}

fn normalize_virtual_axis(offset: i32, size: i32) -> i32 {
    let max = i64::from(size.max(1)) - 1;
    if max <= 0 {
        return 0;
    }
    let offset = i64::from(offset).clamp(0, max);
    ((offset * 65_535 + max / 2) / max).clamp(0, 65_535) as i32
}

#[cfg(target_os = "windows")]
fn mouse_input(
    dx: i32,
    dy: i32,
    flags: windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
) -> windows::Win32::UI::Input::KeyboardAndMouse::INPUT {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT};

    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(target_os = "windows")]
fn send_mouse_inputs(
    inputs: &[windows::Win32::UI::Input::KeyboardAndMouse::INPUT],
) -> Result<(), String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::SendInput;

    let size = i32::try_from(std::mem::size_of::<
        windows::Win32::UI::Input::KeyboardAndMouse::INPUT,
    >())
    .map_err(|error| error.to_string())?;
    let sent = unsafe { SendInput(inputs, size) };
    if sent as usize != inputs.len() {
        return Err(format!(
            "鼠标输入注入失败：{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn mouse_button_flags(
    button: Button,
) -> Result<
    (
        windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
        windows::Win32::UI::Input::KeyboardAndMouse::MOUSE_EVENT_FLAGS,
    ),
    String,
> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    };
    match button {
        Button::Left => Ok((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)),
        Button::Middle => Ok((MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP)),
        Button::Right => Ok((MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)),
        _ => Err(format!("不支持的鼠标按键：{button:?}")),
    }
}

impl InputDriver for EnigoInputDriver {
    fn click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click_button(point, Button::Left)
    }

    fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click_button(point, Button::Right)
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
        #[cfg(target_os = "windows")]
        send_mouse_button(button, pressed)?;
        #[cfg(not(target_os = "windows"))]
        {
            let direction = if pressed {
                Direction::Press
            } else {
                Direction::Release
            };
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
            #[cfg(not(target_os = "windows"))]
            if let Ok(mut buttons) = self.pressed_buttons.lock() {
                for button in buttons.drain(..) {
                    if let Err(error) = enigo.button(button, Direction::Release) {
                        first_error.get_or_insert(error.to_string());
                    }
                }
            }
        }
        #[cfg(target_os = "windows")]
        if let Ok(mut buttons) = self.pressed_buttons.lock() {
            for button in buttons.drain(..) {
                if let Err(error) = send_mouse_button(button, false) {
                    first_error.get_or_insert(error);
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
    fn normalizes_global_coordinates_into_virtual_desktop_range() {
        assert_eq!(normalize_virtual_axis(0, 1920), 0);
        assert_eq!(normalize_virtual_axis(1919, 1920), 65_535);
        assert_eq!(normalize_virtual_axis(1, 1), 0);
        assert_eq!(normalize_virtual_axis(-100, 1920), 0);
        assert_eq!(normalize_virtual_axis(5000, 1920), 65_535);
        assert!(normalize_virtual_axis(960, 1920) > 32_000);
        assert!(normalize_virtual_axis(960, 1920) < 34_000);
    }
}
