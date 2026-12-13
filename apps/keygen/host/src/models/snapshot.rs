//! 密钥库快照与统计。

use serde::{Deserialize, Serialize};

use super::{Customer, LicenseKey};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total_keys: u32,
    pub active_keys: u32,
    pub expiring_keys: u32,
    pub expired_keys: u32,
    pub total_customers: u32,
    pub new_customers: u32,
    pub repeat_customers: u32,
    pub expiring_customers: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub customers: Vec<Customer>,
    pub keys: Vec<LicenseKey>,
    pub stats: Stats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSnapshotInput {
    pub customers: Vec<Customer>,
    pub keys: Vec<LicenseKey>,
}
