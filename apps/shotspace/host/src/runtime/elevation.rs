//! Windows 权限辅助：检测游戏进程完整性级别并在需要时请求以管理员身份重启。
//!
//! Windows UIPI 会静默阻止非提升进程向管理员进程注入键鼠（SendInput 可能返回成功
//! 但游戏收不到事件），因此需要在启动时提升权限，并在注入前做明确的前置校验。

use std::ffi::OsString;

/// 目标进程完整性级别高于自身时，需要提升自身权限才能注入键鼠。
pub fn integrity_requires_elevation(self_rid: u32, target_rid: u32) -> bool {
    target_rid > self_rid
}

/// 是否在本地调试时通过环境变量显式跳过自动提权重启。
pub fn is_elevation_suppressed(flag: Option<&str>) -> bool {
    matches!(
        flag.map(str::trim),
        Some(value)
            if !value.is_empty()
                && value != "0"
                && !value.eq_ignore_ascii_case("false")
    )
}

/// 按 Windows 命令行规则引用单个参数。
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|ch| ch.is_whitespace() || ch == '"') {
        return arg.to_string();
    }
    let mut quoted = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
            quoted.push('"');
            backslashes = 0;
        } else {
            quoted.push_str(&"\\".repeat(backslashes));
            backslashes = 0;
            quoted.push(ch);
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

/// 拼接命令行参数（含引用）。
pub fn join_windows_args(args: impl IntoIterator<Item = OsString>) -> Option<String> {
    let parts: Vec<String> = args
        .into_iter()
        .map(|arg| quote_windows_arg(&arg.to_string_lossy()))
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

/// 当前进程是否已提升（高完整性级别及以上）。
#[cfg(target_os = "windows")]
pub fn is_process_elevated() -> bool {
    current_process_integrity_level().is_some_and(|rid| rid >= 0x3000)
}

/// 当前进程的完整性级别 RID。
#[cfg(target_os = "windows")]
pub fn current_process_integrity_level() -> Option<u32> {
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe { process_integrity_level_handle(GetCurrentProcess()) }
}

/// 读取指定进程的完整性级别 RID。
#[cfg(target_os = "windows")]
pub fn process_integrity_level(pid: u32) -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let level = process_integrity_level_handle(process);
        let _ = CloseHandle(process);
        level
    }
}

#[cfg(target_os = "windows")]
unsafe fn process_integrity_level_handle(
    process: windows::Win32::Foundation::HANDLE,
) -> Option<u32> {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenIntegrityLevel,
        TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::OpenProcessToken;

    unsafe {
        let mut token = HANDLE(std::ptr::null_mut());
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TokenIntegrityLevel, None, 0, &mut needed);
        if needed == 0 {
            let _ = CloseHandle(token);
            return None;
        }
        let words = (needed as usize).div_ceil(size_of::<usize>());
        let mut buffer = vec![0usize; words];
        let mut returned = 0u32;
        let result = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            needed,
            &mut returned,
        );
        let mut rid = None;
        if result.is_ok() {
            let label = &*(buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>());
            let sid = label.Label.Sid;
            if !sid.0.is_null() {
                let count_ptr = GetSidSubAuthorityCount(sid);
                if !count_ptr.is_null() {
                    let count = *count_ptr as u32;
                    if count > 0 {
                        let rid_ptr = GetSidSubAuthority(sid, count - 1);
                        if !rid_ptr.is_null() {
                            rid = Some(*rid_ptr);
                        }
                    }
                }
            }
        }
        let _ = CloseHandle(token);
        rid
    }
}

/// 非管理员启动时通过 UAC 重新以管理员身份启动应用。
/// 返回 `true` 表示当前进程应退出：新进程已启动，或用户未授予权限。
#[cfg(target_os = "windows")]
pub fn relaunch_elevated_if_needed() -> bool {
    if cfg!(debug_assertions)
        && is_elevation_suppressed(std::env::var("SHOTSPACE_NO_ELEVATE").ok().as_deref())
    {
        return false;
    }
    if is_process_elevated() {
        return false;
    }
    if !confirm_elevation_request() {
        return true;
    }
    let Ok(exe) = std::env::current_exe() else {
        show_elevation_required_message();
        return true;
    };
    let params = join_windows_args(std::env::args_os().skip(1));
    let exe_wide = wide_null(exe.as_os_str());
    let params_wide = params.as_deref().map(wide_null);
    let result = unsafe {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        ShellExecuteW(
            None,
            windows::core::w!("runas"),
            PCWSTR(exe_wide.as_ptr()),
            params_wide
                .as_ref()
                .map_or(PCWSTR::null(), |wide| PCWSTR(wide.as_ptr())),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (result.0 as isize) <= 32 {
        show_elevation_required_message();
    }
    true
}

#[cfg(target_os = "windows")]
fn confirm_elevation_request() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDOK, MB_ICONWARNING, MB_OKCANCEL, MB_SETFOREGROUND, MB_TOPMOST,
    };

    unsafe {
        MessageBoxW(
            None,
            windows::core::w!("传奇助手必须以管理员身份启动。\n\n点击“确定”后将弹出 Windows 授权窗口；请使用管理员账号授权。"),
            windows::core::w!("传奇助手 · 需要以管理员身份启动"),
            MB_OKCANCEL | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        ) == IDOK
    }
}

#[cfg(target_os = "windows")]
fn show_elevation_required_message() {
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    };

    let _ = unsafe {
        MessageBoxW(
            None,
            windows::core::w!("未获得管理员权限，传奇助手无法启动。请重新运行，并在系统授权提示中使用管理员账号允许。"),
            windows::core::w!("传奇助手 · 需要管理员权限"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
}

#[cfg(target_os = "windows")]
fn wide_null(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    value
        .as_ref()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(not(target_os = "windows"))]
pub fn relaunch_elevated_if_needed() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn higher_integrity_target_requires_elevation() {
        assert!(integrity_requires_elevation(0x2000, 0x3000));
        assert!(!integrity_requires_elevation(0x3000, 0x3000));
        assert!(!integrity_requires_elevation(0x3000, 0x2000));
    }

    #[test]
    fn elevation_skip_flag_is_parsed() {
        assert!(!is_elevation_suppressed(None));
        assert!(!is_elevation_suppressed(Some("")));
        assert!(!is_elevation_suppressed(Some("0")));
        assert!(!is_elevation_suppressed(Some("false")));
        assert!(is_elevation_suppressed(Some("1")));
        assert!(is_elevation_suppressed(Some("true")));
    }

    #[test]
    fn windows_arguments_are_quoted() {
        assert_eq!(quote_windows_arg("plain"), "plain");
        assert_eq!(quote_windows_arg("two words"), "\"two words\"");
        assert_eq!(quote_windows_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(
            join_windows_args([
                OsString::from("--flag"),
                OsString::from("hello world"),
            ]),
            Some("--flag \"hello world\"".to_string())
        );
        assert_eq!(join_windows_args([]), None);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn current_process_integrity_level_is_readable() {
        let current = current_process_integrity_level().expect("应可读取当前进程完整性级别");
        assert!(current >= 0x1000);
        assert_eq!(
            process_integrity_level(std::process::id()),
            Some(current)
        );
    }
}
