//! 运行时命令：状态查询、总开关、暂停/恢复与实例控制。

use crate::license::LicenseStore;
use tauri::State;

use crate::runtime::{InstanceId, RuntimeEvent, RuntimeStatus, SharedRuntime, system_now_ms};

fn lock_runtime<'a>(
    runtime: &'a State<'_, SharedRuntime>,
) -> Result<std::sync::MutexGuard<'a, crate::runtime::RuntimeManager>, String> {
    runtime
        .inner()
        .lock()
        .map_err(|_| "运行时锁不可用".to_string())
}

#[tauri::command]
pub fn runtime_status(runtime: State<'_, SharedRuntime>) -> Result<RuntimeStatus, String> {
    let manager = lock_runtime(&runtime)?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_events(runtime: State<'_, SharedRuntime>) -> Result<Vec<RuntimeEvent>, String> {
    let manager = lock_runtime(&runtime)?;
    Ok(manager.events())
}

#[tauri::command]
pub fn runtime_snapshot(
    runtime: State<'_, SharedRuntime>,
    id: String,
) -> Result<Option<crate::runtime::Snapshot>, String> {
    let manager = lock_runtime(&runtime)?;
    Ok(manager.snapshot(&InstanceId::from(id)))
}

#[tauri::command]
pub fn runtime_rescan(
    runtime: State<'_, SharedRuntime>,
    license: State<'_, LicenseStore>,
) -> Result<RuntimeStatus, String> {
    license.require_active()?;
    let mut manager = lock_runtime(&runtime)?;
    manager.rescan_windows(system_now_ms());
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_set_master_switch(
    runtime: State<'_, SharedRuntime>,
    license: State<'_, LicenseStore>,
    on: bool,
) -> Result<RuntimeStatus, String> {
    if on {
        license.require_active()?;
    }
    let mut manager = lock_runtime(&runtime)?;
    manager
        .set_master_switch(on, system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_pause(runtime: State<'_, SharedRuntime>) -> Result<RuntimeStatus, String> {
    let mut manager = lock_runtime(&runtime)?;
    manager
        .pause_runtime(system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_resume(
    runtime: State<'_, SharedRuntime>,
    license: State<'_, LicenseStore>,
) -> Result<RuntimeStatus, String> {
    license.require_active()?;
    let mut manager = lock_runtime(&runtime)?;
    manager
        .resume_runtime(system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_start_instance(
    runtime: State<'_, SharedRuntime>,
    license: State<'_, LicenseStore>,
    id: String,
) -> Result<RuntimeStatus, String> {
    license.require_active()?;
    let mut manager = lock_runtime(&runtime)?;
    manager
        .start_instance(&InstanceId::from(id), system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_freeze_instance(
    runtime: State<'_, SharedRuntime>,
    id: String,
) -> Result<RuntimeStatus, String> {
    let mut manager = lock_runtime(&runtime)?;
    manager
        .freeze_instance(&InstanceId::from(id), system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_unfreeze_instance(
    runtime: State<'_, SharedRuntime>,
    license: State<'_, LicenseStore>,
    id: String,
) -> Result<RuntimeStatus, String> {
    license.require_active()?;
    let mut manager = lock_runtime(&runtime)?;
    manager
        .unfreeze_instance(&InstanceId::from(id), system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_stop_instance(
    runtime: State<'_, SharedRuntime>,
    id: String,
) -> Result<RuntimeStatus, String> {
    let mut manager = lock_runtime(&runtime)?;
    manager
        .stop_instance(&InstanceId::from(id), system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}

#[tauri::command]
pub fn runtime_restart_instance(
    runtime: State<'_, SharedRuntime>,
    license: State<'_, LicenseStore>,
    id: String,
) -> Result<RuntimeStatus, String> {
    license.require_active()?;
    let mut manager = lock_runtime(&runtime)?;
    manager
        .restart_instance(&InstanceId::from(id), system_now_ms())
        .map_err(|error| error.to_string())?;
    Ok(manager.status())
}
