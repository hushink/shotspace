//! 方案设置实体：窗口绑定与轮转。

use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "plan_settings")]
pub struct Model {
    /// 所属方案。
    #[sea_orm(primary_key, auto_increment = false)]
    pub plan_id: String,
    /// 自动扫描周期（秒）。
    pub scan_interval_seconds: i64,
    /// 游戏根目录。
    pub game_root: Option<String>,
    /// 匹配规则（RuleGroup + SecondaryCheck JSON）。
    pub match_rules_json: String,
    /// 排除名单（JSON 数组）。
    pub excluded_fingerprints_json: String,
    /// 轮转模式。
    pub rotation_mode: String,
    /// 是否无限循环。
    pub loop_forever: bool,
    /// 失败重试次数。
    pub route_retries: i64,
    /// 是否允许路线覆盖窗口槽位。
    pub allow_slot_override: bool,
    /// 所属方案。
    #[sea_orm(belongs_to, from = "plan_id", to = "id")]
    pub plan: BelongsTo<super::plan::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
