//! 方案元信息与设置命令。

use tauri::State;

use crate::db::Database;
use crate::plan::{OtherSettings, PurchaseItems, RotationStrategy, WindowBinding};

#[tauri::command]
pub async fn update_plan_meta(
    db: State<'_, Database>,
    id: String,
    name: String,
    enabled: bool,
) -> Result<(), String> {
    db.update_plan_meta(&id, &name, enabled)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_window_binding(
    db: State<'_, Database>,
    id: String,
    binding: WindowBinding,
) -> Result<(), String> {
    db.save_window_binding(&id, &binding)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_rotation(
    db: State<'_, Database>,
    id: String,
    rotation: RotationStrategy,
) -> Result<(), String> {
    db.save_rotation(&id, &rotation)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_purchase_items(
    db: State<'_, Database>,
    id: String,
    items: PurchaseItems,
) -> Result<(), String> {
    db.save_purchase_items(&id, &items)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_other_settings(
    db: State<'_, Database>,
    id: String,
    settings: OtherSettings,
) -> Result<(), String> {
    db.save_other_settings(&id, &settings)
        .await
        .map_err(|error| error.to_string())
}
