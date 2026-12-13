//! 路线命令。

use tauri::State;

use crate::db::Database;
use crate::plan::Route;

#[tauri::command]
pub async fn save_route(db: State<'_, Database>, id: String, route: Route) -> Result<(), String> {
    db.save_route(&id, &route)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn delete_route(
    db: State<'_, Database>,
    id: String,
    route_id: String,
) -> Result<(), String> {
    db.delete_route(&id, &route_id)
        .await
        .map_err(|error| error.to_string())
}
