//! 授权密钥。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LicenseKey {
    pub id: String,
    pub serial: String,
    pub plan: String,
    pub days: u32,
    pub windows: u32,
    pub machine: String,
    pub customer_id: String,
    pub sold_at: String,
    pub expires: String,
    pub status: String,
    pub note: String,
}
