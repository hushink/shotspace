//! 窗口扫描与匹配规则求值。
//!
//! 窗口枚举、句柄、类名与进程路径使用 Win32 API；截图仍由后续的 xcap 管线负责。

use std::borrow::Cow;
use std::time::Instant;

use legend_coords::{CLASSIC_HEIGHT, CLASSIC_WIDTH, CoordinateMapper, InternalPoint, MapPoint};
use regex::RegexBuilder;
use serde::Serialize;

use crate::plan::{MatchField, MatchOperator, MatchRules, RuleGroup, RuleLogic, WindowBinding};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
/// 命中匹配规则的窗口。
pub struct WindowCandidate {
    /// 稳定的窗口指纹。
    pub fingerprint: String,
    /// 进程名（含 `.exe`）。
    pub process_name: String,
    /// 进程完整路径。
    pub process_path: String,
    /// 应用名（可执行文件主名）。
    pub app_name: String,
    /// 窗口标题。
    pub title: String,
    /// 窗口类名。
    pub class_name: String,
    /// 窗口句柄（十六进制）。
    pub handle: String,
    /// 客户区宽度。
    pub width: u32,
    /// 客户区高度。
    pub height: u32,
    /// 是否最小化。
    pub minimized: bool,
    /// 命中的规则组名称。
    pub matched_group: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
/// 已激活并定位到屏幕坐标的匹配窗口。
pub struct WindowTarget {
    /// 窗口句柄（十六进制）。
    pub handle: String,
    /// 客户区屏幕 X。
    pub x: i32,
    /// 客户区屏幕 Y。
    pub y: i32,
    /// 客户区宽度。
    pub width: u32,
    /// 客户区高度。
    pub height: u32,
    /// 窗口标题。
    pub title: String,
    /// 进程名。
    pub process_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
/// 一次窗口扫描的结果。
pub struct WindowScanResult {
    /// 枚举到的候选窗口总数。
    pub scanned: usize,
    /// 命中规则的窗口。
    pub matched: Vec<WindowCandidate>,
    /// 扫描耗时（毫秒）。
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
/// 从系统枚举出的窗口快照。
pub struct ScannedWindow {
    pub fingerprint: String,
    pub process_name: String,
    pub process_path: String,
    pub app_name: String,
    pub title: String,
    pub class_name: String,
    pub handle: String,
    pub width: u32,
    pub height: u32,
    pub visible: bool,
    pub minimized: bool,
    pub responsive: bool,
}

/// 扫描当前桌面并按方案规则筛选窗口。
pub fn scan(binding: &WindowBinding) -> WindowScanResult {
    let started = Instant::now();
    let windows = enumerate_windows();
    let matched = match_windows(binding, &windows);
    WindowScanResult {
        scanned: windows.len(),
        matched,
        elapsed_ms: started.elapsed().as_millis() as u64,
    }
}

/// 按当前规则选出第一个命中的窗口，不激活、不修改运行时。
pub fn first_matched_window(binding: &WindowBinding) -> Option<WindowCandidate> {
    let windows = enumerate_windows();
    match_windows(binding, &windows).into_iter().next()
}

/// 客户区比例坐标 → 地图格坐标。
///
/// 比例为叠层客户区内的 0..1 相对位置，因此结果不受窗口尺寸和 DPI 影响。
pub fn map_point_from_ratio(player: MapPoint, x_ratio: f64, y_ratio: f64) -> MapPoint {
    let mapper = CoordinateMapper::default();
    let internal = InternalPoint::new(
        (x_ratio.clamp(0.0, 1.0) * f64::from(CLASSIC_WIDTH)).round() as i64,
        (y_ratio.clamp(0.0, 1.0) * f64::from(CLASSIC_HEIGHT)).round() as i64,
    );
    mapper.internal_to_map(player, internal)
}

/// 激活第一个命中规则的窗口，并返回其客户区屏幕坐标。
///
/// 该操作只服务于圈选预览，不加入运行态实例，也不改变运行中的窗口绑定。
pub fn focus_first_matched(binding: &WindowBinding) -> Option<WindowTarget> {
    let candidate = first_matched_window(binding)?;
    #[cfg(target_os = "windows")]
    let bounds = unsafe { activate_window(&candidate.handle)? };
    #[cfg(not(target_os = "windows"))]
    let _ = &candidate;
    #[cfg(not(target_os = "windows"))]
    return None;
    #[cfg(target_os = "windows")]
    Some(WindowTarget {
        handle: candidate.handle,
        x: bounds.0,
        y: bounds.1,
        width: bounds.2,
        height: bounds.3,
        title: candidate.title,
        process_name: candidate.process_name,
    })
}

#[cfg(target_os = "windows")]
unsafe fn activate_window(handle: &str) -> Option<(i32, i32, u32, u32)> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetClientRect, IsIconic, IsWindowVisible, SW_RESTORE, SW_SHOW,
        SetForegroundWindow, ShowWindow,
    };

    let address = usize::from_str_radix(handle.trim_start_matches("0x"), 16).ok()?;
    let hwnd = HWND(address as *mut c_void);
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else if !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }

    let mut rect = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rect) }.ok()?;
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    let mut origin = POINT { x: 0, y: 0 };
    if !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
        return None;
    }
    Some((origin.x, origin.y, width, height))
}

/// 供运行时扫描复用：枚举桌面窗口快照（包含隐藏与最小化）。
pub(crate) fn runtime_scanned_windows() -> Vec<ScannedWindow> {
    enumerate_windows()
}

/// 读取窗口客户区左上角的桌面屏幕坐标；窗口无效时返回 `None`。
#[cfg(target_os = "windows")]
pub(crate) fn client_origin(handle: &str) -> Option<(i32, i32)> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;

    let address = usize::from_str_radix(handle.trim_start_matches("0x"), 16).ok()?;
    let hwnd = HWND(address as *mut c_void);
    let mut origin = POINT { x: 0, y: 0 };
    if unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
        Some((origin.x, origin.y))
    } else {
        None
    }
}

/// 非 Windows 平台没有桌面窗口扫描。
#[cfg(not(target_os = "windows"))]
pub(crate) fn client_origin(_handle: &str) -> Option<(i32, i32)> {
    None
}

/// 指定窗口是否当前处于系统前台。
#[cfg(target_os = "windows")]
pub(crate) fn is_foreground(handle: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let Ok(address) = usize::from_str_radix(handle.trim_start_matches("0x"), 16) else {
        return false;
    };
    let foreground = unsafe { GetForegroundWindow() };
    foreground.0 as usize == address && address != 0
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn is_foreground(_handle: &str) -> bool {
    false
}

/// 纯匹配函数；便于在不依赖桌面环境的情况下验证规则语义。
pub fn match_windows(binding: &WindowBinding, windows: &[ScannedWindow]) -> Vec<WindowCandidate> {
    windows
        .iter()
        .filter(|window| game_root_passes(binding.game_root.as_deref(), window))
        .filter(|window| {
            !binding
                .excluded_window_fingerprints
                .iter()
                .any(|fingerprint| fingerprint == &window.fingerprint)
        })
        .filter(|window| secondary_passes(&binding.match_rules, window))
        .filter_map(|window| {
            let group = binding
                .match_rules
                .groups
                .iter()
                .find(|group| group_matches(group, window))?;
            Some(WindowCandidate {
                fingerprint: window.fingerprint.clone(),
                process_name: window.process_name.clone(),
                process_path: window.process_path.clone(),
                app_name: window.app_name.clone(),
                title: window.title.clone(),
                class_name: window.class_name.clone(),
                handle: window.handle.clone(),
                width: window.width,
                height: window.height,
                minimized: window.minimized,
                matched_group: group.name.clone(),
            })
        })
        .collect()
}

fn game_root_passes(root: Option<&str>, window: &ScannedWindow) -> bool {
    let Some(root) = root.map(str::trim).filter(|root| !root.is_empty()) else {
        return true;
    };
    let root = root.replace('\\', "/").to_lowercase();
    let root = root.trim_end_matches('/');
    let path = window.process_path.replace('\\', "/").to_lowercase();
    path == root || path.starts_with(&format!("{root}/"))
}

fn secondary_passes(rules: &MatchRules, window: &ScannedWindow) -> bool {
    let secondary = &rules.secondary_check;
    if window.width < secondary.min_width || window.height < secondary.min_height {
        return false;
    }
    if secondary.require_process_responsive && !window.responsive {
        return false;
    }
    !secondary
        .title_excludes
        .iter()
        .filter(|excluded| !excluded.is_empty())
        .any(|excluded| contains_ignore_case(&window.title, excluded))
}

fn group_matches(group: &RuleGroup, window: &ScannedWindow) -> bool {
    if group.conditions.is_empty() {
        return false;
    }
    let mut matches = group.conditions.iter().map(|condition| {
        condition_matches(
            condition.field,
            condition.operator,
            &condition.value,
            window,
        )
    });
    match group.logic {
        RuleLogic::And => matches.all(|matched| matched),
        RuleLogic::Or => matches.any(|matched| matched),
    }
}

fn condition_matches(
    field: MatchField,
    operator: MatchOperator,
    expected: &str,
    window: &ScannedWindow,
) -> bool {
    let value = field_value(field, window);
    match operator {
        MatchOperator::Prefix => value.to_lowercase().starts_with(&expected.to_lowercase()),
        MatchOperator::Contains => contains_ignore_case(&value, expected),
        MatchOperator::Regex => RegexBuilder::new(expected)
            .case_insensitive(true)
            .build()
            .map(|regex| regex.is_match(&value))
            .unwrap_or(false),
    }
}

fn field_value<'a>(field: MatchField, window: &'a ScannedWindow) -> Cow<'a, str> {
    match field {
        MatchField::ProcessName => Cow::Borrowed(&window.process_name),
        MatchField::WindowTitle => Cow::Borrowed(&window.title),
        MatchField::ProcessPath => Cow::Borrowed(&window.process_path),
        MatchField::AppName => Cow::Borrowed(&window.app_name),
        MatchField::WindowClass => Cow::Borrowed(&window.class_name),
        MatchField::WindowHandle => Cow::Borrowed(&window.handle),
        MatchField::WindowSize => Cow::Owned(format!("{}×{}", window.width, window.height)),
    }
}

fn contains_ignore_case(value: &str, expected: &str) -> bool {
    value.to_lowercase().contains(&expected.to_lowercase())
}

fn fingerprint(process_path: &str, class_name: &str, title: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in process_path
        .bytes()
        .chain([0u8])
        .chain(class_name.bytes())
        .chain([0u8])
        .chain(title.bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:08X}", (hash ^ (hash >> 32)) as u32)
}

#[cfg(target_os = "windows")]
fn enumerate_windows() -> Vec<ScannedWindow> {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::UI::WindowsAndMessaging::EnumWindows;

    let mut windows = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(enum_window),
            LPARAM(&mut windows as *mut Vec<ScannedWindow> as isize),
        );
    }
    windows
}

#[cfg(not(target_os = "windows"))]
fn enumerate_windows() -> Vec<ScannedWindow> {
    Vec::new()
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn enum_window(
    hwnd: windows::Win32::Foundation::HWND,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::core::BOOL {
    let windows = unsafe { &mut *(lparam.0 as *mut Vec<ScannedWindow>) };
    if let Some(window) = unsafe { snapshot_window(hwnd) } {
        windows.push(window);
    }
    windows::core::BOOL(1)
}

#[cfg(target_os = "windows")]
unsafe fn snapshot_window(hwnd: windows::Win32::Foundation::HWND) -> Option<ScannedWindow> {
    use std::path::Path;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetClientRect, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindowVisible,
    };

    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || pid == std::process::id() {
        return None;
    }

    let text_length = unsafe { GetWindowTextLengthW(hwnd) };
    if text_length <= 0 {
        return None;
    }
    let mut title_buffer = vec![0u16; text_length as usize + 1];
    let title_length = unsafe { GetWindowTextW(hwnd, &mut title_buffer) };
    if title_length <= 0 {
        return None;
    }
    let title = String::from_utf16_lossy(&title_buffer[..title_length as usize]);
    if title.trim().is_empty() {
        return None;
    }

    let mut class_buffer = [0u16; 256];
    let class_length = unsafe { GetClassNameW(hwnd, &mut class_buffer) };
    let class_name = String::from_utf16_lossy(&class_buffer[..class_length.max(0) as usize]);

    let mut rect = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rect) };
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    if width == 0 || height == 0 {
        return None;
    }

    let process_path = unsafe { process_path_from_pid(pid) }.unwrap_or_default();
    let process_name = Path::new(&process_path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let app_name = Path::new(&process_path)
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let handle = format!("0x{:X}", hwnd.0 as usize);
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let minimized = unsafe { IsIconic(hwnd).as_bool() };
    let responsive = !unsafe { IsHungAppWindow(hwnd).as_bool() };

    Some(ScannedWindow {
        fingerprint: fingerprint(&process_path, &class_name, &title),
        process_name,
        process_path,
        app_name,
        title,
        class_name,
        handle,
        width,
        height,
        visible,
        minimized,
        responsive,
    })
}

#[cfg(target_os = "windows")]
unsafe fn process_path_from_pid(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    let _ = unsafe { CloseHandle(process) };
    result.ok()?;
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{
        MatchCondition, MatchField, MatchOperator, MatchRules, RuleGroup, RuleLogic,
        SecondaryCheck, WindowBinding,
    };

    fn window(process_name: &str, title: &str, fingerprint: &str) -> ScannedWindow {
        ScannedWindow {
            fingerprint: fingerprint.into(),
            process_name: process_name.into(),
            process_path: format!("E:/Games/{process_name}"),
            app_name: process_name.trim_end_matches(".exe").into(),
            title: title.into(),
            class_name: "LegendWindow".into(),
            handle: "0x1A2F".into(),
            width: 1280,
            height: 720,
            visible: true,
            minimized: false,
            responsive: true,
        }
    }

    fn condition(field: MatchField, operator: MatchOperator, value: &str) -> MatchCondition {
        MatchCondition {
            field,
            operator,
            value: value.into(),
        }
    }

    fn binding(groups: Vec<RuleGroup>) -> WindowBinding {
        WindowBinding {
            match_rules: MatchRules {
                groups,
                secondary_check: SecondaryCheck {
                    min_width: 1024,
                    min_height: 720,
                    ..Default::default()
                },
            },
            ..Default::default()
        }
    }

    fn group(name: &str, logic: RuleLogic, conditions: Vec<MatchCondition>) -> RuleGroup {
        RuleGroup {
            id: format!("group-{name}").into(),
            name: name.into(),
            logic,
            conditions,
        }
    }

    #[test]
    fn matches_fields_and_operators_with_group_logic() {
        let windows = vec![
            window("game.exe", "地狱杀神 · 0729-0730区", "A1"),
            window("tool.exe", "更新程序", "B2"),
        ];
        let rules = binding(vec![group(
            "主窗口",
            RuleLogic::And,
            vec![
                condition(MatchField::ProcessName, MatchOperator::Prefix, "game"),
                condition(MatchField::WindowTitle, MatchOperator::Contains, "地狱"),
                condition(MatchField::WindowSize, MatchOperator::Contains, "1280×720"),
            ],
        )]);

        let matched = match_windows(&rules, &windows);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].fingerprint, "A1");
        assert_eq!(matched[0].matched_group, "主窗口");
    }

    #[test]
    fn or_logic_and_regex_match_windows() {
        let windows = vec![window("legend.exe", "传奇 · 0730区", "C3")];
        let rules = binding(vec![group(
            "兼容",
            RuleLogic::Or,
            vec![
                condition(
                    MatchField::ProcessName,
                    MatchOperator::Contains,
                    "not-there",
                ),
                condition(
                    MatchField::ProcessPath,
                    MatchOperator::Regex,
                    r"E:/Games/legend\.exe",
                ),
                condition(MatchField::WindowTitle, MatchOperator::Regex, r"不存在.*"),
            ],
        )]);

        let matched = match_windows(&rules, &windows);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].matched_group, "兼容");
    }

    #[test]
    fn secondary_checks_and_exclusions_filter_windows() {
        let mut rules = binding(vec![group(
            "主窗口",
            RuleLogic::And,
            vec![condition(
                MatchField::ProcessName,
                MatchOperator::Prefix,
                "game",
            )],
        )]);
        rules.excluded_window_fingerprints.push("EXCLUDED".into());
        let excluded = window("game.exe", "地狱杀神", "EXCLUDED");
        let mut small = window("game.exe", "地狱杀神", "SMALL");
        small.width = 800;
        let candidate = window("game.exe", "地狱杀神", "CANDIDATE");

        let matched = match_windows(&rules, &[excluded, small, candidate]);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].fingerprint, "CANDIDATE");
    }

    #[test]
    fn hidden_and_minimized_windows_are_still_candidates() {
        let rules = binding(vec![group(
            "主窗口",
            RuleLogic::And,
            vec![condition(
                MatchField::ProcessName,
                MatchOperator::Prefix,
                "game",
            )],
        )]);
        let mut hidden = window("game.exe", "地狱杀神", "HIDDEN");
        hidden.visible = false;
        hidden.minimized = true;

        let matched = match_windows(&rules, &[hidden]);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].fingerprint, "HIDDEN");
    }

    #[test]
    fn client_ratio_maps_to_the_same_tile_at_any_window_size() {
        let player = MapPoint::new(333, 333);
        assert_eq!(
            map_point_from_ratio(player, 0.5, 0.5),
            MapPoint::new(333, 336)
        );
    }

    #[test]
    fn game_root_restricts_candidates_to_the_configured_directory() {
        let mut rules = binding(vec![group(
            "主窗口",
            RuleLogic::And,
            vec![condition(
                MatchField::ProcessName,
                MatchOperator::Prefix,
                "game",
            )],
        )]);
        rules.game_root = Some(r"E:\Games".into());
        let inside = window("game.exe", "地狱杀神", "INSIDE");
        let mut outside = window("game.exe", "地狱杀神", "OUTSIDE");
        outside.process_path = "D:/Other/game.exe".into();

        let matched = match_windows(&rules, &[inside, outside]);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].fingerprint, "INSIDE");
    }
}
