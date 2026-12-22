//! 运行时服务装配：生产适配器、检查点落库、人为干预监听与后台 tick 循环。

use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::db::Database;
use crate::ocr::OcrPool;
use crate::recognition_cache::RecognitionCache;

#[cfg(not(target_os = "windows"))]
use super::adapters::EnigoInputDriver;
use super::adapters::{
    CaptureFrameSource, DesktopWindowSource, DirectoryTemplateSource, WindowsForegroundGuard,
};
use super::checkpoint::{CheckpointOp, SyncedCheckpointStore};
use super::clock::{local_time_of_day, system_now_ms};
use super::driver::{DEFAULT_LEASE_DURATION_MS, ExecutionServices};
use super::event::EventLevel;
use super::guard::{InterventionReason, spawn_intervention_watcher};
use super::logging;
use super::manager::{RuntimeManager, RuntimeManagerConfig};
use super::recognizer::RuntimeRecognizer;
use super::state::RuntimeState;

/// 运行时共享句柄：Tauri 命令与后台循环共用。
pub type SharedRuntime = Arc<Mutex<RuntimeManager>>;

/// 前端运行时状态事件名。
pub const RUNTIME_STATUS_EVENT: &str = "runtime-status";

/// 后台循环 tick 间隔（毫秒）。
const TICK_INTERVAL_MS: u64 = 50;
/// 状态推送间隔（毫秒）。
const STATUS_EMIT_INTERVAL_MS: u64 = 200;
/// HUD 低频刷新间隔（毫秒，1–2 Hz）。
const HUD_REFRESH_INTERVAL_MS: u64 = 1_000;
/// 识别执行工作线程数：截图与 OCR 在独立线程完成，避免阻塞运行时 tick 循环。
// 多窗口同时进图时，HUD 与步骤识别会并发；至少为两个窗口各留一个识别槽。
const RECOGNITION_WORKERS: usize = 4;
/// 识别作业有界队列容量；满载时调用方非阻塞重试而不是阻塞 tick。
const RECOGNITION_QUEUE_CAPACITY: usize = 32;
/// 方案自动刷新间隔（秒）。
const PLAN_RELOAD_INTERVAL_SECS: u64 = 2;
/// 恢复运行后忽略真实用户输入的宽限时间（毫秒），避免“点击继续”本身再次触发暂停。
const USER_INPUT_GRACE_MS: i64 = 1_000;

/// 只有运行时处于运行态且到达刷新周期时才重新读取方案库，避免服务关闭时持续查询数据库。
fn should_reload_plans(state: RuntimeState, elapsed: Duration) -> bool {
    state == RuntimeState::Running && elapsed >= Duration::from_secs(PLAN_RELOAD_INTERVAL_SECS)
}

/// 状态发生变化（或有人为干预强制要求）时立即推送；运行中按固定间隔心跳，
/// 非运行态且状态未变化时不重复推送，避免前端无效渲染与轮询。
fn should_emit_status(
    previous: Option<&super::instance::RuntimeStatus>,
    current: &super::instance::RuntimeStatus,
    elapsed: Duration,
    force: bool,
) -> bool {
    if force || previous != Some(current) {
        return true;
    }
    current.state == RuntimeState::Running
        && elapsed >= Duration::from_millis(STATUS_EMIT_INTERVAL_MS)
}

struct InterventionGate {
    previous_state: Option<RuntimeState>,
    ignore_user_until_ms: i64,
}

impl InterventionGate {
    fn new() -> Self {
        Self {
            previous_state: None,
            ignore_user_until_ms: 0,
        }
    }

    fn observe_state(&mut self, state: RuntimeState, now_ms: i64) {
        let resumed = self.previous_state.is_some_and(|previous| {
            previous != state
                && matches!(
                    previous,
                    RuntimeState::Paused
                        | RuntimeState::Stopped
                        | RuntimeState::Stopping
                        | RuntimeState::Pausing
                        | RuntimeState::Error
                )
                && state == RuntimeState::Running
        });
        if resumed {
            self.ignore_user_until_ms = now_ms.saturating_add(USER_INPUT_GRACE_MS);
        }
        self.previous_state = Some(state);
    }

    fn allows(&self, reason: InterventionReason, now_ms: i64) -> bool {
        match reason {
            InterventionReason::EmergencyHotkey => true,
            InterventionReason::UserInput => now_ms >= self.ignore_user_until_ms,
        }
    }
}

/// 组装生产适配器并启动后台运行时循环与人为干预监听。
pub fn start_runtime(
    app: AppHandle,
    database: Database,
    ocr: OcrPool,
    cache: RecognitionCache,
    template_dir: &Path,
) -> Result<SharedRuntime, String> {
    let library = tauri::async_runtime::block_on(database.load_library())
        .map_err(|error| error.to_string())?;
    let checkpoint_rows = tauri::async_runtime::block_on(database.load_checkpoints())
        .map_err(|error| error.to_string())?;
    let loaded_checkpoints = checkpoint_rows.len();
    let checkpoints = Arc::new(SyncedCheckpointStore::new(checkpoint_rows));
    let log_dir = app
        .path()
        .app_log_dir()
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|error| format!("未知（{error}）"));
    logging::info(
        None,
        format!(
            "运行时服务启动：方案数={} 已加载检查点={} 识别工作线程={} 识别队列容量={} tick间隔={}ms HUD刷新间隔={}ms 模板目录={} 日志目录={}",
            library.plans.len(),
            loaded_checkpoints,
            RECOGNITION_WORKERS,
            RECOGNITION_QUEUE_CAPACITY,
            TICK_INTERVAL_MS,
            HUD_REFRESH_INTERVAL_MS,
            template_dir.display(),
            log_dir
        ),
    );

    #[cfg(target_os = "windows")]
    let input = super::windows_input::WindowsInputDriver::from_environment()?;
    #[cfg(not(target_os = "windows"))]
    let input = EnigoInputDriver::new()?;
    let warmup_ocr = ocr.clone();
    let recognizer = RuntimeRecognizer::new(
        CaptureFrameSource,
        ocr,
        DirectoryTemplateSource::new(template_dir),
        cache,
    );
    let services = Arc::new(
        ExecutionServices::new(input, recognizer, DEFAULT_LEASE_DURATION_MS)
            .with_threaded_recognition(RECOGNITION_WORKERS, RECOGNITION_QUEUE_CAPACITY)
            .map_err(|error| format!("初始化识别执行线程失败：{error}"))?
            .with_foreground_guard(WindowsForegroundGuard),
    );
    let manager = RuntimeManager::new(
        RuntimeManagerConfig::default(),
        library.plans,
        services,
        Box::new(DesktopWindowSource),
        false,
    )
    .with_checkpoint_store(checkpoints.clone())
    .with_threaded_executors();
    let shared: SharedRuntime = Arc::new(Mutex::new(manager));

    let (intervention_tx, intervention_rx) = mpsc::sync_channel::<InterventionReason>(1);
    if let Err(error) = spawn_intervention_watcher(intervention_tx) {
        logging::warn(None, format!("运行时人为干预监听启动失败：{error}"));
        eprintln!("运行时人为干预监听启动失败：{error}");
        if let Ok(mut manager) = shared.lock() {
            manager.notify(
                system_now_ms(),
                EventLevel::Warn,
                format!("人为干预监听不可用：{error}"),
            );
        }
    }

    let loop_shared = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("shotspace-runtime".into())
        .spawn(move || {
            runtime_loop(
                app,
                loop_shared,
                database,
                checkpoints,
                intervention_rx,
                warmup_ocr,
            );
        })
        .map_err(|error| {
            logging::error(None, format!("启动运行时后台循环线程失败：{error}"));
            error.to_string()
        })?;

    Ok(shared)
}

fn runtime_loop(
    app: AppHandle,
    runtime: SharedRuntime,
    database: Database,
    checkpoints: Arc<SyncedCheckpointStore>,
    intervention_rx: mpsc::Receiver<InterventionReason>,
    ocr: OcrPool,
) {
    let mut last_status_emit = Instant::now() - Duration::from_secs(1);
    let mut last_plan_reload = Instant::now() - Duration::from_secs(PLAN_RELOAD_INTERVAL_SECS);
    let mut last_hud_refresh = Instant::now() - Duration::from_secs(1);
    let mut last_emitted_status: Option<super::instance::RuntimeStatus> = None;
    let mut gate = InterventionGate::new();
    let mut ocr_warmed = false;
    logging::info(
        None,
        format!(
            "运行时后台循环启动：tick间隔={}ms HUD刷新间隔={}ms 状态推送间隔={}ms 方案重载间隔={}s",
            TICK_INTERVAL_MS,
            HUD_REFRESH_INTERVAL_MS,
            STATUS_EMIT_INTERVAL_MS,
            PLAN_RELOAD_INTERVAL_SECS
        ),
    );

    loop {
        std::thread::sleep(Duration::from_millis(TICK_INTERVAL_MS));
        let mut now_ms = system_now_ms();

        let licensed = app
            .try_state::<crate::license::LicenseStore>()
            .is_some_and(|license| license.require_active().is_ok());
        if !licensed {
            if let Ok(mut manager) = runtime.lock()
                && manager.status().master_switch
            {
                let _ = manager.set_master_switch(false, now_ms);
            }
            continue;
        }
        let mut current_state = runtime
            .lock()
            .map(|manager| manager.status().state)
            .unwrap_or(RuntimeState::Stopped);
        if current_state == RuntimeState::Running && !ocr_warmed {
            logging::info(None, "识别服务预热开始：初始化并试运行 OCR 引擎");
            let started = Instant::now();
            match ocr.warm_up(RECOGNITION_WORKERS) {
                Ok(()) => {
                    ocr_warmed = true;
                    now_ms = system_now_ms();
                    current_state = runtime
                        .lock()
                        .map(|manager| manager.status().state)
                        .unwrap_or(RuntimeState::Stopped);
                    logging::info(
                        None,
                        format!(
                            "识别服务预热完成：OCR 引擎数={} 耗时={}ms",
                            RECOGNITION_WORKERS,
                            started.elapsed().as_millis()
                        ),
                    );
                }
                Err(error) => {
                    logging::error(None, format!("识别服务预热失败：{error}"));
                    if let Ok(mut manager) = runtime.lock()
                        && manager.status().state == RuntimeState::Running
                    {
                        manager.notify(
                            now_ms,
                            EventLevel::Error,
                            format!("识别服务预热失败：{error}"),
                        );
                        let _ = manager.set_master_switch(false, now_ms);
                    }
                    continue;
                }
            }
        }
        let time_of_day = local_time_of_day(now_ms);
        if should_reload_plans(current_state, last_plan_reload.elapsed()) {
            let loaded = tauri::async_runtime::block_on(database.load_library()).ok();
            if let Some(library) = loaded
                && let Ok(mut manager) = runtime.lock()
                && manager.status().state == RuntimeState::Running
            {
                logging::debug(
                    None,
                    format!("周期重载方案库：方案数={}", library.plans.len()),
                );
                manager.update_plans(library.plans, now_ms);
            }
            last_plan_reload = Instant::now();
        }

        let intervention = intervention_rx.try_iter().last();
        let mut emit_now = false;
        let status = {
            let Ok(mut manager) = runtime.lock() else {
                continue;
            };
            let current_state = manager.status().state;
            gate.observe_state(current_state, now_ms);
            if let Some(reason) = intervention {
                let was_running = current_state == RuntimeState::Running;
                if was_running
                    && gate.allows(reason, now_ms)
                    && manager.pause_runtime(now_ms).is_ok()
                {
                    let label = match reason {
                        InterventionReason::EmergencyHotkey => "全局急停热键",
                        InterventionReason::UserInput => "检测到用户操作",
                    };
                    logging::warn(None, format!("人为干预暂停运行时：{label} now={now_ms}"));
                    manager.notify(now_ms, EventLevel::Warn, format!("已暂停：{label}"));
                    emit_now = true;
                }
            }
            manager.tick(now_ms, time_of_day);
            if current_state == RuntimeState::Running
                && last_hud_refresh.elapsed() >= Duration::from_millis(HUD_REFRESH_INTERVAL_MS)
            {
                manager.refresh_hud_snapshots(now_ms);
                last_hud_refresh = Instant::now();
            }
            manager.status()
        };

        for op in checkpoints.drain_ops() {
            let result = match op {
                CheckpointOp::Save { key, checkpoint } => {
                    tauri::async_runtime::block_on(database.save_checkpoint(&key, &checkpoint))
                        .map(|()| ())
                }
                CheckpointOp::Remove { key } => {
                    tauri::async_runtime::block_on(database.delete_checkpoint(&key)).map(|_| ())
                }
            };
            if let Err(error) = result {
                logging::error(None, format!("检查点落库失败：{error}"));
                eprintln!("检查点落库失败：{error}");
            }
        }

        if should_emit_status(
            last_emitted_status.as_ref(),
            &status,
            last_status_emit.elapsed(),
            emit_now,
        ) {
            let _ = app.emit(RUNTIME_STATUS_EVENT, &status);
            last_status_emit = Instant::now();
            last_emitted_status = Some(status);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::RuntimeStatus;

    #[test]
    fn plan_reload_only_runs_while_runtime_is_running() {
        assert!(should_reload_plans(
            RuntimeState::Running,
            Duration::from_secs(PLAN_RELOAD_INTERVAL_SECS)
        ));
        assert!(!should_reload_plans(
            RuntimeState::Running,
            Duration::from_millis(1_999)
        ));
        assert!(!should_reload_plans(
            RuntimeState::Stopped,
            Duration::from_secs(60)
        ));
        assert!(!should_reload_plans(
            RuntimeState::Paused,
            Duration::from_secs(60)
        ));
    }

    #[test]
    fn status_emits_on_change_or_running_interval_only() {
        let stopped = RuntimeStatus {
            master_switch: false,
            state: RuntimeState::Stopped,
            instances: Vec::new(),
        };
        let running = RuntimeStatus {
            master_switch: true,
            state: RuntimeState::Running,
            instances: Vec::new(),
        };
        assert!(should_emit_status(None, &stopped, Duration::ZERO, false));
        assert!(!should_emit_status(
            Some(&stopped),
            &stopped,
            Duration::from_secs(10),
            false
        ));
        assert!(should_emit_status(
            Some(&stopped),
            &stopped,
            Duration::ZERO,
            true
        ));
        assert!(should_emit_status(
            Some(&stopped),
            &running,
            Duration::ZERO,
            false
        ));
        assert!(!should_emit_status(
            Some(&running),
            &running,
            Duration::from_millis(100),
            false
        ));
        assert!(should_emit_status(
            Some(&running),
            &running,
            Duration::from_millis(STATUS_EMIT_INTERVAL_MS),
            false
        ));
    }

    #[test]
    fn intervention_gate_suppresses_user_input_right_after_resume() {
        let mut gate = InterventionGate::new();
        gate.observe_state(RuntimeState::Paused, 100);
        gate.observe_state(RuntimeState::Running, 200);

        assert!(!gate.allows(InterventionReason::UserInput, 300));
        assert!(gate.allows(InterventionReason::EmergencyHotkey, 300));
        assert!(gate.allows(InterventionReason::UserInput, 1_200));
    }

    #[test]
    fn intervention_gate_accepts_user_input_while_running_normally() {
        let mut gate = InterventionGate::new();
        gate.observe_state(RuntimeState::Running, 0);
        gate.observe_state(RuntimeState::Running, 100);

        assert!(gate.allows(InterventionReason::UserInput, 100));
    }
}
