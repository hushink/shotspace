//! Interception 的最小 Rust FFI 适配。只发送键鼠输入，不拦截或过滤设备事件。
//! 驱动由用户预先安装；仅从程序目录或显式指定的绝对路径加载匹配架构的 DLL。

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use legend_coords::ScreenPoint;
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_RBUTTONDOWN,
};
use windows::core::{PCSTR, PCWSTR};

use crate::plan::MouseButton;

use super::super::adapters::{
    CLICK_HOLD_MS, CURSOR_SETTLE_MS, TRANSFER_MOVE_CLICK_HOLD_MS,
    TRANSFER_MOVE_DOUBLE_CLICK_GAP_MS, parse_key,
};
use super::super::driver::InputDriver;
use super::super::guard::{expect_hid_key_event, expect_hid_mouse_event};
use super::{scan_code, virtual_key};

type CreateContext = unsafe extern "C" fn() -> *mut c_void;
type DestroyContext = unsafe extern "C" fn(*mut c_void);
type SendStroke = unsafe extern "C" fn(*mut c_void, i32, *const c_void, u32) -> i32;
type GetHardwareId = unsafe extern "C" fn(*mut c_void, i32, *mut c_void, u32) -> u32;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct MouseStroke {
    state: u16,
    flags: u16,
    rolling: i16,
    x: i32,
    y: i32,
    information: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct KeyStroke {
    code: u16,
    state: u16,
    information: u32,
}

struct HidState {
    module: HMODULE,
    context: usize,
    destroy: DestroyContext,
    send: SendStroke,
    keyboard: i32,
    mouse: i32,
    keys: Vec<u16>,
    buttons: Vec<MouseButton>,
}

// Interception 的 context 和 DLL 句柄只在 Mutex 保护下访问。
unsafe impl Send for HidState {}

impl HidState {
    fn send_mouse(&self, stroke: MouseStroke) -> Result<(), String> {
        let message = match stroke.state {
            0x001 => Some(WM_LBUTTONDOWN),
            0x004 => Some(WM_RBUTTONDOWN),
            0x010 => Some(WM_MBUTTONDOWN),
            _ => None,
        };
        if let Some(message) = message {
            expect_hid_mouse_event(message);
        }
        let sent = unsafe {
            (self.send)(
                self.context as *mut c_void,
                self.mouse,
                &stroke as *const _ as *const c_void,
                1,
            )
        };
        if sent == 1 {
            Ok(())
        } else {
            Err("Interception 鼠标输入发送失败".to_string())
        }
    }

    fn send_key(&self, vk: u16, pressed: bool) -> Result<(), String> {
        let scan = scan_code(vk);
        if scan == 0 {
            return Err(format!("按键 {vk:#x} 无扫描码"));
        }
        let extended = matches!(vk, 0x21..=0x28 | 0x2d | 0x2e | 0x5b);
        let stroke = KeyStroke {
            code: scan,
            state: (if pressed { 0 } else { 1 }) | (if extended { 2 } else { 0 }),
            information: 0,
        };
        expect_hid_key_event(scan as u32, pressed);
        let sent = unsafe {
            (self.send)(
                self.context as *mut c_void,
                self.keyboard,
                &stroke as *const _ as *const c_void,
                1,
            )
        };
        if sent == 1 {
            Ok(())
        } else {
            Err("Interception 键盘输入发送失败".to_string())
        }
    }

    fn button(&mut self, button: MouseButton, pressed: bool) -> Result<(), String> {
        let state = match (button, pressed) {
            (MouseButton::Left, true) => 0x001,
            (MouseButton::Left, false) => 0x002,
            (MouseButton::Right, true) => 0x004,
            (MouseButton::Right, false) => 0x008,
            (MouseButton::Middle, true) => 0x010,
            (MouseButton::Middle, false) => 0x020,
        };
        self.send_mouse(MouseStroke {
            state,
            ..Default::default()
        })?;
        if pressed {
            if !self.buttons.contains(&button) {
                self.buttons.push(button);
            }
        } else {
            self.buttons.retain(|held| *held != button);
        }
        Ok(())
    }

    fn move_to(&self, point: ScreenPoint) -> Result<(), String> {
        let (left, top, width, height) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        if width <= 1 || height <= 1 {
            return Err("虚拟桌面尺寸无效".to_string());
        }
        let x = normalized_coordinate(point.x, left, width);
        let y = normalized_coordinate(point.y, top, height);
        self.send_mouse(MouseStroke {
            flags: 0x001 | 0x002,
            x,
            y,
            ..Default::default()
        })
    }
}

impl Drop for HidState {
    fn drop(&mut self) {
        unsafe {
            (self.destroy)(self.context as *mut c_void);
            let _ = FreeLibrary(self.module);
        }
    }
}

fn normalized_coordinate(position: i32, origin: i32, extent: i32) -> i32 {
    (((position as i64 - origin as i64).clamp(0, extent as i64 - 1) * 65_535) / (extent as i64 - 1))
        as i32
}

fn dll_path() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("SHOTSPACE_INTERCEPTION_DLL") {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("SHOTSPACE_INTERCEPTION_DLL 必须是绝对路径".to_string());
        }
        return Ok(path);
    }
    Ok(std::env::current_exe()
        .map_err(|error| error.to_string())?
        .parent()
        .ok_or("无法定位程序目录")?
        .join("interception.dll"))
}

unsafe fn symbol<T: Copy>(module: HMODULE, name: &'static [u8]) -> Result<T, String> {
    let proc = unsafe { GetProcAddress(module, PCSTR(name.as_ptr())) }.ok_or_else(|| {
        format!(
            "Interception DLL 缺少 {}",
            String::from_utf8_lossy(&name[..name.len() - 1])
        )
    })?;
    Ok(unsafe { std::mem::transmute_copy(&proc) })
}

pub struct InterceptionInputDriver {
    state: Mutex<HidState>,
}

impl InterceptionInputDriver {
    pub fn new() -> Result<Self, String> {
        let path = dll_path()?;
        if !path.is_file() {
            return Err(format!(
                "Interception DLL 不存在：{}；先安装驱动并放置 DLL",
                path.display()
            ));
        }
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }
            .map_err(|error| format!("加载 Interception DLL 失败：{error}"))?;
        let loaded = (|| -> Result<HidState, String> {
            let create: CreateContext =
                unsafe { symbol(module, b"interception_create_context\0")? };
            let destroy: DestroyContext =
                unsafe { symbol(module, b"interception_destroy_context\0")? };
            let send: SendStroke = unsafe { symbol(module, b"interception_send\0")? };
            let hardware_id: GetHardwareId =
                unsafe { symbol(module, b"interception_get_hardware_id\0")? };
            let context = unsafe { create() };
            if context.is_null() {
                return Err("Interception 上下文创建失败；请确认驱动已安装".to_string());
            }
            let find_device = |range: std::ops::RangeInclusive<i32>| {
                range.into_iter().find(|device| {
                    let mut buffer = [0u16; 256];
                    (unsafe {
                        hardware_id(
                            context,
                            *device,
                            buffer.as_mut_ptr() as *mut c_void,
                            std::mem::size_of_val(&buffer) as u32,
                        )
                    }) > 0
                })
            };
            let keyboard = find_device(1..=10);
            let mouse = find_device(11..=20);
            if keyboard.is_none() || mouse.is_none() {
                unsafe {
                    destroy(context);
                }
                return Err("Interception 未发现可用键盘和鼠标设备；请确认驱动已安装".to_string());
            }
            Ok(HidState {
                module,
                context: context as usize,
                destroy,
                send,
                keyboard: keyboard.unwrap(),
                mouse: mouse.unwrap(),
                keys: Vec::new(),
                buttons: Vec::new(),
            })
        })();
        match loaded {
            Ok(state) => Ok(Self {
                state: Mutex::new(state),
            }),
            Err(error) => {
                unsafe {
                    let _ = FreeLibrary(module);
                }
                Err(error)
            }
        }
    }

    fn click_with(&self, point: ScreenPoint, button: MouseButton) -> Result<(), String> {
        self.move_pointer(point)?;
        std::thread::sleep(Duration::from_millis(CURSOR_SETTLE_MS));
        self.mouse_button(button, true)?;
        std::thread::sleep(Duration::from_millis(CLICK_HOLD_MS));
        self.mouse_button(button, false)
    }
}

impl InputDriver for InterceptionInputDriver {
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
        self.state
            .lock()
            .map_err(|_| "HID 输入锁不可用".to_string())?
            .move_to(point)
    }
    fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
        let vk = virtual_key(parse_key(key)?)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| "HID 输入锁不可用".to_string())?;
        state.send_key(vk, pressed)?;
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
        self.state
            .lock()
            .map_err(|_| "HID 输入锁不可用".to_string())?
            .button(button, pressed)
    }
    fn release_all(&self) -> Result<(), String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "HID 输入锁不可用".to_string())?;
        let mut first_error = None;
        for vk in std::mem::take(&mut state.keys) {
            if let Err(error) = state.send_key(vk, false) {
                first_error.get_or_insert(error);
            }
        }
        for button in std::mem::take(&mut state.buttons) {
            if let Err(error) = state.button(button, false) {
                first_error.get_or_insert(error);
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

impl Drop for InterceptionInputDriver {
    fn drop(&mut self) {
        let _ = self.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interception_abi_and_virtual_desktop_coordinates() {
        assert_eq!(std::mem::size_of::<MouseStroke>(), 20);
        assert_eq!(std::mem::size_of::<KeyStroke>(), 8);
        assert_eq!(normalized_coordinate(-1920, -1920, 3840), 0);
        assert_eq!(normalized_coordinate(1919, -1920, 3840), 65_535);
    }
}
