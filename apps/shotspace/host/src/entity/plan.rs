//! 方案记录实体；方案本体以 JSON 保存，元数据用于列表与排序。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "plans")]
pub struct Model {
    /// 方案 ID。
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// 方案名称；库内唯一。
    #[sea_orm(unique)]
    pub name: String,
    /// 是否启用。
    pub enabled: bool,
    /// 方案库中的位置。
    #[sea_orm(indexed)]
    pub position: i64,
    /// 方案完整 JSON。
    pub plan_json: String,
    /// 创建时间（Unix 毫秒）。
    pub created_at: i64,
    /// 最近修改时间（Unix 毫秒）。
    pub updated_at: i64,
}

impl ActiveModelBehavior for ActiveModel {}
