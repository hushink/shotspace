use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindowBuilder, Wry,
    image::Image,
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
};

pub const TRAY_ID: &str = "main-tray";
pub const TRAY_WINDOW_LABEL: &str = "tray";
pub const NAVIGATE_EVENT: &str = "tray-navigate";
pub const SERVICE_EVENT: &str = "tray-service";
pub const MENU_STATE_EVENT: &str = "tray-menu-state";

pub const TRAY_MENU_WIDTH: f64 = 320.0;
pub const TRAY_MENU_HEIGHT: f64 = 302.0;

static EXITING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayStatus {
    Unlicensed,
    Running,
    Queued,
    Error,
    Paused,
    Idle,
}

impl TrayStatus {
    pub fn parse(value: &str) -> Self {
        match value {
            "running" => Self::Running,
            "queued" => Self::Queued,
            "error" => Self::Error,
            "paused" => Self::Paused,
            "idle" => Self::Idle,
            _ => Self::Unlicensed,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Unlicensed => "未激活",
            Self::Running => "运行中",
            Self::Queued => "待运行",
            Self::Error => "异常",
            Self::Paused => "已暂停",
            Self::Idle => "未运行",
        }
    }

    fn icon(self) -> tauri::Result<Image<'static>> {
        let bytes: &'static [u8] = match self {
            Self::Unlicensed => include_bytes!("../icons/tray/status-locked.png"),
            Self::Running => include_bytes!("../icons/tray/status-running.png"),
            Self::Queued => include_bytes!("../icons/tray/status-queued.png"),
            Self::Error => include_bytes!("../icons/tray/status-error.png"),
            Self::Paused => include_bytes!("../icons/tray/status-paused.png"),
            Self::Idle => include_bytes!("../icons/tray/status-idle.png"),
        };
        Image::from_bytes(bytes)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct TrayCounts {
    running: u32,
    waiting: u32,
    error: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayMenuState {
    activated: bool,
    status: String,
    version: String,
    running: u32,
    waiting: u32,
    error: u32,
}

pub struct TrayRuntime {
    tray: TrayIcon<Wry>,
    activated: AtomicBool,
    status: Mutex<TrayStatus>,
    counts: Mutex<TrayCounts>,
    version: String,
}

impl TrayRuntime {
    fn snapshot(&self) -> TrayMenuState {
        let counts = self.counts.lock().map(|value| *value).unwrap_or_default();
        let status = self
            .status
            .lock()
            .map(|value| *value)
            .unwrap_or(TrayStatus::Unlicensed);
        TrayMenuState {
            activated: self.activated.load(Ordering::SeqCst),
            status: status.label().to_string(),
            version: self.version.clone(),
            running: counts.running,
            waiting: counts.waiting,
            error: counts.error,
        }
    }
}

pub fn begin_exit() {
    EXITING.store(true, Ordering::SeqCst);
}

pub fn is_exiting() -> bool {
    EXITING.load(Ordering::SeqCst)
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(TrayStatus::Unlicensed.icon()?)
        .show_menu_on_left_click(false)
        .tooltip("传奇助手 · 未激活")
        .on_tray_icon_event(handle_tray_event)
        .build(app)?;

    WebviewWindowBuilder::new(app, TRAY_WINDOW_LABEL, WebviewUrl::App("index.html".into()))
        .title("传奇助手")
        .inner_size(TRAY_MENU_WIDTH, TRAY_MENU_HEIGHT)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .background_color(tauri::window::Color(0, 0, 0, 0))
        .always_on_top(true)
        .skip_taskbar(true)
        .shadow(false)
        .visible(false)
        .focused(true)
        .initialization_script("window.__SHOTSPACE_TRAY__ = true;")
        .build()?;

    app.manage(TrayRuntime {
        tray,
        activated: AtomicBool::new(false),
        status: Mutex::new(TrayStatus::Unlicensed),
        counts: Mutex::new(TrayCounts::default()),
        version: app.package_info().version.to_string(),
    });
    Ok(())
}

#[tauri::command]
pub fn sync_tray_state(
    runtime: State<'_, TrayRuntime>,
    license: State<'_, crate::license::LicenseStore>,
    activated: bool,
    status: String,
    running: u32,
    waiting: u32,
    error: u32,
) -> Result<(), String> {
    let status = TrayStatus::parse(&status);
    let activated =
        activated && license.require_active().is_ok() && status != TrayStatus::Unlicensed;
    runtime.activated.store(activated, Ordering::SeqCst);
    *runtime.status.lock().map_err(|err| err.to_string())? = status;
    *runtime.counts.lock().map_err(|err| err.to_string())? = TrayCounts {
        running,
        waiting,
        error,
    };
    runtime
        .tray
        .set_icon(Some(status.icon().map_err(|error| error.to_string())?))
        .map_err(|error| error.to_string())?;
    runtime
        .tray
        .set_tooltip(Some(format!("传奇助手 · {}", status.label())))
        .map_err(|error| error.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn tray_menu_state(runtime: State<'_, TrayRuntime>) -> TrayMenuState {
    runtime.snapshot()
}

#[tauri::command]
pub fn tray_menu_action(app: AppHandle, action: String) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(TRAY_WINDOW_LABEL) {
        let _ = window.hide();
    }
    match action.as_str() {
        "open" => show_main(&app, Some("/workbench")),
        "start" | "pause" | "stop" => {
            if action == "start"
                && app
                    .try_state::<crate::license::LicenseStore>()
                    .is_none_or(|license| license.require_active().is_err())
            {
                return Err("授权未激活或已到期".into());
            }
            if let Some(runtime) = app.try_state::<crate::runtime::SharedRuntime>()
                && let Ok(mut manager) = runtime.lock()
            {
                manager.apply_service_action(&action, crate::runtime::system_now_ms());
            }
            emit_service(&app, &action);
        }
        "license" => show_main(&app, Some("/authorization")),
        "about" => show_main(&app, Some("/brand")),
        "quit" => {
            begin_exit();
            app.exit(0);
        }
        _ => {}
    }
    Ok(())
}

fn emit_service(app: &AppHandle, action: &str) {
    let _ = app.emit_to("main", SERVICE_EVENT, action);
}

fn handle_tray_event(tray: &TrayIcon<Wry>, event: TrayIconEvent) {
    match event {
        TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            let app = tray.app_handle();
            let activated = app
                .try_state::<TrayRuntime>()
                .map(|runtime| runtime.activated.load(Ordering::SeqCst))
                .unwrap_or(false);
            show_main(
                app,
                Some(if activated {
                    "/workbench"
                } else {
                    "/authorization"
                }),
            );
        }
        TrayIconEvent::Click {
            button: MouseButton::Right,
            button_state: MouseButtonState::Up,
            position,
            ..
        } => {
            toggle_tray_menu(tray.app_handle(), position);
        }
        _ => {}
    }
}

fn toggle_tray_menu(app: &AppHandle, anchor: PhysicalPosition<f64>) {
    let Some(window) = app.get_webview_window(TRAY_WINDOW_LABEL) else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    if let Some(runtime) = app.try_state::<TrayRuntime>() {
        let _ = window.emit(MENU_STATE_EVENT, runtime.snapshot());
    }
    if let Ok(Some(monitor)) = app.monitor_from_point(anchor.x, anchor.y) {
        let scale = monitor.scale_factor();
        let width = TRAY_MENU_WIDTH * scale;
        let height = TRAY_MENU_HEIGHT * scale;
        let margin = 10.0 * scale;
        let icon_shift = 12.0 * scale;
        let work = monitor.work_area();
        let min_x = work.position.x as f64;
        let min_y = work.position.y as f64;
        let max_x = min_x + work.size.width as f64;
        let max_y = min_y + work.size.height as f64;
        let x = (anchor.x + icon_shift - width).clamp(min_x, (max_x - width).max(min_x));
        let y = (anchor.y - height - margin).clamp(min_y, (max_y - height).max(min_y));
        let _ = window.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
    }
    let _ = window.show();
    let _ = window.set_focus();
}

fn show_main(app: &AppHandle, path: Option<&str>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        if let Some(path) = path {
            let _ = window.emit(NAVIGATE_EVENT, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_values_and_defaults_to_unlicensed() {
        assert_eq!(TrayStatus::parse("running"), TrayStatus::Running);
        assert_eq!(TrayStatus::parse("queued"), TrayStatus::Queued);
        assert_eq!(TrayStatus::parse("error"), TrayStatus::Error);
        assert_eq!(TrayStatus::parse("paused"), TrayStatus::Paused);
        assert_eq!(TrayStatus::parse("idle"), TrayStatus::Idle);
        assert_eq!(TrayStatus::parse("unlicensed"), TrayStatus::Unlicensed);
        assert_eq!(TrayStatus::parse("anything"), TrayStatus::Unlicensed);
    }

    #[test]
    fn labels_status_for_the_menu_header() {
        assert_eq!(TrayStatus::Error.label(), "异常");
        assert_eq!(TrayStatus::Queued.label(), "待运行");
        assert_eq!(TrayStatus::Running.label(), "运行中");
        assert_eq!(TrayStatus::Paused.label(), "已暂停");
        assert_eq!(TrayStatus::Idle.label(), "未运行");
        assert_eq!(TrayStatus::Unlicensed.label(), "未激活");
    }

    #[test]
    fn tray_menu_matches_the_design_size() {
        assert_eq!(TRAY_MENU_WIDTH, 320.0);
        assert_eq!(TRAY_MENU_HEIGHT, 302.0);
    }
}
