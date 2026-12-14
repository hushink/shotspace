//! 执行世界：决策层可见的每实例状态。
//!
//! 只保存数据（快照、识别历史、进度、事件、命令与反馈），
//! 不持有调度器、输入驱动或识别器；这些由执行层独占。

use std::sync::Arc;

use legend_coords::MapPoint;
use serde::{Deserialize, Serialize};

use crate::plan::{Plan, Route, RouteId, StageId};

use super::command::{ExecutionFeedback, RuntimeCommand};
use super::event::{RuntimeEvent, RuntimeEventKind};
use super::instance::{InstanceId, RuntimeCheckpoint};
use super::recognition::{RecognitionHistory, RecognitionResult, Snapshot};

/// 窗口视图：客户区尺寸与屏幕原点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowView {
    /// 客户区宽度（像素）。
    pub width: u32,
    /// 客户区高度（像素）。
    pub height: u32,
    /// 客户区左上角桌面 X（多屏可为负）。
    pub origin_x: i32,
    /// 客户区左上角桌面 Y（多屏可为负）。
    pub origin_y: i32,
}

/// 每实例可变的执行世界（作为 playact 的行为树 World）。
pub struct ExecutionWorld {
    /// 实例 ID。
    pub instance_id: InstanceId,
    /// 游戏窗口句柄（十六进制）。
    pub window_handle: String,
    /// 窗口指纹。
    pub window_fingerprint: String,
    /// 当前窗口视图。
    pub view: WindowView,
    /// 当前方案（共享只读快照）。
    pub plan: Arc<Plan>,
    /// 当前轮次选中的路线。
    pub route: Arc<Route>,
    /// 当前轮次编号（从 1 开始）。
    pub round: u32,
    /// 当前轮次选中的路线 ID；供路线分支守卫使用。
    pub selected_route: Option<RouteId>,
    /// 续跑起点环节：本轮中位于它之前的环节直接跳过。
    pub resume_stage: Option<StageId>,
    /// 最近一次决策点快照。
    pub snapshot: Option<Snapshot>,
    /// 每实例独立的识别历史。
    pub recognition: RecognitionHistory,
    /// 当前进度检查点。
    pub progress: Option<RuntimeCheckpoint>,
    /// 本轮已完成的步骤数。
    pub steps_completed: u32,
    /// 待引擎取走的运行时事件。
    pub events: Vec<RuntimeEvent>,
    /// 决策层本帧发出的命令，等待执行层取走。
    pub commands: Vec<RuntimeCommand>,
    /// 执行层回写的最近一次执行结果，等待决策层取走。
    pub feedback: Option<ExecutionFeedback>,
}

impl ExecutionWorld {
    /// 构造空执行世界；路线在轮次开始时填入。
    pub fn new(
        instance_id: InstanceId,
        window_handle: String,
        window_fingerprint: String,
        view: WindowView,
        plan: Arc<Plan>,
    ) -> Self {
        Self {
            instance_id,
            window_handle,
            window_fingerprint,
            view,
            plan,
            route: Arc::new(Route {
                id: RouteId::from(""),
                name: String::new(),
                enabled: false,
                time_window: None,
                stages: Vec::new(),
            }),
            round: 0,
            selected_route: None,
            resume_stage: None,
            snapshot: None,
            recognition: RecognitionHistory::default(),
            progress: None,
            steps_completed: 0,
            events: Vec::new(),
            commands: Vec::new(),
            feedback: None,
        }
    }

    /// 从最近一次快照解析人物当前地图格坐标。
    pub fn player_anchor(&self) -> Result<MapPoint, String> {
        let Some(snapshot) = &self.snapshot else {
            return Err("缺少识别快照".to_string());
        };
        match snapshot.get(crate::plan::RecognitionItemId::CharacterPosition) {
            Some(RecognitionResult::Text { value }) => {
                crate::recognition::PlayerCoordinateProcessor.convert(value)
            }
            _ => Err("人物坐标无法判定".to_string()),
        }
    }

    /// 写入一条带实例标识的运行时事件。
    pub fn emit(&mut self, at_ms: i64, kind: RuntimeEventKind) {
        self.events.push(RuntimeEvent::new(
            at_ms,
            Some(self.instance_id.clone()),
            kind,
        ));
    }

    /// 写入执行反馈。
    pub fn set_feedback(&mut self, feedback: ExecutionFeedback) {
        self.feedback = Some(feedback);
    }

    /// 取走执行反馈。
    pub fn take_feedback(&mut self) -> Option<ExecutionFeedback> {
        self.feedback.take()
    }
}
