//! 方案存储命令。

use tauri::State;

use crate::db::Database;
use crate::plan::{Plan, PlanLibrary};

#[tauri::command]
pub async fn load_plan_library(store: State<'_, Database>) -> Result<PlanLibrary, String> {
    store
        .load_library()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn load_plan(store: State<'_, Database>, id: String) -> Result<Option<Plan>, String> {
    store
        .load_plan(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_plan(store: State<'_, Database>, plan: Plan) -> Result<Plan, String> {
    store
        .save_plan(&plan)
        .await
        .map_err(|error| error.to_string())?;
    Ok(plan)
}

#[tauri::command]
pub async fn delete_plan(store: State<'_, Database>, id: String) -> Result<bool, String> {
    store
        .delete_plan(&id)
        .await
        .map_err(|error| error.to_string())
}
