//! SQLite 密钥存储的 Tauri 命令接口。

use tauri::State;

use crate::db::{Database, IssueLicenseInput, IssueLicenseResult, SaveSnapshotInput, Snapshot};

#[tauri::command]
pub fn load_store(db: State<'_, Database>) -> Result<Snapshot, String> {
    db.snapshot()
}

#[tauri::command]
pub fn save_store(db: State<'_, Database>, input: SaveSnapshotInput) -> Result<Snapshot, String> {
    db.save_snapshot(&input)
}

#[tauri::command]
pub fn issue_license(
    db: State<'_, Database>,
    input: IssueLicenseInput,
) -> Result<IssueLicenseResult, String> {
    db.issue_license(&input)
}

#[tauri::command]
pub fn delete_license(db: State<'_, Database>, id: String) -> Result<Snapshot, String> {
    db.delete_license(&id)
}

#[tauri::command]
pub fn delete_customer(db: State<'_, Database>, id: String) -> Result<Snapshot, String> {
    db.delete_customer(&id)
}

#[tauri::command]
pub fn export_store(db: State<'_, Database>) -> Result<String, String> {
    db.export_store()
}

#[tauri::command]
pub fn import_store(db: State<'_, Database>, payload: String) -> Result<Snapshot, String> {
    db.import_store(&payload)
}

#[tauri::command]
pub fn verify_license(
    db: State<'_, Database>,
    serial: String,
    machine_id: String,
) -> Result<license_core::LicenseClaims, String> {
    db.verify_serial(&serial, &machine_id)
}
