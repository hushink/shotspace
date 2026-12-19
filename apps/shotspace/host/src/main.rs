// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    #[cfg(target_os = "windows")]
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;

        let path = std::env::temp_dir().join("shotspace-startup-error.log");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(file, "{info}");
        }
    }));

    #[cfg(target_os = "windows")]
    if shotspace_lib::runtime::relaunch_elevated_if_needed() {
        return;
    }

    #[cfg(target_os = "windows")]
    let _single_instance = match SingleInstance::acquire() {
        Ok(Some(instance)) => instance,
        Ok(None) => {
            show_startup_message("Shotspace 已在运行，请从任务栏通知区域打开。");
            return;
        }
        Err(error) => {
            eprintln!("无法确认 Shotspace 是否已在运行：{error}");
            show_startup_message("无法确认 Shotspace 是否已在运行，请稍后重试。");
            return;
        }
    };

    shotspace_lib::run()
}

#[cfg(target_os = "windows")]
struct SingleInstance(windows::Win32::Foundation::HANDLE);

#[cfg(target_os = "windows")]
impl SingleInstance {
    fn acquire() -> windows::core::Result<Option<Self>> {
        use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
        use windows::Win32::System::Threading::CreateMutexW;

        unsafe {
            let handle = CreateMutexW(
                None,
                false,
                windows::core::w!("Global\\com.hushink.shotspace"),
            )?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Ok(None);
            }
            Ok(Some(Self(handle)))
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(target_os = "windows")]
fn show_startup_message(message: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND,
    };
    let message: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(
            None,
            windows::core::PCWSTR(message.as_ptr()),
            windows::core::w!("Shotspace"),
            MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND,
        );
    }
}
