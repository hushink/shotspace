//! 路线实体。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "routes")]
pub struct Model {
    /// 行主键。
    #[sea_orm(primary_key)]
    pub id: i64,
    /// 所属方案。
    #[sea_orm(indexed)]
    pub plan_id: String,
    /// 域内路线 ID。
    pub route_id: String,
    /// 路线名称。
    pub name: String,
    /// 是否启用。
    pub enabled: bool,
    /// 路线共用地图模板。
    pub template_id: Option<String>,
    /// 路线顺序。
    pub position: i64,
    /// 生效时段开始（当天分钟数）。
    pub time_start_minute: Option<i64>,
    /// 生效时段结束（当天分钟数）。
    pub time_end_minute: Option<i64>,
    /// 所属方案。
    #[sea_orm(belongs_to, from = "plan_id", to = "id")]
    pub plan: BelongsTo<super::plan::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
