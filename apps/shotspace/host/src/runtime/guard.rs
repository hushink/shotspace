//! 人为干预与急停监听。
//!
//! 自动化会竞争全局鼠标，因此必须提供不依赖窗口焦点的退出通道：
//! - 全局急停热键（Ctrl + Alt + F12）：无论焦点在哪都能立即暂停运行时；
//! - 低级键鼠钩子：检测到真实用户输入（忽略程序注入的带 INJECTED 标记
//!   事件）时立即暂停，把鼠标 / 键盘控制权还给用户。
//!
//! 监听线程只做轻量通知（向有界通道 try_send）；真正的暂停动作由运行时
//! 循环串行执行，避免在系统钩子回调里做重活。

use std::sync::mpsc::SyncSender;
use std::sync::{OnceLock, mpsc};

/// 急停热键显示名。
pub const EMERGENCY_HOTKEY_LABEL: &str = "Ctrl+Alt+F12";

/// 人为干预原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InterventionReason {
    /// 按下全局急停热键。
    EmergencyHotkey,
    /// 检测到真实用户键鼠输入。
    UserInput,
}

static INTERVENTION_TX: OnceLock<SyncSender<InterventionReason>> = OnceLock::new();

#[cfg(target_os = "windows")]
const HOTKEY_ID: i32 = 0x5348;

#[cfg(target_os = "windows")]
const KEYBOARD_INJECTED_FLAG: u32 = 0x10;

#[cfg(target_os = "windows")]
const MOUSE_INJECTED_FLAG: u32 = 0x01;

/// 低级键盘钩子事件是否由程序注入（应忽略）。
pub fn keyboard_event_is_injected(flags: u32) -> bool {
    flags & KEYBOARD_INJECTED_FLAG != 0
}

/// 低级鼠标钩子事件是否由程序注入（应忽略）。
pub fn mouse_event_is_injected(flags: u32) -> bool {
    flags & MOUSE_INJECTED_FLAG != 0
}

fn notify(reason: InterventionReason) {
    if let Some(tx) = INTERVENTION_TX.get() {
        let _ = tx.try_send(reason);
    }
}

/// 启动全局急停热键与真实用户输入监听；回调通过通道投递。
pub fn spawn_intervention_watcher(tx: SyncSender<InterventionReason>) -> Result<(), String> {
    if INTERVENTION_TX.set(tx).is_err() {
        return Err("人为干预监听已启动".to_string());
    }
    spawn_platform_watchers()
}

#[cfg(target_os = "windows")]
fn spawn_platform_watchers() -> Result<(), String> {
    let hotkey = spawn_hotkey_thread();
    let hooks = spawn_input_hook_thread();
    match (hotkey, hooks) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(hotkey), Ok(())) => Err(format!("全局急停热键不可用：{hotkey}")),
        (Ok(()), Err(hooks)) => Err(format!("用户输入监听不可用：{hooks}")),
        (Err(hotkey), Err(hooks)) => Err(format!(
            "全局急停热键不可用：{hotkey}；用户输入监听不可用：{hooks}"
        )),
    }
}

#[cfg(not(target_os = "windows"))]
fn spawn_platform_watchers() -> Result<(), String> {
    Ok(())
}

#[cfg(target_os = "windows")]
fn spawn_hotkey_thread() -> Result<(), String> {
    use std::time::Duration;

    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, RegisterHotKey, VK_F12,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    std::thread::Builder::new()
        .name("shotspace-hotkey".into())
        .spawn(move || {
            let modifiers = HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_ALT.0);
            let registered = unsafe {
                RegisterHotKey(None, HOTKEY_ID, modifiers, u32::from(VK_F12.0))
            };
            if let Err(error) = registered {
                let _ = init_tx.send(Err(error.to_string()));
                return;
            }
            let _ = init_tx.send(Ok(()));
            let mut message = MSG::default();
            loop {
                let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
                if result.0 <= 0 {
                    break;
                }
                if message.message == WM_HOTKEY {
                    notify(InterventionReason::EmergencyHotkey);
                }
            }
        })
        .map_err(|error| error.to_string())?;

    match init_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => result,
        Err(_) => Err("注册急停热键超时".to_string()),
    }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn keyboard_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, KBDLLHOOKSTRUCT,
    };

    if code >= 0 {
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if !keyboard_event_is_injected(info.flags.0) {
            notify(InterventionReason::UserInput);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn mouse_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{CallNextHookEx, MSLLHOOKSTRUCT};

    if code >= 0 {
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if !mouse_event_is_injected(info.flags) {
            notify(InterventionReason::UserInput);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(target_os = "windows")]
fn spawn_input_hook_thread() -> Result<(), String> {
    use std::time::Duration;

    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    };

    let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    std::thread::Builder::new()
        .name("shotspace-input-guard".into())
        .spawn(move || {
            let keyboard = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0) };
            let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) };
            let (keyboard, mouse) = match (keyboard, mouse) {
                (Ok(keyboard), Ok(mouse)) => (keyboard, mouse),
                (Ok(keyboard), Err(error)) => {
                    let _ = unsafe { UnhookWindowsHookEx(keyboard) };
                    let _ = init_tx.send(Err(error.to_string()));
                    return;
                }
                (Err(error), Ok(mouse)) => {
                    let _ = unsafe { UnhookWindowsHookEx(mouse) };
                    let _ = init_tx.send(Err(error.to_string()));
                    return;
                }
                (Err(keyboard), Err(mouse)) => {
                    let _ = init_tx.send(Err(format!("{keyboard}; {mouse}")));
                    return;
                }
            };
            let _ = init_tx.send(Ok(()));
            let mut message = MSG::default();
            loop {
                let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
                if result.0 <= 0 {
                    break;
                }
            }
            let _ = unsafe { UnhookWindowsHookEx(keyboard) };
            let _ = unsafe { UnhookWindowsHookEx(mouse) };
        })
        .map_err(|error| error.to_string())?;

    match init_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(result) => result,
        Err(_) => Err("安装用户输入监听超时".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injected_flags_are_classified() {
        assert!(keyboard_event_is_injected(KEYBOARD_INJECTED_FLAG));
        assert!(!keyboard_event_is_injected(0));
        assert!(mouse_event_is_injected(MOUSE_INJECTED_FLAG));
        assert!(!mouse_event_is_injected(0));
    }

    #[test]
    fn intervention_reasons_are_distinct() {
        assert_ne!(
            InterventionReason::EmergencyHotkey,
            InterventionReason::UserInput
        );
        assert_eq!(EMERGENCY_HOTKEY_LABEL, "Ctrl+Alt+F12");
    }
}
