//! Windows 输入后端。设计参考 winput 的消息 / HID 分层；默认使用 SendInput。
//! 消息后端只向指定窗口投递消息；HID 后端依赖已安装的 Interception 驱动。

mod interception;

use std::ffi::c_void;
use std::sync::Mutex;
use std::time::Duration;

use enigo::Key;
use legend_coords::ScreenPoint;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC, MapVirtualKeyW, VkKeyScanW};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, mouse_event};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, IsWindow, PostMessageW, SetCursorPos, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::plan::MouseButton;

use super::adapters::{
    CLICK_HOLD_MS, CURSOR_SETTLE_MS, EnigoInputDriver, TRANSFER_MOVE_CLICK_HOLD_MS,
    TRANSFER_MOVE_DOUBLE_CLICK_GAP_MS, parse_key,
};
use super::driver::InputDriver;
use super::logging;

/// `SHOTSPACE_INPUT_BACKEND=message|auto|sendinput|hid`；默认 SendInput，自动模式优先尝试 HID。
pub struct WindowsInputDriver {
    inner: Box<dyn InputDriver>,
    movement: Option<EnigoInputDriver>,
    foreground_required: bool,
}

impl WindowsInputDriver {
    pub fn from_environment() -> Result<Self, String> {
        let selected = std::env::var("SHOTSPACE_INPUT_BACKEND")
            .unwrap_or_else(|_| "sendinput".to_string())
            .trim()
            .to_ascii_lowercase();
        Self::from_selected(&selected)
    }

    fn from_selected(selected: &str) -> Result<Self, String> {
        let (inner, movement, foreground_required, active): (Box<dyn InputDriver>, Option<EnigoInputDriver>, bool, &str) =
            match selected {
                "auto" => match interception::InterceptionInputDriver::new() {
                    Ok(driver) => (Box::new(driver), None, true, "hid"),
                    Err(reason) => {
                        logging::info(None, format!("HID 后端不可用，使用 SendInput：{reason}"));
                        (Box::new(EnigoInputDriver::new()?), None, true, "sendinput")
                    }
                },
                "" | "sendinput" => (Box::new(EnigoInputDriver::new()?), None, true, "sendinput"),
                "message" => (Box::new(MessageInputDriver::default()), Some(EnigoInputDriver::new()?), false, "message + SendInput 寻路"),
                "hid" => (
                    Box::new(interception::InterceptionInputDriver::new()?),
                    None,
                    true,
                    "hid",
                ),
                other => {
                    return Err(format!(
                        "未知输入后端：{other}；可选 auto、sendinput、message、hid"
                    ));
                }
            };
        logging::info(
            None,
            format!("Windows 输入后端：{active}（配置：{selected}）"),
        );
        Ok(Self {
            inner,
            movement,
            foreground_required,
        })
    }
}

impl InputDriver for WindowsInputDriver {
    fn set_target_window(&self, handle: &str) -> Result<(), String> {
        self.inner.set_target_window(handle)
    }
    fn requires_foreground(&self) -> bool {
        self.foreground_required
    }
    fn requires_foreground_for_transfer_move(&self) -> bool {
        self.movement.is_some() || self.foreground_required
    }
    fn requires_foreground_for_transfer_click(&self) -> bool {
        self.movement.is_some() || self.foreground_required
    }
    fn click(&self, point: ScreenPoint) -> Result<(), String> {
        self.inner.click(point)
    }
    fn transfer_click(&self, point: ScreenPoint) -> Result<(), String> {
        match &self.movement {
            // 游戏的挂机按钮需要真实前台点击。直接设置系统光标位置并延长按下
            // 时间，避免 Enigo 的绝对坐标换算在多显示器 DPI 下偏离实际位置。
            Some(_) => click_foreground_control(point),
            None => self.inner.click(point),
        }
    }
    fn move_pointer(&self, point: ScreenPoint) -> Result<(), String> {
        self.inner.move_pointer(point)
    }
    fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.inner.right_click(point)
    }
    fn transfer_move_click(&self, point: ScreenPoint) -> Result<(), String> {
        match &self.movement {
            Some(driver) => driver.transfer_move_click(point),
            None => self.inner.transfer_move_click(point),
        }
    }
    fn mark_target(&self, point: ScreenPoint) {
        match &self.movement {
            Some(driver) => driver.mark_target(point),
            None => self.inner.mark_target(point),
        }
    }
    fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
        self.inner.key(key, pressed)
    }
    fn mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), String> {
        self.inner.mouse_button(button, pressed)
    }
    fn release_all(&self) -> Result<(), String> {
        let regular = self.inner.release_all();
        let movement = self.movement.as_ref().map(EnigoInputDriver::release_all);
        regular.and(movement.unwrap_or(Ok(())))
    }
}

fn click_foreground_control(point: ScreenPoint) -> Result<(), String> {
    unsafe { SetCursorPos(point.x, point.y) }
        .map_err(|error| format!("无法定位游戏控件：{error}"))?;
    std::thread::sleep(Duration::from_millis(CURSOR_SETTLE_MS));
    let mut actual = POINT::default();
    unsafe { GetCursorPos(&mut actual) }
        .map_err(|error| format!("无法核对游戏控件位置：{error}"))?;
    if (actual.x - point.x).abs() > 2 || (actual.y - point.y).abs() > 2 {
        return Err(format!(
            "游戏控件点击位置偏移：目标 ({}, {})，实际 ({}, {})",
            point.x, point.y, actual.x, actual.y
        ));
    }
    unsafe { mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0) };
    std::thread::sleep(Duration::from_millis(60));
    unsafe { mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0) };
    Ok(())
}

fn parse_hwnd(handle: &str) -> Result<HWND, String> {
    let address = usize::from_str_radix(handle.trim_start_matches("0x"), 16)
        .map_err(|_| "窗口句柄无效".to_string())?;
    if address == 0 {
        return Err("窗口句柄无效".to_string());
    }
    let hwnd = HWND(address as *mut c_void);
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err("目标窗口已关闭".to_string());
    }
    Ok(hwnd)
}

fn client_lparam(hwnd: HWND, point: ScreenPoint) -> Result<LPARAM, String> {
    let mut client = POINT {
        x: point.x,
        y: point.y,
    };
    if !unsafe { ScreenToClient(hwnd, &mut client) }.as_bool() {
        return Err("无法换算目标窗口客户区坐标".to_string());
    }
    let x = i16::try_from(client.x).map_err(|_| "客户区 X 坐标超出范围".to_string())?;
    let y = i16::try_from(client.y).map_err(|_| "客户区 Y 坐标超出范围".to_string())?;
    Ok(LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize))
}

fn virtual_key(key: Key) -> Result<u16, String> {
    let code = match key {
        Key::Unicode(ch) => {
            let code = unsafe { VkKeyScanW(ch as u16) };
            if code == -1 {
                return Err(format!("无法映射按键：{ch}"));
            }
            (code as u16) & 0xff
        }
        Key::Control => 0x11,
        Key::Shift => 0x10,
        Key::Alt => 0x12,
        Key::Meta => 0x5b,
        Key::Return => 0x0d,
        Key::Escape => 0x1b,
        Key::Space => 0x20,
        Key::Tab => 0x09,
        Key::Backspace => 0x08,
        Key::Delete => 0x2e,
        Key::Insert => 0x2d,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::UpArrow => 0x26,
        Key::DownArrow => 0x28,
        Key::LeftArrow => 0x25,
        Key::RightArrow => 0x27,
        Key::F1 => 0x70,
        Key::F2 => 0x71,
        Key::F3 => 0x72,
        Key::F4 => 0x73,
        Key::F5 => 0x74,
        Key::F6 => 0x75,
        Key::F7 => 0x76,
        Key::F8 => 0x77,
        Key::F9 => 0x78,
        Key::F10 => 0x79,
        Key::F11 => 0x7a,
        Key::F12 => 0x7b,
        _ => return Err("此按键暂不支持 Windows 消息 / HID 后端".to_string()),
    };
    Ok(code)
}

fn scan_code(vk: u16) -> u16 {
    unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 }
}

#[derive(Default)]
struct MessageState {
    target: Option<usize>,
    pointer: Option<ScreenPoint>,
    keys: Vec<u16>,
    buttons: Vec<MouseButton>,
}

#[derive(Default)]
struct MessageInputDriver {
    state: Mutex<MessageState>,
}

impl MessageInputDriver {
    fn target(state: &MessageState) -> Result<HWND, String> {
        let address = state.target.ok_or("尚未绑定目标窗口")?;
        let hwnd = HWND(address as *mut c_void);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err("目标窗口已关闭".to_string());
        }
        Ok(hwnd)
    }

    fn post(hwnd: HWND, message: u32, wparam: usize, lparam: LPARAM) -> Result<(), String> {
        unsafe { PostMessageW(Some(hwnd), message, WPARAM(wparam), lparam) }
            .map_err(|error| format!("窗口消息投递失败：{error}"))
    }

    fn button(state: &mut MessageState, button: MouseButton, pressed: bool) -> Result<(), String> {
        let hwnd = Self::target(state)?;
        let point = state.pointer.ok_or("鼠标按钮操作缺少目标坐标")?;
        let position = client_lparam(hwnd, point)?;
        let (down, up, mask) = match button {
            MouseButton::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, 0x0001),
            MouseButton::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, 0x0002),
            MouseButton::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, 0x0010),
        };
        Self::post(
            hwnd,
            if pressed { down } else { up },
            if pressed { mask } else { 0 },
            position,
        )?;
        if pressed {
            if !state.buttons.contains(&button) {
                state.buttons.push(button);
            }
        } else {
            state.buttons.retain(|held| *held != button);
        }
        Ok(())
    }

    fn click_with(&self, point: ScreenPoint, button: MouseButton) -> Result<(), String> {
        self.move_pointer(point)?;
        self.mouse_button(button, true)?;
        std::thread::sleep(Duration::from_millis(CLICK_HOLD_MS));
        self.mouse_button(button, false)
    }
}

impl InputDriver for MessageInputDriver {
    fn set_target_window(&self, handle: &str) -> Result<(), String> {
        let hwnd = parse_hwnd(handle)?;
        let address = hwnd.0 as usize;
        let mut state = self.state.lock().map_err(|_| "消息输入锁不可用")?;
        if state.target != Some(address) {
            if state.target.is_some() {
                drop(state);
                self.release_all()?;
                state = self.state.lock().map_err(|_| "消息输入锁不可用")?;
            }
            state.target = Some(address);
            state.pointer = None;
        }
        Ok(())
    }

    fn requires_foreground(&self) -> bool {
        false
    }

    fn click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click_with(point, MouseButton::Left)
    }

    fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click_with(point, MouseButton::Right)
    }

    fn transfer_move_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.move_pointer(point)?;
        std::thread::sleep(Duration::from_millis(CURSOR_SETTLE_MS));
        for index in 0..2 {
            self.mouse_button(MouseButton::Right, true)?;
            std::thread::sleep(Duration::from_millis(TRANSFER_MOVE_CLICK_HOLD_MS));
            self.mouse_button(MouseButton::Right, false)?;
            if index == 0 {
                std::thread::sleep(Duration::from_millis(TRANSFER_MOVE_DOUBLE_CLICK_GAP_MS));
            }
        }
        Ok(())
    }

    fn move_pointer(&self, point: ScreenPoint) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "消息输入锁不可用")?;
        let hwnd = Self::target(&state)?;
        let position = client_lparam(hwnd, point)?;
        Self::post(hwnd, WM_MOUSEMOVE, 0, position)?;
        state.pointer = Some(point);
        Ok(())
    }

    fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
        let vk = virtual_key(parse_key(key)?)?;
        let scan = scan_code(vk);
        let extended = matches!(vk, 0x21..=0x28 | 0x2d | 0x2e | 0x5b);
        let mut state = self.state.lock().map_err(|_| "消息输入锁不可用")?;
        let alt_context = vk == 0x12 || state.keys.contains(&0x12);
        let mut bits = 1isize | ((scan as isize) << 16);
        if extended {
            bits |= 1 << 24;
        }
        if alt_context {
            bits |= 1 << 29;
        }
        if !pressed {
            bits |= 3 << 30;
        }
        Self::post(
            Self::target(&state)?,
            match (alt_context, pressed) {
                (true, true) => WM_SYSKEYDOWN,
                (true, false) => WM_SYSKEYUP,
                (false, true) => WM_KEYDOWN,
                (false, false) => WM_KEYUP,
            },
            vk as usize,
            LPARAM(bits),
        )?;
        if pressed {
            if !state.keys.contains(&vk) {
                state.keys.push(vk);
            }
        } else {
            state.keys.retain(|held| *held != vk);
        }
        Ok(())
    }

    fn mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "消息输入锁不可用")?;
        Self::button(&mut state, button, pressed)
    }

    fn release_all(&self) -> Result<(), String> {
        let mut state = self.state.lock().map_err(|_| "消息输入锁不可用")?;
        if state.target.is_none() {
            return Ok(());
        }
        let mut first_error = None;
        for vk in std::mem::take(&mut state.keys) {
            let scan = scan_code(vk);
            let result = Self::post(
                Self::target(&state)?,
                WM_KEYUP,
                vk as usize,
                LPARAM(1 | ((scan as isize) << 16) | (3 << 30)),
            );
            if let Err(error) = result {
                first_error.get_or_insert(error);
            }
        }
        for button in std::mem::take(&mut state.buttons) {
            if let Err(error) = Self::button(&mut state, button, false) {
                first_error.get_or_insert(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for MessageInputDriver {
    fn drop(&mut self) {
        let _ = self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_mapping_supports_recorded_shortcuts() {
        assert_eq!(virtual_key(parse_key("F12").unwrap()).unwrap(), 0x7b);
        assert_eq!(virtual_key(parse_key("ArrowUp").unwrap()).unwrap(), 0x26);
        assert_eq!(virtual_key(parse_key("Ctrl").unwrap()).unwrap(), 0x11);
    }

    #[test]
    fn message_backend_requires_a_valid_target() {
        let driver = MessageInputDriver::default();
        assert!(!driver.requires_foreground());
        assert!(driver.set_target_window("not-a-handle").is_err());
        assert!(driver.click(ScreenPoint { x: 1, y: 1 }).is_err());
    }

    #[test]
    fn message_mode_uses_foreground_sendinput_for_transfer_movement() {
        let driver = WindowsInputDriver::from_selected("message").unwrap();
        assert!(!driver.requires_foreground());
        assert!(driver.requires_foreground_for_transfer_move());
        assert!(driver.requires_foreground_for_transfer_click());
        assert!(driver.movement.is_some());
    }

    #[test]
    fn message_backend_posts_to_a_hidden_target_window() {
        use windows::Win32::Graphics::Gdi::ClientToScreen;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, MSG, PM_REMOVE, PeekMessageW, WINDOW_EX_STYLE,
            WINDOW_STYLE,
        };
        use windows::core::w;

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("input-test"),
                WINDOW_STYLE(0),
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .expect("创建隐藏窗口");
        let driver = MessageInputDriver::default();
        driver
            .set_target_window(&format!("0x{:x}", hwnd.0 as usize))
            .unwrap();
        driver.key("F2", true).unwrap();
        let mut click_point = POINT { x: 10, y: 20 };
        assert!(unsafe { ClientToScreen(hwnd, &mut click_point) }.as_bool());
        driver
            .click(ScreenPoint {
                x: click_point.x,
                y: click_point.y,
            })
            .unwrap();
        let mut message = MSG::default();
        let mut found_key = false;
        let mut found_down = false;
        let mut found_up = false;
        while unsafe { PeekMessageW(&mut message, Some(hwnd), 0, 0, PM_REMOVE) }.as_bool() {
            found_key |= message.message == WM_KEYDOWN && message.wParam.0 == 0x71;
            found_down |=
                message.message == WM_LBUTTONDOWN && message.lParam.0 == ((20 << 16) | 10);
            found_up |= message.message == WM_LBUTTONUP && message.lParam.0 == ((20 << 16) | 10);
        }
        driver.release_all().unwrap();
        unsafe { DestroyWindow(hwnd) }.unwrap();
        assert!(found_key, "后台目标窗口应收到 F2 按下消息");
        assert!(found_down && found_up, "后台目标窗口应收到点击及客户区坐标");
    }
}
