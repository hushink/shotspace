//! 环节命令。

use tauri::State;

use crate::db::Database;
use crate::license::LicenseStore;
use crate::plan::{Stage, Step};

#[tauri::command]
pub async fn save_stage(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    route_id: String,
    stage: Stage,
) -> Result<(), String> {
    license.require_active()?;
    db.save_stage(&id, &route_id, &stage)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_stage(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    route_id: String,
    stage_id: String,
) -> Result<(), String> {
    license.require_active()?;
    db.delete_stage(&id, &route_id, &stage_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_step(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    route_id: String,
    stage_id: String,
    step: Step,
) -> Result<(), String> {
    license.require_active()?;
    db.save_step(&id, &route_id, &stage_id, &step)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_step(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    route_id: String,
    stage_id: String,
    step_id: String,
) -> Result<(), String> {
    license.require_active()?;
    db.delete_step(&id, &route_id, &stage_id, &step_id)
        .await
        .map_err(|error| error.to_string())
}
