//! 决策层与执行层之间的命令与反馈契约。
//!
//! 决策层（playact2 行为树）只描述“要做什么”，把命令写入执行世界；
//! 执行层（[`crate::runtime::ExecutionDriver`]）消费命令并操作租约 / 输入 / 识别，
//! 识别作业在独立执行线程（或测试用内联后端）完成，tick 中非阻塞收取 Ack，
//! 再把结果以反馈写回执行世界。

use legend_coords::MapPoint;

use crate::plan::{InputEvent, Point, RecognitionItemId, TemplateId};

/// 决策层要求执行层完成的一次动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeCommand {
    /// 在决策点按模板批量识别，执行层把快照写回世界。
    Recognize {
        /// 本次识别使用的模板（环节绑定或默认模板）。
        template_id: TemplateId,
        /// 要识别的识别项。
        items: Vec<RecognitionItemId>,
    },
    /// 执行一个步骤的输入批次；执行层负责解析地图格坐标、申请步骤级
    /// 前台租约、注入键鼠并在注入后释放租约。
    InjectInput {
        /// 地图格点击目标；`None` 表示只回放键鼠序列。
        click: Option<MapPoint>,
        /// 键鼠录制事件序列。
        events: Vec<InputEvent>,
        /// 是否为 UI 操作：直接换算屏幕坐标执行，不向目标附近移动。
        is_ui_operation: bool,
        /// 坐标录制时的固定屏幕内部坐标（1024×768），供 UI 操作直接点击。
        screen_point: Option<Point>,
        /// 当前步骤所属环节要求的地图名，用于步骤切换后确认地图已切换。
        stage_map_name: String,
        /// 该步骤紧接 UI 弹窗步骤时需更靠近目标点，确保 NPC/传送阵点击能触发弹窗。
        approach_interaction: bool,
    },
}

/// 执行层回写给决策层的执行结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionFeedback {
    /// 识别命令已完成；结果快照已写入执行世界的 `snapshot`。
    SnapshotReady,
    /// 识别命令失败（例如等待执行线程 Ack 超时）；步骤应记为失败并进入重试。
    RecognizeFailed(String),
    /// 输入批次已完成（成功，或失败原因）。
    InputDone(Result<(), String>),
}
