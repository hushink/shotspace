use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::plan::{PlanId, RouteId, StageId};

use super::instance::InstanceId;
use super::state::{InstanceState, RuntimeState};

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
