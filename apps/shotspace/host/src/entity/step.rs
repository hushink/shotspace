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
    /// 是否为 UI 操作（直接换算屏幕坐标执行，不寻路）。
    #[sea_orm(default_value = false)]
    pub is_ui_operation: bool,
    /// 步骤顺序。
    pub position: i64,
    /// 点击坐标 X。
    pub coordinate_x: Option<i64>,
    /// 点击坐标 Y。
    pub coordinate_y: Option<i64>,
    /// 录制时的固定屏幕内部 X（1024×768）。
    pub screen_x: Option<i64>,
    /// 录制时的固定屏幕内部 Y（1024×768）。
    pub screen_y: Option<i64>,
    /// 步骤执行后等待（毫秒）。
    pub delay_ms: Option<i64>,
    /// 键鼠事件（JSON 数组）。
    pub input_json: Option<String>,
    /// 所属环节。
    #[sea_orm(belongs_to, from = "stage_ref", to = "id")]
    pub stage: BelongsTo<super::stage::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
