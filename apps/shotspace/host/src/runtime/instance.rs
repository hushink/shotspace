use serde::{Deserialize, Serialize};

use crate::plan::{PlanId, RouteId, StageId};

use super::error::RuntimeError;
use super::recognition::RecognitionHistory;
use super::state::{InstanceState, RuntimeState};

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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// 上次有效识别值；仅运行时，不持久化。
    #[serde(skip)]
    pub recognition: RecognitionHistory,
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
            recognition: RecognitionHistory::default(),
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
    /// 游戏窗口标题；运行时扫描分配后由管理器填充。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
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
            window_title: None,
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
