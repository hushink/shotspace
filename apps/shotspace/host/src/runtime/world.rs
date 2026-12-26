//! 执行世界：决策层可见的每实例状态。
//!
//! 只保存数据（快照、识别历史、进度、事件、命令与反馈），
//! 不持有调度器、输入驱动或识别器；这些由执行层独占。

use std::sync::Arc;

use legend_coords::MapPoint;
use serde::{Deserialize, Serialize};

use crate::plan::{Plan, RecognitionItemId, Route, RouteId, StageId, StageKind, TemplateId};

use super::command::{ExecutionFeedback, RuntimeCommand};
use super::event::{RuntimeEvent, RuntimeEventKind};
use super::instance::{InstanceId, RuntimeCheckpoint};
use super::recognition::{BooleanOutcome, RecognitionHistory, RecognitionResult, Snapshot};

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

/// 每实例可变的执行世界（由 playact2 决策节点共享）。
#[derive(Clone)]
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
    /// 续跑起点步骤下标：续跑环节中位于它之前的步骤直接跳过。
    pub resume_step_index: u32,
    /// 最近一次决策点快照。
    pub snapshot: Option<Snapshot>,
    /// 当前识别使用的模板（供传送寻路期间刷新人物坐标）。
    pub active_template_id: Option<TemplateId>,
    /// 当前人物位置估算：识别成功时同步，传送寻路每次右键移动后按 2 格推算。
    pub estimated_position: Option<MapPoint>,
    /// 最近一次人物坐标识别是否成功；识别失败时非挂机状态需随机移动刷新。
    pub position_recognized: bool,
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
                template_id: None,
                id: RouteId::from(""),
                name: String::new(),
                enabled: false,
                time_window: None,
                stages: Vec::new(),
            }),
            round: 0,
            selected_route: None,
            resume_stage: None,
            resume_step_index: 0,
            snapshot: None,
            active_template_id: None,
            estimated_position: None,
            position_recognized: false,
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
        if let Some(point) = self.estimated_position {
            return Ok(point);
        }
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

    /// 自动挂机保护只作用于已经到达的路线终点。进图环节即使识别项
    /// 误报为真，也必须继续寻路，否则会永远停在路线第一步。
    pub fn auto_grind_guard_relevant(&self) -> bool {
        self.snapshot
            .as_ref()
            .is_some_and(|snapshot| self.auto_grind_guard_relevant_with(snapshot))
    }

    /// 按指定快照判断终点挂机保护，供执行器使用最新的 HUD 或决策快照。
    pub fn auto_grind_guard_relevant_with(&self, snapshot: &Snapshot) -> bool {
        let Some(progress) = &self.progress else {
            return false;
        };
        let Some(target) = self.route.stages.last() else {
            return false;
        };
        if progress.stage_id != target.id
            || (progress.step_index as usize) < target.steps.len()
            || !(target.kind == StageKind::Grind
                || target.steps.iter().any(|step| step.is_ui_operation))
        {
            return false;
        }
        let Some(RecognitionResult::Text { value: current_map }) = snapshot
            .get(RecognitionItemId::CurrentMap)
        else {
            return false;
        };
        let normalized = super::map_name::normalize_map_name;
        !target.map_name.trim().is_empty()
            && normalized(current_map) == normalized(&target.map_name)
    }

    /// 只读取识别项；坐标丢失时据此避免在可能挂机的角色周围随机移动。
    pub fn is_auto_grind_detected(&self) -> bool {
        matches!(
            self.snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.get(RecognitionItemId::AutoGrind)),
            Some(RecognitionResult::Boolean {
                value: BooleanOutcome::True
            })
        )
    }

    /// 到达终点并确认处于游戏自动挂机状态时，暂停键鼠接管。
    pub fn is_auto_grinding(&self) -> bool {
        self.auto_grind_guard_relevant() && self.is_auto_grind_detected()
    }

    /// 写入识别快照；若包含有效人物坐标，同步当前估算位置与识别状态。
    pub fn ingest_snapshot(&mut self, snapshot: Snapshot) {
        if let Some(point) = snapshot_position(&snapshot) {
            self.estimated_position = Some(point);
            self.position_recognized = true;
        } else {
            self.position_recognized = false;
        }
        self.snapshot = Some(snapshot);
    }

    /// 传送寻路每次右键移动后更新推算位置（游戏每次点击只移动 2 格）。
    pub fn update_estimated_position(&mut self, point: MapPoint) {
        self.estimated_position = Some(point);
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

/// 从识别快照解析有效人物坐标；无法解析时返回 `None`。
pub fn snapshot_position(snapshot: &Snapshot) -> Option<MapPoint> {
    match snapshot.get(RecognitionItemId::CharacterPosition) {
        Some(RecognitionResult::Text { value }) => crate::recognition::PlayerCoordinateProcessor
            .convert(value)
            .ok(),
        _ => None,
    }
}
