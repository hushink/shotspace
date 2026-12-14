use super::instance::InstanceId;
use super::state::{InstanceState, RuntimeState};

/// 运行态错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuntimeError {
    /// 非法的运行时状态迁移。
    #[error("运行时状态不能从 {from:?} 迁移到 {to:?}")]
    InvalidRuntimeTransition {
        /// 原状态。
        from: RuntimeState,
        /// 目标状态。
        to: RuntimeState,
    },
    /// 非法的实例状态迁移。
    #[error("实例状态不能从 {from:?} 迁移到 {to:?}")]
    InvalidInstanceState {
        /// 原状态。
        from: InstanceState,
        /// 目标状态。
        to: InstanceState,
    },
    /// 总开关未开启。
    #[error("总开关未开启")]
    MasterSwitchOff,
    /// 未找到实例。
    #[error("未找到实例：{0}")]
    InstanceNotFound(InstanceId),
    /// 租约时长非法。
    #[error("租约时长必须大于 0")]
    InvalidLeaseDuration,
    /// 已有实例持有前台租约。
    #[error("已有实例持有前台租约")]
    LeaseAlreadyHeld,
    /// 指定实例已持有或已排队申请前台租约。
    #[error("实例已持有或正在排队申请前台租约：{0}")]
    LeaseAlreadyRequested(InstanceId),
    /// 指定实例当前不持有前台租约。
    #[error("实例未持有前台租约：{0}")]
    LeaseNotHeld(InstanceId),
}
