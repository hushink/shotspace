//! 签发许可证的输入与结果。

use serde::{Deserialize, Serialize};

use super::{LicenseKey, Snapshot};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLicenseInput {
    pub customer_id: String,
    pub plan: String,
    pub start: String,
    pub days: u32,
    pub windows: u32,
    pub machine: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueLicenseResult {
    pub snapshot: Snapshot,
    pub key: LicenseKey,
}
