//! 方案元信息与设置命令。

use tauri::State;

use crate::db::Database;
use crate::license::LicenseStore;
use crate::plan::{RotationStrategy, WindowBinding};

#[tauri::command]
pub async fn update_plan_meta(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    name: String,
    enabled: bool,
) -> Result<(), String> {
    license.require_active()?;
    db.update_plan_meta(&id, &name, enabled)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_window_binding(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    binding: WindowBinding,
) -> Result<(), String> {
    license.require_active()?;
    db.save_window_binding(&id, &binding)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn save_rotation(
    db: State<'_, Database>,
    license: State<'_, LicenseStore>,
    id: String,
    rotation: RotationStrategy,
) -> Result<(), String> {
    license.require_active()?;
    db.save_rotation(&id, &rotation)
        .await
        .map_err(|error| error.to_string())
}
