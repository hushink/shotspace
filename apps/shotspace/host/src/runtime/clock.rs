//! 系统时钟辅助：运行时循环与命令层共用。

use std::time::{SystemTime, UNIX_EPOCH};

use crate::plan::TimeOfDay;

/// 当前 Unix 毫秒时间戳。
pub fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

/// Unix 毫秒时间戳对应的本地时刻（时:分）；越界退化为 00:00。
pub fn local_time_of_day(now_ms: i64) -> TimeOfDay {
    use chrono::{Local, TimeZone, Timelike};

    match Local.timestamp_millis_opt(now_ms).single() {
        Some(datetime) => TimeOfDay {
            hour: (datetime.hour() as u8).min(23),
            minute: (datetime.minute() as u8).min(59),
        },
        None => TimeOfDay { hour: 0, minute: 0 },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_now_ms_is_a_positive_timestamp() {
        assert!(system_now_ms() > 0);
    }

    #[test]
    fn local_time_of_day_returns_a_valid_clock_time() {
        let time = local_time_of_day(system_now_ms());
        assert!(time.hour < 24);
        assert!(time.minute < 60);
    }

    #[test]
    fn out_of_range_timestamp_falls_back_to_midnight() {
        assert_eq!(
            local_time_of_day(i64::MAX),
            TimeOfDay { hour: 0, minute: 0 }
        );
    }
}
