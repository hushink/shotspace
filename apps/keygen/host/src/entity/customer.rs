//! 客户实体。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "customers")]
pub struct Model {
    /// 客户编号。
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    /// 展示编码。
    pub code: String,
    /// 姓名。
    pub name: String,
    /// 联系方式类型。
    pub contact_type: String,
    /// 联系方式。
    pub contact: String,
    /// 备用联系方式。
    pub backup: String,
    /// 性别。
    pub gender: String,
    /// 年龄。
    pub age: String,
    /// 地区。
    pub region: String,
    /// 游戏账号。
    pub game_account: String,
    /// 区服。
    pub server: String,
    /// 角色。
    pub role: String,
    /// 备注。
    pub note: String,
    /// 标签（JSON 数组）。
    pub tags: String,
    /// 首次购买时间。
    pub first_purchase: String,
    /// 最近出售时间。
    pub last_sold: String,
    /// 列表位置；旧库补列时默认 0。
    #[sea_orm(indexed, default_value = 0)]
    pub position: i64,
    /// 创建时间。
    pub created_at: String,
    /// 更新时间。
    pub updated_at: String,
    /// 该客户名下的密钥。
    #[sea_orm(has_many)]
    pub licenses: HasMany<super::license::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
