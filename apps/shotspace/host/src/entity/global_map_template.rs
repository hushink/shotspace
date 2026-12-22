//! 公共地图模板；方案只保存模板引用和默认标记。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "global_map_templates")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub template_id: String,
    pub name: String,
    pub is_default: bool,
    pub inherit_default: bool,
    pub position: i64,
    pub recognition_items_json: String,
    pub disabled_items_json: String,
}

impl ActiveModelBehavior for ActiveModel {}
