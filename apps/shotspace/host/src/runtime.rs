//! 运行态模型：服务 / 实例状态机、检查点与状态快照。
//!
//! 本模块只定义数据与状态迁移规则；窗口扫描、前台租约、识别与执行由后续运行时模块实现。

use serde::{Deserialize, Serialize};

use crate::plan::{PlanId, RouteId, StageId};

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
}

/// 实例唯一标识（仅运行时，不跨启动）。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstanceId(pub String);

impl InstanceId {
    /// 构造实例 ID。
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// 字符串视图。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for InstanceId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for InstanceId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl std::fmt::Display for InstanceId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// 运行进度检查点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCheckpoint {
    /// 方案 ID。
    pub plan_id: PlanId,
    /// 路线 ID。
    pub route_id: RouteId,
    /// 环节 ID。
    pub stage_id: StageId,
    /// 环节内步骤下标。
    pub step_index: u32,
    /// 轮次。
    pub round: u32,
    /// 保存时间（Unix 毫秒）。
    pub saved_at: i64,
}

/// 检查点索引：同一游戏窗口可以绑定不同方案，因此按指纹 + 方案区分。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointKey {
    /// 窗口指纹（进程路径 + 类名 + 区服 / 账号）。
    pub fingerprint: String,
    /// 方案 ID。
    pub plan_id: PlanId,
}

/// 一个运行中的游戏窗口实例。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    /// 运行时 ID。
    pub id: InstanceId,
    /// 窗口指纹。
    pub fingerprint: String,
    /// 绑定的方案。
    pub plan_id: PlanId,
    /// 实例开关：临时冻结，不持久化。
    pub frozen: bool,
    /// 运行状态。
    pub state: InstanceState,
    /// 当前进度。
    pub progress: Option<RuntimeCheckpoint>,
}

impl Instance {
    /// 新建实例，默认待运行且未冻结。
    pub fn new(
        id: impl Into<InstanceId>,
        fingerprint: impl Into<String>,
        plan_id: impl Into<PlanId>,
    ) -> Self {
        Self {
            id: id.into(),
            fingerprint: fingerprint.into(),
            plan_id: plan_id.into(),
            frozen: false,
            state: InstanceState::Idle,
            progress: None,
        }
    }

    /// 临时冻结；保留实例与队列位置。
    pub fn freeze(&mut self) -> Result<(), RuntimeError> {
        if self.state != InstanceState::Frozen {
            self.state.transition_to(InstanceState::Frozen)?;
        }
        self.frozen = true;
        Ok(())
    }

    /// 解冻；回到运行中。
    pub fn unfreeze(&mut self) -> Result<(), RuntimeError> {
        if self.frozen || self.state == InstanceState::Frozen {
            self.state.transition_to(InstanceState::Running)?;
            self.frozen = false;
        }
        Ok(())
    }
}

/// 给 UI 的实例状态快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStatus {
    /// 运行时 ID。
    pub id: InstanceId,
    /// 窗口指纹。
    pub fingerprint: String,
    /// 绑定的方案。
    pub plan_id: PlanId,
    /// 是否冻结。
    pub frozen: bool,
    /// 运行状态。
    pub state: InstanceState,
    /// 当前进度。
    pub progress: Option<RuntimeCheckpoint>,
}

impl From<&Instance> for InstanceStatus {
    fn from(instance: &Instance) -> Self {
        Self {
            id: instance.id.clone(),
            fingerprint: instance.fingerprint.clone(),
            plan_id: instance.plan_id.clone(),
            frozen: instance.frozen,
            state: instance.state,
            progress: instance.progress.clone(),
        }
    }
}

/// 给 UI 的运行时状态快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatus {
    /// 总开关。
    pub master_switch: bool,
    /// 运行时状态。
    pub state: RuntimeState,
    /// 实例快照。
    pub instances: Vec<InstanceStatus>,
}

impl RuntimeStatus {
    /// 由实例列表构造状态快照。
    pub fn new(master_switch: bool, state: RuntimeState, instances: &[Instance]) -> Self {
        Self {
            master_switch,
            state,
            instances: instances.iter().map(InstanceStatus::from).collect(),
        }
    }
}

/// 布尔识别结果：真 / 假 / 无法判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BooleanOutcome {
    /// 真。
    True,
    /// 假。
    False,
    /// 无法判定。
    Unknown,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_state_allows_the_lifecycle() {
        use RuntimeState::*;
        assert!(Stopped.can_transition_to(Starting));
        assert!(Starting.can_transition_to(Running));
        assert!(Running.can_transition_to(Pausing));
        assert!(Pausing.can_transition_to(Paused));
        assert!(Paused.can_transition_to(Running));
        assert!(Running.can_transition_to(Stopping));
        assert!(Stopping.can_transition_to(Stopped));
        assert!(Running.can_transition_to(Error));
        assert!(Error.can_transition_to(Stopped));
    }

    #[test]
    fn runtime_state_rejects_invalid_transitions() {
        use RuntimeState::*;
        assert!(!Stopped.can_transition_to(Running));
        assert!(!Running.can_transition_to(Starting));
        assert!(!Paused.can_transition_to(Pausing));

        let mut state = Stopped;
        assert!(matches!(
            state.transition_to(Running),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));
        assert_eq!(state, Stopped);

        state.transition_to(Starting).expect("合法迁移");
        assert_eq!(state, Starting);
    }

    #[test]
    fn instance_state_allows_freeze_and_resume() {
        use InstanceState::*;
        assert!(Idle.can_transition_to(Starting));
        assert!(Starting.can_transition_to(Running));
        assert!(Running.can_transition_to(Frozen));
        assert!(Frozen.can_transition_to(Running));
        assert!(Running.can_transition_to(Stopping));
        assert!(Stopping.can_transition_to(Idle));
        assert!(Running.can_transition_to(Abnormal));
        assert!(Abnormal.can_transition_to(Starting));
    }

    #[test]
    fn instance_state_rejects_invalid_transitions() {
        use InstanceState::*;
        assert!(!Idle.can_transition_to(Running));
        assert!(!Frozen.can_transition_to(Abnormal));

        let mut state = Idle;
        assert!(matches!(
            state.transition_to(Running),
            Err(RuntimeError::InvalidInstanceState { .. })
        ));
        assert_eq!(state, Idle);
    }

    #[test]
    fn instance_freeze_and_unfreeze_keep_state_in_sync() {
        let mut instance = Instance::new("i-1", "game.exe|Mir2|0729", "plan-1");
        instance.state = InstanceState::Running;

        instance.freeze().expect("运行中可冻结");
        assert!(instance.frozen);
        assert_eq!(instance.state, InstanceState::Frozen);

        instance.unfreeze().expect("冻结可解冻");
        assert!(!instance.frozen);
        assert_eq!(instance.state, InstanceState::Running);
    }

    #[test]
    fn freezing_an_idle_instance_is_rejected() {
        let mut instance = Instance::new("i-1", "fp", "plan-1");
        assert!(matches!(
            instance.freeze(),
            Err(RuntimeError::InvalidInstanceState { .. })
        ));
        assert!(!instance.frozen);
    }

    #[test]
    fn checkpoint_roundtrips_through_camel_case_json() {
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s1".into(),
            step_index: 3,
            round: 2,
            saved_at: 1_700_000_000_000,
        };
        let json = serde_json::to_value(&checkpoint).expect("序列化");
        assert_eq!(json["planId"], "p1");
        assert_eq!(json["stepIndex"], 3);

        let decoded: RuntimeCheckpoint = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn checkpoint_key_is_hashable_and_serializable() {
        use std::collections::HashSet;

        let key = CheckpointKey {
            fingerprint: "fp".into(),
            plan_id: "p1".into(),
        };
        let mut keys = HashSet::new();
        keys.insert(key.clone());
        assert!(keys.contains(&key));

        let json = serde_json::to_value(&key).expect("序列化");
        assert_eq!(json["planId"], "p1");
    }

    #[test]
    fn runtime_status_serializes_camel_case() {
        let mut instance = Instance::new("i-1", "fp", "p1");
        instance.state = InstanceState::Running;
        let status = RuntimeStatus::new(true, RuntimeState::Running, &[instance]);

        let json = serde_json::to_value(&status).expect("序列化");
        assert_eq!(json["masterSwitch"], true);
        assert_eq!(json["state"], "running");
        assert_eq!(json["instances"][0]["planId"], "p1");
    }

    #[test]
    fn boolean_outcome_has_three_values() {
        assert_ne!(BooleanOutcome::True, BooleanOutcome::False);
        assert_ne!(BooleanOutcome::False, BooleanOutcome::Unknown);

        let json = serde_json::to_value(BooleanOutcome::Unknown).expect("序列化");
        assert_eq!(json, "unknown");
    }
}
