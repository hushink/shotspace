use serde::{Deserialize, Serialize};

use super::error::PlanError;

/// 一天中的时刻（时:分）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeOfDay {
    /// 小时（0–23）。
    pub hour: u8,
    /// 分钟（0–59）。
    pub minute: u8,
}

impl TimeOfDay {
    /// 构造时刻，并校验小时与分钟范围。
    pub fn new(hour: u8, minute: u8) -> Result<Self, PlanError> {
        if hour < 24 && minute < 60 {
            Ok(Self { hour, minute })
        } else {
            Err(PlanError::InvalidTime)
        }
    }

    /// 转换为自零点起的分钟数。
    pub fn minutes(self) -> u16 {
        u16::from(self.hour) * 60 + u16::from(self.minute)
    }
}

/// 路线生效时段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeWindow {
    /// 开始时刻。
    pub start: TimeOfDay,
    /// 结束时刻；早于开始表示跨零点（如 22:00–02:00）。
    pub end: TimeOfDay,
}

impl TimeWindow {
    /// 起点等于终点视为全天；起点晚于终点视为跨零点（如 22:00–02:00）。
    pub fn contains(&self, at: TimeOfDay) -> bool {
        let start = self.start.minutes();
        let end = self.end.minutes();
        let at = at.minutes();

        if start == end {
            true
        } else if start < end {
            at >= start && at < end
        } else {
            at >= start || at < end
        }
    }
}
