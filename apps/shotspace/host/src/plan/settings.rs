use serde::{Deserialize, Serialize};

use super::error::PlanError;
use super::ids::PurchaseItemId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 补货规则。
pub enum PurchaseRule {
    /// 系统联动：由环节自动补充。
    SystemLinked,
    /// 手动补货。
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 补货清单中的一项。
pub struct PurchaseItem {
    /// 条目唯一标识。
    pub id: PurchaseItemId,
    /// 物品名称，必须与背包中文字完全一致。
    pub name: String,
    /// 补货规则。
    pub rule: PurchaseRule,
    /// 库存低于该值时触发补货。
    pub trigger_below: u32,
    /// 补货目标数量。
    pub target: u32,
    /// 是否启用。
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 购买物品：自动购买设置与补货清单。
pub struct PurchaseItems {
    /// 是否自动购买。
    pub auto_purchase: bool,
    /// 刷新周期（秒）。
    pub refresh_interval_seconds: u32,
    /// 默认补货阈值（库存低于该值）。
    pub restock_threshold: u32,
    /// 补货清单；最多 5 项，按顺序执行。
    pub items: Vec<PurchaseItem>,
}

impl Default for PurchaseItems {
    fn default() -> Self {
        Self {
            auto_purchase: true,
            refresh_interval_seconds: 30,
            restock_threshold: 2,
            items: Vec::new(),
        }
    }
}

impl PurchaseItems {
    /// 校验补货条目数量与目标值。
    pub fn validate(&self) -> Result<(), PlanError> {
        if self.items.len() > super::MAX_PURCHASE_ITEMS {
            return Err(PlanError::PurchaseItemLimit);
        }
        for item in &self.items {
            if item.trigger_below >= item.target {
                return Err(PlanError::InvalidPurchaseTarget(item.name.clone()));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 闭区间取值范围。
pub struct ValueRange {
    /// 最小值。
    pub min: u32,
    /// 最大值。
    pub max: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 回城与物品中的物品名称。
pub struct ReturnItemNames {
    /// 回城物品。
    pub return_stone: String,
    /// 随机传送物品。
    pub random_teleport_stone: String,
    /// 红名清洗物品。
    pub red_name_cleaner: String,
}

impl Default for ReturnItemNames {
    fn default() -> Self {
        Self {
            return_stone: "回城石".into(),
            random_teleport_stone: "随机传送石".into(),
            red_name_cleaner: "红名清洗卡".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 回城触发条件。
pub struct ReturnTrigger {
    /// 连续无怪多少秒后回城。
    pub no_monster_seconds: u32,
    /// 单点停留上限（分钟）。
    pub stay_limit_minutes: u32,
    /// 环节失败后自动回城。
    pub auto_return_on_stage_failure: bool,
}

impl Default for ReturnTrigger {
    fn default() -> Self {
        Self {
            no_monster_seconds: 60,
            stay_limit_minutes: 10,
            auto_return_on_stage_failure: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 红名处理。
pub struct RedNameHandling {
    /// 检测红名并使用清洗卡。
    pub detect_and_clean: bool,
    /// 使用清洗卡后等待秒数。
    pub wait_after_use_seconds: u32,
}

impl Default for RedNameHandling {
    fn default() -> Self {
        Self {
            detect_and_clean: true,
            wait_after_use_seconds: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 运行周期。
pub struct RunCycle {
    /// 连续运行分钟数。
    pub run_minutes: u32,
    /// 休息分钟数。
    pub rest_minutes: u32,
}

impl Default for RunCycle {
    fn default() -> Self {
        Self {
            run_minutes: 90,
            rest_minutes: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 距离与等待。
pub struct DistanceAndWait {
    /// NPC 接近范围（格）。
    pub npc_approach: ValueRange,
    /// 回城等待（秒）。
    pub return_wait: ValueRange,
    /// 中转地图等待（秒）。
    pub transfer_wait: ValueRange,
}

impl Default for DistanceAndWait {
    fn default() -> Self {
        Self {
            npc_approach: ValueRange { min: 6, max: 8 },
            return_wait: ValueRange { min: 30, max: 60 },
            transfer_wait: ValueRange { min: 3, max: 8 },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 日志与提醒。
pub struct LoggingAndAlerts {
    /// 异常时记录详细日志。
    pub detailed_on_error: bool,
    /// 断线重连后继续原环节。
    pub resume_after_reconnect: bool,
    /// 补货失败时推送通知。
    pub notify_on_restock_failure: bool,
    /// 日志保留天数。
    pub retention_days: u32,
}

impl Default for LoggingAndAlerts {
    fn default() -> Self {
        Self {
            detailed_on_error: false,
            resume_after_reconnect: true,
            notify_on_restock_failure: true,
            retention_days: 7,
        }
    }
}

/// 其他设置（设计稿「拾贰 · 方案 / 其他设置」）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherSettings {
    /// 回城与物品
    pub return_and_items: ReturnAndItems,
    /// 红名处理
    pub red_name: RedNameHandling,
    /// 运行周期
    pub run_cycle: RunCycle,
    /// 距离与等待
    pub distance_and_wait: DistanceAndWait,
    /// 日志与提醒
    pub logging_and_alerts: LoggingAndAlerts,
}

impl OtherSettings {
    /// 校验各取值范围。
    pub fn validate(&self) -> Result<(), PlanError> {
        for (label, range) in [
            ("NPC 接近范围", self.distance_and_wait.npc_approach),
            ("回城等待", self.distance_and_wait.return_wait),
            ("中转地图等待", self.distance_and_wait.transfer_wait),
        ] {
            if range.min > range.max {
                return Err(PlanError::InvalidRange(label));
            }
        }
        Ok(())
    }
}

/// 回城与物品。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnAndItems {
    /// 物品名称
    pub item_names: ReturnItemNames,
    /// 回城触发
    pub trigger: ReturnTrigger,
}
