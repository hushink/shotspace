//! 方案库整体读写命令。

use tauri::State;

use crate::db::Database;
use crate::plan::{Plan, PlanLibrary};

#[tauri::command]
pub async fn load_plan_library(db: State<'_, Database>) -> Result<PlanLibrary, String> {
    db.load_library().await.map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn create_plan(
    db: State<'_, Database>,
    id: String,
    name: String,
    template_ids: Option<Vec<String>>,
) -> Result<Plan, String> {
    db.create_plan_with_templates(&id, &name, &template_ids.unwrap_or_default())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn load_plan(db: State<'_, Database>, id: String) -> Result<Option<Plan>, String> {
    db.load_plan(&id).await.map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_plan(db: State<'_, Database>, plan: Plan) -> Result<Plan, String> {
    db.save_plan(&plan)
        .await
        .map_err(|error| error.to_string())?;
    Ok(plan)
}

#[tauri::command]
pub async fn delete_plan(db: State<'_, Database>, id: String) -> Result<bool, String> {
    db.delete_plan(&id).await.map_err(|error| error.to_string())
}
