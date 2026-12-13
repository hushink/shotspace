//! 密钥库整体读写命令。

use tauri::State;

use crate::db::Database;
use crate::models::{SaveSnapshotInput, Snapshot};

#[tauri::command]
pub async fn load_store(db: State<'_, Database>) -> Result<Snapshot, String> {
    db.snapshot().await
}

#[tauri::command]
pub async fn save_store(
    db: State<'_, Database>,
    input: SaveSnapshotInput,
) -> Result<Snapshot, String> {
    db.save_snapshot(&input).await
}

#[tauri::command]
pub async fn export_store(db: State<'_, Database>) -> Result<String, String> {
    db.export_store().await
}

#[tauri::command]
pub async fn import_store(db: State<'_, Database>, payload: String) -> Result<Snapshot, String> {
    db.import_store(&payload).await
}
