//! 授权密钥实体。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "licenses")]
pub struct Model {
    /// 密钥编号。
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// 序列号；全库唯一。
    #[sea_orm(unique)]
    pub serial: String,
    /// 套餐名称。
    pub plan: String,
    /// 有效期天数。
    pub days: i64,
    /// 旧授权格式的兼容字段；不作为运行额度。
    pub windows: i64,
    /// 机器码。
    pub machine: String,
    /// 所属客户。
    #[sea_orm(indexed)]
    pub customer_id: String,
    /// 出售时间。
    pub sold_at: String,
    /// 到期日。
    #[sea_orm(indexed)]
    pub expires: String,
    /// 备注。
    pub note: String,
    /// 创建时间。
    pub created_at: String,
    /// 所属客户。
    #[sea_orm(belongs_to, from = "customer_id", to = "id")]
    pub customer: BelongsTo<super::customer::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
