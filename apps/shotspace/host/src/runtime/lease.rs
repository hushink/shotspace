use serde::{Deserialize, Serialize};

use super::error::RuntimeError;
use super::instance::InstanceId;

/// 前台租约：某个实例在限定时间内独占键鼠输入。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForegroundLease {
    /// 持有实例。
    pub instance_id: InstanceId,
    /// 授予时间（Unix 毫秒）。
    pub granted_at_ms: i64,
    /// 到期时间（Unix 毫秒）。
    pub expires_at_ms: i64,
}

impl ForegroundLease {
    /// 构造租约；时长必须大于 0。
    pub fn new(
        instance_id: impl Into<InstanceId>,
        granted_at_ms: i64,
        max_duration_ms: i64,
    ) -> Result<Self, RuntimeError> {
        if max_duration_ms <= 0 {
            return Err(RuntimeError::InvalidLeaseDuration);
        }
        Ok(Self {
            instance_id: instance_id.into(),
            granted_at_ms,
            expires_at_ms: granted_at_ms.saturating_add(max_duration_ms),
        })
    }

    /// 是否已到期（到期时刻视为已过期）。
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }

    /// 剩余毫秒；已过期返回 0。
    pub fn remaining_ms(&self, now_ms: i64) -> i64 {
        (self.expires_at_ms - now_ms).max(0)
    }
}

/// 前台租约看门狗：同一时刻最多一个租约。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaseWatchdog {
    current: Option<ForegroundLease>,
}

impl LeaseWatchdog {
    /// 构造空看门狗。
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前持有的租约。
    pub fn active(&self) -> Option<&ForegroundLease> {
        self.current.as_ref()
    }

    /// 授予租约；已有租约时返回错误。
    pub fn grant(&mut self, lease: ForegroundLease) -> Result<(), RuntimeError> {
        if self.current.is_some() {
            return Err(RuntimeError::LeaseAlreadyHeld);
        }
        self.current = Some(lease);
        Ok(())
    }

    /// 主动释放当前租约。
    pub fn release(&mut self) -> Option<ForegroundLease> {
        self.current.take()
    }

    /// 看门狗检查：到期则释放并返回被释放的租约。
    pub fn expire(&mut self, now_ms: i64) -> Option<ForegroundLease> {
        if self
            .current
            .as_ref()
            .is_some_and(|lease| lease.is_expired(now_ms))
        {
            self.current.take()
        } else {
            None
        }
    }
}
