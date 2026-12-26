//! 执行驱动：消费决策层命令，独占租约 / 输入 / 识别资源并把结果写回世界。
//!
//! 决策层（行为树）只输出 [`RuntimeCommand`]；本模块负责命令执行：
//! 识别命令提交到识别作业调度中心（内联后端或执行线程池），tick 中仅非阻塞
//! poll Ack 并写回快照/反馈；驱动内部的停稳与切图观测同样拆成异步作业状态机。
//! 输入命令解析坐标、申请步骤级前台租约、注入键鼠、释放租约，
//! 然后把 [`ExecutionFeedback`] 写回世界。

use std::sync::{Arc, Mutex};

use legend_coords::{CoordinateMapper, InternalPoint, MapPoint, ScreenPoint, ViewContext};

use crate::plan::{InputEvent, Point, RECOGNITION_ITEMS, RecognitionItemId, StageId, TemplateId};

use super::command::{ExecutionFeedback, RuntimeCommand};
use super::instance::InstanceId;
use super::logging;
use super::recognition::{RecognitionHistory, Snapshot};
use super::recognition_jobs::{
    RecognitionAck, RecognitionHub, RecognitionLane, RecognitionRequest, SignatureSubmitError,
};
use super::recognizer::{FrameSignature, POPUP_LUMA_DELTA, SnapshotRecognizer};
use super::scheduler::{ForegroundScheduler, LeaseDecision, LeaseRequest, LeaseStep};
use super::world::{ExecutionWorld, snapshot_position};

/// 默认步骤级租约上限（毫秒）。
pub const DEFAULT_LEASE_DURATION_MS: i64 = 5_000;

/// 单次识别作业的最长等待时间（毫秒）；超时后按识别失败处理，避免步骤无限等待。
pub const DEFAULT_RECOGNITION_TIMEOUT_MS: i64 = 15_000;

/// 传送环节：目标距离大于该值（地图格）时先自动寻路靠近，进入 4 格后执行原步骤动作。
pub const TRANSFER_APPROACH_DISTANCE: f64 = 4.0;
/// 交互步骤的接近距离；已与普通接近距离统一。
pub const TRANSFER_INTERACTION_APPROACH_DISTANCE: f64 = TRANSFER_APPROACH_DISTANCE;
/// 寻路右键点击目标与人物之间的期望距离（地图格）；点击过近（小于 4 格）游戏可能不移动。
pub const TRANSFER_MOVE_CLICK_DISTANCE: f64 = 6.0;
/// 交互步骤在寻路停稳确认后到注入点击前的缓冲时间（毫秒），避免游戏移动收尾时忽略交互点击。
pub const TRANSFER_INTERACTION_ACTION_DELAY_MS: i64 = 500;
/// 当前游戏每次右键点击只移动 2 个地图格。
pub const TRANSFER_STEP_TILES: f64 = 2.0;
/// 右键移动后的初始等待时间（毫秒），之后开始轮询人物是否停稳。
pub const TRANSFER_MOVE_INTERVAL_MS: i64 = 240;
/// 轮询人物是否停稳的间隔（毫秒）；两次相同坐标至少间隔该时长确认停稳。
pub const TRANSFER_SETTLE_POLL_MS: i64 = 180;
/// 人物停稳等待上限（毫秒）；期间识别失败会持续等待重试，超时后才按推算位置继续。
pub const TRANSFER_SETTLE_TIMEOUT_MS: i64 = 3_000;
/// 连续多次识别仍停在移动前位置时，视为被阻挡（而非仍在移动）。
pub const TRANSFER_SETTLE_STUCK_POLLS: u32 = 4;
/// 人物坐标识别失败时最多随机移动几次以刷新识别。
pub const MAX_RANDOM_RECOVERY_MOVES: u32 = 16;
/// 上一步动作可能触发角色移动后，下一步动作前等待停稳的确认时长（毫秒）
/// 与上限（毫秒）；确保角色走位动画和传送弹窗已完成。
pub const ACTION_STOP_CONFIRM_MS: i64 = 600;
/// 上一步动作后等待停稳的超时上限（毫秒）。
pub const ACTION_STOP_TIMEOUT_MS: i64 = 5_000;
/// 单个传送步骤内最多右键寻路次数，覆盖跨地图长距离（每次仅移动 2 格）。
pub const MAX_TRANSFER_MOVE_CLICKS: usize = 512;
/// Limit movement based only on predicted coordinates after OCR stops confirming position.
pub const MAX_TRANSFER_UNVERIFIED_MOVE_CLICKS: usize = 3;
/// 人物连续多次未移动（原地不动）后判定寻路被卡住。
pub const MAX_TRANSFER_STUCK_MOVES: u32 = 10;
/// 至少确认连续受阻；临时清怪仅在所有绕路方向均失败后触发。
const TEMPORARY_GRIND_STUCK_MOVES: u32 = 3;
const TEMPORARY_GRIND_WAIT_MS: i64 = 5_000;
const MAX_TEMPORARY_GRIND_CYCLES: u8 = 3;
/// 绕过大型障碍时允许暂时远离目标；超过此次数仍未刷新最近距离才判定异常。
pub const MAX_TRANSFER_NO_PROGRESS_MOVES: u32 = 64;
/// 连续向远离目标方向移动的上限；绕障可以短暂后退，但不能一直走反方向。
pub const MAX_TRANSFER_AWAY_MOVES: u32 = 20;
/// 传送寻路进度日志的输出间隔（按移动次数）。
pub const TRANSFER_PROGRESS_LOG_EVERY: usize = 10;
/// 传送寻路期间单次观测允许的最大坐标跳变（地图格）。
/// 每次移动最多 2 格，超过该值的 OCR 读数视为误读，继续按推算位置移动。
pub const TRANSFER_MAX_OBSERVATION_JUMP_TILES: f64 = 4.0;
/// 仅校正小范围累计误差；大幅跳变常是坐标 OCR 漏掉数字，不能作为寻路锚点。
pub const TRANSFER_CORRECTION_MIN_JUMP_TILES: f64 = 9.0;
pub const TRANSFER_CORRECTION_MAX_JUMP_TILES: f64 = 12.0;
/// 远离目标的坐标校正须连续多次读到完全相同的坐标。
const STABLE_AWAY_JUMP_OBSERVATIONS: u8 = 4;
/// 点击触发切图后等待新地图识别生效的最长时间（毫秒）。
pub const STAGE_MAP_WAIT_TIMEOUT_MS: i64 = 5_000;
/// 等待切图期间重新识别当前地图的轮询间隔（毫秒）。
pub const STAGE_MAP_WAIT_POLL_MS: i64 = 250;
/// 交互点击后等待弹窗画面出现的最长时间（毫秒）。
pub const POPUP_WAIT_TIMEOUT_MS: i64 = 5_000;
/// 等待弹窗期间画面签名探测的轮询间隔（毫秒）。
pub const POPUP_WAIT_POLL_MS: i64 = 150;
/// 截图会话自动恢复后的再次探测间隔（毫秒）。
pub const CAPTURE_RECOVERY_INTERVAL_MS: i64 = 10_000;
/// 同一次识别/弹窗等待最多重建截图会话的次数。
pub const MAX_CAPTURE_RECOVERIES: u8 = 3;

/// 输入注入抽象：坐标点击与键鼠事件。
///
/// 真实实现由平台输入注入提供；测试使用记录型 mock。
pub trait InputDriver: Send + Sync {
    /// 绑定本次输入的目标窗口；消息后端据此定向投递。
    fn set_target_window(&self, _window_handle: &str) -> Result<(), String> {
        Ok(())
    }
    /// 硬件与 SendInput 输入要求目标窗口在前台；消息后端可跳过激活。
    fn requires_foreground(&self) -> bool {
        true
    }
    /// 寻路移动可使用与普通 UI 操作不同的输入后端。
    fn requires_foreground_for_transfer_move(&self) -> bool {
        self.requires_foreground()
    }
    /// 进图环节的点击也可使用实体输入，确保地图入口与弹窗按钮生效。
    fn requires_foreground_for_transfer_click(&self) -> bool {
        self.requires_foreground()
    }
    /// 在桌面屏幕坐标处左键单击。
    fn click(&self, point: ScreenPoint) -> Result<(), String>;
    fn transfer_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.click(point)
    }
    /// 把鼠标移动到桌面屏幕坐标（不点击），用于坐标 + 已录制键鼠的步骤。
    fn move_pointer(&self, point: ScreenPoint) -> Result<(), String> {
        let _ = point;
        Ok(())
    }
    /// 在桌面屏幕坐标处右键点击（传送环节自动寻路移动）。
    fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
        let _ = point;
        Err("右键点击未实现".to_string())
    }
    /// 传送寻路移动点击（长按右键）；默认沿用右键（兼容测试与旧驱动），
    /// 生产输入驱动可覆盖按住时长等时序细节。
    fn transfer_move_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.right_click(point)
    }
    /// 标记当前步骤目标点的屏幕坐标（仅用于调试叠加显示）。
    fn mark_target(&self, point: ScreenPoint) {
        let _ = point;
    }
    /// 注入键盘按键事件。
    fn key(&self, key: &str, pressed: bool) -> Result<(), String>;
    /// 注入鼠标按钮事件。
    fn mouse_button(&self, button: crate::plan::MouseButton, pressed: bool) -> Result<(), String>;
    /// 释放程序此前按下但尚未抬起的键鼠按键（暂停 / 急停时调用）。
    fn release_all(&self) -> Result<(), String> {
        Ok(())
    }
}

/// 前台窗口保护：注入输入前确认目标游戏窗口处于前台，
/// 避免把键鼠事件打到桌面或软件自身界面。
pub trait ForegroundGuard: Send + Sync {
    /// 指定窗口句柄是否当前处于前台。
    fn is_foreground(&self, window_handle: &str) -> bool;

    /// 注入前确保目标窗口处于前台；必要时激活并复核活动窗口。
    fn ensure_foreground(&self, window_handle: &str) -> Result<(), String> {
        if self.is_foreground(window_handle) {
            Ok(())
        } else {
            Err("目标窗口不在前台".to_string())
        }
    }

    /// 注入前检查当前进程是否有权限向目标窗口注入输入（例如管理员游戏需提权）。
    fn ensure_input_allowed(&self, _window_handle: &str) -> Result<(), String> {
        Ok(())
    }
}

/// 同一引擎下实例共享的执行资源：前台调度、输入注入与识别来源。
pub struct ExecutionServices {
    /// 前台租约调度器。
    pub scheduler: Mutex<ForegroundScheduler>,
    /// 键鼠输入注入。
    pub input: Box<dyn InputDriver>,
    /// 决策点识别来源。
    pub recognizer: Arc<dyn SnapshotRecognizer>,
    /// 识别作业调度中心（有界队列 + 执行线程 / 内联后端）。
    pub recognition: RecognitionHub,
    /// 单次识别作业等待 Ack 的超时时间（毫秒）。
    pub recognition_timeout_ms: i64,
    /// 步骤级租约上限（毫秒）。
    pub lease_duration_ms: i64,
    /// 可选的前台窗口保护。
    pub foreground: Option<Box<dyn ForegroundGuard>>,
}

impl ExecutionServices {
    /// 用输入驱动、识别来源与租约上限构造共享资源。
    ///
    /// 默认为同步内联识别后端，保持测试与虚拟时钟下的确定性；
    /// 生产环境可通过 [`Self::with_threaded_recognition`] 切换为执行线程池。
    pub fn new(
        input: impl InputDriver + 'static,
        recognizer: impl SnapshotRecognizer + 'static,
        lease_duration_ms: i64,
    ) -> Self {
        let recognizer: Arc<dyn SnapshotRecognizer> = Arc::new(recognizer);
        let recognition = RecognitionHub::inline(Arc::clone(&recognizer));
        Self {
            scheduler: Mutex::new(ForegroundScheduler::new()),
            input: Box::new(input),
            recognizer,
            recognition,
            recognition_timeout_ms: DEFAULT_RECOGNITION_TIMEOUT_MS,
            lease_duration_ms,
            foreground: None,
        }
    }

    /// 挂载前台窗口保护。
    pub fn with_foreground_guard(mut self, guard: impl ForegroundGuard + 'static) -> Self {
        self.foreground = Some(Box::new(guard));
        self
    }

    /// 切换为有界队列 + 固定工作线程池识别执行方式；`submit` 不阻塞调用线程。
    pub fn with_threaded_recognition(
        mut self,
        workers: usize,
        queue_capacity: usize,
    ) -> Result<Self, String> {
        self.recognition = RecognitionHub::threaded(
            Arc::clone(&self.recognizer),
            workers,
            queue_capacity,
        )?;
        Ok(self)
    }

    /// 挂载自定义识别调度后端（测试可控异步场景使用）。
    pub fn with_recognition_hub(mut self, hub: RecognitionHub) -> Self {
        self.recognition = hub;
        self
    }
}

/// 等待前台租约并待注入的输入批次。
struct PendingInput {
    click: Option<MapPoint>,
    events: Vec<InputEvent>,
    is_ui_operation: bool,
    screen_point: Option<Point>,
    stage_map_name: String,
    approach_interaction: bool,
    map_check_after_stop: bool,
    interaction_action_ready_at_ms: Option<i64>,
    map_wait_started_at: Option<i64>,
    map_wait_next_poll_ms: Option<i64>,
    last_move_at_ms: Option<i64>,
    settle_last_position: Option<MapPoint>,
    settle_next_poll_ms: Option<i64>,
    settle_origin_polls: u32,
    last_verified_position: Option<MapPoint>,
    last_verified_move_clicks: usize,
    position_recovery: Option<PositionRecovery>,
    last_click_from: Option<MapPoint>,
    last_click_kind: Option<MoveKind>,
    last_click_predicted: Option<MapPoint>,
    detour_side: i8,
    detour_anchor: Option<MapPoint>,
    detour_heading: Option<(i64, i64)>,
    detour_forward: Option<(i64, i64)>,
    detour_forward_moves: u8,
    tried_waypoints: Vec<(u32, u32)>,
    blocked_landings: Vec<(u32, u32)>,
    stuck_anchors: Vec<(u32, u32)>,
    visited_positions: Vec<(u32, u32)>,
    loop_moves: u32,
    move_clicks: usize,
    stuck_moves: u32,
    temporary_grind: Option<TemporaryGrind>,
    temporary_grind_cycles: u8,
    best_target_distance: Option<f64>,
    moves_without_progress: u32,
    moves_away_from_target: u32,
    rejected_away_position: Option<MapPoint>,
    rejected_away_moves: u32,
}

#[derive(Debug, Clone, Copy)]
struct TemporaryGrind {
    screen: ScreenPoint,
    anchor: MapPoint,
    started_at_ms: i64,
    next_poll_ms: i64,
}

/// 人物坐标识别失败时的随机移动恢复状态。
#[derive(Debug, Default)]
struct PositionRecovery {
    moves: u32,
    last_move_at_ms: Option<i64>,
    last_position: Option<MapPoint>,
    next_poll_ms: Option<i64>,
    origin: Option<MapPoint>,
    predicted: Option<MapPoint>,
    origin_polls: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MoveKind {
    /// 朝目标方向的前进移动。
    Direct,
    /// 遇到障碍时垂直于目标方向的侧移绕行。
    Detour,
    /// 已绕到障碍边缘，沿原目标方向越过障碍。
    DetourForward,
}

enum ActionPlan {
    Wait,
    Execute(PendingAction),
}

enum PendingAction {
    TemporaryGrindToggle {
        screen: ScreenPoint,
        enable: bool,
        anchor: MapPoint,
    },
    RightClick {
        screen: ScreenPoint,
        target_marker: Option<ScreenPoint>,
        origin: MapPoint,
        waypoint: MapPoint,
        kind: MoveKind,
    },
    RandomMove {
        screen: ScreenPoint,
    },
    Standard {
        click: Option<ScreenPoint>,
        target_marker: Option<ScreenPoint>,
        await_stop_after: bool,
    },
}

enum LeaseOutcome {
    Acquired,
    Queued,
    Failed(String),
}

/// 每实例一个的执行驱动：持有共享资源与待执行输入批次。
/// 上一步动作可能触发了角色移动（如点击传送阵后自动走向 NPC），
/// 下一次动作前先等待人物停稳。
#[derive(Debug)]
struct StopWait {
    started_at_ms: i64,
    last_position: Option<MapPoint>,
    same_since_ms: Option<i64>,
    next_poll_ms: Option<i64>,
}

/// 驱动内部识别请求用途：用于分流 Ack 并决定结果写回方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecognitionKind {
    /// 行为树发出的 Recognize 命令：写回快照、历史、当前模板并回写 SnapshotReady。
    Command,
    /// 停稳/切图/挂机恢复等内部刷新决策快照：写回快照与历史，不产生反馈。
    Refresh(RefreshPurpose),
    /// 人物坐标观测：只更新估算位置/识别状态，结果交给对应调用点。
    Position(PositionPurpose),
}

/// 内部决策快照刷新的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RefreshPurpose {
    AwaitStop,
    StageMap,
    AutoGrind,
}

/// 人物坐标观测的调用点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PositionPurpose {
    RecoveryCheck,
    TransferSettle,
    AwaitStop,
    RecoveryPoll,
    TemporaryGrind,
}

/// 等待提交或等待 Ack 的识别作业（每实例单飞）。
struct InFlightRecognition {
    job_id: Option<u64>,
    kind: RecognitionKind,
    template_id: TemplateId,
    items: Vec<RecognitionItemId>,
    history: RecognitionHistory,
    requested_at_ms: i64,
    recovery_attempts: u8,
}

/// 尚未开始执行的识别命令（前一个识别作业未结束时暂存）。
struct QueuedRecognize {
    template_id: TemplateId,
    items: Vec<RecognitionItemId>,
    requested_at_ms: i64,
}

/// 人物坐标观测结果：尚未返回或已就绪。
enum PositionProbe {
    Pending,
    Ready(Option<MapPoint>),
}

/// 交互点击前的弹窗基线画面采集状态。
enum PopupBaselineState {
    Idle,
    InFlight {
        job_id: u64,
        epoch: u64,
        requested_at_ms: i64,
    },
    Ready(Option<FrameSignature>),
}

/// 基线画面采集轮询结果。
enum PopupBaselinePoll {
    Wait,
    Ready(Option<FrameSignature>),
}

/// 等待弹窗出现的画面签名探测状态。
struct PopupWait {
    baseline: FrameSignature,
    started_at_ms: i64,
    next_poll_ms: Option<i64>,
    job: Option<(u64, u64)>,
    recovery_attempts: u8,
}

/// 最近一次确认打开的交互弹窗，供同一环节重试时识别已打开的对话框。
struct VisiblePopup {
    stage_id: StageId,
    map_name: String,
    signature: FrameSignature,
    focus: (f64, f64),
}

impl VisiblePopup {
    fn matches(&self, stage_id: &StageId, map_name: &str, frame: &FrameSignature) -> bool {
        self.stage_id == *stage_id
            && self.map_name == map_name
            && frame.changed_ratio_near(
                &self.signature,
                POPUP_LUMA_DELTA,
                self.focus.0,
                self.focus.1,
            ) < 0.10
    }
}

/// 弹窗画面等待轮询结果。
enum PopupWaitPoll {
    Pending,
    Ready,
}

/// 每实例一个的执行驱动：持有共享资源与待执行输入批次。
pub struct ExecutionDriver {
    services: Arc<ExecutionServices>,
    pending_input: Option<PendingInput>,
    await_stop: Option<StopWait>,
    allow_position_jump: bool,
    position_jump_candidate: Option<MapPoint>,
    position_jump_candidate_observations: u8,
    retry_position_before_recovery: bool,
    map_transition_pending: bool,
    random_state: u64,
    recognition: Option<InFlightRecognition>,
    queued_recognize: Option<QueuedRecognize>,
    position_result: Option<(PositionPurpose, Option<MapPoint>)>,
    refresh_done: Option<RefreshPurpose>,
    recognition_epoch: u64,
    popup_baseline: PopupBaselineState,
    popup_wait: Option<PopupWait>,
    visible_popup: Option<VisiblePopup>,
    current_target: Option<MapPoint>,
}

impl ExecutionDriver {
    pub(super) fn is_temporary_grind_recovering(&self) -> bool {
        self.pending_input.as_ref().is_some_and(|pending| {
            pending.temporary_grind.is_some() || pending.temporary_grind_cycles > 0
        })
    }

    /// 绑定共享执行资源。
    pub fn new(services: Arc<ExecutionServices>) -> Self {
        Self::new_with_seed(services, 0x9E37_79B9_7F4A_7C15)
    }

    /// 绑定共享执行资源并使用指定随机种子（随机移动方向）。
    pub fn new_with_seed(services: Arc<ExecutionServices>, seed: u64) -> Self {
        let random_state = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self {
            services,
            pending_input: None,
            await_stop: None,
            allow_position_jump: false,
            position_jump_candidate: None,
            position_jump_candidate_observations: 0,
            retry_position_before_recovery: false,
            map_transition_pending: false,
            random_state,
            recognition: None,
            queued_recognize: None,
            position_result: None,
            refresh_done: None,
            recognition_epoch: 1,
            popup_baseline: PopupBaselineState::Idle,
            popup_wait: None,
            visible_popup: None,
            current_target: None,
        }
    }

    /// 看门狗检查：过期租约强制释放并转交给等待队首。
    pub fn expire_lease(&self, now_ms: i64) -> Option<LeaseStep> {
        let step = self
            .services
            .scheduler
            .lock()
            .ok()
            .and_then(|mut scheduler| scheduler.tick(now_ms));
        if let Some(step) = &step {
            logging::warn(None, format!("前台租约过期释放：now={now_ms} step={step:?}"));
        }
        step
    }

    /// 推进一帧：先非阻塞收取识别 Ack，再尝试执行挂起的输入批次。
    /// 返回本次是否推进了执行（处理了有效 Ack、产生反馈或完成输入）。
    pub fn advance(&mut self, world: &mut ExecutionWorld, now_ms: i64) -> bool {
        let recognized = self.poll_recognition(world, now_ms);
        let input_progressed = self.run_pending_input(world, now_ms);
        recognized || input_progressed
    }

    /// 消费决策层本帧发出的命令；返回是否立即推进了执行。
    ///
    /// 识别命令只提交到调度中心并在后续 `poll_recognition` 中非阻塞收取 Ack，
    /// 输入命令仍保持现有的同步注入语义。
    pub fn submit(
        &mut self,
        commands: Vec<RuntimeCommand>,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> bool {
        let mut progressed = false;
        for command in commands {
            match command {
                RuntimeCommand::Recognize { template_id, items } => {
                    self.begin_command_recognize(world, template_id, items, now_ms);
                    progressed = true;
                }
                RuntimeCommand::InjectInput {
                    click,
                    events,
                    is_ui_operation,
                    screen_point,
                    stage_map_name,
                    approach_interaction,
                } => {
                    self.pending_input = Some(PendingInput {
                        click,
                        events,
                        is_ui_operation,
                        screen_point,
                        stage_map_name,
                        approach_interaction,
                        map_check_after_stop: false,
                        interaction_action_ready_at_ms: None,
                        map_wait_started_at: None,
                        map_wait_next_poll_ms: None,
                        last_move_at_ms: None,
                        settle_last_position: None,
                        settle_next_poll_ms: None,
                        settle_origin_polls: 0,
                        last_verified_position: if world.position_recognized {
                            world.player_anchor().ok()
                        } else {
                            None
                        },
                        last_verified_move_clicks: 0,
                        position_recovery: None,
                        last_click_from: None,
                        last_click_kind: None,
                        last_click_predicted: None,
                        detour_side: 0,
                        detour_anchor: None,
                        detour_heading: None,
                        detour_forward: None,
                        detour_forward_moves: 0,
                        tried_waypoints: Vec::new(),
                        blocked_landings: Vec::new(),
                        stuck_anchors: Vec::new(),
                        visited_positions: Vec::new(),
                        loop_moves: 0,
                        move_clicks: 0,
                        stuck_moves: 0,
                        temporary_grind: None,
                        temporary_grind_cycles: 0,
                        best_target_distance: None,
                        moves_without_progress: 0,
                        moves_away_from_target: 0,
                        rejected_away_position: None,
                        rejected_away_moves: 0,
                    });
                    progressed |= self.run_pending_input(world, now_ms);
                }
            }
        }
        progressed
    }

    /// 取消挂起批次与实例的排队 / 持有租约（停止、冻结或回退时调用）。
    pub fn cancel(&mut self, instance_id: &InstanceId, now_ms: i64) {
        logging::info(
            Some(instance_id),
            format!(
                "取消执行驱动：清理挂起输入、在途识别与前台租约，now={now_ms}，had_pending_input={}",
                self.pending_input.is_some()
            ),
        );
        self.pending_input = None;
        self.allow_position_jump = false;
        self.clear_position_jump_candidate();
        self.retry_position_before_recovery = false;
        self.map_transition_pending = false;
        self.visible_popup = None;
        self.invalidate_recognitions();
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(instance_id, now_ms);
        }
    }

    /// 恢复检查点后，首次动作前若快照缺少人物坐标，先单点重新识别再决定是否随机移动。
    pub fn request_recovery_position_check(&mut self) {
        self.retry_position_before_recovery = true;
        logging::debug(None, "请求恢复后的首次人物坐标检查");
    }

    /// 暂停执行：取消实例的排队 / 持有租约并丢弃在途识别，但保留挂起输入批次供解冻后继续。
    pub fn suspend(&mut self, instance_id: &InstanceId, now_ms: i64) {
        logging::info(
            Some(instance_id),
            format!(
                "暂停执行驱动：丢弃在途识别并取消租约，now={now_ms}，保留挂起输入={}",
                self.pending_input.is_some()
            ),
        );
        self.invalidate_recognitions();
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(instance_id, now_ms);
        }
    }

    /// 窗口句柄变化：保留当前识别请求并用新窗口句柄重新提交，旧代次 Ack 将被丢弃。
    pub(super) fn window_changed(&mut self) {
        logging::debug(
            None,
            format!(
                "窗口变化：识别代次 {} -> {}，重新提交在途识别={}",
                self.recognition_epoch,
                self.recognition_epoch.wrapping_add(1),
                self.recognition.is_some()
            ),
        );
        self.recognition_epoch = self.recognition_epoch.wrapping_add(1);
        if let Some(rec) = self.recognition.as_mut() {
            rec.job_id = None;
        }
        self.position_result = None;
        self.refresh_done = None;
        self.visible_popup = None;
        self.reset_popup_tracking();
    }

    /// 丢弃当前在途决策识别（例如轮次边界条件变化，不再需要本次地图识别）。
    pub(super) fn discard_recognition(&mut self) {
        if self.recognition.is_some() || self.queued_recognize.is_some() {
            logging::debug(None, "丢弃当前在途/暂存的决策识别");
        }
        self.invalidate_recognitions();
    }

    fn invalidate_recognitions(&mut self) {
        self.recognition_epoch = self.recognition_epoch.wrapping_add(1);
        self.recognition = None;
        self.queued_recognize = None;
        self.position_result = None;
        self.refresh_done = None;
        self.reset_popup_tracking();
    }

    fn reset_popup_tracking(&mut self) {
        self.popup_baseline = PopupBaselineState::Idle;
        self.popup_wait = None;
    }

    /// 把识别命令放入单飞槽；若已有识别在途则暂存，当前识别结束后再启动。
    fn begin_command_recognize(
        &mut self,
        world: &ExecutionWorld,
        template_id: TemplateId,
        items: Vec<RecognitionItemId>,
        now_ms: i64,
    ) {
        if self.recognition.is_some() {
            logging::debug(
                Some(&world.instance_id),
                format!(
                    "前一个识别尚未结束，暂存识别命令：template={template_id:?} items={items:?} requested_at={now_ms}"
                ),
            );
            self.queued_recognize = Some(QueuedRecognize {
                template_id,
                items,
                requested_at_ms: now_ms,
            });
            return;
        }
        self.start_recognition(
            world,
            RecognitionKind::Command,
            template_id,
            items,
            world.recognition.clone(),
            now_ms,
        );
    }

    fn start_recognition(
        &mut self,
        world: &ExecutionWorld,
        kind: RecognitionKind,
        template_id: TemplateId,
        items: Vec<RecognitionItemId>,
        history: RecognitionHistory,
        requested_at_ms: i64,
    ) {
        self.recognition = Some(InFlightRecognition {
            job_id: None,
            kind,
            template_id,
            items,
            history,
            requested_at_ms,
            recovery_attempts: 0,
        });
        let _ = self.dispatch_recognition(world);
    }

    /// 尝试把尚未提交的当前识别请求发送到调度中心；队列满时不阻塞并留待下次重试。
    fn dispatch_recognition(&mut self, world: &ExecutionWorld) -> bool {
        let epoch = self.recognition_epoch;
        let Some(rec) = self.recognition.as_mut() else {
            return false;
        };
        if rec.job_id.is_some() {
            return true;
        }
        let request = RecognitionRequest {
            lane: RecognitionLane::Decision,
            instance_id: world.instance_id.clone(),
            epoch,
            plan: Arc::clone(&world.plan),
            template_id: rec.template_id.clone(),
            items: rec.items.clone(),
            window_handle: world.window_handle.clone(),
            window_fingerprint: world.window_fingerprint.clone(),
            history: rec.history.clone(),
            requested_at_ms: rec.requested_at_ms,
        };
        match self.services.recognition.submit(request) {
            Ok(job_id) => {
                rec.job_id = Some(job_id);
                logging::debug(
                    Some(&world.instance_id),
                    format!(
                        "提交识别请求：job={job_id} kind={:?} template={:?} items={:?} epoch={epoch} requested_at={}",
                        rec.kind, rec.template_id, rec.items, rec.requested_at_ms
                    ),
                );
                true
            }
            Err(error) => {
                logging::warn(
                    Some(&world.instance_id),
                    format!(
                        "提交识别请求失败，等待下帧重试：kind={:?} template={:?} error={error}",
                        rec.kind, rec.template_id
                    ),
                );
                false
            }
        }
    }

    /// 非阻塞收取决策通道 Ack：写回快照/反馈/坐标观测结果；返回是否处理了有效 Ack。
    pub(super) fn poll_recognition(
        &mut self,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> bool {
        if self.recognition.is_none()
            && let Some(queued) = self.queued_recognize.take()
        {
            logging::debug(
                Some(&world.instance_id),
                format!(
                    "启动暂存识别命令：template={:?} items={:?} requested_at={}",
                    queued.template_id, queued.items, queued.requested_at_ms
                ),
            );
            self.recognition = Some(InFlightRecognition {
                job_id: None,
                kind: RecognitionKind::Command,
                template_id: queued.template_id,
                items: queued.items,
                history: world.recognition.clone(),
                requested_at_ms: queued.requested_at_ms,
                recovery_attempts: 0,
            });
        }
        if self
            .recognition
            .as_ref()
            .is_some_and(|rec| rec.job_id.is_none())
        {
            let _ = self.dispatch_recognition(world);
        }
        loop {
            let Some(ack) = self
                .services
                .recognition
                .try_recv(&world.instance_id, RecognitionLane::Decision)
            else {
                break;
            };
            let Some(rec) = self.recognition.as_ref() else {
                logging::debug(
                    Some(&world.instance_id),
                    format!("丢弃无主识别 Ack：job={} epoch={}", ack.job_id, ack.epoch),
                );
                continue;
            };
            if rec.job_id != Some(ack.job_id) || ack.epoch != self.recognition_epoch {
                logging::debug(
                    Some(&world.instance_id),
                    format!(
                        "丢弃过期识别 Ack：job={} ack_epoch={} current_epoch={} expected_job={:?}",
                        ack.job_id,
                        ack.epoch,
                        self.recognition_epoch,
                        rec.job_id
                    ),
                );
                continue;
            }
            let kind = rec.kind;
            let template_id = rec.template_id.clone();
            self.recognition = None;
            logging::debug(
                Some(&world.instance_id),
                format!(
                    "收到识别 Ack：job={} kind={:?} template={:?} captured_at={} values={} epoch={}",
                    ack.job_id,
                    kind,
                    template_id,
                    ack.snapshot.captured_at_ms,
                    ack.snapshot.values.len(),
                    ack.epoch
                ),
            );
            match kind {
                RecognitionKind::Command => {
                    world.recognition = ack.history;
                    world.active_template_id = Some(template_id);
                    world.ingest_snapshot(ack.snapshot);
                    world.set_feedback(ExecutionFeedback::SnapshotReady);
                }
                RecognitionKind::Refresh(purpose) => {
                    world.recognition = ack.history;
                    world.active_template_id = Some(template_id);
                    world.ingest_snapshot(ack.snapshot);
                    self.refresh_done = Some(purpose);
                }
                RecognitionKind::Position(purpose) => {
                    let result = self.resolve_observed_position(world, &ack.snapshot);
                    if purpose == PositionPurpose::RecoveryCheck {
                        self.retry_position_before_recovery = false;
                    }
                    self.position_result = Some((purpose, result));
                }
            }
            return true;
        }
        let timed_out = self.recognition.as_ref().is_some_and(|rec| {
            let timeout_ms = if rec.recovery_attempts == 0 {
                self.services.recognition_timeout_ms
            } else {
                CAPTURE_RECOVERY_INTERVAL_MS
            };
            now_ms.saturating_sub(rec.requested_at_ms) >= timeout_ms
        });
        if timed_out {
            let mut rec = self.recognition.take().expect("已检查在途识别");
            let waited_ms = now_ms.saturating_sub(rec.requested_at_ms);
            let timeout_ms = if rec.recovery_attempts == 0 {
                self.services.recognition_timeout_ms
            } else {
                CAPTURE_RECOVERY_INTERVAL_MS
            };
            logging::warn(
                Some(&world.instance_id),
                format!(
                    "识别超时：job={:?} kind={:?} 已等待={}ms 阈值={}ms",
                    rec.job_id, rec.kind, waited_ms, timeout_ms
                ),
            );
            if rec.job_id.is_some()
                && rec.recovery_attempts < MAX_CAPTURE_RECOVERIES
                && self.services.recognizer.recover_capture(&world.window_handle)
            {
                logging::warn(
                    Some(&world.instance_id),
                    format!(
                        "识别超时后重建窗口截图会话：第 {} 次 kind={:?} handle={}",
                        rec.recovery_attempts + 1,
                        rec.kind,
                        world.window_handle
                    ),
                );
                self.recognition_epoch = self.recognition_epoch.wrapping_add(1);
                rec.job_id = None;
                rec.requested_at_ms = now_ms;
                rec.recovery_attempts += 1;
                self.recognition = Some(rec);
                return true;
            }
            match rec.kind {
                RecognitionKind::Command => {
                    world.set_feedback(ExecutionFeedback::RecognizeFailed(format!(
                        "识别超时（{}ms）",
                        timeout_ms
                    )));
                }
                RecognitionKind::Refresh(purpose) => {
                    self.refresh_done = Some(purpose);
                }
                RecognitionKind::Position(purpose) => {
                    if purpose == PositionPurpose::RecoveryCheck {
                        self.retry_position_before_recovery = false;
                    }
                    world.position_recognized = false;
                    self.position_result = Some((purpose, None));
                }
            }
            return true;
        }
        false
    }

    /// 当前配置的单次识别超时时间（毫秒）。
    pub(super) fn recognition_timeout_ms(&self) -> i64 {
        self.services.recognition_timeout_ms
    }

    /// 提交 HUD 快照识别作业到独立通道，不阻塞 tick。
    pub(super) fn submit_hud_recognition(
        &self,
        world: &ExecutionWorld,
        template_id: &TemplateId,
        history: RecognitionHistory,
        now_ms: i64,
        epoch: u64,
    ) -> Result<u64, String> {
        self.services.recognition.submit(RecognitionRequest {
            lane: RecognitionLane::Hud,
            instance_id: world.instance_id.clone(),
            epoch,
            plan: Arc::clone(&world.plan),
            template_id: template_id.clone(),
            items: RECOGNITION_ITEMS.to_vec(),
            window_handle: world.window_handle.clone(),
            window_fingerprint: world.window_fingerprint.clone(),
            history,
            requested_at_ms: now_ms,
        })
    }

    /// 非阻塞收取当前窗口指纹下的 HUD 识别 Ack。
    pub(super) fn try_recv_hud_recognition(
        &self,
        world: &ExecutionWorld,
    ) -> Option<RecognitionAck> {
        loop {
            let ack = self
                .services
                .recognition
                .try_recv(&world.instance_id, RecognitionLane::Hud)?;
            if ack.snapshot.window_fingerprint == world.window_fingerprint {
                return Some(ack);
            }
        }
    }

    /// 挂机恢复后刷新决策快照：返回 true 表示刷新完成（或无需刷新），false 表示等待 Ack。
    pub(super) fn refresh_decision_snapshot_after_auto_grind(
        &mut self,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> bool {
        self.poll_or_start_refresh(world, now_ms, RefreshPurpose::AutoGrind)
    }

    /// 当前是否存在指定用途的刷新作业（在途或已完成待消费）。
    fn has_refresh_tracked(&self, purpose: RefreshPurpose) -> bool {
        self.refresh_done == Some(purpose)
            || matches!(
                &self.recognition,
                Some(rec) if rec.kind == RecognitionKind::Refresh(purpose)
            )
    }

    /// 请求/推进一次内部决策快照刷新；返回 true 表示刷新结果已写回世界并消费完成。
    fn poll_or_start_refresh(
        &mut self,
        world: &mut ExecutionWorld,
        now_ms: i64,
        purpose: RefreshPurpose,
    ) -> bool {
        if self.refresh_done == Some(purpose) {
            self.refresh_done = None;
            return true;
        }
        if let Some(rec) = &self.recognition {
            if rec.kind == RecognitionKind::Refresh(purpose) {
                self.poll_recognition(world, now_ms);
                if self.refresh_done == Some(purpose) {
                    self.refresh_done = None;
                    return true;
                }
                return false;
            }
            self.poll_recognition(world, now_ms);
            return false;
        }
        let template_id = world.active_template_id.clone().or_else(|| {
            world
                .plan
                .default_template()
                .map(|template| template.id.clone())
        });
        let Some(template_id) = template_id else {
            logging::debug(
                Some(&world.instance_id),
                format!("跳过决策快照刷新：缺少当前模板 purpose={purpose:?}"),
            );
            return true;
        };
        logging::debug(
            Some(&world.instance_id),
            format!(
                "发起决策快照刷新：purpose={purpose:?} template={template_id:?} requested_at={now_ms}"
            ),
        );
        self.start_recognition(
            world,
            RecognitionKind::Refresh(purpose),
            template_id,
            RECOGNITION_ITEMS.to_vec(),
            world.recognition.clone(),
            now_ms,
        );
        self.poll_recognition(world, now_ms);
        if self.refresh_done == Some(purpose) {
            self.refresh_done = None;
            return true;
        }
        false
    }

    /// 交互点击前采集弹窗基线画面签名（异步）；等待期间返回 `Wait` 且不执行点击。
    fn poll_popup_baseline(
        &mut self,
        world: &ExecutionWorld,
        now_ms: i64,
    ) -> PopupBaselinePoll {
        loop {
            let state = std::mem::replace(&mut self.popup_baseline, PopupBaselineState::Idle);
            match state {
                PopupBaselineState::Ready(signature) => {
                    self.popup_baseline = PopupBaselineState::Ready(signature.clone());
                    return PopupBaselinePoll::Ready(signature);
                }
                PopupBaselineState::Idle => {
                    let epoch = self.recognition_epoch;
                    match self.services.recognition.submit_frame_signature(
                        world.instance_id.clone(),
                        epoch,
                        world.window_handle.clone(),
                        now_ms,
                    ) {
                        Ok(job_id) => {
                            logging::debug(
                                Some(&world.instance_id),
                                format!(
                                    "提交弹窗基线画面签名作业：job={job_id} epoch={epoch} now={now_ms}"
                                ),
                            );
                            self.popup_baseline = PopupBaselineState::InFlight {
                                job_id,
                                epoch,
                                requested_at_ms: now_ms,
                            };
                        }
                        Err(SignatureSubmitError::Unsupported) => {
                            logging::debug(
                                Some(&world.instance_id),
                                "识别后端不支持画面签名，跳过弹窗画面等待",
                            );
                            self.popup_baseline = PopupBaselineState::Ready(None);
                        }
                        Err(SignatureSubmitError::Stopped) => {
                            logging::warn(
                                Some(&world.instance_id),
                                "画面签名执行线程已停止，跳过弹窗画面等待",
                            );
                            self.popup_baseline = PopupBaselineState::Ready(None);
                        }
                        Err(SignatureSubmitError::QueueFull) => {
                            logging::warn(
                                Some(&world.instance_id),
                                format!("画面签名队列已满，暂缓交互点击 now={now_ms}"),
                            );
                            return PopupBaselinePoll::Wait;
                        }
                    }
                }
                PopupBaselineState::InFlight {
                    job_id,
                    epoch,
                    requested_at_ms,
                } => {
                    let mut resolved = None;
                    while let Some(ack) = self
                        .services
                        .recognition
                        .try_recv_frame_signature(&world.instance_id)
                    {
                        if ack.job_id != job_id || ack.epoch != epoch {
                            logging::debug(
                                Some(&world.instance_id),
                                format!(
                                    "丢弃过期弹窗基线 Ack：job={} ack_epoch={} expected_job={job_id}",
                                    ack.job_id, ack.epoch
                                ),
                            );
                            continue;
                        }
                        logging::debug(
                            Some(&world.instance_id),
                            format!(
                                "收到弹窗基线画面签名：job={} 成功={} 耗时={}ms",
                                ack.job_id,
                                ack.signature.is_some(),
                                now_ms.saturating_sub(requested_at_ms)
                            ),
                        );
                        resolved = Some(ack.signature);
                        break;
                    }
                    if let Some(signature) = resolved {
                        self.popup_baseline = PopupBaselineState::Ready(signature.clone());
                        return PopupBaselinePoll::Ready(signature);
                    }
                    if now_ms.saturating_sub(requested_at_ms) >= POPUP_WAIT_TIMEOUT_MS {
                        logging::warn(
                            Some(&world.instance_id),
                            format!(
                                "采集弹窗基线画面签名超时（{}ms），跳过弹窗画面等待",
                                now_ms.saturating_sub(requested_at_ms)
                            ),
                        );
                        self.popup_baseline = PopupBaselineState::Ready(None);
                        return PopupBaselinePoll::Ready(None);
                    }
                    self.popup_baseline = PopupBaselineState::InFlight {
                        job_id,
                        epoch,
                        requested_at_ms,
                    };
                    return PopupBaselinePoll::Wait;
                }
            }
        }
    }

    /// 推进 UI 步骤前的弹窗画面等待；`Pending` 时调用方应暂缓 UI 点击。
    fn poll_popup_wait(
        &mut self,
        world: &ExecutionWorld,
        now_ms: i64,
        focus: Option<(f64, f64)>,
    ) -> Result<PopupWaitPoll, String> {
        let Some(mut wait) = self.popup_wait.take() else {
            return Ok(PopupWaitPoll::Ready);
        };
        let waited_ms = now_ms.saturating_sub(wait.started_at_ms);
        if waited_ms >= Self::popup_wait_timeout_ms(&wait) {
            if self.recover_popup_wait(world, &mut wait, now_ms) {
                self.popup_wait = Some(wait);
                return Ok(PopupWaitPoll::Pending);
            }
            logging::warn(
                Some(&world.instance_id),
                format!(
                    "等待弹窗画面出现超时（{waited_ms}ms），放弃 UI 点击以避免误点游戏世界"
                ),
            );
            return Err(format!("等待弹窗出现超时（{waited_ms}ms）"));
        }
        if let Some(next_poll) = wait.next_poll_ms
            && now_ms < next_poll
        {
            self.popup_wait = Some(wait);
            return Ok(PopupWaitPoll::Pending);
        }
        if wait.job.is_none() {
            let epoch = self.recognition_epoch;
            match self.services.recognition.submit_frame_signature(
                world.instance_id.clone(),
                epoch,
                world.window_handle.clone(),
                now_ms,
            ) {
                Ok(job_id) => {
                    logging::debug(
                        Some(&world.instance_id),
                        format!(
                            "提交弹窗画面探测作业：job={job_id} epoch={epoch} 已等待={waited_ms}ms now={now_ms}"
                        ),
                    );
                    wait.job = Some((job_id, epoch));
                }
                Err(SignatureSubmitError::QueueFull) => {
                    logging::warn(
                        Some(&world.instance_id),
                        "画面签名队列已满，弹窗探测稍后重试",
                    );
                    wait.next_poll_ms = Some(now_ms.saturating_add(POPUP_WAIT_POLL_MS));
                    self.popup_wait = Some(wait);
                    return Ok(PopupWaitPoll::Pending);
                }
                Err(SignatureSubmitError::Unsupported | SignatureSubmitError::Stopped) => {
                    logging::warn(
                        Some(&world.instance_id),
                        "画面签名后端不可用，放弃弹窗画面等待并继续执行 UI 点击",
                    );
                    return Ok(PopupWaitPoll::Ready);
                }
            }
        }
        if let Some((job_id, epoch)) = wait.job {
            while let Some(ack) = self
                .services
                .recognition
                .try_recv_frame_signature(&world.instance_id)
            {
                if ack.job_id != job_id || ack.epoch != epoch {
                    logging::debug(
                        Some(&world.instance_id),
                        format!(
                            "丢弃过期弹窗探测 Ack：job={} ack_epoch={} expected_job={job_id}",
                            ack.job_id, ack.epoch
                        ),
                    );
                    continue;
                }
                wait.job = None;
                if let Some(signature) = ack.signature {
                    let changed_cells = signature.changed_cells(&wait.baseline, POPUP_LUMA_DELTA);
                    let ratio = signature.changed_ratio(&wait.baseline, POPUP_LUMA_DELTA);
                    let focus_ratio = focus.map(|(focus_x, focus_y)| {
                        signature.changed_ratio_near(
                            &wait.baseline,
                            POPUP_LUMA_DELTA,
                            focus_x,
                            focus_y,
                        )
                    });
                    if signature.is_popup_visible_from(&wait.baseline, focus) {
                        if let (Some(progress), Some(focus)) = (world.progress.as_ref(), focus) {
                            self.visible_popup = Some(VisiblePopup {
                                stage_id: progress.stage_id.clone(),
                                map_name: world
                                    .route
                                    .stages
                                    .iter()
                                    .find(|stage| stage.id == progress.stage_id)
                                    .map(|stage| stage.map_name.clone())
                                    .unwrap_or_default(),
                                signature: signature.clone(),
                                focus,
                            });
                        }
                        dump_popup_debug_frames(&wait.baseline, &signature, waited_ms);
                        logging::info(
                            Some(&world.instance_id),
                            format!(
                                "检测到弹窗画面出现：变化格数={changed_cells} 比例={:.2}% 点击区域比例={} 等待={waited_ms}ms",
                                ratio * 100.0,
                                format_ratio_percent(focus_ratio)
                            ),
                        );
                        return Ok(PopupWaitPoll::Ready);
                    }
                    logging::debug(
                        Some(&world.instance_id),
                        format!(
                            "弹窗画面尚未出现：变化格数={changed_cells} 比例={:.2}% 点击区域比例={} 已等待={waited_ms}ms",
                            ratio * 100.0,
                            format_ratio_percent(focus_ratio)
                        ),
                    );
                } else {
                    logging::debug(
                        Some(&world.instance_id),
                        format!("弹窗探测画面采集失败，继续等待 now={now_ms}"),
                    );
                }
                break;
            }
        }
        let waited_ms = now_ms.saturating_sub(wait.started_at_ms);
        if waited_ms >= Self::popup_wait_timeout_ms(&wait) {
            if self.recover_popup_wait(world, &mut wait, now_ms) {
                self.popup_wait = Some(wait);
                return Ok(PopupWaitPoll::Pending);
            }
            logging::warn(
                Some(&world.instance_id),
                format!(
                    "等待弹窗画面出现超时（{waited_ms}ms），放弃 UI 点击以避免误点游戏世界"
                ),
            );
            return Err(format!("等待弹窗出现超时（{waited_ms}ms）"));
        }
        wait.next_poll_ms = Some(now_ms.saturating_add(POPUP_WAIT_POLL_MS));
        self.popup_wait = Some(wait);
        Ok(PopupWaitPoll::Pending)
    }

    /// 弹窗等待只恢复一次采集会话；重试期间仍须确认画面变化才允许点击。
    fn recover_popup_wait(
        &self,
        world: &ExecutionWorld,
        wait: &mut PopupWait,
        now_ms: i64,
    ) -> bool {
        if wait.recovery_attempts >= MAX_CAPTURE_RECOVERIES
            || !self.services.recognizer.recover_capture(&world.window_handle)
        {
            return false;
        }
        logging::warn(
            Some(&world.instance_id),
            format!(
                "弹窗等待超时，重建窗口截图会话并再次确认：第 {} 次 handle={}",
                wait.recovery_attempts + 1,
                world.window_handle
            ),
        );
        wait.recovery_attempts += 1;
        wait.started_at_ms = now_ms;
        wait.next_poll_ms = None;
        wait.job = None;
        true
    }

    fn popup_wait_timeout_ms(wait: &PopupWait) -> i64 {
        if wait.recovery_attempts == 0 {
            POPUP_WAIT_TIMEOUT_MS
        } else {
            CAPTURE_RECOVERY_INTERVAL_MS
        }
    }

    /// 尝试执行挂起的输入批次：先解析坐标，再申请租约并注入。
    fn run_pending_input(&mut self, world: &mut ExecutionWorld, now_ms: i64) -> bool {
        let Some(mut pending) = self.pending_input.take() else {
            return false;
        };

        // 坐标解析 / 传送寻路决策在申请前台之前完成；无法判定 / 不可见直接失败，不占租约。
        let action = match self.plan_action(&mut pending, world, now_ms) {
            Ok(ActionPlan::Wait) => {
                self.pending_input = Some(pending);
                return false;
            }
            Ok(ActionPlan::Execute(action)) => action,
            Err(reason) => {
                logging::warn(
                    Some(&world.instance_id),
                    format!("输入批次规划失败：{reason}"),
                );
                self.reset_popup_tracking();
                world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                return true;
            }
        };
        // 已确认角色处于自动挂机状态时不再接管键鼠：不移动、不点击、不按键。
        if world.is_auto_grinding()
            && pending.temporary_grind.is_none()
            && pending.temporary_grind_cycles == 0
        {
            logging::debug(
                Some(&world.instance_id),
                format!("角色处于自动挂机状态，暂缓输入注入 now={now_ms}"),
            );
            self.pending_input = Some(pending);
            return false;
        }

        // 交互步骤（紧接 UI 弹窗步骤的点击）在注入前先异步采集弹窗基线画面。
        let needs_popup_baseline = !pending.is_ui_operation
            && pending.click.is_some()
            && pending.events.is_empty()
            && pending.approach_interaction
            && matches!(action, PendingAction::Standard { .. });
        let popup_baseline = if needs_popup_baseline {
            match self.poll_popup_baseline(world, now_ms) {
                PopupBaselinePoll::Wait => {
                    self.pending_input = Some(pending);
                    return false;
                }
                PopupBaselinePoll::Ready(signature) => Some(signature),
            }
        } else {
            None
        };
        if let (Some(baseline), Some(progress), Some(visible)) = (
            popup_baseline.as_ref().and_then(Option::as_ref),
            world.progress.as_ref(),
            self.visible_popup.as_ref(),
        ) {
            if visible.matches(&progress.stage_id, &pending.stage_map_name, baseline) {
                logging::info(
                    Some(&world.instance_id),
                    "交互弹窗已打开，跳过重复点击并继续执行弹窗选项",
                );
                self.popup_baseline = PopupBaselineState::Idle;
                self.popup_wait = None;
                world.set_feedback(ExecutionFeedback::InputDone(Ok(())));
                return true;
            }
        }

        let lease = self.acquire_lease(world, now_ms);
        match lease {
            LeaseOutcome::Acquired => {}
            LeaseOutcome::Queued => {
                self.pending_input = Some(pending);
                return false;
            }
            LeaseOutcome::Failed(reason) => {
                logging::warn(
                    Some(&world.instance_id),
                    format!("前台租约申请失败：{reason}"),
                );
                self.reset_popup_tracking();
                world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                return true;
            }
        }

        let movement_action = matches!(action, PendingAction::RightClick { .. } | PendingAction::RandomMove { .. });
        let physical_click = matches!(action, PendingAction::TemporaryGrindToggle { .. })
            || (matches!(action, PendingAction::Standard { click: Some(_), .. })
                && (pending.is_ui_operation
                    || world.progress.as_ref().and_then(|progress| {
                        world.route.stages.iter().find(|stage| stage.id == progress.stage_id)
                    }).is_some_and(|stage| stage.kind == crate::plan::StageKind::Transfer)));
        let foreground = self.services.foreground.as_ref().map_or(Ok(()), |guard| {
            guard
                .ensure_input_allowed(&world.window_handle)
                .and_then(|()| {
                    let required = if movement_action {
                        self.services.input.requires_foreground_for_transfer_move()
                    } else if physical_click {
                        self.services.input.requires_foreground_for_transfer_click()
                    } else {
                        self.services.input.requires_foreground()
                    };
                    if required {
                        guard.ensure_foreground(&world.window_handle)
                    } else {
                        Ok(())
                    }
                })
        }).and_then(|()| self.services.input.set_target_window(&world.window_handle));
        let result = match foreground {
            Ok(()) => match &action {
                PendingAction::TemporaryGrindToggle { screen, enable, .. } => {
                    logging::info(
                        Some(&world.instance_id),
                        format!("寻路受攻击恢复：{}临时挂机，点击 {screen:?}", if *enable { "开启" } else { "关闭" }),
                    );
                    self.services.input.transfer_click(*screen)
                }
                PendingAction::RightClick {
                    screen,
                    target_marker,
                    origin,
                    waypoint,
                    kind,
                } => {
                    logging::info(
                        Some(&world.instance_id),
                        format!(
                            "注入传送右键移动：screen={screen:?} 原位置=({},{}) 路径点=({},{}) kind={kind:?} target_marker={target_marker:?}",
                            origin.x, origin.y, waypoint.x, waypoint.y
                        ),
                    );
                    if let Some(target_point) = target_marker {
                        self.services.input.mark_target(*target_point);
                    }
                    self.services.input.transfer_move_click(*screen)
                }
                PendingAction::RandomMove { screen } => {
                    logging::info(
                        Some(&world.instance_id),
                        format!("注入随机移动：screen={screen:?}"),
                    );
                    self.services.input.transfer_move_click(*screen)
                }
                PendingAction::Standard {
                    click,
                    target_marker,
                    await_stop_after,
                } => {
                    logging::info(
                        Some(&world.instance_id),
                        format!(
                            "注入输入：点击={click:?} 事件数={} is_ui={} screen_point={:?} await_stop={} target_marker={target_marker:?}",
                            pending.events.len(),
                            pending.is_ui_operation,
                            pending.screen_point,
                            await_stop_after
                        ),
                    );
                    if let Some(target_point) = target_marker {
                        self.services.input.mark_target(*target_point);
                    }
                    inject_input(
                        self.services.input.as_ref(),
                        &world.instance_id,
                        *click,
                        &pending.events,
                        physical_click,
                    )
                }
            },
            Err(reason) => {
                logging::warn(
                    Some(&world.instance_id),
                    format!("前台窗口保护检查失败：{reason}"),
                );
                Err(reason)
            }
        };
        match &result {
            Ok(()) => logging::debug(
                Some(&world.instance_id),
                format!("输入注入成功 now={now_ms}"),
            ),
            Err(reason) => logging::warn(
                Some(&world.instance_id),
                format!("输入注入失败：{reason}"),
            ),
        }
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            let _ = scheduler.release(&world.instance_id, now_ms);
            logging::debug(
                Some(&world.instance_id),
                format!("释放前台租约 now={now_ms}"),
            );
        }

        let popup_baseline_signature = popup_baseline.flatten();
        match action {
            PendingAction::TemporaryGrindToggle { screen, enable, anchor } => {
                if let Err(reason) = result {
                    world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                    return true;
                }
                if enable {
                    pending.temporary_grind = Some(TemporaryGrind {
                        screen,
                        anchor,
                        started_at_ms: now_ms,
                        next_poll_ms: now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS),
                    });
                    pending.temporary_grind_cycles = pending.temporary_grind_cycles.saturating_add(1);
                } else {
                    pending.temporary_grind = None;
                    pending.last_move_at_ms = None;
                    pending.settle_last_position = None;
                    pending.settle_next_poll_ms = None;
                    pending.settle_origin_polls = 0;
                    pending.last_click_from = None;
                    pending.last_click_kind = None;
                    pending.last_click_predicted = None;
                    pending.stuck_moves = 0;
                    pending.tried_waypoints.clear();
                    pending.blocked_landings.clear();
                    pending.stuck_anchors.clear();
                    pending.visited_positions.clear();
                    pending.detour_side = 0;
                    pending.detour_anchor = None;
                    pending.detour_heading = None;
                    pending.detour_forward = None;
                    pending.detour_forward_moves = 0;
                }
                self.pending_input = Some(pending);
                true
            }
            PendingAction::RightClick {
                origin,
                waypoint,
                kind,
                ..
            } => {
                if let Err(reason) = result {
                    world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                    return true;
                }
                // 游戏每次右键沿点击方向移动 2 个地图格；按方向预测本次落点，
                // 下一次移动前再用识别到的真实坐标校正并检测障碍。
                let predicted = predicted_after_move(origin, waypoint);
                world.update_estimated_position(predicted);
                pending.last_move_at_ms = Some(now_ms);
                pending.interaction_action_ready_at_ms = None;
                pending.settle_last_position = None;
                pending.settle_next_poll_ms = None;
                pending.settle_origin_polls = 0;
                pending.last_click_from = Some(origin);
                pending.last_click_kind = Some(kind);
                pending.last_click_predicted = Some(predicted);
                push_unique_point(&mut pending.tried_waypoints, waypoint);
                pending.move_clicks += 1;
                self.allow_position_jump = false;
                logging::debug(
                    Some(&world.instance_id),
                    format!(
                        "传送移动后按推算更新位置：from=({},{}) waypoint=({},{}) predicted=({},{}) move_clicks={}",
                        origin.x,
                        origin.y,
                        waypoint.x,
                        waypoint.y,
                        predicted.x,
                        predicted.y,
                        pending.move_clicks
                    ),
                );
                if let Some(target) = pending.click {
                    let remaining = map_distance(predicted, target);
                    if pending.move_clicks == 1 {
                        let step_label = transfer_step_label(world);
                        world.emit(
                            now_ms,
                            super::event::RuntimeEventKind::Log {
                                level: super::event::EventLevel::Info,
                                message: format!(
                                    "{step_label}传送寻路开始：当前位置 ({}, {})，目标 ({}, {})，距离 {:.0} 格",
                                    origin.x,
                                    origin.y,
                                    target.x,
                                    target.y,
                                    map_distance(origin, target)
                                ),
                            },
                        );
                    } else if pending
                        .move_clicks
                        .is_multiple_of(TRANSFER_PROGRESS_LOG_EVERY)
                    {
                        let step_label = transfer_step_label(world);
                        world.emit(
                            now_ms,
                            super::event::RuntimeEventKind::Log {
                                level: super::event::EventLevel::Info,
                                message: format!(
                                    "{step_label}传送寻路：已移动 {} 次，当前位置 ({}, {})，距离 {:.0} 格",
                                    pending.move_clicks, predicted.x, predicted.y, remaining
                                ),
                            },
                        );
                    }
                }
                self.pending_input = Some(pending);
                true
            }
            PendingAction::RandomMove { .. } => {
                if let Err(reason) = result {
                    world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                    return true;
                }
                if let Some(recovery) = pending.position_recovery.as_mut() {
                    recovery.last_move_at_ms = Some(now_ms);
                    recovery.last_position = None;
                    recovery.next_poll_ms = None;
                    recovery.origin_polls = 0;
                    if let Some(predicted) = recovery.predicted {
                        world.update_estimated_position(predicted);
                    }
                }
                self.pending_input = Some(pending);
                true
            }
            PendingAction::Standard {
                await_stop_after, ..
            } => {
                self.popup_baseline = PopupBaselineState::Idle;
                let input_ok = result.is_ok();
                if input_ok && await_stop_after {
                    logging::debug(
                        Some(&world.instance_id),
                        format!("动作后等待人物停稳：now={now_ms}"),
                    );
                    self.await_stop = Some(StopWait {
                        started_at_ms: now_ms,
                        last_position: None,
                        same_since_ms: None,
                        next_poll_ms: None,
                    });
                }
                if input_ok {
                    if let Some(signature) = popup_baseline_signature {
                        logging::info(
                            Some(&world.instance_id),
                            format!(
                                "交互点击完成，开始等待弹窗画面出现 now={now_ms} 超时={POPUP_WAIT_TIMEOUT_MS}ms"
                            ),
                        );
                        self.popup_wait = Some(PopupWait {
                            baseline: signature,
                            started_at_ms: now_ms,
                            next_poll_ms: None,
                            job: None,
                            recovery_attempts: 0,
                        });
                    }
                    // 步骤点击可能触发传送/切换地图，允许随后确认到的大坐标跳变。
                    self.allow_position_jump = true;
                    self.clear_position_jump_candidate();
                } else {
                    self.popup_wait = None;
                }
                world.set_feedback(ExecutionFeedback::InputDone(result));
                true
            }
        }
    }

    fn plan_action(
        &mut self,
        pending: &mut PendingInput,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> Result<ActionPlan, String> {
        let awaited_stop = self.await_stop.is_some();
        if let Some(action) = self.plan_await_stop(world, now_ms) {
            return Ok(action);
        }
        if awaited_stop {
            pending.map_check_after_stop = true;
        }
        if awaited_stop || self.has_refresh_tracked(RefreshPurpose::AwaitStop) {
            if !self.poll_or_start_refresh(world, now_ms, RefreshPurpose::AwaitStop) {
                return Ok(ActionPlan::Wait);
            }
        }
        if let Some(action) = self.check_stage_map(
            pending,
            world,
            now_ms,
            awaited_stop || pending.map_check_after_stop,
        )? {
            return Ok(action);
        }
        if let Some(recovery) = pending.temporary_grind.as_mut() {
            if now_ms < recovery.next_poll_ms {
                return Ok(ActionPlan::Wait);
            }
            match self.observe_position_step(world, now_ms, PositionPurpose::TemporaryGrind) {
                PositionProbe::Pending => return Ok(ActionPlan::Wait),
                PositionProbe::Ready(observed) => {
                    recovery.next_poll_ms = now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS);
                    if let Some(actual) = observed {
                        pending.last_verified_position = Some(actual);
                        pending.last_verified_move_clicks = pending.move_clicks;
                        if map_distance(actual, recovery.anchor) > 0.5 {
                            world.update_estimated_position(actual);
                            return Ok(ActionPlan::Execute(PendingAction::TemporaryGrindToggle {
                                screen: recovery.screen,
                                enable: false,
                                anchor: actual,
                            }));
                        }
                    }
                    if now_ms.saturating_sub(recovery.started_at_ms) >= TEMPORARY_GRIND_WAIT_MS {
                        // 挂机没有自行挪动时，短暂关闭并尝试新的寻路方向。
                        return Ok(ActionPlan::Execute(PendingAction::TemporaryGrindToggle {
                            screen: recovery.screen,
                            enable: false,
                            anchor: observed.unwrap_or(recovery.anchor),
                        }));
                    }
                    return Ok(ActionPlan::Wait);
                }
            }
        }
        let uses_fixed_screen_point = pending.is_ui_operation && pending.screen_point.is_some();
        let mut should_recover = !uses_fixed_screen_point
            && pending.click.is_some()
            && !world.is_auto_grind_detected()
            && (pending.position_recovery.is_some()
                || (!world.position_recognized && world.estimated_position.is_none()));
        if should_recover
            && pending.position_recovery.is_none()
            && self.retry_position_before_recovery
        {
            match self.observe_position_step(world, now_ms, PositionPurpose::RecoveryCheck) {
                PositionProbe::Pending => return Ok(ActionPlan::Wait),
                PositionProbe::Ready(Some(_)) => {
                    self.retry_position_before_recovery = false;
                    should_recover = false;
                }
                PositionProbe::Ready(None) => {
                    self.retry_position_before_recovery = false;
                }
            }
        }
        if should_recover
            && let Some(action) = self.plan_random_position_recovery(pending, world, now_ms)?
        {
            return Ok(action);
        }
        self.plan_standard_action(pending, world, now_ms)
    }

    fn plan_standard_action(
        &mut self,
        pending: &mut PendingInput,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> Result<ActionPlan, String> {
        self.current_target = pending.click;
        if !pending.is_ui_operation
            && let Some(target) = pending.click
        {
            if let Some(last_move_at) = pending.last_move_at_ms {
                let elapsed = now_ms.saturating_sub(last_move_at);
                if elapsed < TRANSFER_MOVE_INTERVAL_MS {
                    return Ok(ActionPlan::Wait);
                }
                if let Some(next_poll) = pending.settle_next_poll_ms
                    && now_ms < next_poll
                {
                    return Ok(ActionPlan::Wait);
                }
                // 人物停稳判定：至少连续两次识别到相同坐标，再执行下一步操作，
                // 避免移动中识别模糊导致误判位置或误触发障碍绕行。
                let mut observed = match self.observe_position_step(
                    world,
                    now_ms,
                    PositionPurpose::TransferSettle,
                ) {
                    PositionProbe::Pending => return Ok(ActionPlan::Wait),
                    PositionProbe::Ready(observed) => observed,
                };
                if observed.is_none()
                    && let Some(candidate) = self.position_jump_candidate
                    && self.position_jump_candidate_observations >= 3
                    && pending.last_verified_position.is_some_and(|verified| {
                        map_distance(verified, candidate) <= 2.0
                    })
                {
                    // A repeated reading near the last verified position means the
                    // character stayed behind while dead reckoning moved ahead.
                    logging::info(
                        Some(&world.instance_id),
                        format!(
                            "寻路坐标回到最近确认位置：actual=({},{})，停止按推算位置盲走",
                            candidate.x, candidate.y
                        ),
                    );
                    self.clear_position_jump_candidate();
                    world.update_estimated_position(candidate);
                    world.position_recognized = true;
                    observed = Some(candidate);
                }
                let previous_verified_position = pending.last_verified_position;
                if observed.is_some() {
                    pending.last_verified_position = observed;
                    pending.last_verified_move_clicks = pending.move_clicks;
                    // 目标地图坐标固定；人物移动导致镜头变化时，按最新位置重新投影目标标记。
                    self.mark_transfer_target(world, target);
                }
                if observed.is_none() {
                    if let Some(candidate) = self.position_jump_candidate {
                        if let Some(previous) = pending.rejected_away_position
                            && candidate != previous
                        {
                            let steadily_away = map_distance(previous, candidate)
                                <= TRANSFER_MAX_OBSERVATION_JUMP_TILES
                                && map_distance(candidate, target)
                                    > map_distance(previous, target) + 0.5;
                            pending.rejected_away_moves = if steadily_away {
                                pending.rejected_away_moves.saturating_add(1)
                            } else {
                                0
                            };
                        }
                        pending.rejected_away_position = Some(candidate);
                        if pending.rejected_away_moves >= 8 {
                            return Err(format!(
                                "传送寻路未接近目标：连续识别到远离目标的位置 ({}, {})，目标 ({}, {})",
                                candidate.x, candidate.y, target.x, target.y
                            ));
                        }
                    }
                    if elapsed >= TRANSFER_SETTLE_TIMEOUT_MS {
                        if pending.move_clicks.saturating_sub(pending.last_verified_move_clicks)
                            >= MAX_TRANSFER_UNVERIFIED_MOVE_CLICKS
                        {
                            if let Some(verified) = pending.last_verified_position {
                                world.update_estimated_position(verified);
                                world.position_recognized = false;
                            }
                            return Err(format!(
                                "传送寻路坐标连续失去确认，停止盲点：最近确认位置 {:?}，目标 ({}, {})",
                                pending.last_verified_position.map(|point| (point.x, point.y)),
                                target.x,
                                target.y
                            ));
                        }
                        logging::debug(
                            Some(&world.instance_id),
                            format!(
                                "等待传送停稳观测超时（{}ms），按推算位置继续",
                                elapsed
                            ),
                        );
                        pending.last_move_at_ms = None;
                        pending.settle_last_position = None;
                        pending.settle_next_poll_ms = None;
                        pending.settle_origin_polls = 0;
                    } else {
                        logging::debug(
                            Some(&world.instance_id),
                            format!(
                                "传送停稳观测未识别到坐标，继续等待重新识别 now={now_ms} 已等待={}ms",
                                elapsed
                            ),
                        );
                        pending.settle_next_poll_ms =
                            Some(now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS));
                        return Ok(ActionPlan::Wait);
                    }
                } else {
                    pending.rejected_away_position = None;
                    pending.rejected_away_moves = 0;
                    let origin = pending.last_click_from;
                    let stable = match observed {
                        Some(actual) => {
                            let same = pending.settle_last_position == Some(actual);
                            let same_origin = origin == Some(actual);
                            if same_origin {
                                pending.settle_origin_polls =
                                    pending.settle_origin_polls.saturating_add(1);
                            } else {
                                pending.settle_origin_polls = 0;
                            }
                            pending.settle_last_position = Some(actual);
                            same && (!same_origin
                                || pending.settle_origin_polls >= TRANSFER_SETTLE_STUCK_POLLS)
                        }
                        None => false,
                    };
                    if stable {
                        if let Some(actual) = observed {
                            logging::debug(
                                Some(&world.instance_id),
                                format!(
                                    "传送移动停稳确认：actual=({},{}) move_clicks={}",
                                    actual.x, actual.y, pending.move_clicks
                                ),
                            );
                            let resynced = pending.last_click_from.is_some_and(|from| {
                                map_distance(from, actual)
                                    > TRANSFER_MAX_OBSERVATION_JUMP_TILES
                            });
                            let returned_to_known_area = resynced
                                && (pending.visited_positions.contains(&(actual.x, actual.y))
                                    || pending.stuck_anchors.contains(&(actual.x, actual.y))
                                    || previous_verified_position.is_some_and(|verified| {
                                        map_distance(verified, actual) <= 2.0
                                    }));
                            if returned_to_known_area {
                                logging::info(
                                    Some(&world.instance_id),
                                    format!(
                                        "人物回到已知受阻区域：actual=({},{})，保留绕障记录并改试其他方向",
                                        actual.x, actual.y
                                    ),
                                );
                                pending.last_click_from = Some(actual);
                                resolve_obstacle(pending, actual, target)?;
                            } else if resynced {
                                logging::info(
                                    Some(&world.instance_id),
                                    format!(
                                        "人物坐标大幅校正：actual=({},{}) 清除旧绕障状态并重新计算寻路方向",
                                        actual.x, actual.y
                                    ),
                                );
                                pending.tried_waypoints.clear();
                                pending.blocked_landings.clear();
                                pending.stuck_anchors.clear();
                                pending.visited_positions.clear();
                                pending.loop_moves = 0;
                                pending.detour_side = 0;
                                pending.detour_anchor = None;
                                pending.detour_heading = None;
                                pending.detour_forward = None;
                                pending.detour_forward_moves = 0;
                                pending.stuck_moves = 0;
                                pending.moves_without_progress = 0;
                                pending.moves_away_from_target = 0;
                                pending.best_target_distance = None;
                                pending.last_click_from = None;
                                pending.last_click_kind = None;
                                pending.last_click_predicted = None;
                            } else if pending.last_click_from.is_some() {
                                resolve_obstacle(pending, actual, target)?;
                            }
                            if pending.approach_interaction && pending.move_clicks > 0 {
                                pending.interaction_action_ready_at_ms = Some(
                                    now_ms.saturating_add(TRANSFER_INTERACTION_ACTION_DELAY_MS),
                                );
                            }
                        }
                        pending.last_move_at_ms = None;
                        pending.settle_last_position = None;
                        pending.settle_next_poll_ms = None;
                        pending.settle_origin_polls = 0;
                    } else if elapsed >= TRANSFER_SETTLE_TIMEOUT_MS {
                        logging::debug(
                            Some(&world.instance_id),
                            format!("等待传送停稳超时（{}ms），按推算位置继续", elapsed),
                        );
                        pending.last_move_at_ms = None;
                        pending.settle_last_position = None;
                        pending.settle_next_poll_ms = None;
                        pending.settle_origin_polls = 0;
                    } else {
                        pending.settle_next_poll_ms =
                            Some(now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS));
                        return Ok(ActionPlan::Wait);
                    }
                }
            }
            let anchor = world.player_anchor()?;
            let distance = map_distance(anchor, target);
            let approach_distance = TRANSFER_APPROACH_DISTANCE;
            let within_approach = distance.round() <= approach_distance;
            // 只有近期真实坐标也在目标附近，才可用推算位置完成最后两格。
            // 否则 OCR 连续失效时推算位置可能已与人物相差几十格。
            let near_estimated_target = pending.move_clicks >= 3 && distance <= 2.0;
            let can_interact_from_estimate = near_estimated_target
                && pending.last_verified_position.is_some_and(|verified| {
                    map_distance(verified, target) <= TRANSFER_APPROACH_DISTANCE
                        && map_distance(verified, anchor) <= TRANSFER_APPROACH_DISTANCE
                        && pending.move_clicks.saturating_sub(pending.last_verified_move_clicks)
                            <= 2
                });
            if near_estimated_target && !world.position_recognized && !can_interact_from_estimate {
                return Err(format!(
                    "推算位置 ({},{}) 已到目标附近，但最近确认坐标 {:?} 过远或过期，停止盲点",
                    anchor.x,
                    anchor.y,
                    pending.last_verified_position.map(|point| (point.x, point.y))
                ));
            }
            if !within_approach || (!world.position_recognized && !can_interact_from_estimate) {
                if pending.move_clicks >= MAX_TRANSFER_MOVE_CLICKS {
                    return Err(format!(
                        "传送寻路步数过多，已停止：当前位置 ({}, {})，目标 ({}, {})",
                        anchor.x, anchor.y, target.x, target.y
                    ));
                }
                let (waypoint, kind) = if !within_approach {
                    match next_move_waypoint(pending, anchor, target) {
                        Ok(next) => next,
                        Err(reason) => {
                            if let Some(screen) = temporary_grind_screen(pending, world, anchor, target) {
                                return Ok(ActionPlan::Execute(PendingAction::TemporaryGrindToggle {
                                    screen,
                                    enable: true,
                                    anchor,
                                }));
                            }
                            return Err(reason);
                        }
                    }
                } else if anchor != target {
                    (
                        approach_waypoint(anchor, target, TRANSFER_MOVE_CLICK_DISTANCE),
                        MoveKind::Direct,
                    )
                } else {
                    let (dx, dy) = self.next_random_direction();
                    let far = TRANSFER_MOVE_CLICK_DISTANCE as i64;
                    let waypoint = MapPoint::new(
                        (i64::from(anchor.x) + i64::from(dx) * far).max(0) as u32,
                        (i64::from(anchor.y) + i64::from(dy) * far).max(0) as u32,
                    );
                    (waypoint, MoveKind::Direct)
                };
                let screen = resolve_screen_point_from(world, anchor, waypoint)?;
                // 目标点若在可视范围内，顺便在调试叠加层上标出目标位置。
                let target_marker = resolve_screen_point_from(world, anchor, target).ok();
                return Ok(ActionPlan::Execute(PendingAction::RightClick {
                    screen,
                    target_marker,
                    origin: anchor,
                    waypoint,
                    kind,
                }));
            }
            if !world.position_recognized && can_interact_from_estimate {
                logging::info(
                    Some(&world.instance_id),
                    format!(
                        "传送目标近在两格内，坐标识别暂缺，按推算位置 ({},{}) 尝试交互",
                        anchor.x, anchor.y
                    ),
                );
            }
            if pending.approach_interaction
                && let Some(ready_at) = pending.interaction_action_ready_at_ms
                && now_ms < ready_at
            {
                return Ok(ActionPlan::Wait);
            }
            let screen = resolve_step_screen_point_from(
                world,
                anchor,
                target,
                pending.screen_point,
            )?;
            return Ok(ActionPlan::Execute(PendingAction::Standard {
                click: Some(screen),
                target_marker: Some(screen),
                await_stop_after: pending.move_clicks > 0 && pending.events.is_empty(),
            }));
        }

        if pending.is_ui_operation && self.popup_wait.is_some() {
            let focus = pending.screen_point.map(popup_focus_ratio);
            match self.poll_popup_wait(world, now_ms, focus)? {
                PopupWaitPoll::Pending => return Ok(ActionPlan::Wait),
                PopupWaitPoll::Ready => {}
            }
        }

        let click = if pending.is_ui_operation {
            if let Some(point) = pending.screen_point {
                Some(resolve_fixed_screen_point(world, point))
            } else {
                let click = pending
                    .click
                    .map(|target| resolve_screen_point(world, target))
                    .transpose()?;
                if click.is_some() {
                    let step_label = transfer_step_label(world);
                    world.emit(
                        now_ms,
                        super::event::RuntimeEventKind::Log {
                            level: super::event::EventLevel::Warn,
                            message: format!(
                                "{step_label}UI 操作缺少固定屏幕坐标，当前按人物位置换算；请重新录制该步骤坐标以固定界面点击位置"
                            ),
                        },
                    );
                }
                click
            }
        } else {
            pending
                .click
                .map(|target| {
                    resolve_step_screen_point(world, target, pending.screen_point)
                })
                .transpose()?
        };
        Ok(ActionPlan::Execute(PendingAction::Standard {
            click,
            target_marker: None,
            await_stop_after: pending.is_ui_operation
                && pending.screen_point.is_some()
                && pending.click.is_some(),
        }))
    }

    /// 点击触发切图后确认当前地图与步骤所属环节地图一致；不匹配时仅轮询识别等待，
    /// 超时则明确失败，避免在新旧地图不一致时继续寻路或点击。
    fn check_stage_map(
        &mut self,
        pending: &mut PendingInput,
        world: &mut ExecutionWorld,
        now_ms: i64,
        awaited_stop: bool,
    ) -> Result<Option<ActionPlan>, String> {
        let required = pending.stage_map_name.trim();
        if required.is_empty() {
            pending.map_check_after_stop = false;
            self.map_transition_pending = false;
            return Ok(None);
        }
        let waiting = pending.map_wait_started_at.is_some();
        let enforce_map = (pending.click.is_some() || pending.is_ui_operation)
            && world.plan.map_templates.iter().any(|template| {
                world.plan.effective_config(&template.id, RecognitionItemId::CurrentMap).is_some()
            });
        if !awaited_stop && !waiting && !self.map_transition_pending && !enforce_map {
            return Ok(None);
        }
        if let Some(next_poll) = pending.map_wait_next_poll_ms
            && now_ms < next_poll
        {
            if pending
                .map_wait_started_at
                .is_some_and(|started| now_ms.saturating_sub(started) >= STAGE_MAP_WAIT_TIMEOUT_MS)
            {
                let current = world
                    .snapshot
                    .as_ref()
                    .and_then(|snapshot| match snapshot.get(RecognitionItemId::CurrentMap) {
                        Some(super::recognition::RecognitionResult::Text { value }) => {
                            Some(value.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| "未知".to_string());
                return Err(format!(
                    "地图未切换：当前地图「{current}」，环节要求地图「{required}」"
                ));
            }
            return Ok(Some(ActionPlan::Wait));
        }
        if waiting && !self.poll_or_start_refresh(world, now_ms, RefreshPurpose::StageMap) {
            if pending
                .map_wait_started_at
                .is_some_and(|started| now_ms.saturating_sub(started) >= STAGE_MAP_WAIT_TIMEOUT_MS)
            {
                let current = world
                    .snapshot
                    .as_ref()
                    .and_then(|snapshot| match snapshot.get(RecognitionItemId::CurrentMap) {
                        Some(super::recognition::RecognitionResult::Text { value }) => {
                            Some(value.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| "未知".to_string());
                return Err(format!(
                    "地图未切换：当前地图「{current}」，环节要求地图「{required}」"
                ));
            }
            return Ok(Some(ActionPlan::Wait));
        }
        let current = world
            .snapshot
            .as_ref()
            .and_then(|snapshot| match snapshot.get(RecognitionItemId::CurrentMap) {
                Some(super::recognition::RecognitionResult::Text { value }) => {
                    let trimmed = value.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_string())
                }
                _ => None,
            });
        let Some(current) = current else {
            if let Some(started) = pending.map_wait_started_at {
                if now_ms.saturating_sub(started) >= STAGE_MAP_WAIT_TIMEOUT_MS {
                    return Err(format!(
                        "地图未切换：无法识别当前地图，环节要求地图「{required}」"
                    ));
                }
                pending.map_wait_next_poll_ms = Some(now_ms.saturating_add(STAGE_MAP_WAIT_POLL_MS));
                return Ok(Some(ActionPlan::Wait));
            }
            if !enforce_map {
                return Ok(None);
            }
            pending.map_wait_started_at = Some(now_ms);
            pending.map_wait_next_poll_ms = Some(now_ms.saturating_add(STAGE_MAP_WAIT_POLL_MS));
            return Ok(Some(ActionPlan::Wait));
        };
        let normalize = super::map_name::normalize_map_name;
        if normalize(&current) == normalize(required) {
            if waiting || awaited_stop || self.map_transition_pending || pending.map_check_after_stop {
                logging::debug(
                    Some(&world.instance_id),
                    format!("地图切换确认：map=「{current}」 required=「{required}」 now={now_ms}"),
                );
            }
            pending.map_wait_started_at = None;
            pending.map_wait_next_poll_ms = None;
            pending.map_check_after_stop = false;
            self.map_transition_pending = false;
            if self
                .visible_popup
                .as_ref()
                .is_some_and(|popup| normalize(&popup.map_name) != normalize(&current))
            {
                self.visible_popup = None;
            }
            return Ok(None);
        }
        if pending.map_wait_started_at.is_none() {
            if !awaited_stop && !self.map_transition_pending && !enforce_map {
                return Ok(None);
            }
            logging::debug(
                Some(&world.instance_id),
                format!(
                    "环节地图校验：当前=「{current}」 要求=「{required}」 超时={}ms now={now_ms}",
                    STAGE_MAP_WAIT_TIMEOUT_MS
                ),
            );
            pending.map_wait_started_at = Some(now_ms);
            pending.map_wait_next_poll_ms = Some(now_ms.saturating_add(STAGE_MAP_WAIT_POLL_MS));
            pending.map_check_after_stop = false;
            self.map_transition_pending = true;
            return Ok(Some(ActionPlan::Wait));
        }
        if pending
            .map_wait_started_at
            .is_some_and(|started| now_ms.saturating_sub(started) >= STAGE_MAP_WAIT_TIMEOUT_MS)
        {
            return Err(format!(
                "地图未切换：当前地图「{current}」，环节要求地图「{required}」"
            ));
        }
        pending.map_wait_next_poll_ms = Some(now_ms.saturating_add(STAGE_MAP_WAIT_POLL_MS));
        Ok(Some(ActionPlan::Wait))
    }

    /// 上一步动作可能触发了角色移动时，在执行本次动作前等待人物停稳。
    fn plan_await_stop(
        &mut self,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> Option<ActionPlan> {
        let mut wait = self.await_stop.take()?;
        let elapsed = now_ms.saturating_sub(wait.started_at_ms);
        if elapsed < TRANSFER_MOVE_INTERVAL_MS {
            self.await_stop = Some(wait);
            return Some(ActionPlan::Wait);
        }
        if let Some(next_poll) = wait.next_poll_ms
            && now_ms < next_poll
        {
            self.await_stop = Some(wait);
            return Some(ActionPlan::Wait);
        }
        match self.observe_position_step(world, now_ms, PositionPurpose::AwaitStop) {
            PositionProbe::Pending => {
                self.await_stop = Some(wait);
                Some(ActionPlan::Wait)
            }
            PositionProbe::Ready(Some(actual)) => {
                if wait.last_position == Some(actual) {
                    let same_since = wait.same_since_ms.unwrap_or(now_ms);
                    if now_ms.saturating_sub(same_since) >= ACTION_STOP_CONFIRM_MS {
                        logging::debug(
                            Some(&world.instance_id),
                            format!("动作后人物停稳确认：position=({},{}) now={now_ms}", actual.x, actual.y),
                        );
                        let step_label = transfer_step_label(world);
                        world.emit(
                            now_ms,
                            super::event::RuntimeEventKind::Log {
                                level: super::event::EventLevel::Info,
                                message: format!("{step_label}人物已停稳，继续执行下一步动作"),
                            },
                        );
                        return None;
                    }
                } else {
                    wait.last_position = Some(actual);
                    wait.same_since_ms = Some(now_ms);
                }
                wait.next_poll_ms = Some(now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS));
                self.await_stop = Some(wait);
                Some(ActionPlan::Wait)
            }
            PositionProbe::Ready(None) if elapsed >= ACTION_STOP_TIMEOUT_MS => {
                let step_label = transfer_step_label(world);
                world.emit(
                    now_ms,
                    super::event::RuntimeEventKind::Log {
                        level: super::event::EventLevel::Warn,
                        message: format!("{step_label}等待人物停稳超时，继续执行下一步动作"),
                    },
                );
                None
            }
            PositionProbe::Ready(None) => {
                wait.next_poll_ms = Some(now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS));
                self.await_stop = Some(wait);
                Some(ActionPlan::Wait)
            }
        }
    }

    /// 人物坐标识别失败且非挂机状态：随机右键移动并等待重新识别成功。
    ///
    /// 返回 `Some(action)` 表示本帧继续等待 / 执行随机移动；返回 `None` 表示
    /// 已重新识别并停稳，可继续正常步骤动作。
    fn plan_random_position_recovery(
        &mut self,
        pending: &mut PendingInput,
        world: &mut ExecutionWorld,
        now_ms: i64,
    ) -> Result<Option<ActionPlan>, String> {
        if pending.click.is_none()
            || (pending.is_ui_operation && pending.screen_point.is_some())
            || world.is_auto_grind_detected()
        {
            pending.position_recovery = None;
            return Ok(None);
        }
        if pending.position_recovery.is_none() {
            pending.position_recovery = Some(PositionRecovery::default());
        }
        let recovery = pending.position_recovery.as_mut().expect("恢复状态已初始化");
        if let Some(last_move_at) = recovery.last_move_at_ms {
            let elapsed = now_ms.saturating_sub(last_move_at);
            if elapsed < TRANSFER_MOVE_INTERVAL_MS {
                return Ok(Some(ActionPlan::Wait));
            }
            if let Some(next_poll) = recovery.next_poll_ms
                && now_ms < next_poll
            {
                return Ok(Some(ActionPlan::Wait));
            }
            let observed = match self.observe_position_step(
                world,
                now_ms,
                PositionPurpose::RecoveryPoll,
            ) {
                PositionProbe::Pending => return Ok(Some(ActionPlan::Wait)),
                PositionProbe::Ready(observed) => observed,
            };
            if let Some(actual) = observed {
                let same = recovery.last_position == Some(actual);
                let same_origin = recovery.origin == Some(actual);
                if same_origin {
                    recovery.origin_polls = recovery.origin_polls.saturating_add(1);
                } else {
                    recovery.origin_polls = 0;
                }
                recovery.last_position = Some(actual);
                let stable = same
                    && (!same_origin || recovery.origin_polls >= TRANSFER_SETTLE_STUCK_POLLS);
                if stable {
                    pending.position_recovery = None;
                    return Ok(None);
                }
                recovery.next_poll_ms = Some(now_ms.saturating_add(TRANSFER_SETTLE_POLL_MS));
                return Ok(Some(ActionPlan::Wait));
            }
            // 仍识别不到人物坐标：继续随机找一个方向移动，直到识别成功。
            recovery.last_move_at_ms = None;
            recovery.last_position = None;
            recovery.next_poll_ms = None;
            recovery.origin = None;
            recovery.predicted = None;
            recovery.origin_polls = 0;
        }
        let recovery = pending.position_recovery.as_mut().expect("恢复状态已初始化");
        if recovery.moves >= MAX_RANDOM_RECOVERY_MOVES {
            return Err(format!(
                "人物坐标识别失败：随机移动 {} 次后仍无法识别",
                recovery.moves
            ));
        }
        let origin = world.estimated_position;
        let (screen, predicted) = self.random_move_screen_point(world);
        recovery.moves += 1;
        recovery.origin = origin;
        recovery.predicted = predicted;
        recovery.last_position = None;
        recovery.next_poll_ms = None;
        recovery.origin_polls = 0;
        let step_label = transfer_step_label(world);
        world.emit(
            now_ms,
            super::event::RuntimeEventKind::Log {
                level: super::event::EventLevel::Warn,
                message: format!(
                    "{step_label}人物坐标识别失败，非挂机状态：随机移动以刷新识别（第 {} 次）",
                    recovery.moves
                ),
            },
        );
        Ok(Some(ActionPlan::Execute(PendingAction::RandomMove { screen })))
    }

    /// 生成下一个随机 8 方向之一。
    fn next_random_direction(&mut self) -> (i8, i8) {
        const DIRECTIONS: [(i8, i8); 8] = [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ];
        let mut state = self.random_state;
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.random_state = state;
        DIRECTIONS[(state as usize) % DIRECTIONS.len()]
    }

    /// 以人物屏幕锚点为中心随机选一个方向，偏移 6 个地图格生成右键移动点。
    /// 若已有估算位置，同时按 8 方向推算本次移动 2 格后的落点。
    fn random_move_screen_point(
        &mut self,
        world: &ExecutionWorld,
    ) -> (ScreenPoint, Option<MapPoint>) {
        let (dx, dy) = self.next_random_direction();
        let mapper = CoordinateMapper::default();
        let layout = mapper.layout();
        let origin_x = i64::from(layout.anchor_x + layout.tile_width);
        let origin_y = i64::from(layout.anchor_y + layout.tile_height);
        let step_tiles = TRANSFER_MOVE_CLICK_DISTANCE as i64;
        let internal = InternalPoint::new(
            origin_x + i64::from(dx) * step_tiles * i64::from(layout.tile_width),
            origin_y + i64::from(dy) * step_tiles * i64::from(layout.tile_height),
        );
        let context = ViewContext::new(
            MapPoint::new(0, 0),
            world.view.width,
            world.view.height,
            world.view.origin_x,
            world.view.origin_y,
        );
        let predicted = world.estimated_position.map(|current| {
            let x = if dx >= 0 {
                current.x.saturating_add(2)
            } else {
                current.x.saturating_sub(2)
            };
            let y = if dy >= 0 {
                current.y.saturating_add(2)
            } else {
                current.y.saturating_sub(2)
            };
            MapPoint::new(x, y)
        });
        (mapper.internal_to_screen(internal, context), predicted)
    }

    /// 按当前镜头（人物坐标）重新投影固定地图目标并刷新调试叠加圆圈。
    fn mark_transfer_target(&self, world: &ExecutionWorld, target: MapPoint) {
        if let Ok(anchor) = world.player_anchor()
            && let Ok(marker) = resolve_screen_point_from(world, anchor, target)
        {
            self.services.input.mark_target(marker);
        }
    }

    fn acquire_lease(&self, world: &ExecutionWorld, now_ms: i64) -> LeaseOutcome {
        match self.services.scheduler.lock() {
            Ok(mut scheduler) => {
                let instance_id = &world.instance_id;
                if scheduler
                    .active()
                    .is_some_and(|lease| &lease.instance_id == instance_id)
                {
                    logging::debug(
                        Some(instance_id),
                        format!("前台租约已持有：now={now_ms}"),
                    );
                    return LeaseOutcome::Acquired;
                }
                if scheduler.is_queued(instance_id) {
                    return LeaseOutcome::Queued;
                }
                match scheduler.request(
                    LeaseRequest::normal(instance_id.clone(), self.services.lease_duration_ms),
                    now_ms,
                ) {
                    Ok(LeaseDecision::Granted(_)) => {
                        logging::info(
                            Some(instance_id),
                            format!(
                                "获得前台租约：now={now_ms} lease_ms={}",
                                self.services.lease_duration_ms
                            ),
                        );
                        LeaseOutcome::Acquired
                    }
                    Ok(LeaseDecision::Queued) => {
                        logging::debug(
                            Some(instance_id),
                            format!("前台租约排队：now={now_ms}"),
                        );
                        LeaseOutcome::Queued
                    }
                    Err(error) => {
                        logging::warn(
                            Some(instance_id),
                            format!("前台租约申请失败：{error}"),
                        );
                        LeaseOutcome::Failed(error.to_string())
                    }
                }
            }
            Err(_) => {
                logging::error(Some(&world.instance_id), "前台租约调度器锁不可用");
                LeaseOutcome::Failed("调度器不可用".to_string())
            }
        }
    }

    /// 发起或推进一次人物坐标观测；等待 Ack 时返回 `Pending`，绝不阻塞。
    fn observe_position_step(
        &mut self,
        world: &mut ExecutionWorld,
        now_ms: i64,
        purpose: PositionPurpose,
    ) -> PositionProbe {
        if let Some((stored_purpose, result)) = self.position_result.take() {
            if stored_purpose == purpose {
                return PositionProbe::Ready(result);
            }
            self.position_result = Some((stored_purpose, result));
        }
        if let Some(kind) = self.recognition.as_ref().map(|recognition| recognition.kind) {
            if kind == RecognitionKind::Position(purpose) {
                self.poll_recognition(world, now_ms);
                if let Some((stored_purpose, result)) = self.position_result.take() {
                    if stored_purpose == purpose {
                        return PositionProbe::Ready(result);
                    }
                    self.position_result = Some((stored_purpose, result));
                }
                return PositionProbe::Pending;
            }
            self.poll_recognition(world, now_ms);
            return PositionProbe::Pending;
        }
        let Some(template_id) = world.active_template_id.clone() else {
            logging::debug(
                Some(&world.instance_id),
                format!("跳过人物坐标观测：缺少当前模板 purpose={purpose:?}"),
            );
            world.position_recognized = false;
            return PositionProbe::Ready(None);
        };
        logging::debug(
            Some(&world.instance_id),
            format!(
                "发起人物坐标观测：purpose={purpose:?} template={template_id:?} requested_at={now_ms}"
            ),
        );
        // 使用独立的识别历史，避免模板配置「沿用上次有效值」时把旧坐标误当成当前真实位置。
        self.start_recognition(
            world,
            RecognitionKind::Position(purpose),
            template_id,
            vec![RecognitionItemId::CharacterPosition],
            RecognitionHistory::default(),
            now_ms,
        );
        self.poll_recognition(world, now_ms);
        if let Some((stored_purpose, result)) = self.position_result.take() {
            if stored_purpose == purpose {
                return PositionProbe::Ready(result);
            }
            self.position_result = Some((stored_purpose, result));
        }
        PositionProbe::Pending
    }

    fn clear_position_jump_candidate(&mut self) {
        self.position_jump_candidate = None;
        self.position_jump_candidate_observations = 0;
    }

    fn record_position_jump_candidate(&mut self, position: MapPoint) -> u8 {
        if self.position_jump_candidate == Some(position) {
            self.position_jump_candidate_observations =
                self.position_jump_candidate_observations.saturating_add(1);
        } else {
            self.position_jump_candidate = Some(position);
            self.position_jump_candidate_observations = 1;
        }
        self.position_jump_candidate_observations
    }

    /// 解析坐标观测快照并按跳变规则更新估算位置；返回观测到的坐标。
    fn resolve_observed_position(
        &mut self,
        world: &mut ExecutionWorld,
        snapshot: &Snapshot,
    ) -> Option<MapPoint> {
        let Some(position) = snapshot_position(snapshot) else {
            logging::debug(
                Some(&world.instance_id),
                format!(
                    "人物坐标观测失败：无法解析坐标，captured_at={}",
                    snapshot.captured_at_ms
                ),
            );
            world.position_recognized = false;
            self.clear_position_jump_candidate();
            return None;
        };
        if let Ok(baseline) = world.player_anchor()
            && map_distance(baseline, position) > TRANSFER_MAX_OBSERVATION_JUMP_TILES
        {
            logging::debug(
                Some(&world.instance_id),
                format!(
                    "人物坐标跳变超过阈值：baseline=({},{}) observed=({},{}) allow_jump={} candidate={:?}",
                    baseline.x,
                    baseline.y,
                    position.x,
                    position.y,
                    self.allow_position_jump,
                    self.position_jump_candidate.map(|point| (point.x, point.y))
                ),
            );
            // 单次移动最多 2 格；跳变过大通常是 OCR 误读，忽略并保留推算位置。
            // 但步骤点击可能导致传送/切换地图：连续两次识别到同一新坐标时确认为真实位置。
            // 寻路中只允许有限距离的重定位。OCR 会稳定地把 173 读成 17，
            // 即使连续多次读到同一错误值，也不能据此向远处反向寻路。
            if self.allow_position_jump {
                if self.position_jump_candidate == Some(position) {
                    self.clear_position_jump_candidate();
                    self.allow_position_jump = false;
                    world.update_estimated_position(position);
                    world.position_recognized = true;
                    logging::info(
                        Some(&world.instance_id),
                        format!(
                            "确认地图坐标跳变：新位置 ({},{})",
                            position.x, position.y
                        ),
                    );
                    return Some(position);
                }
                self.record_position_jump_candidate(position);
            } else if let Some(candidate) = self.position_jump_candidate {
                let stable_observations = self.record_position_jump_candidate(position);
                let jump = map_distance(baseline, position);
                let closer_to_target = self.current_target.is_none_or(|target| {
                    let before = map_distance(baseline, target);
                    let after = map_distance(position, target);
                    after < before || after <= TRANSFER_MAX_OBSERVATION_JUMP_TILES
                });
                // OCR 偶尔把坐标末尾整段截断，例如实际 23:41 连续读成 23:3。
                // 多次读到较完整的数字且另一轴基本不变时，允许恢复真实坐标。
                let restored_truncated_coordinate = stable_observations >= STABLE_AWAY_JUMP_OBSERVATIONS
                    && ((baseline.x.to_string().len() < position.x.to_string().len()
                        && baseline.y.abs_diff(position.y) <= 2)
                        || (baseline.y.to_string().len() < position.y.to_string().len()
                            && baseline.x.abs_diff(position.x) <= 2));
                if jump >= TRANSFER_CORRECTION_MIN_JUMP_TILES
                    && ((map_distance(candidate, position) <= TRANSFER_MAX_OBSERVATION_JUMP_TILES
                        && closer_to_target)
                        || (jump <= TRANSFER_CORRECTION_MAX_JUMP_TILES
                            && stable_observations >= STABLE_AWAY_JUMP_OBSERVATIONS)
                        || (map_distance(candidate, position) <= TRANSFER_MAX_OBSERVATION_JUMP_TILES
                            && restored_truncated_coordinate))
                {
                    self.clear_position_jump_candidate();
                    world.update_estimated_position(position);
                    world.position_recognized = true;
                    logging::info(
                        Some(&world.instance_id),
                        format!(
                            "确认连续坐标校正：新位置 ({},{})，旧候选 ({},{})，连续观测={}，接近目标={closer_to_target}",
                            position.x, position.y, candidate.x, candidate.y, stable_observations
                        ),
                    );
                    return Some(position);
                }
                if !closer_to_target || jump < TRANSFER_CORRECTION_MIN_JUMP_TILES {
                    logging::debug(
                        Some(&world.instance_id),
                        format!(
                            "忽略不可信坐标跳变：baseline=({},{}) observed=({},{}) jump={:.1} closer={closer_to_target}",
                            baseline.x, baseline.y, position.x, position.y, jump
                        ),
                    );
                }
            } else {
                self.record_position_jump_candidate(position);
            }
            world.position_recognized = false;
            return None;
        }
        self.clear_position_jump_candidate();
        world.update_estimated_position(position);
        world.position_recognized = true;
        logging::debug(
            Some(&world.instance_id),
            format!(
                "人物坐标更新：position=({},{}) captured_at={}",
                position.x, position.y, snapshot.captured_at_ms
            ),
        );
        Some(position)
    }
}

/// 将录制时保存的内部屏幕点换算为画面归一化焦点坐标（用于弹窗区域判定）。
fn popup_focus_ratio(point: Point) -> (f64, f64) {
    let layout = CoordinateMapper::default().layout();
    let width = f64::from(layout.internal_width.max(1));
    let height = f64::from(layout.internal_height.max(1));
    (
        (f64::from(point.x) / width).clamp(0.0, 1.0),
        (f64::from(point.y) / height).clamp(0.0, 1.0),
    )
}

/// 调试用：设置 `SHOTSPACE_POPUP_DEBUG_DIR` 时，将弹窗判定命中的基线/当前画面签名保存为 PNG。
fn dump_popup_debug_frames(baseline: &FrameSignature, current: &FrameSignature, waited_ms: i64) {
    let Ok(dir) = std::env::var("SHOTSPACE_POPUP_DEBUG_DIR") else {
        return;
    };
    if dir.trim().is_empty() {
        return;
    }
    let dir = std::path::PathBuf::from(dir);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    let _ = baseline.to_gray_image().save(dir.join(format!("popup-{stamp}-{waited_ms}-baseline.png")));
    let _ = current.to_gray_image().save(dir.join(format!("popup-{stamp}-{waited_ms}-probe.png")));
}

/// 比例值的统一日志格式。
fn format_ratio_percent(ratio: Option<f32>) -> String {
    match ratio {
        Some(value) => format!("{:.2}%", value * 100.0),
        None => "-".to_string(),
    }
}

/// 当前步骤日志前缀（例如 `step 01「点击传送阵」`）；缺少进度时为空。
fn transfer_step_label(world: &ExecutionWorld) -> String {
    let Some(progress) = world.progress.as_ref() else {
        return String::new();
    };
    let Some(step) = world
        .route
        .stages
        .iter()
        .find(|stage| stage.id == progress.stage_id)
        .and_then(|stage| stage.steps.get(progress.step_index as usize))
    else {
        return String::new();
    };
    format!("step {:02}「{}」", progress.step_index + 1, step.name)
}

/// 根据上一步点击后的实际人物位置判断是否被障碍阻挡并更新绕行方向；
/// 连续原地不动或长期无法接近目标时返回错误，避免静默空转。
///
/// 绕行时记录已尝试的点击点、受阻落点与卡死锚点，避免重复点击同一无效方向
/// 或退开后立刻走回已知卡死位置。
fn resolve_obstacle(
    pending: &mut PendingInput,
    actual: MapPoint,
    target: MapPoint,
) -> Result<(), String> {
    let after = map_distance(actual, target);
    let improved_best = pending
        .best_target_distance
        .is_none_or(|best| after < best - 0.5);
    match pending.best_target_distance {
        Some(best) if after >= best - 0.5 => {
            pending.moves_without_progress = pending.moves_without_progress.saturating_add(1);
        }
        _ => {
            pending.best_target_distance = Some(after);
            pending.moves_without_progress = 0;
        }
    }
    if pending.moves_without_progress >= MAX_TRANSFER_NO_PROGRESS_MOVES {
        return Err(format!(
            "传送寻路未接近目标，当前位置 ({}, {})，目标 ({}, {})",
            actual.x, actual.y, target.x, target.y
        ));
    }

    let Some(from) = pending.last_click_from.take() else {
        return Ok(());
    };
    let revisited = pending
        .visited_positions
        .contains(&(actual.x, actual.y));
    push_unique_point(&mut pending.visited_positions, from);
    push_unique_point(&mut pending.visited_positions, actual);
    let kind = pending.last_click_kind.take().unwrap_or(MoveKind::Direct);
    let predicted_landing = pending.last_click_predicted.take();
    let moved = map_distance(from, actual) > 0.5;
    if moved {
        let bounced_back = kind == MoveKind::Direct
            && predicted_landing.is_some_and(|predicted| {
                let expected_x = i64::from(predicted.x) - i64::from(from.x);
                let expected_y = i64::from(predicted.y) - i64::from(from.y);
                let actual_x = i64::from(actual.x) - i64::from(from.x);
                let actual_y = i64::from(actual.y) - i64::from(from.y);
                actual_x * expected_x + actual_y * expected_y <= 0
            });
        let before = map_distance(from, target);
        if after > before + 0.5 {
            pending.moves_away_from_target = pending.moves_away_from_target.saturating_add(1);
        } else {
            pending.moves_away_from_target = 0;
        }
        if pending.moves_away_from_target >= MAX_TRANSFER_AWAY_MOVES {
            return Err(format!(
                "传送寻路未接近目标：连续远离目标，当前位置 ({}, {})，目标 ({}, {})",
                actual.x, actual.y, target.x, target.y
            ));
        }
        pending.stuck_moves = 0;
        if bounced_back {
            // 实际被障碍弹向反方向；沿障碍边缘走一段再重试直线。
            pending.detour_anchor = Some(from);
            pending.detour_heading = Some(perpendicular_detour_heading(from, actual, target));
            pending.detour_side = 1;
            if let Some(predicted) = predicted_landing {
                push_unique_point(&mut pending.blocked_landings, predicted);
            }
            return Ok(());
        }
        if improved_best {
            pending.tried_waypoints.clear();
            pending.loop_moves = 0;
        } else if revisited {
            pending.loop_moves = pending.loop_moves.saturating_add(1);
            pending.detour_side = 1;
            if pending.loop_moves >= 3 {
                if let Some((x, y)) = pending.detour_heading {
                    pending.detour_heading = Some((-x, -y));
                }
                pending.loop_moves = 0;
            }
            // 实际落点再次回到原区域时，不能把这一小步视为绕障成功。
            // 保留已试点击点，下一步改试别的方向。
            return Ok(());
        }
        match kind {
            MoveKind::Direct => {
                let before = map_distance(from, target);
                if after <= before - 0.5 {
                    // 直行成功接近目标，说明已绕过当前障碍，清除绕障状态。
                    pending.detour_side = 0;
                    pending.detour_anchor = None;
                    pending.detour_heading = None;
                    pending.detour_forward = None;
                    pending.detour_forward_moves = 0;
                } else {
                    pending.detour_side = 1;
                }
            }
            MoveKind::Detour => {
                // 保持侧移方向，下一步从新的位置再次探测能否越过障碍。
                pending.detour_side = 1;
                pending.detour_forward_moves = 0;
                let dx = i64::from(actual.x) - i64::from(from.x);
                let dy = i64::from(actual.y) - i64::from(from.y);
                pending.detour_heading = Some((dx.signum(), dy.signum()));
            }
            MoveKind::DetourForward => {
                pending.detour_forward_moves = pending.detour_forward_moves.saturating_add(1);
                pending.detour_forward_moves = pending.detour_forward_moves.min(3);
            }
        }
        return Ok(());
    }

    pending.stuck_moves = pending.stuck_moves.saturating_add(1);
    if let Some(predicted) = predicted_landing {
        push_unique_point(&mut pending.blocked_landings, predicted);
    }
    push_unique_point(&mut pending.stuck_anchors, actual);
    pending.detour_side = 1;
    if kind == MoveKind::DetourForward {
        pending.detour_forward_moves = 0;
    }
    if pending.stuck_moves >= MAX_TRANSFER_STUCK_MOVES {
        return Err(format!(
            "传送寻路无进展，人物停在 ({}, {})，目标 ({}, {})",
            actual.x, actual.y, target.x, target.y
        ));
    }
    Ok(())
}

fn push_unique_point(points: &mut Vec<(u32, u32)>, point: MapPoint) {
    let key = (point.x, point.y);
    if !points.contains(&key) {
        points.push(key);
    }
}

fn perpendicular_detour_heading(from: MapPoint, actual: MapPoint, target: MapPoint) -> (i64, i64) {
    let dx = i64::from(target.x) - i64::from(from.x);
    let dy = i64::from(target.y) - i64::from(from.y);
    if dx.abs() >= dy.abs() {
        let bounced_y = i64::from(actual.y) - i64::from(from.y);
        (0, if bounced_y != 0 { -bounced_y.signum() } else { 1 })
    } else {
        let bounced_x = i64::from(actual.x) - i64::from(from.x);
        (if bounced_x != 0 { -bounced_x.signum() } else { 1 }, 0)
    }
}

/// 绕障候选点：按与人物→目标连线的方向一致程度从高到低排序，
/// 每个方向取大于 4 格的点击点（正交 6 格、斜向约 4 格）。
fn detour_candidates(current: MapPoint, target: MapPoint) -> Vec<MapPoint> {
    const DIRECTIONS: [(i64, i64); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];
    let step = TRANSFER_MOVE_CLICK_DISTANCE.round() as i64;
    let diagonal = (TRANSFER_MOVE_CLICK_DISTANCE / 2.0_f64.sqrt()).round() as i64;
    let dx = i64::from(target.x) - i64::from(current.x);
    let dy = i64::from(target.y) - i64::from(current.y);
    let mut directions: Vec<((i64, i64), f64)> = DIRECTIONS
        .into_iter()
        .map(|(sx, sy)| {
            let alignment = (sx as f64 * dx as f64 + sy as f64 * dy as f64)
                / ((sx * sx + sy * sy) as f64).sqrt();
            ((sx, sy), alignment)
        })
        .collect();
    directions.sort_by(|left, right| right.1.total_cmp(&left.1));
    let mut candidates = Vec::with_capacity(directions.len());
    for ((sx, sy), _) in directions {
        let distance = if sx == 0 || sy == 0 { step } else { diagonal };
        let x = (i64::from(current.x) + sx * distance).clamp(0, i64::from(u32::MAX)) as u32;
        let y = (i64::from(current.y) + sy * distance).clamp(0, i64::from(u32::MAX)) as u32;
        let waypoint = MapPoint::new(x, y);
        if waypoint != current && !candidates.contains(&waypoint) {
            candidates.push(waypoint);
        }
    }
    candidates
}

fn is_blocked_landing(
    pending: &PendingInput,
    landing: MapPoint,
    target: MapPoint,
    anchor: MapPoint,
) -> bool {
    let key = (landing.x, landing.y);
    if pending.blocked_landings.contains(&key) {
        return true;
    }
    landing != target && landing != anchor && pending.stuck_anchors.contains(&key)
}

fn directional_waypoint(anchor: MapPoint, direction: (i64, i64)) -> MapPoint {
    let distance = TRANSFER_MOVE_CLICK_DISTANCE.round() as i64;
    MapPoint::new(
        (i64::from(anchor.x) + direction.0 * distance).max(0) as u32,
        (i64::from(anchor.y) + direction.1 * distance).max(0) as u32,
    )
}

/// 计算下一步移动点：正常沿人物与目标连线前进到约 6 格处；受阻时从未尝试且未落入受阻区域的
/// 方向候选中选择距离目标最近的一个，避免重复点击同一无效方向。
fn next_move_waypoint(
    pending: &mut PendingInput,
    anchor: MapPoint,
    target: MapPoint,
) -> Result<(MapPoint, MoveKind), String> {
    if let (Some(detour_anchor), Some(heading)) =
        (pending.detour_anchor, pending.detour_heading)
    {
        let side_distance = (i64::from(anchor.x) - i64::from(detour_anchor.x)) * heading.0
            + (i64::from(anchor.y) - i64::from(detour_anchor.y)) * heading.1;
        if side_distance < 10 {
            let waypoint = directional_waypoint(anchor, heading);
            let landing = predicted_after_move(anchor, waypoint);
            if waypoint != anchor
                && !pending.tried_waypoints.contains(&(waypoint.x, waypoint.y))
                && !is_blocked_landing(pending, landing, target, anchor)
                && !pending.visited_positions.contains(&(landing.x, landing.y))
            {
                return Ok((waypoint, MoveKind::DetourForward));
            }
        }
        pending.detour_anchor = None;
    }
    if pending.detour_side != 0
        && pending.moves_without_progress >= 8
        && pending.detour_forward_moves < 3
        && let Some(heading) = pending.detour_heading
    {
        let waypoint = directional_waypoint(anchor, heading);
        let landing = predicted_after_move(anchor, waypoint);
        if waypoint != anchor
            && !pending.tried_waypoints.contains(&(waypoint.x, waypoint.y))
            && !is_blocked_landing(pending, landing, target, anchor)
            && !pending.visited_positions.contains(&(landing.x, landing.y))
        {
            return Ok((waypoint, MoveKind::DetourForward));
        }
    }
    let direct = click_waypoint(anchor, target, TRANSFER_MOVE_CLICK_DISTANCE);
    let direct_landing = predicted_after_move(anchor, direct);
    let direct_blocked = direct == anchor
        || pending.tried_waypoints.contains(&(direct.x, direct.y))
        || is_blocked_landing(pending, direct_landing, target, anchor)
        || (pending.moves_without_progress > 0
            && pending
                .visited_positions
                .contains(&(direct_landing.x, direct_landing.y)));
    if !direct_blocked {
        pending.detour_side = 0;
        return Ok((direct, MoveKind::Direct));
    }

    pending.detour_side = 1;
    if pending.detour_heading.is_none() {
        let dx = i64::from(target.x) - i64::from(anchor.x);
        let dy = i64::from(target.y) - i64::from(anchor.y);
        let forward = if dx.abs() >= dy.abs() {
            (dx.signum(), 0)
        } else {
            (0, dy.signum())
        };
        pending.detour_forward = Some(forward);
        pending.detour_heading = Some(if forward.0 != 0 { (0, 1) } else { (1, 0) });
        pending.detour_forward_moves = 0;
    }
    let available = |waypoint: MapPoint| {
        let landing = predicted_after_move(anchor, waypoint);
        waypoint != anchor
            && !pending.tried_waypoints.contains(&(waypoint.x, waypoint.y))
            && !is_blocked_landing(pending, landing, target, anchor)
            && !pending
                .visited_positions
                .contains(&(landing.x, landing.y))
    };
    let candidates = detour_candidates(anchor, target);
    if pending.moves_without_progress >= 8
        && pending.detour_forward_moves >= 3
        && let Some(heading) = pending.detour_heading
    {
        let waypoint = directional_waypoint(anchor, heading);
        if available(waypoint) {
            return Ok((waypoint, MoveKind::DetourForward));
        }
    }
    for candidate in &candidates {
        if available(*candidate) {
            return Ok((*candidate, MoveKind::Detour));
        }
    }
    if let Some(forward) = pending.detour_forward {
        let waypoint = directional_waypoint(anchor, forward);
        if available(waypoint) {
            return Ok((waypoint, MoveKind::DetourForward));
        }
    }
    if let Some(heading) = pending.detour_heading {
        let waypoint = directional_waypoint(anchor, heading);
        if available(waypoint) {
            return Ok((waypoint, MoveKind::Detour));
        }
        let opposite = (-heading.0, -heading.1);
        let waypoint = directional_waypoint(anchor, opposite);
        if available(waypoint) {
            pending.detour_heading = Some(opposite);
            return Ok((waypoint, MoveKind::Detour));
        }
    }
    for candidate in candidates {
        if pending.tried_waypoints.contains(&(candidate.x, candidate.y)) {
            continue;
        }
        let landing = predicted_after_move(anchor, candidate);
        if landing == anchor || is_blocked_landing(pending, landing, target, anchor) {
            continue;
        }
        return Ok((candidate, MoveKind::Detour));
    }
    Err(format!(
        "传送寻路无进展：障碍物各绕行方向均已尝试，人物停在 ({}, {})，目标 ({}, {})",
        anchor.x, anchor.y, target.x, target.y
    ))
}

/// 根据点击方向预测右键一次移动后的落点：沿 8 方向前进 2 个地图格。
fn predicted_after_move(current: MapPoint, waypoint: MapPoint) -> MapPoint {
    let dx = i64::from(waypoint.x) - i64::from(current.x);
    let dy = i64::from(waypoint.y) - i64::from(current.y);
    if dx == 0 && dy == 0 {
        return current;
    }
    let sx = dx.signum();
    let sy = dy.signum();
    let adx = dx.abs();
    let ady = dy.abs();
    let (step_x, step_y) = if adx == 0 {
        (0, sy)
    } else if ady == 0 {
        (sx, 0)
    } else if ady * 2 >= adx && adx * 2 >= ady {
        // 游戏按地图格偏移判定 8 方向，斜向阈值约为两轴 1:2。
        (sx, sy)
    } else if adx > ady {
        (sx, 0)
    } else {
        (0, sy)
    };
    MapPoint::new(
        (i64::from(current.x) + step_x * 2).max(0) as u32,
        (i64::from(current.y) + step_y * 2).max(0) as u32,
    )
}

/// 地图格直线距离。
fn map_distance(from: MapPoint, to: MapPoint) -> f64 {
    let dx = to.x as f64 - from.x as f64;
    let dy = to.y as f64 - from.y as f64;
    (dx * dx + dy * dy).sqrt()
}

/// 仅在终点地图、尚未到目标坐标且识别明确为未挂机时复用终点的固定 UI 按钮。
/// 无法确定按钮或状态时继续原寻路，避免把普通 UI 步骤误当成挂机开关。
fn temporary_grind_screen(
    pending: &PendingInput,
    world: &ExecutionWorld,
    actual: MapPoint,
    target: MapPoint,
) -> Option<ScreenPoint> {
    if pending.is_ui_operation
        || pending.stuck_moves < TEMPORARY_GRIND_STUCK_MOVES
        || pending.temporary_grind_cycles >= MAX_TEMPORARY_GRIND_CYCLES
        || map_distance(actual, target) <= TRANSFER_APPROACH_DISTANCE
    {
        return None;
    }
    let final_stage = world.route.stages.last()?;
    if world.progress.as_ref()?.stage_id != final_stage.id
        || final_stage.map_name.trim().is_empty()
        || pending.stage_map_name.trim() != final_stage.map_name.trim()
    {
        return None;
    }
    let current_map = match world.snapshot.as_ref()?.get(RecognitionItemId::CurrentMap)? {
        super::recognition::RecognitionResult::Text { value } => value,
        _ => return None,
    };
    let normalized = |value: &str| value.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    if normalized(current_map) != normalized(&final_stage.map_name) {
        return None;
    }
    if !matches!(
        world.snapshot.as_ref()?.get(RecognitionItemId::AutoGrind),
        Some(super::recognition::RecognitionResult::Boolean {
            value: super::recognition::BooleanOutcome::False,
        })
    ) {
        return None;
    }
    let eligible = |step: &&crate::plan::Step| {
        step.is_ui_operation
            && step.screen_point.is_some()
            && step.input.as_ref().is_none_or(Vec::is_empty)
    };
    let toggle = final_stage
        .steps
        .iter()
        .filter(eligible)
        .find(|step| step.name.contains("挂机"))
        .or_else(|| {
            let mut buttons = final_stage.steps.iter().filter(eligible);
            let only = buttons.next()?;
            (final_stage.kind == crate::plan::StageKind::Grind && buttons.next().is_none())
                .then_some(only)
        })?;
    Some(resolve_fixed_screen_point(world, toggle.screen_point?))
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    use image::{Rgba, RgbaImage};

    #[test]
    fn retry_recognizes_dialog_already_open_in_same_stage() {
        let mut popup = RgbaImage::from_pixel(640, 480, Rgba([20, 20, 20, 255]));
        for y in 0..180 {
            for x in 0..320 {
                popup.put_pixel(x, y, Rgba([180, 180, 180, 255]));
            }
        }
        let mut animated = popup.clone();
        for y in 280..440 {
            for x in 400..600 {
                animated.put_pixel(x, y, Rgba([240, 240, 240, 255]));
            }
        }
        let stage = StageId("first-floor".into());
        let visible = VisiblePopup {
            stage_id: stage.clone(),
            map_name: "九层妖塔一层".into(),
            signature: FrameSignature::from_image(&popup),
            focus: (0.20, 0.18),
        };
        assert!(visible.matches(&stage, "九层妖塔一层", &FrameSignature::from_image(&animated)));
        assert!(!visible.matches(&stage, "九层妖塔二层", &FrameSignature::from_image(&animated)));
        assert!(!visible.matches(
            &stage,
            "九层妖塔一层",
            &FrameSignature::from_image(&RgbaImage::from_pixel(640, 480, Rgba([20, 20, 20, 255])))
        ));
    }

    fn pending_navigation() -> PendingInput {
        PendingInput {
            click: None,
            events: Vec::new(),
            is_ui_operation: false,
            screen_point: None,
            stage_map_name: String::new(),
            approach_interaction: false,
            map_check_after_stop: false,
            interaction_action_ready_at_ms: None,
            map_wait_started_at: None,
            map_wait_next_poll_ms: None,
            last_move_at_ms: None,
            settle_last_position: None,
            settle_next_poll_ms: None,
            settle_origin_polls: 0,
            last_verified_position: None,
            last_verified_move_clicks: 0,
            position_recovery: None,
            last_click_from: None,
            last_click_kind: None,
            last_click_predicted: None,
            detour_side: 0,
            detour_anchor: None,
            detour_heading: None,
            detour_forward: None,
            detour_forward_moves: 0,
            tried_waypoints: Vec::new(),
            blocked_landings: Vec::new(),
            stuck_anchors: Vec::new(),
            visited_positions: Vec::new(),
            loop_moves: 0,
            move_clicks: 0,
            stuck_moves: 0,
            temporary_grind: None,
            temporary_grind_cycles: 0,
            best_target_distance: None,
            moves_without_progress: 0,
            moves_away_from_target: 0,
            rejected_away_position: None,
            rejected_away_moves: 0,
        }
    }

    #[test]
    fn bounced_direct_click_follows_wall_before_retrying_target() {
        let mut pending = pending_navigation();
        let target = MapPoint::new(207, 161);
        let from = MapPoint::new(128, 148);
        let initial_waypoint = MapPoint::new(133, 149);
        pending.last_click_from = Some(from);
        pending.last_click_kind = Some(MoveKind::Direct);
        pending.last_click_predicted = Some(predicted_after_move(from, initial_waypoint));
        push_unique_point(&mut pending.tried_waypoints, initial_waypoint);

        let mut actual = MapPoint::new(127, 149);
        resolve_obstacle(&mut pending, actual, target).unwrap();
        for _ in 0..6 {
            let (waypoint, kind) = next_move_waypoint(&mut pending, actual, target).unwrap();
            assert_eq!(kind, MoveKind::DetourForward);
            assert_eq!(waypoint.x, actual.x);
            assert!(waypoint.y < actual.y, "被弹向南侧后应沿北侧绕障");
            let next = predicted_after_move(actual, waypoint);
            pending.last_click_from = Some(actual);
            pending.last_click_kind = Some(kind);
            pending.last_click_predicted = Some(next);
            push_unique_point(&mut pending.tried_waypoints, waypoint);
            actual = next;
            resolve_obstacle(&mut pending, actual, target).unwrap();
        }
        let (_, kind) = next_move_waypoint(&mut pending, actual, target).unwrap();
        assert_eq!(kind, MoveKind::Direct, "绕过障碍后才重试朝目标直行");
    }

    #[test]
    fn bounced_wall_route_reaches_target_without_repeated_backtracking() {
        let mut pending = pending_navigation();
        let target = MapPoint::new(207, 161);
        let mut position = MapPoint::new(119, 150);
        for _ in 0..80 {
            if map_distance(position, target) <= TRANSFER_APPROACH_DISTANCE {
                return;
            }
            let (waypoint, kind) = next_move_waypoint(&mut pending, position, target).unwrap();
            let predicted = predicted_after_move(position, waypoint);
            let bounced = (130..=150).contains(&predicted.x)
                && (135..=155).contains(&predicted.y);
            let actual = if bounced {
                MapPoint::new(position.x.saturating_sub(1), position.y + 1)
            } else {
                predicted
            };
            pending.last_click_from = Some(position);
            pending.last_click_kind = Some(kind);
            pending.last_click_predicted = Some(predicted);
            push_unique_point(&mut pending.tried_waypoints, waypoint);
            pending.move_clicks += 1;
            position = actual;
            resolve_obstacle(&mut pending, position, target).unwrap();
        }
        panic!("failed to cross bouncing wall: ({}, {})", position.x, position.y);
    }

    #[test]
    fn breaks_out_of_revisited_obstacle_loop() {
        let mut pending = pending_navigation();
        let target = MapPoint::new(126, 168);
        let mut position = MapPoint::new(157, 158);
        for _ in 0..40 {
            let (waypoint, kind) = next_move_waypoint(&mut pending, position, target).unwrap();
            let predicted = predicted_after_move(position, waypoint);
            let old = position;
            // 现场日志中的三点往返：向目标点击会被障碍挤到相邻格，
            // 必须改向北侧绕开，不能每次小幅移动后重试原方向。
            position = if position.y <= 154 {
                predicted
            } else if waypoint.y + 1 < position.y {
                MapPoint::new(position.x, position.y - 2)
            } else if waypoint.y > position.y + 2 {
                MapPoint::new(158, 159)
            } else if position == MapPoint::new(157, 157) {
                MapPoint::new(157, 158)
            } else if position == MapPoint::new(158, 159) {
                MapPoint::new(157, 158)
            } else {
                MapPoint::new(157, 157)
            };
            pending.last_click_from = Some(old);
            pending.last_click_kind = Some(kind);
            pending.last_click_predicted = Some(predicted);
            push_unique_point(&mut pending.tried_waypoints, waypoint);
            resolve_obstacle(&mut pending, position, target).unwrap();
            if position.y <= 154 {
                return;
            }
        }
        panic!("did not leave observed loop: ({}, {})", position.x, position.y);
    }

    #[test]
    fn navigates_around_a_long_wall_without_repeating_positions() {
        let mut pending = pending_navigation();
        let target = MapPoint::new(2, 10);
        let mut position = MapPoint::new(16, 10);
        for _ in 0..160 {
            if map_distance(position, target) <= TRANSFER_APPROACH_DISTANCE {
                return;
            }
            let (waypoint, kind) = next_move_waypoint(&mut pending, position, target).unwrap();
            let predicted = predicted_after_move(position, waypoint);
            let blocked = (8..=10).contains(&predicted.x) && predicted.y <= 24;
            pending.last_click_from = Some(position);
            pending.last_click_kind = Some(kind);
            pending.last_click_predicted = Some(predicted);
            pending.move_clicks += 1;
            if !blocked {
                position = predicted;
            }
            resolve_obstacle(&mut pending, position, target).unwrap();
        }
        panic!("did not reach target: ({}, {})", position.x, position.y);
    }
}

/// 沿人物 → 目标方向前进指定格数的中间点；目标更近时停在目标处。
fn approach_waypoint(current: MapPoint, target: MapPoint, step: f64) -> MapPoint {
    let dx = target.x as f64 - current.x as f64;
    let dy = target.y as f64 - current.y as f64;
    let len = (dx * dx + dy * dy).sqrt();
    if len <= step || len == 0.0 {
        return target;
    }
    nearest_step_point(
        current,
        current.x as f64 + dx / len * step,
        current.y as f64 + dy / len * step,
        step,
    )
}

/// 沿人物 → 目标方向取指定距离的寻路点击点；即使目标更近也保持点击距离，
/// 避免右键点击点落到目标点上（点击过近时游戏可能不移动或误触目标）。
fn click_waypoint(current: MapPoint, target: MapPoint, step: f64) -> MapPoint {
    let dx = target.x as f64 - current.x as f64;
    let dy = target.y as f64 - current.y as f64;
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        return target;
    }
    nearest_step_point(
        current,
        current.x as f64 + dx / len * step,
        current.y as f64 + dy / len * step,
        step,
    )
}

/// 在不超过 `max_step` 的相邻格点中找最接近理想坐标的点，确保每次点击不超过目标距离。
fn nearest_step_point(current: MapPoint, ideal_x: f64, ideal_y: f64, max_step: f64) -> MapPoint {
    let base_x = ideal_x.round() as i64;
    let base_y = ideal_y.round() as i64;
    let mut best = current;
    let mut best_error = f64::INFINITY;
    for offset_x in -1..=1 {
        for offset_y in -1..=1 {
            let x = base_x + offset_x;
            let y = base_y + offset_y;
            if x < 0 || y < 0 || x > i64::from(u32::MAX) || y > i64::from(u32::MAX) {
                continue;
            }
            let candidate = MapPoint::new(x as u32, y as u32);
            if map_distance(current, candidate) > max_step + 1e-6 {
                continue;
            }
            let error = ((candidate.x as f64 - ideal_x).powi(2)
                + (candidate.y as f64 - ideal_y).powi(2))
            .sqrt();
            if error < best_error {
                best_error = error;
                best = candidate;
            }
        }
    }
    best
}

/// 把地图格点击目标投影为屏幕坐标（人物坐标来自最近一次快照或估算位置）。
fn resolve_screen_point(world: &ExecutionWorld, target: MapPoint) -> Result<ScreenPoint, String> {
    let player = world.player_anchor()?;
    resolve_screen_point_from(world, player, target)
}

/// 地图目标投影：若录制时保存了精确屏幕点，则按录制锚点还原录制像素偏移，
/// 避免地图格取整造成的点击位置偏差；否则回退到地图坐标投影。
fn resolve_step_screen_point(
    world: &ExecutionWorld,
    target: MapPoint,
    screen_point: Option<Point>,
) -> Result<ScreenPoint, String> {
    let player = world.player_anchor()?;
    resolve_step_screen_point_from(world, player, target, screen_point)
}

fn resolve_step_screen_point_from(
    world: &ExecutionWorld,
    player: MapPoint,
    target: MapPoint,
    screen_point: Option<Point>,
) -> Result<ScreenPoint, String> {
    let Some(screen) = screen_point else {
        return resolve_screen_point_from(world, player, target);
    };
    let mapper = CoordinateMapper::default();
    let layout = mapper.layout();
    let origin_x = i64::from(layout.anchor_x) + i64::from(layout.tile_width);
    let origin_y = i64::from(layout.anchor_y) + i64::from(layout.tile_height);
    let tile_width = f64::from(layout.tile_width.max(1));
    let tile_height = f64::from(layout.tile_height.max(1));
    let recording_anchor = MapPoint::new(
        (f64::from(target.x)
            - (f64::from(screen.x) - origin_x as f64) / tile_width)
            .round()
            .max(0.0) as u32,
        (f64::from(target.y)
            - (f64::from(screen.y) - origin_y as f64) / tile_height)
            .round()
            .max(0.0) as u32,
    );
    let dx = i64::from(recording_anchor.x) - i64::from(player.x);
    let dy = i64::from(recording_anchor.y) - i64::from(player.y);
    let internal = InternalPoint::new(
        i64::from(screen.x) + dx * i64::from(layout.tile_width),
        i64::from(screen.y) + dy * i64::from(layout.tile_height),
    );
    let context = ViewContext::new(
        player,
        world.view.width,
        world.view.height,
        world.view.origin_x,
        world.view.origin_y,
    );
    Ok(mapper.internal_to_screen(internal, context))
}

/// 把 UI 操作录制时保存的固定屏幕内部坐标换算为桌面屏幕坐标。
fn resolve_fixed_screen_point(world: &ExecutionWorld, point: Point) -> ScreenPoint {
    let mapper = CoordinateMapper::default();
    let context = ViewContext::new(
        MapPoint::new(0, 0),
        world.view.width,
        world.view.height,
        world.view.origin_x,
        world.view.origin_y,
    );
    mapper.internal_to_screen(
        InternalPoint::new(i64::from(point.x), i64::from(point.y)),
        context,
    )
}

fn resolve_screen_point_from(
    world: &ExecutionWorld,
    player: MapPoint,
    target: MapPoint,
) -> Result<ScreenPoint, String> {
    let view = world.view;
    let context = ViewContext::new(
        player,
        view.width,
        view.height,
        view.origin_x,
        view.origin_y,
    );
    CoordinateMapper::default()
        .map_to_screen(context, target)
        .map_err(|error| error.to_string())
}

/// 注入一次点击与键鼠事件序列；遇到第一个错误即停止。
///
/// - 只有坐标录制、没有录入键鼠：默认在坐标处左键点击；
/// - 同时录入了键鼠：先把鼠标移到坐标（不默认点击），再回放录制的键鼠事件；
/// - 只有键鼠录入：直接回放事件。
fn inject_input(
    input: &dyn InputDriver,
    instance_id: &InstanceId,
    click: Option<ScreenPoint>,
    events: &[InputEvent],
    transfer_click: bool,
) -> Result<(), String> {
    if let Some(point) = click {
        if events.is_empty() {
            logging::debug(
                Some(instance_id),
                format!("执行左键点击：point={point:?}"),
            );
            if transfer_click {
                input.transfer_click(point)?;
            } else {
                input.click(point)?;
            }
        } else {
            logging::debug(
                Some(instance_id),
                format!("移动鼠标到点击坐标：point={point:?}"),
            );
            input.move_pointer(point)?;
        }
    }
    for event in events {
        match event {
            InputEvent::Key { key, pressed } => {
                logging::debug(
                    Some(instance_id),
                    format!("回放键盘事件：key={key} pressed={pressed}"),
                );
                input.key(key, *pressed)?;
            }
            InputEvent::MouseButton { button, pressed } => {
                logging::debug(
                    Some(instance_id),
                    format!("回放鼠标按键事件：button={button:?} pressed={pressed}"),
                );
                input.mouse_button(*button, *pressed)?;
            }
        }
    }
    Ok(())
}
