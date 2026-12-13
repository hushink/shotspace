//! 步骤实体；键鼠事件作为行内小 JSON。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "steps")]
pub struct Model {
    /// 行主键。
    #[sea_orm(primary_key)]
    pub id: i64,
    /// 所属环节行。
    #[sea_orm(indexed)]
    pub stage_ref: i64,
    /// 域内步骤 ID。
    pub step_id: String,
    /// 步骤说明。
    pub name: String,
    /// 步骤顺序。
    pub position: i64,
    /// 点击坐标 X。
    pub coordinate_x: Option<i64>,
    /// 点击坐标 Y。
    pub coordinate_y: Option<i64>,
    /// 步骤执行后等待（毫秒）。
    pub delay_ms: Option<i64>,
    /// 键鼠事件（JSON 数组）。
    pub input_json: Option<String>,
    /// 所属环节。
    #[sea_orm(belongs_to, from = "stage_ref", to = "id")]
    pub stage: BelongsTo<super::stage::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
