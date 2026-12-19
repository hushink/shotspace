//! 授权密钥命令。

use tauri::State;

use crate::db::Database;
use crate::models::{IssueLicenseInput, IssueLicenseResult, Snapshot};

#[tauri::command]
pub async fn issue_license(
    db: State<'_, Database>,
    input: IssueLicenseInput,
) -> Result<IssueLicenseResult, String> {
    db.issue_license(&input).await
}

#[tauri::command]
pub async fn delete_license(db: State<'_, Database>, id: String) -> Result<Snapshot, String> {
    db.delete_license(&id).await
}

#[tauri::command]
pub fn verify_license(
    db: State<'_, Database>,
    serial: String,
    machine_id: String,
) -> Result<license_core::signed::Claims, String> {
    db.verify_serial(&serial, &machine_id)
}
