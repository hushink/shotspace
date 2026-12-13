//! 补货条目实体。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "purchase_items")]
pub struct Model {
    /// 行主键。
    #[sea_orm(primary_key)]
    pub id: i64,
    /// 所属方案。
    #[sea_orm(indexed)]
    pub plan_id: String,
    /// 域内条目 ID。
    pub item_id: String,
    /// 物品名称。
    pub name: String,
    /// 补货规则。
    pub rule: String,
    /// 触发阈值。
    pub trigger_below: i64,
    /// 目标数量。
    pub target: i64,
    /// 是否启用。
    pub enabled: bool,
    /// 条目顺序。
    pub position: i64,
    /// 所属方案。
    #[sea_orm(belongs_to, from = "plan_id", to = "id")]
    pub plan: BelongsTo<super::plan::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
