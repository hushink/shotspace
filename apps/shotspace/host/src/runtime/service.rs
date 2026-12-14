//! 运行时服务装配：生产适配器、检查点落库、人为干预监听与后台 tick 循环。

use std::path::Path;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};

use crate::db::Database;
use crate::ocr::OcrPool;
use crate::recognition_cache::RecognitionCache;

use super::adapters::{
    CaptureFrameSource, DesktopWindowSource, DirectoryTemplateSource, EnigoInputDriver,
    WindowsForegroundGuard,
};
use super::checkpoint::{CheckpointOp, SyncedCheckpointStore};
use super::clock::{local_time_of_day, system_now_ms};
use super::driver::{DEFAULT_LEASE_DURATION_MS, ExecutionServices};
use super::event::EventLevel;
use super::guard::{InterventionReason, spawn_intervention_watcher};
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
/// 方案自动刷新间隔（秒）。
const PLAN_RELOAD_INTERVAL_SECS: u64 = 2;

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
    let checkpoints = Arc::new(SyncedCheckpointStore::new(checkpoint_rows));

    let input = EnigoInputDriver::new()?;
    let recognizer = RuntimeRecognizer::new(
        CaptureFrameSource,
        ocr,
        DirectoryTemplateSource::new(template_dir),
        cache,
    );
    let services = Arc::new(
        ExecutionServices::new(input, recognizer, DEFAULT_LEASE_DURATION_MS)
            .with_foreground_guard(WindowsForegroundGuard),
    );
    let manager = RuntimeManager::new(
        RuntimeManagerConfig::default(),
        library.plans,
        services,
        Box::new(DesktopWindowSource),
        false,
    )
    .with_checkpoint_store(checkpoints.clone());
    let shared: SharedRuntime = Arc::new(Mutex::new(manager));

    let (intervention_tx, intervention_rx) = mpsc::sync_channel::<InterventionReason>(1);
    if let Err(error) = spawn_intervention_watcher(intervention_tx) {
        eprintln!("运行时人为干预监听启动失败：{error}");
    }

    let loop_shared = Arc::clone(&shared);
    std::thread::Builder::new()
        .name("shotspace-runtime".into())
        .spawn(move || {
            runtime_loop(app, loop_shared, database, checkpoints, intervention_rx);
        })
        .map_err(|error| error.to_string())?;

    Ok(shared)
}

fn runtime_loop(
    app: AppHandle,
    runtime: SharedRuntime,
    database: Database,
    checkpoints: Arc<SyncedCheckpointStore>,
    intervention_rx: mpsc::Receiver<InterventionReason>,
) {
    let mut last_status_emit = Instant::now() - Duration::from_secs(1);
    let mut last_plan_reload = Instant::now() - Duration::from_secs(PLAN_RELOAD_INTERVAL_SECS);

    loop {
        std::thread::sleep(Duration::from_millis(TICK_INTERVAL_MS));
        let now_ms = system_now_ms();
        let time_of_day = local_time_of_day(now_ms);

        if last_plan_reload.elapsed() >= Duration::from_secs(PLAN_RELOAD_INTERVAL_SECS) {
            if let Ok(library) = tauri::async_runtime::block_on(database.load_library())
                && let Ok(mut manager) = runtime.lock()
            {
                manager.update_plans(library.plans);
            }
            last_plan_reload = Instant::now();
        }

        let intervention = intervention_rx.try_iter().last();
        let mut emit_now = false;
        let status = {
            let Ok(mut manager) = runtime.lock() else {
                continue;
            };
            if let Some(reason) = intervention {
                let was_running = manager.status().state == RuntimeState::Running;
                if manager.pause_runtime(now_ms).is_ok() && was_running {
                    let label = match reason {
                        InterventionReason::EmergencyHotkey => "全局急停热键",
                        InterventionReason::UserInput => "检测到用户操作",
                    };
                    manager.notify(now_ms, EventLevel::Warn, format!("已暂停：{label}"));
                    emit_now = true;
                }
            }
            manager.tick(now_ms, time_of_day);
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
                eprintln!("检查点落库失败：{error}");
            }
        }

        if emit_now || last_status_emit.elapsed() >= Duration::from_millis(STATUS_EMIT_INTERVAL_MS)
        {
            let _ = app.emit(RUNTIME_STATUS_EVENT, &status);
            last_status_emit = Instant::now();
        }
    }
}
