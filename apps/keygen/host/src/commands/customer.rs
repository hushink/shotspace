//! 客户命令。

use tauri::State;

use crate::db::Database;
use crate::models::Snapshot;

#[tauri::command]
pub async fn delete_customer(db: State<'_, Database>, id: String) -> Result<Snapshot, String> {
    db.delete_customer(&id).await
}
