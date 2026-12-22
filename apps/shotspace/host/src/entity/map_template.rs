//! 地图模板实体；识别项与禁用项作为行内小 JSON。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "map_templates")]
pub struct Model {
    /// 行主键。
    #[sea_orm(primary_key)]
    pub id: i64,
    /// 所属方案。
    #[sea_orm(indexed)]
    pub plan_id: String,
    /// 域内模板 ID。
    pub template_id: String,
    /// 模板名称。
    pub name: String,
    /// 是否为默认模板。
    pub is_default: bool,
    /// 是否继承方案默认模板。
    pub inherit_default: bool,
    /// 模板顺序。
    pub position: i64,
    /// 识别项配置（JSON 数组）。
    pub recognition_items_json: String,
    /// 禁用项（JSON 数组）。
    pub disabled_items_json: String,
    /// 所属方案。
    #[sea_orm(belongs_to, from = "plan_id", to = "id")]
    pub plan: BelongsTo<super::plan::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
