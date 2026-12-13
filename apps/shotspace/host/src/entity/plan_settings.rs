//! 方案设置实体：窗口绑定、轮转、补货头信息与其他设置。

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
    /// 是否自动购买。
    pub purchase_auto: bool,
    /// 补货刷新周期（秒）。
    pub purchase_refresh_interval_seconds: i64,
    /// 默认补货阈值。
    pub restock_threshold: i64,
    /// 回城物品名。
    pub return_stone: String,
    /// 随机传送物品名。
    pub random_teleport_stone: String,
    /// 红名清洗物品名。
    pub red_name_cleaner: String,
    /// 连续无怪秒数。
    pub no_monster_seconds: i64,
    /// 单点停留上限（分钟）。
    pub stay_limit_minutes: i64,
    /// 环节失败后自动回城。
    pub auto_return_on_stage_failure: bool,
    /// 检测红名并清洗。
    pub red_detect_and_clean: bool,
    /// 使用清洗卡后等待秒数。
    pub red_wait_after_use_seconds: i64,
    /// 连续运行分钟数。
    pub run_minutes: i64,
    /// 休息分钟数。
    pub rest_minutes: i64,
    /// NPC 接近范围最小值。
    pub npc_approach_min: i64,
    /// NPC 接近范围最大值。
    pub npc_approach_max: i64,
    /// 回城等待最小值。
    pub return_wait_min: i64,
    /// 回城等待最大值。
    pub return_wait_max: i64,
    /// 中转地图等待最小值。
    pub transfer_wait_min: i64,
    /// 中转地图等待最大值。
    pub transfer_wait_max: i64,
    /// 异常时记录详细日志。
    pub log_detailed_on_error: bool,
    /// 断线重连后继续原环节。
    pub log_resume_after_reconnect: bool,
    /// 补货失败时推送通知。
    pub log_notify_on_restock_failure: bool,
    /// 日志保留天数。
    pub log_retention_days: i64,
    /// 所属方案。
    #[sea_orm(belongs_to, from = "plan_id", to = "id")]
    pub plan: BelongsTo<super::plan::Entity>,
}

impl ActiveModelBehavior for ActiveModel {}
