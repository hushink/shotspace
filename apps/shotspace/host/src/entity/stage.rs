//! 环节实体。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "stages")]
pub struct Model {
    /// 行主键。
    #[sea_orm(primary_key)]
    pub id: i64,
    /// 所属路线行。
    #[sea_orm(indexed)]
    pub route_ref: i64,
    /// 域内环节 ID。
    pub stage_id: String,
    /// 环节名称。
    pub name: String,
    /// 环节类型。
    pub kind: String,
    /// 当前地图名。
    pub map_name: String,
    /// 绑定的模板 ID。
    pub template_id: Option<String>,
    /// 环节顺序。
    pub position: i64,
    /// 所属路线。
    #[sea_orm(belongs_to, from = "route_ref", to = "id")]
    pub route: BelongsTo<super::route::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
