//! 持久化窗口捕获：每个窗口保持一个 WGC 会话，截图时只取最新帧。
//!
//! `xcap` 的单次截图每次都会创建 frame pool 与 capture session，等待首帧
//! 约 50–60 ms。这里复用会话，把截图降到读取最新帧的量级。

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use image::RgbaImage;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostThreadMessageW, WM_QUIT};
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

type HandlerError = Box<dyn std::error::Error + Send + Sync>;
type SharedImage = Arc<RgbaImage>;

/// 首帧等待上限；超时后回退到 `xcap`，并在一段时间内不再尝试。
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(2);
/// 捕获失败后的冷却时间，避免每次识别都重复等待首帧。
const FAILURE_COOLDOWN: Duration = Duration::from_secs(60);
/// 同时保持的窗口捕获会话上限，避免预热多个方案时无限占用资源。
const MAX_SESSIONS: usize = 5;

#[derive(Default)]
enum SessionState {
    #[default]
    Running,
    Failed(String),
    Closed,
}

/// 最新一帧、会话状态及唤醒条件。
#[derive(Default)]
struct LatestFrame {
    image: Mutex<Option<SharedImage>>,
    state: Mutex<SessionState>,
    ready: Condvar,
}

impl LatestFrame {
    fn is_running(&self) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| matches!(*state, SessionState::Running))
    }
}

fn publish(latest: &LatestFrame, image: SharedImage) {
    if let Ok(mut slot) = latest.image.lock() {
        *slot = Some(image);
    }
    latest.ready.notify_all();
}

fn fail(latest: &LatestFrame, error: String) {
    if let Ok(mut state) = latest.state.lock() {
        *state = SessionState::Failed(error);
    }
    latest.ready.notify_all();
}

struct FrameHandler {
    latest: Arc<LatestFrame>,
    buffer: Vec<u8>,
}

impl GraphicsCaptureApiHandler for FrameHandler {
    type Flags = Arc<LatestFrame>;
    type Error = HandlerError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self {
            latest: ctx.flags,
            buffer: Vec::new(),
        })
    }

    fn on_frame_arrived(
        &mut self,
        frame: &mut Frame,
        _control: InternalCaptureControl,
    ) -> Result<(), Self::Error> {
        let width = frame.width();
        let height = frame.height();
        if width == 0 || height == 0 {
            return Ok(());
        }

        let mut buffer = std::mem::take(&mut self.buffer);
        let pixels = frame.buffer()?.as_nopadding_buffer(&mut buffer).to_vec();
        let Some(image) = RgbaImage::from_raw(width, height, pixels) else {
            return Err(std::io::Error::other("捕获帧尺寸无效").into());
        };
        self.buffer = buffer;
        publish(&self.latest, Arc::new(image));
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        if let Ok(mut state) = self.latest.state.lock() {
            *state = SessionState::Closed;
        }
        self.latest.ready.notify_all();
        Ok(())
    }
}

struct Session {
    latest: Arc<LatestFrame>,
    thread_id: Arc<AtomicU32>,
    last_used: Instant,
}

static SESSIONS: OnceLock<Mutex<HashMap<usize, Session>>> = OnceLock::new();
static FAILED_UNTIL: OnceLock<Mutex<HashMap<usize, Instant>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<usize, Session>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cooldown_active(handle: usize) -> bool {
    let Ok(failed) = FAILED_UNTIL
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    else {
        return false;
    };
    failed
        .get(&handle)
        .is_some_and(|until| *until > Instant::now())
}

fn mark_failed(handle: usize) {
    if let Ok(mut failed) = FAILED_UNTIL
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
    {
        failed.insert(handle, Instant::now() + FAILURE_COOLDOWN);
    }
}

/// 等待第一帧；已有缓存帧时立即返回。
fn wait_for_frame(latest: &LatestFrame, timeout: Duration) -> Result<SharedImage, String> {
    let deadline = Instant::now() + timeout;
    let mut image = latest
        .image
        .lock()
        .map_err(|_| "捕获帧锁不可用".to_string())?;
    loop {
        if let Some(frame) = image.as_ref() {
            return Ok(frame.clone());
        }
        let state = latest
            .state
            .lock()
            .map_err(|_| "捕获状态锁不可用".to_string())?;
        match &*state {
            SessionState::Failed(error) => return Err(error.clone()),
            SessionState::Closed => return Err("窗口已关闭".to_string()),
            SessionState::Running => {}
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("窗口捕获未在限定时间内提供帧".to_string());
        }
        let (next, _) = latest
            .ready
            .wait_timeout(image, remaining)
            .map_err(|_| "捕获等待失败".to_string())?;
        image = next;
    }
}

/// 启动捕获线程后立即返回；首帧由 [`wait_for_frame`] 限定等待。
fn start_session(handle: usize) -> Result<Session, String> {
    let latest = Arc::new(LatestFrame::default());
    let window = Window::from_raw_hwnd(handle as *mut c_void);
    let settings = Settings::new(
        window,
        CursorCaptureSettings::WithoutCursor,
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Custom(Duration::from_millis(50)),
        DirtyRegionSettings::Default,
        ColorFormat::Rgba8,
        latest.clone(),
    );
    let thread_id = Arc::new(AtomicU32::new(0));
    let worker_thread_id = thread_id.clone();
    let thread_latest = latest.clone();
    thread::Builder::new()
        .name("shotspace-wgc".to_string())
        .spawn(move || {
            unsafe {
                worker_thread_id.store(GetCurrentThreadId(), Ordering::Relaxed);
            }
            match FrameHandler::start(settings) {
                Ok(()) => {}
                Err(error) => fail(&thread_latest, format!("窗口捕获失败：{error}")),
            }
            if let Ok(mut state) = thread_latest.state.lock()
                && matches!(*state, SessionState::Running)
            {
                *state = SessionState::Failed("窗口捕获已结束".to_string());
            }
            thread_latest.ready.notify_all();
        })
        .map_err(|error| format!("启动捕获线程失败：{error}"))?;
    Ok(Session {
        latest,
        thread_id,
        last_used: Instant::now(),
    })
}

fn oldest_session(sessions: &HashMap<usize, Session>) -> Option<usize> {
    sessions
        .iter()
        .min_by_key(|(_, session)| session.last_used)
        .map(|(handle, _)| *handle)
}

fn stop_session(session: Session) {
    let thread_id = session.thread_id.load(Ordering::Relaxed);
    if thread_id != 0 {
        unsafe {
            let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM::default(), LPARAM::default());
        }
    }
}

/// 读取指定窗口的最新帧；会话不存在时创建，失败时返回错误。
fn latest_frame(handle: usize) -> Result<SharedImage, String> {
    if handle == 0 || !unsafe { IsWindow(Some(HWND(handle as *mut c_void))) }.as_bool() {
        return Err("窗口句柄无效或已关闭".to_string());
    }
    if cooldown_active(handle) {
        return Err("窗口捕获暂不可用".to_string());
    }

    let latest = {
        let mut sessions = sessions()
            .lock()
            .map_err(|_| "窗口捕获会话锁不可用".to_string())?;
        let stale = sessions
            .iter()
            .filter(|(_, session)| !session.latest.is_running())
            .map(|(handle, _)| *handle)
            .collect::<Vec<_>>();
        for stale in stale {
            if let Some(session) = sessions.remove(&stale) {
                stop_session(session);
            }
        }
        if let Some(session) = sessions.get_mut(&handle) {
            session.last_used = Instant::now();
            session.latest.clone()
        } else {
            while sessions.len() >= MAX_SESSIONS
                && let Some(oldest) = oldest_session(&sessions)
            {
                if let Some(session) = sessions.remove(&oldest) {
                    stop_session(session);
                } else {
                    break;
                }
            }
            let session = start_session(handle)?;
            let latest = session.latest.clone();
            sessions.insert(handle, session);
            latest
        }
    };

    match wait_for_frame(&latest, FIRST_FRAME_TIMEOUT) {
        Ok(image) => Ok(image),
        Err(error) => {
            mark_failed(handle);
            if let Ok(mut sessions) = sessions().lock()
                && let Some(session) = sessions.get(&handle)
                && Arc::ptr_eq(&session.latest, &latest)
                && let Some(session) = sessions.remove(&handle)
            {
                stop_session(session);
            }
            Err(error)
        }
    }
}

/// 截取指定窗口的最新一帧。
pub fn capture_window(handle: usize) -> Result<RgbaImage, String> {
    latest_frame(handle).map(|image| (*image).clone())
}

/// 预热指定窗口的捕获会话；只等待首帧，不复制像素。
pub fn prewarm_window(handle: usize) -> Result<(), String> {
    latest_frame(handle).map(|_| ())
}

/// 丢弃该窗口的捕获会话和失败冷却；下一次采集会重新建立会话。
pub fn reset_window(handle: usize) -> Result<(), String> {
    if handle == 0 || !unsafe { IsWindow(Some(HWND(handle as *mut c_void))) }.as_bool() {
        return Err("窗口句柄无效或已关闭".to_string());
    }
    if let Ok(mut sessions) = sessions().lock()
        && let Some(session) = sessions.remove(&handle)
    {
        stop_session(session);
    }
    if let Some(failed) = FAILED_UNTIL.get()
        && let Ok(mut failed) = failed.lock()
    {
        failed.remove(&handle);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32) -> SharedImage {
        Arc::new(RgbaImage::from_pixel(
            width,
            height,
            image::Rgba([1, 2, 3, 255]),
        ))
    }

    #[test]
    fn waits_for_a_frame_published_after_waiting_starts() {
        let latest = Arc::new(LatestFrame::default());
        let publisher = latest.clone();
        let worker = thread::spawn(move || {
            thread::sleep(Duration::from_millis(20));
            publish(&publisher, frame(4, 3));
        });

        let image = wait_for_frame(&latest, Duration::from_secs(1)).expect("应收到首帧");
        assert_eq!((image.width(), image.height()), (4, 3));
        worker.join().expect("发布线程不应异常");
    }

    #[test]
    fn returns_the_cached_frame_immediately() {
        let latest = LatestFrame::default();
        publish(&latest, frame(2, 2));

        let started = Instant::now();
        let image = wait_for_frame(&latest, Duration::from_millis(100)).expect("应收到缓存帧");
        assert_eq!(image.width(), 2);
        assert!(started.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn times_out_without_a_frame() {
        let latest = LatestFrame::default();
        let error = wait_for_frame(&latest, Duration::from_millis(30)).unwrap_err();
        assert!(error.contains("未在限定时间内"));
    }

    #[test]
    fn reports_a_failed_capture_session() {
        let latest = LatestFrame::default();
        fail(&latest, "采集失败".to_string());

        let error = wait_for_frame(&latest, Duration::from_secs(1)).unwrap_err();
        assert_eq!(error, "采集失败");
    }

    #[test]
    fn rejects_invalid_window_handles() {
        let error = capture_window(0).unwrap_err();
        assert!(error.contains("无效"));
    }

    #[test]
    fn prewarm_rejects_invalid_window_handles() {
        let error = prewarm_window(0).unwrap_err();
        assert!(error.contains("无效"));
    }

    #[test]
    fn finds_the_least_recently_used_session() {
        let now = Instant::now();
        let mut sessions = HashMap::new();
        sessions.insert(
            1,
            Session {
                latest: Arc::new(LatestFrame::default()),
                thread_id: Arc::new(AtomicU32::new(0)),
                last_used: now,
            },
        );
        sessions.insert(
            2,
            Session {
                latest: Arc::new(LatestFrame::default()),
                thread_id: Arc::new(AtomicU32::new(0)),
                last_used: now + Duration::from_secs(1),
            },
        );

        assert_eq!(oldest_session(&sessions), Some(1));
        sessions.get_mut(&1).expect("会话存在").last_used = now + Duration::from_secs(2);
        assert_eq!(oldest_session(&sessions), Some(2));
        assert_eq!(oldest_session(&HashMap::new()), None);
    }
}
