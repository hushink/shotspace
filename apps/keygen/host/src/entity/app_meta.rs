//! 密钥库元信息实体。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "app_meta")]
pub struct Model {
    /// 元信息键。
    #[sea_orm(primary_key, auto_increment = false)]
    pub key: String,
    /// 元信息值。
    pub value: String,
}

impl ActiveModelBehavior for ActiveModel {}
