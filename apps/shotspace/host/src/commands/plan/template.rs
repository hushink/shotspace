//! 地图模板命令。

use tauri::State;

use crate::db::Database;
use crate::plan::MapTemplate;

#[tauri::command]
pub async fn save_template(
    db: State<'_, Database>,
    id: String,
    template: MapTemplate,
) -> Result<(), String> {
    db.save_template(&id, &template)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_template(
    db: State<'_, Database>,
    id: String,
    template_id: String,
) -> Result<(), String> {
    db.delete_template(&id, &template_id)
        .await
        .map_err(|error| error.to_string())
}
