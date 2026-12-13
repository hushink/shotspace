//! 客户。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Customer {
    pub id: String,
    pub code: String,
    pub name: String,
    pub contact_type: String,
    pub contact: String,
    pub backup: String,
    pub gender: String,
    pub age: String,
    pub region: String,
    pub game_account: String,
    pub server: String,
    pub role: String,
    pub note: String,
    pub tags: Vec<String>,
    pub first_purchase: String,
    pub last_sold: String,
    pub purchased_count: u32,
    pub active_count: u32,
    pub status: String,
}
