//! 运行时检查点实体；按 `(窗口指纹, 方案 ID)` 保存续跑进度。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "runtime_checkpoints")]
pub struct Model {
    /// 窗口指纹。
    #[sea_orm(primary_key, auto_increment = false)]
    pub fingerprint: String,
    /// 方案 ID。
    #[sea_orm(primary_key, auto_increment = false)]
    pub plan_id: String,
    /// 路线 ID。
    pub route_id: String,
    /// 环节 ID。
    pub stage_id: String,
    /// 环节内步骤下标。
    pub step_index: i64,
    /// 轮次。
    pub round: i64,
    /// 保存时间（Unix 毫秒）。
    pub saved_at: i64,
}

impl ActiveModelBehavior for ActiveModel {}
