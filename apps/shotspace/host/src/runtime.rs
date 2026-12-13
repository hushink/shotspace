//! 运行态模型：服务 / 实例状态机、检查点与状态快照。
//!
//! 本模块只定义数据与状态迁移规则；窗口扫描、前台租约、识别与执行由后续运行时模块实现。

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::plan::{
    ExhaustedFallback, FailureFallback, PlanId, RECOGNITION_ITEMS, RecognitionItemId, RouteId,
    StageId,
};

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

/// 运行时管理器：总开关、生命周期与实例集合。
///
/// 本阶段只管理状态与实例集合；窗口扫描、前台租约、识别与执行由后续模块接入。
#[derive(Debug, Clone, PartialEq)]
pub struct AppRuntime {
    master_switch: bool,
    state: RuntimeState,
    instances: Vec<Instance>,
}

impl AppRuntime {
    /// 构造运行时；总开关由持久化配置传入。
    pub fn new(master_switch: bool) -> Self {
        Self {
            master_switch,
            state: RuntimeState::Stopped,
            instances: Vec::new(),
        }
    }

    /// 总开关。
    pub fn master_switch(&self) -> bool {
        self.master_switch
    }

    /// 当前运行时状态。
    pub fn state(&self) -> RuntimeState {
        self.state
    }

    /// 当前实例列表。
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// 给 UI 的状态快照。
    pub fn status(&self) -> RuntimeStatus {
        RuntimeStatus::new(self.master_switch, self.state, &self.instances)
    }

    /// 设置总开关；开 = 启动，关 = 停止。
    pub fn set_master_switch(&mut self, on: bool) -> Result<(), RuntimeError> {
        self.master_switch = on;
        if on { self.start() } else { self.stop() }
    }

    /// 启动服务。
    pub fn start(&mut self) -> Result<(), RuntimeError> {
        if !self.master_switch {
            return Err(RuntimeError::MasterSwitchOff);
        }

        match self.state {
            RuntimeState::Running | RuntimeState::Starting => Ok(()),
            RuntimeState::Stopped | RuntimeState::Error => {
                self.state.transition_to(RuntimeState::Starting)?;
                self.state.transition_to(RuntimeState::Running)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Running,
            }),
        }
    }

    /// 暂停服务。
    pub fn pause(&mut self) -> Result<(), RuntimeError> {
        match self.state {
            RuntimeState::Paused | RuntimeState::Pausing => Ok(()),
            RuntimeState::Running => {
                self.state.transition_to(RuntimeState::Pausing)?;
                self.state.transition_to(RuntimeState::Paused)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Paused,
            }),
        }
    }

    /// 恢复服务。
    pub fn resume(&mut self) -> Result<(), RuntimeError> {
        match self.state {
            RuntimeState::Paused => {
                self.state.transition_to(RuntimeState::Running)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Running,
            }),
        }
    }

    /// 停止服务。
    pub fn stop(&mut self) -> Result<(), RuntimeError> {
        match self.state {
            RuntimeState::Stopped => Ok(()),
            RuntimeState::Running | RuntimeState::Paused => {
                self.state.transition_to(RuntimeState::Stopping)?;
                self.state.transition_to(RuntimeState::Stopped)?;
                Ok(())
            }
            RuntimeState::Error => {
                self.state.transition_to(RuntimeState::Stopped)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Stopped,
            }),
        }
    }

    /// 加入一个实例。
    pub fn add_instance(&mut self, instance: Instance) {
        self.instances.push(instance);
    }

    /// 按 ID 查找实例。
    pub fn instance(&self, id: &InstanceId) -> Option<&Instance> {
        self.instances.iter().find(|instance| &instance.id == id)
    }

    /// 按 ID 查找可变实例。
    pub fn instance_mut(&mut self, id: &InstanceId) -> Option<&mut Instance> {
        self.instances
            .iter_mut()
            .find(|instance| &instance.id == id)
    }

    /// 冻结指定实例。
    pub fn freeze_instance(&mut self, id: &InstanceId) -> Result<(), RuntimeError> {
        self.instance_mut(id)
            .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?
            .freeze()
    }

    /// 解冻指定实例。
    pub fn unfreeze_instance(&mut self, id: &InstanceId) -> Result<(), RuntimeError> {
        self.instance_mut(id)
            .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?
            .unfreeze()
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

/// 单个识别项的结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RecognitionResult {
    /// 数值。
    Number {
        /// 数值。
        value: f64,
    },
    /// 文本。
    Text {
        /// 文本。
        value: String,
    },
    /// 布尔三态。
    Boolean {
        /// 布尔结果。
        value: BooleanOutcome,
    },
    /// 无法判定。
    Unknown,
}

impl RecognitionResult {
    /// 是否为有效识别值；`Unknown` 与布尔「无法判定」都不算。
    pub fn is_valid(&self) -> bool {
        !matches!(
            self,
            Self::Unknown
                | Self::Boolean {
                    value: BooleanOutcome::Unknown
                }
        )
    }
}

/// 每实例的识别历史：记录上次有效值，失败时按策略回落。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecognitionHistory {
    last_valid: BTreeMap<RecognitionItemId, RecognitionResult>,
}

impl RecognitionHistory {
    /// 上次有效值。
    pub fn last_valid(&self, item: RecognitionItemId) -> Option<&RecognitionResult> {
        self.last_valid.get(&item)
    }

    /// 处理一次识别尝试；成功时记录并返回，失败或无法判定时按策略回落。
    pub fn resolve(
        &mut self,
        item: RecognitionItemId,
        attempt: Option<RecognitionResult>,
        fallback: FailureFallback,
    ) -> RecognitionResult {
        match attempt {
            Some(result) if result.is_valid() => {
                self.last_valid.insert(item, result.clone());
                result
            }
            _ => self.fallback(item, fallback),
        }
    }

    /// 按兜底策略回落。
    pub fn fallback(
        &self,
        item: RecognitionItemId,
        fallback: FailureFallback,
    ) -> RecognitionResult {
        match fallback.on_exhausted {
            ExhaustedFallback::UseLastValid => self
                .last_valid
                .get(&item)
                .cloned()
                .unwrap_or(RecognitionResult::Unknown),
            ExhaustedFallback::Unknown => RecognitionResult::Unknown,
        }
    }
}

/// 一次识别批次的合并结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 窗口指纹。
    pub window_fingerprint: String,
    /// 抓帧时间（Unix 毫秒）。
    pub captured_at_ms: i64,
    /// 识别项结果。
    pub values: BTreeMap<RecognitionItemId, RecognitionResult>,
}

impl Snapshot {
    /// 构造空快照。
    pub fn new(window_fingerprint: impl Into<String>, captured_at_ms: i64) -> Self {
        Self {
            window_fingerprint: window_fingerprint.into(),
            captured_at_ms,
            values: BTreeMap::new(),
        }
    }

    /// 读取某个识别项的结果。
    pub fn get(&self, item: RecognitionItemId) -> Option<&RecognitionResult> {
        self.values.get(&item)
    }

    /// 写入某个识别项的结果。
    pub fn insert(
        &mut self,
        item: RecognitionItemId,
        result: RecognitionResult,
    ) -> Option<RecognitionResult> {
        self.values.insert(item, result)
    }

    /// 仍然缺失的必录项。
    pub fn missing_required(&self) -> Vec<RecognitionItemId> {
        RECOGNITION_ITEMS
            .iter()
            .copied()
            .filter(|item| item.required() && !self.values.contains_key(item))
            .collect()
    }

    /// 必录项是否全部到齐。
    pub fn is_complete(&self) -> bool {
        self.missing_required().is_empty()
    }
}

/// 事件级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventLevel {
    /// 信息。
    Info,
    /// 警告。
    Warn,
    /// 错误。
    Error,
}

/// 运行时事件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEvent {
    /// 事件时间（Unix 毫秒）。
    pub at_ms: i64,
    /// 关联实例；服务级事件为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<InstanceId>,
    /// 事件内容。
    pub kind: RuntimeEventKind,
}

impl RuntimeEvent {
    /// 构造事件。
    pub fn new(at_ms: i64, instance_id: Option<InstanceId>, kind: RuntimeEventKind) -> Self {
        Self {
            at_ms,
            instance_id,
            kind,
        }
    }
}

/// 事件类型。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RuntimeEventKind {
    /// 服务生命周期变化。
    ServiceStateChanged {
        /// 原状态。
        from: RuntimeState,
        /// 目标状态。
        to: RuntimeState,
    },
    /// 实例状态变化。
    InstanceStateChanged {
        /// 原状态。
        from: InstanceState,
        /// 目标状态。
        to: InstanceState,
    },
    /// 实例接管窗口。
    InstanceBound {
        /// 窗口指纹。
        fingerprint: String,
        /// 绑定的方案。
        plan_id: PlanId,
    },
    /// 实例丢失窗口。
    InstanceLost {
        /// 窗口指纹。
        fingerprint: String,
        /// 原因。
        reason: String,
    },
    /// 一轮开始。
    RoundStarted {
        /// 路线 ID。
        route_id: RouteId,
        /// 轮次。
        round: u32,
    },
    /// 一轮结算。
    RoundSettled {
        /// 路线 ID。
        route_id: RouteId,
        /// 轮次。
        round: u32,
        /// 完成步骤数。
        steps_completed: u32,
        /// 用时（毫秒）。
        duration_ms: i64,
    },
    /// 步骤成功。
    StepSucceeded {
        /// 环节 ID。
        stage_id: StageId,
        /// 步骤下标。
        step_index: u32,
    },
    /// 步骤失败。
    StepFailed {
        /// 环节 ID。
        stage_id: StageId,
        /// 步骤下标。
        step_index: u32,
        /// 当前尝试次数。
        attempt: u32,
        /// 最大尝试次数。
        max_attempts: u32,
        /// 原因。
        reason: String,
    },
    /// 通知。
    Notification {
        /// 级别。
        level: EventLevel,
        /// 内容。
        message: String,
    },
    /// 日志。
    Log {
        /// 级别。
        level: EventLevel,
        /// 内容。
        message: String,
    },
}

/// 最近事件的有界缓冲。
#[derive(Debug, Clone, PartialEq)]
pub struct EventBuffer {
    capacity: usize,
    events: VecDeque<RuntimeEvent>,
}

impl EventBuffer {
    /// 默认容量（设计稿事件流 50 条）。
    pub const DEFAULT_CAPACITY: usize = 50;

    /// 构造缓冲区；容量为 0 时按 1 处理。
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        Self {
            capacity,
            events: VecDeque::with_capacity(capacity),
        }
    }

    /// 容量。
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// 当前事件数。
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// 追加事件；超出容量时丢弃最旧的一条并返回它。
    pub fn push(&mut self, event: RuntimeEvent) -> Option<RuntimeEvent> {
        let dropped = if self.events.len() == self.capacity {
            self.events.pop_front()
        } else {
            None
        };
        self.events.push_back(event);
        dropped
    }

    /// 按时间顺序读取全部事件。
    pub fn recent(&self) -> impl Iterator<Item = &RuntimeEvent> {
        self.events.iter()
    }
}

impl Default for EventBuffer {
    fn default() -> Self {
        Self::new(Self::DEFAULT_CAPACITY)
    }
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

    #[test]
    fn runtime_requires_master_switch_to_start() {
        let mut runtime = AppRuntime::new(false);
        assert!(matches!(
            runtime.start(),
            Err(RuntimeError::MasterSwitchOff)
        ));
        assert_eq!(runtime.state(), RuntimeState::Stopped);

        runtime.set_master_switch(true).expect("开启总开关");
        assert!(runtime.master_switch());
        assert_eq!(runtime.state(), RuntimeState::Running);
    }

    #[test]
    fn master_switch_stops_and_restarts() {
        let mut runtime = AppRuntime::new(false);
        runtime.set_master_switch(true).expect("启动");
        assert_eq!(runtime.state(), RuntimeState::Running);

        runtime.set_master_switch(false).expect("停止");
        assert!(!runtime.master_switch());
        assert_eq!(runtime.state(), RuntimeState::Stopped);

        runtime.set_master_switch(true).expect("重新启动");
        assert_eq!(runtime.state(), RuntimeState::Running);
    }

    #[test]
    fn runtime_pause_resume_and_stop() {
        let mut runtime = AppRuntime::new(true);
        runtime.start().expect("启动");
        runtime.pause().expect("暂停");
        assert_eq!(runtime.state(), RuntimeState::Paused);

        runtime.resume().expect("恢复");
        assert_eq!(runtime.state(), RuntimeState::Running);

        runtime.stop().expect("停止");
        assert_eq!(runtime.state(), RuntimeState::Stopped);
    }

    #[test]
    fn runtime_rejects_invalid_lifecycle_calls() {
        let mut runtime = AppRuntime::new(true);
        assert!(matches!(
            runtime.pause(),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));

        runtime.start().expect("启动");
        assert!(matches!(
            runtime.resume(),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));
    }

    #[test]
    fn instance_freeze_is_isolated() {
        let mut runtime = AppRuntime::new(true);
        let mut first = Instance::new("i-1", "fp1", "p1");
        first.state = InstanceState::Running;
        let mut second = Instance::new("i-2", "fp2", "p1");
        second.state = InstanceState::Running;
        runtime.add_instance(first);
        runtime.add_instance(second);

        runtime
            .freeze_instance(&InstanceId::from("i-1"))
            .expect("冻结第一个实例");

        let first = runtime.instance(&InstanceId::from("i-1")).expect("实例 1");
        assert!(first.frozen);
        assert_eq!(first.state, InstanceState::Frozen);

        let second = runtime.instance(&InstanceId::from("i-2")).expect("实例 2");
        assert!(!second.frozen);
        assert_eq!(second.state, InstanceState::Running);
    }

    #[test]
    fn freezing_unknown_instance_reports_not_found() {
        let mut runtime = AppRuntime::new(false);
        assert!(matches!(
            runtime.freeze_instance(&InstanceId::from("missing")),
            Err(RuntimeError::InstanceNotFound(_))
        ));
    }

    #[test]
    fn runtime_status_reflects_master_switch_and_instances() {
        let mut runtime = AppRuntime::new(true);
        runtime.start().expect("启动");
        let mut instance = Instance::new("i-1", "fp", "p1");
        instance.state = InstanceState::Running;
        runtime.add_instance(instance);

        let status = runtime.status();
        assert!(status.master_switch);
        assert_eq!(status.state, RuntimeState::Running);
        assert_eq!(status.instances.len(), 1);
        assert_eq!(status.instances[0].id.as_str(), "i-1");
    }

    #[test]
    fn lease_expires_at_the_deadline() {
        let lease = ForegroundLease::new("i-1", 1_000, 500).expect("合法租约");
        assert!(!lease.is_expired(1_499));
        assert_eq!(lease.remaining_ms(1_499), 1);
        assert!(lease.is_expired(1_500));
        assert_eq!(lease.remaining_ms(1_500), 0);
    }

    #[test]
    fn lease_rejects_non_positive_duration() {
        assert!(matches!(
            ForegroundLease::new("i-1", 0, 0),
            Err(RuntimeError::InvalidLeaseDuration)
        ));
        assert!(matches!(
            ForegroundLease::new("i-1", 0, -1),
            Err(RuntimeError::InvalidLeaseDuration)
        ));
    }

    #[test]
    fn watchdog_grants_one_lease_at_a_time() {
        let mut watchdog = LeaseWatchdog::new();
        let lease = ForegroundLease::new("i-1", 0, 100).expect("合法租约");
        watchdog.grant(lease.clone()).expect("授予");
        assert_eq!(watchdog.active(), Some(&lease));

        assert!(matches!(
            watchdog.grant(ForegroundLease::new("i-2", 0, 100).expect("合法租约")),
            Err(RuntimeError::LeaseAlreadyHeld)
        ));

        assert_eq!(watchdog.release(), Some(lease));
        assert!(watchdog.active().is_none());
    }

    #[test]
    fn watchdog_expires_stale_lease() {
        let mut watchdog = LeaseWatchdog::new();
        let lease = ForegroundLease::new("i-1", 1_000, 500).expect("合法租约");
        watchdog.grant(lease.clone()).expect("授予");

        assert!(watchdog.expire(1_499).is_none());
        assert_eq!(watchdog.expire(1_500), Some(lease));
        assert!(watchdog.active().is_none());
    }

    #[test]
    fn lease_roundtrips_through_camel_case_json() {
        let lease = ForegroundLease::new("i-1", 1_000, 500).expect("合法租约");
        let json = serde_json::to_value(&lease).expect("序列化");
        assert_eq!(json["instanceId"], "i-1");
        assert_eq!(json["expiresAtMs"], 1_500);

        let decoded: ForegroundLease = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, lease);
    }

    #[test]
    fn snapshot_stores_and_retrieves_recognition_results() {
        let mut snapshot = Snapshot::new("fp", 1_000);
        snapshot.insert(
            RecognitionItemId::CurrentMap,
            RecognitionResult::Text {
                value: "元素王座".into(),
            },
        );
        snapshot.insert(
            RecognitionItemId::Hp,
            RecognitionResult::Number { value: 123.0 },
        );
        snapshot.insert(
            RecognitionItemId::IsDead,
            RecognitionResult::Boolean {
                value: BooleanOutcome::Unknown,
            },
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "元素王座".into()
            })
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 123.0 })
        );
    }

    #[test]
    fn snapshot_reports_missing_required_items() {
        let mut snapshot = Snapshot::new("fp", 0);
        assert_eq!(snapshot.missing_required().len(), 4);
        assert!(!snapshot.is_complete());

        for item in [
            RecognitionItemId::CurrentMap,
            RecognitionItemId::CharacterPosition,
            RecognitionItemId::AutoGrind,
            RecognitionItemId::AutoLoot,
        ] {
            snapshot.insert(item, RecognitionResult::Unknown);
        }

        assert!(snapshot.missing_required().is_empty());
        assert!(snapshot.is_complete());
    }

    #[test]
    fn snapshot_roundtrips_through_camel_case_json() {
        let mut snapshot = Snapshot::new("fp", 1_000);
        snapshot.insert(
            RecognitionItemId::CurrentMap,
            RecognitionResult::Text {
                value: "元素王座".into(),
            },
        );
        snapshot.insert(
            RecognitionItemId::Hp,
            RecognitionResult::Number { value: 123.0 },
        );

        let json = serde_json::to_value(&snapshot).expect("序列化");
        assert_eq!(json["windowFingerprint"], "fp");
        assert_eq!(json["capturedAtMs"], 1_000);
        assert_eq!(json["values"]["currentMap"]["kind"], "text");

        let decoded: Snapshot = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn recognition_result_variants_serialize() {
        let number = serde_json::to_value(RecognitionResult::Number { value: 1.5 }).expect("数值");
        assert_eq!(number["kind"], "number");
        assert_eq!(number["value"], 1.5);

        let text =
            serde_json::to_value(RecognitionResult::Text { value: "a".into() }).expect("文本");
        assert_eq!(text["kind"], "text");

        let boolean = serde_json::to_value(RecognitionResult::Boolean {
            value: BooleanOutcome::Unknown,
        })
        .expect("布尔");
        assert_eq!(boolean["kind"], "boolean");
        assert_eq!(boolean["value"], "unknown");

        let unknown = serde_json::to_value(RecognitionResult::Unknown).expect("未知");
        assert_eq!(unknown["kind"], "unknown");
    }

    #[test]
    fn runtime_event_serializes_with_optional_instance() {
        let event = RuntimeEvent::new(
            1_000,
            Some(InstanceId::from("i-1")),
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 2,
            },
        );
        let json = serde_json::to_value(&event).expect("序列化");
        assert_eq!(json["atMs"], 1_000);
        assert_eq!(json["instanceId"], "i-1");
        assert_eq!(json["kind"]["type"], "stepSucceeded");
        assert_eq!(json["kind"]["stepIndex"], 2);

        let decoded: RuntimeEvent = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, event);
    }

    #[test]
    fn service_event_omits_instance_id() {
        let event = RuntimeEvent::new(
            0,
            None,
            RuntimeEventKind::ServiceStateChanged {
                from: RuntimeState::Stopped,
                to: RuntimeState::Starting,
            },
        );
        let json = serde_json::to_value(&event).expect("序列化");
        assert!(json.get("instanceId").is_none());
        assert_eq!(json["kind"]["type"], "serviceStateChanged");
        assert_eq!(json["kind"]["from"], "stopped");
        assert_eq!(json["kind"]["to"], "starting");
    }

    #[test]
    fn event_buffer_keeps_only_latest_events() {
        let mut buffer = EventBuffer::new(2);
        assert!(
            buffer
                .push(RuntimeEvent::new(
                    1,
                    None,
                    RuntimeEventKind::Notification {
                        level: EventLevel::Info,
                        message: "a".into(),
                    },
                ))
                .is_none()
        );
        assert!(
            buffer
                .push(RuntimeEvent::new(
                    2,
                    None,
                    RuntimeEventKind::Notification {
                        level: EventLevel::Info,
                        message: "b".into(),
                    },
                ))
                .is_none()
        );
        assert_eq!(buffer.len(), 2);

        let dropped = buffer.push(RuntimeEvent::new(
            3,
            None,
            RuntimeEventKind::Notification {
                level: EventLevel::Info,
                message: "c".into(),
            },
        ));
        assert!(dropped.is_some());
        assert_eq!(buffer.len(), 2);

        let messages: Vec<&str> = buffer
            .recent()
            .map(|event| match &event.kind {
                RuntimeEventKind::Notification { message, .. } => message.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(messages, vec!["b", "c"]);
    }

    #[test]
    fn event_buffer_default_capacity_is_fifty() {
        assert_eq!(EventBuffer::default().capacity(), 50);
        assert!(EventBuffer::default().is_empty());
    }

    #[test]
    fn zero_capacity_is_clamped_to_one() {
        assert_eq!(EventBuffer::new(0).capacity(), 1);
    }

    #[test]
    fn recognition_history_records_valid_values() {
        let mut history = RecognitionHistory::default();
        let value = RecognitionResult::Number { value: 123.0 };

        assert_eq!(
            history.resolve(
                RecognitionItemId::Hp,
                Some(value.clone()),
                FailureFallback::default()
            ),
            value
        );
        assert_eq!(history.last_valid(RecognitionItemId::Hp), Some(&value));
    }

    #[test]
    fn failed_recognition_defaults_to_unknown() {
        let mut history = RecognitionHistory::default();

        assert_eq!(
            history.resolve(RecognitionItemId::Hp, None, FailureFallback::default()),
            RecognitionResult::Unknown
        );
        assert_eq!(history.last_valid(RecognitionItemId::Hp), None);
    }

    #[test]
    fn failed_recognition_reuses_the_last_valid_value_when_configured() {
        let mut history = RecognitionHistory::default();
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        history.resolve(
            RecognitionItemId::Hp,
            Some(RecognitionResult::Number { value: 100.0 }),
            fallback,
        );

        assert_eq!(
            history.resolve(RecognitionItemId::Hp, None, fallback),
            RecognitionResult::Number { value: 100.0 }
        );
    }

    #[test]
    fn use_last_valid_without_history_is_unknown() {
        let mut history = RecognitionHistory::default();
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };

        assert_eq!(
            history.resolve(RecognitionItemId::Hp, None, fallback),
            RecognitionResult::Unknown
        );
    }

    #[test]
    fn boolean_unknown_does_not_replace_the_last_valid_value() {
        let mut history = RecognitionHistory::default();
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        let enabled = RecognitionResult::Boolean {
            value: BooleanOutcome::True,
        };
        history.resolve(RecognitionItemId::AutoGrind, Some(enabled.clone()), fallback);

        assert_eq!(
            history.resolve(
                RecognitionItemId::AutoGrind,
                Some(RecognitionResult::Boolean {
                    value: BooleanOutcome::Unknown,
                }),
                fallback,
            ),
            enabled
        );
        assert_eq!(
            history.last_valid(RecognitionItemId::AutoGrind),
            Some(&enabled)
        );
    }

    #[test]
    fn instances_keep_independent_recognition_history() {
        let mut runtime = AppRuntime::new(true);
        runtime.add_instance(Instance::new("i-1", "fp1", "p1"));
        runtime.add_instance(Instance::new("i-2", "fp2", "p1"));
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        let first = InstanceId::from("i-1");
        let second = InstanceId::from("i-2");

        runtime
            .instance_mut(&first)
            .expect("实例 1")
            .recognition
            .resolve(
                RecognitionItemId::Hp,
                Some(RecognitionResult::Number { value: 99.0 }),
                fallback,
            );

        assert_eq!(
            runtime
                .instance_mut(&second)
                .expect("实例 2")
                .recognition
                .resolve(RecognitionItemId::Hp, None, fallback),
            RecognitionResult::Unknown
        );
        assert_eq!(
            runtime
                .instance(&first)
                .expect("实例 1")
                .recognition
                .last_valid(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 99.0 })
        );
    }
}
