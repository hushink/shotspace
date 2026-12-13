use serde::{Deserialize, Serialize};

use super::error::RuntimeError;

/// 运行时生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeState {
    /// 已停止。
    Stopped,
    /// 正在启动。
    Starting,
    /// 运行中。
    Running,
    /// 正在暂停。
    Pausing,
    /// 已暂停。
    Paused,
    /// 正在停止。
    Stopping,
    /// 出错。
    Error,
}

impl RuntimeState {
    /// 是否允许从当前状态迁移到 `next`。
    pub const fn can_transition_to(self, next: Self) -> bool {
        use RuntimeState::*;
        matches!(
            (self, next),
            (Stopped, Starting)
                | (Starting, Running | Stopped | Error)
                | (Running, Pausing | Stopping | Error)
                | (Pausing, Paused | Error)
                | (Paused, Running | Stopping | Error)
                | (Stopping, Stopped | Error)
                | (Error, Stopped | Starting)
        )
    }

    /// 执行状态迁移；非法迁移返回错误。
    pub fn transition_to(&mut self, next: Self) -> Result<(), RuntimeError> {
        if !self.can_transition_to(next) {
            return Err(RuntimeError::InvalidRuntimeTransition {
                from: *self,
                to: next,
            });
        }
        *self = next;
        Ok(())
    }
}

/// 实例运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstanceState {
    /// 待运行。
    Idle,
    /// 正在启动。
    Starting,
    /// 运行中。
    Running,
    /// 临时冻结（实例开关关）。
    Frozen,
    /// 正在停止。
    Stopping,
    /// 异常。
    Abnormal,
}

impl InstanceState {
    /// 是否允许从当前状态迁移到 `next`。
    pub const fn can_transition_to(self, next: Self) -> bool {
        use InstanceState::*;
        matches!(
            (self, next),
            (Idle, Starting)
                | (Starting, Running | Idle | Abnormal)
                | (Running, Frozen | Stopping | Abnormal)
                | (Frozen, Running | Stopping)
                | (Stopping, Idle)
                | (Abnormal, Idle | Starting)
        )
    }

    /// 执行状态迁移；非法迁移返回错误。
    pub fn transition_to(&mut self, next: Self) -> Result<(), RuntimeError> {
        if !self.can_transition_to(next) {
            return Err(RuntimeError::InvalidInstanceState {
                from: *self,
                to: next,
            });
        }
        *self = next;
        Ok(())
    }
}
