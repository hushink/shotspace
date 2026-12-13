//! 环节命令。

use tauri::State;

use crate::db::Database;
use crate::plan::Stage;

#[tauri::command]
pub async fn save_stage(
    db: State<'_, Database>,
    id: String,
    route_id: String,
    stage: Stage,
) -> Result<(), String> {
    db.save_stage(&id, &route_id, &stage)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_stage(
    db: State<'_, Database>,
    id: String,
    route_id: String,
    stage_id: String,
) -> Result<(), String> {
    db.delete_stage(&id, &route_id, &stage_id)
        .await
        .map_err(|error| error.to_string())
}
