//! 执行驱动：消费决策层命令，独占租约 / 输入 / 识别资源并把结果写回世界。
//!
//! 决策层（行为树）只输出 [`RuntimeCommand`]；本模块在 tick 之外执行命令：
//! 识别命令同步取快照并写回世界；输入命令解析坐标、申请步骤级前台租约、
//! 注入键鼠、释放租约，然后把 [`ExecutionFeedback`] 写回世界。

use std::sync::{Arc, Mutex};

use legend_coords::{CoordinateMapper, InternalPoint, MapPoint, ScreenPoint, ViewContext};

use crate::plan::{InputEvent, Point, RecognitionItemId, TemplateId};

use super::command::{ExecutionFeedback, RuntimeCommand};
use super::instance::InstanceId;
use super::recognition::Snapshot;
use super::recognizer::SnapshotRecognizer;
use super::scheduler::{ForegroundScheduler, LeaseDecision, LeaseRequest, LeaseStep};
use super::world::{ExecutionWorld, snapshot_position};

/// 默认步骤级租约上限（毫秒）。
pub const DEFAULT_LEASE_DURATION_MS: i64 = 5_000;

/// 传送环节：目标距离大于该值（地图格）时先自动寻路靠近，进入 4 格后执行原步骤动作。
pub const TRANSFER_APPROACH_DISTANCE: f64 = 4.0;
/// 后接弹窗 UI 操作的交互步骤需要更靠近目标（NPC/传送阵交互距离），避免点击落空。
pub const TRANSFER_INTERACTION_APPROACH_DISTANCE: f64 = 2.0;
/// 当前游戏每次右键点击只移动 2 个地图格。
pub const TRANSFER_STEP_TILES: f64 = 2.0;
/// 右键移动后的初始等待时间（毫秒），之后开始轮询人物是否停稳。
pub const TRANSFER_MOVE_INTERVAL_MS: i64 = 240;
/// 轮询人物是否停稳的间隔（毫秒）；两次相同坐标至少间隔该时长确认停稳。
pub const TRANSFER_SETTLE_POLL_MS: i64 = 180;
/// 人物停稳等待上限（毫秒）；超时后按推算位置继续，避免识别失败时卡死。
pub const TRANSFER_SETTLE_TIMEOUT_MS: i64 = 1_100;
/// 连续多次识别仍停在移动前位置时，视为被阻挡（而非仍在移动）。
pub const TRANSFER_SETTLE_STUCK_POLLS: u32 = 4;
/// 人物坐标识别失败时最多随机移动几次以刷新识别。
pub const MAX_RANDOM_RECOVERY_MOVES: u32 = 16;
/// 上一步动作可能触发角色移动后，下一步动作前等待停稳的确认时长（毫秒）
/// 与上限（毫秒）；确保角色走位动画和传送弹窗已完成。
pub const ACTION_STOP_CONFIRM_MS: i64 = 600;
/// 上一步动作后等待停稳的超时上限（毫秒）。
pub const ACTION_STOP_TIMEOUT_MS: i64 = 5_000;
/// 右键移动后，在执行步骤动作（点击/键鼠）前至少等待的时间（毫秒），
/// 确保人物完成 2 格移动动画并真正停稳。
pub const MOVEMENT_ACTION_READY_MS: i64 = 1_000;
/// 单个传送步骤内最多右键寻路次数，覆盖跨地图长距离（每次仅移动 2 格）。
pub const MAX_TRANSFER_MOVE_CLICKS: usize = 512;
/// 人物连续多次未移动（原地不动）后判定寻路被卡住。
pub const MAX_TRANSFER_STUCK_MOVES: u32 = 6;
/// 人物连续多次移动却始终未更接近目标后判定寻路异常。
pub const MAX_TRANSFER_NO_PROGRESS_MOVES: u32 = 12;
/// 传送寻路进度日志的输出间隔（按移动次数）。
pub const TRANSFER_PROGRESS_LOG_EVERY: usize = 10;
/// 传送寻路期间单次观测允许的最大坐标跳变（地图格）。
/// 每次移动最多 2 格，超过该值的 OCR 读数视为误读，继续按推算位置移动。
pub const TRANSFER_MAX_OBSERVATION_JUMP_TILES: f64 = 4.0;
/// 点击触发切图后等待新地图识别生效的最长时间（毫秒）。
pub const STAGE_MAP_WAIT_TIMEOUT_MS: i64 = 5_000;
/// 等待切图期间重新识别当前地图的轮询间隔（毫秒）。
pub const STAGE_MAP_WAIT_POLL_MS: i64 = 250;

/// 输入注入抽象：坐标点击与键鼠事件。
///
/// 真实实现由平台输入注入提供；测试使用记录型 mock。
pub trait InputDriver: Send + Sync {
    /// 在桌面屏幕坐标处左键单击。
    fn click(&self, point: ScreenPoint) -> Result<(), String>;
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
    pub recognizer: Box<dyn SnapshotRecognizer>,
    /// 步骤级租约上限（毫秒）。
    pub lease_duration_ms: i64,
    /// 可选的前台窗口保护。
    pub foreground: Option<Box<dyn ForegroundGuard>>,
}

impl ExecutionServices {
    /// 用输入驱动、识别来源与租约上限构造共享资源。
    pub fn new(
        input: impl InputDriver + 'static,
        recognizer: impl SnapshotRecognizer + 'static,
        lease_duration_ms: i64,
    ) -> Self {
        Self {
            scheduler: Mutex::new(ForegroundScheduler::new()),
            input: Box::new(input),
            recognizer: Box::new(recognizer),
            lease_duration_ms,
            foreground: None,
        }
    }

    /// 挂载前台窗口保护。
    pub fn with_foreground_guard(mut self, guard: impl ForegroundGuard + 'static) -> Self {
        self.foreground = Some(Box::new(guard));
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
    map_wait_started_at: Option<i64>,
    map_wait_next_poll_ms: Option<i64>,
    last_move_at_ms: Option<i64>,
    last_movement_click_at_ms: Option<i64>,
    settle_last_position: Option<MapPoint>,
    settle_next_poll_ms: Option<i64>,
    settle_origin_polls: u32,
    position_recovery: Option<PositionRecovery>,
    last_click_from: Option<MapPoint>,
    last_click_kind: Option<MoveKind>,
    detour_side: i8,
    tried_detour_sides: u8,
    move_clicks: usize,
    stuck_moves: u32,
    best_target_distance: Option<f64>,
    moves_without_progress: u32,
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
}

enum ActionPlan {
    Wait,
    Execute(PendingAction),
}

enum PendingAction {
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

/// 每实例一个的执行驱动：持有共享资源与待执行输入批次。
pub struct ExecutionDriver {
    services: Arc<ExecutionServices>,
    pending_input: Option<PendingInput>,
    await_stop: Option<StopWait>,
    allow_position_jump: bool,
    position_jump_candidate: Option<MapPoint>,
    retry_position_before_recovery: bool,
    map_transition_pending: bool,
    random_state: u64,
}

impl ExecutionDriver {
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
            retry_position_before_recovery: false,
            map_transition_pending: false,
            random_state,
        }
    }

    /// 看门狗检查：过期租约强制释放并转交给等待队首。
    pub fn expire_lease(&self, now_ms: i64) -> Option<LeaseStep> {
        self.services
            .scheduler
            .lock()
            .ok()
            .and_then(|mut scheduler| scheduler.tick(now_ms))
    }

    /// 推进挂起的输入批次：租约可用时注入并释放，否则保持等待。
    /// 返回本次是否推进了执行（产生反馈或完成输入）。
    pub fn advance(&mut self, world: &mut ExecutionWorld, now_ms: i64) -> bool {
        self.run_pending_input(world, now_ms)
    }

    /// 消费决策层本帧发出的命令；返回是否立即推进了执行。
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
                    self.execute_recognize(world, &template_id, &items, now_ms);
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
                        map_wait_started_at: None,
                        map_wait_next_poll_ms: None,
                        last_move_at_ms: None,
                        last_movement_click_at_ms: None,
                        settle_last_position: None,
                        settle_next_poll_ms: None,
                        settle_origin_polls: 0,
                        position_recovery: None,
                        last_click_from: None,
                        last_click_kind: None,
                        detour_side: 0,
                        tried_detour_sides: 0,
                        move_clicks: 0,
                        stuck_moves: 0,
                        best_target_distance: None,
                        moves_without_progress: 0,
                    });
                    progressed |= self.run_pending_input(world, now_ms);
                }
            }
        }
        progressed
    }

    /// 取消挂起批次与实例的排队 / 持有租约（停止或冻结时调用）。
    pub fn cancel(&mut self, instance_id: &InstanceId, now_ms: i64) {
        self.pending_input = None;
        self.allow_position_jump = false;
        self.position_jump_candidate = None;
        self.retry_position_before_recovery = false;
        self.map_transition_pending = false;
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(instance_id, now_ms);
        }
    }

    /// 恢复检查点后，首次动作前若快照缺少人物坐标，先单点重新识别再决定是否随机移动。
    pub fn request_recovery_position_check(&mut self) {
        self.retry_position_before_recovery = true;
    }

    /// 暂停执行：取消实例的排队 / 持有租约，但保留挂起输入批次供解冻后继续。
    pub fn suspend(&mut self, instance_id: &InstanceId, now_ms: i64) {
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(instance_id, now_ms);
        }
    }

    /// HUD 低频刷新：按模板批量识别识别项，返回新快照但不改写决策层的执行世界。
    pub fn recognize_hud(
        &mut self,
        world: &mut ExecutionWorld,
        template_id: &TemplateId,
        now_ms: i64,
    ) -> Snapshot {
        let ExecutionWorld {
            plan,
            recognition,
            window_handle,
            window_fingerprint,
            ..
        } = world;
        self.services.recognizer.snapshot(
            plan.as_ref(),
            template_id,
            &crate::plan::RECOGNITION_ITEMS,
            window_handle,
            window_fingerprint,
            recognition,
            now_ms,
        )
    }

    /// 执行识别命令：按模板批量识别并把快照写入执行世界。
    fn execute_recognize(
        &self,
        world: &mut ExecutionWorld,
        template_id: &TemplateId,
        items: &[RecognitionItemId],
        now_ms: i64,
    ) {
        self.recognize_into_world(world, template_id, items, now_ms);
        world.set_feedback(ExecutionFeedback::SnapshotReady);
    }

    /// 批量识别并写入执行世界，但不产生执行反馈。
    fn recognize_into_world(
        &self,
        world: &mut ExecutionWorld,
        template_id: &TemplateId,
        items: &[RecognitionItemId],
        now_ms: i64,
    ) {
        let snapshot = {
            let ExecutionWorld {
                plan,
                recognition,
                window_handle,
                window_fingerprint,
                ..
            } = world;
            self.services.recognizer.snapshot(
                plan.as_ref(),
                template_id,
                items,
                window_handle,
                window_fingerprint,
                recognition,
                now_ms,
            )
        };
        world.active_template_id = Some(template_id.clone());
        world.ingest_snapshot(snapshot);
    }

    /// 停稳等待结束后重新识别决策快照，确保下一步使用点击/传送后的最新地图与坐标。
    pub(super) fn refresh_decision_snapshot(&self, world: &mut ExecutionWorld, now_ms: i64) {
        let template_id = world.active_template_id.clone().or_else(|| {
            world
                .plan
                .default_template()
                .map(|template| template.id.clone())
        });
        let Some(template_id) = template_id else {
            return;
        };
        self.recognize_into_world(
            world,
            &template_id,
            &crate::plan::RECOGNITION_ITEMS,
            now_ms,
        );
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
                world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                return true;
            }
        };
        // 已确认角色处于自动挂机状态时不再接管键鼠：不移动、不点击、不按键。
        if world.is_auto_grinding() {
            self.pending_input = Some(pending);
            return false;
        }

        let lease = self.acquire_lease(world, now_ms);
        match lease {
            LeaseOutcome::Acquired => {}
            LeaseOutcome::Queued => {
                self.pending_input = Some(pending);
                return false;
            }
            LeaseOutcome::Failed(reason) => {
                world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                return true;
            }
        }

        let foreground = self.services.foreground.as_ref().map_or(Ok(()), |guard| {
            guard
                .ensure_input_allowed(&world.window_handle)
                .and_then(|()| guard.ensure_foreground(&world.window_handle))
        });
        let result = match foreground {
            Ok(()) => match &action {
                PendingAction::RightClick {
                    screen,
                    target_marker,
                    ..
                } => {
                    if let Some(target_point) = target_marker {
                        self.services.input.mark_target(*target_point);
                    }
                    self.services.input.transfer_move_click(*screen)
                }
                PendingAction::RandomMove { screen } => {
                    self.services.input.transfer_move_click(*screen)
                }
                PendingAction::Standard {
                    click,
                    target_marker,
                    ..
                } => {
                    if let Some(target_point) = target_marker {
                        self.services.input.mark_target(*target_point);
                    }
                    inject_input(self.services.input.as_ref(), *click, &pending.events)
                }
            },
            Err(reason) => Err(reason),
        };
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            let _ = scheduler.release(&world.instance_id, now_ms);
        }

        match action {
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
                pending.last_movement_click_at_ms = Some(now_ms);
                pending.settle_last_position = None;
                pending.settle_next_poll_ms = None;
                pending.settle_origin_polls = 0;
                pending.last_click_from = Some(origin);
                pending.last_click_kind = Some(kind);
                pending.move_clicks += 1;
                self.allow_position_jump = false;
                self.position_jump_candidate = None;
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
                pending.last_movement_click_at_ms = Some(now_ms);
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
                let input_ok = result.is_ok();
                if input_ok && await_stop_after {
                    self.await_stop = Some(StopWait {
                        started_at_ms: now_ms,
                        last_position: None,
                        same_since_ms: None,
                        next_poll_ms: None,
                    });
                }
                if input_ok {
                    // 步骤点击可能触发传送/切换地图，允许随后确认到的大坐标跳变。
                    self.allow_position_jump = true;
                    self.position_jump_candidate = None;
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
            self.refresh_decision_snapshot(world, now_ms);
        }
        if let Some(action) = self.check_stage_map(pending, world, now_ms, awaited_stop)? {
            return Ok(action);
        }
        let uses_fixed_screen_point = pending.is_ui_operation && pending.screen_point.is_some();
        let mut should_recover = !uses_fixed_screen_point
            && pending.click.is_some()
            && !world.is_auto_grinding()
            && (pending.position_recovery.is_some()
                || (!world.position_recognized && world.estimated_position.is_none()));
        if should_recover
            && pending.position_recovery.is_none()
            && self.retry_position_before_recovery
        {
            self.retry_position_before_recovery = false;
            if self.observe_position(world, now_ms).is_some() {
                should_recover = false;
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
                let observed = self.observe_position(world, now_ms);
                if observed.is_some() {
                    // 目标地图坐标固定；人物移动导致镜头变化时，按最新位置重新投影目标标记。
                    self.mark_transfer_target(world, target);
                }
                if observed.is_none() {
                    // 人物坐标识别失败：已有位置估算与目标时，按推算方向继续移动直到重新识别。
                    pending.last_move_at_ms = None;
                    pending.settle_last_position = None;
                    pending.settle_next_poll_ms = None;
                    pending.settle_origin_polls = 0;
                } else {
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
                            resolve_obstacle(pending, actual, target)?;
                        }
                        pending.last_move_at_ms = None;
                        pending.settle_last_position = None;
                        pending.settle_next_poll_ms = None;
                        pending.settle_origin_polls = 0;
                    } else if elapsed >= TRANSFER_SETTLE_TIMEOUT_MS {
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
            let approach_distance = if pending.approach_interaction {
                TRANSFER_INTERACTION_APPROACH_DISTANCE
            } else {
                TRANSFER_APPROACH_DISTANCE
            };
            if distance > approach_distance || !world.position_recognized {
                if pending.move_clicks >= MAX_TRANSFER_MOVE_CLICKS {
                    return Err(format!(
                        "传送寻路步数过多，已停止：当前位置 ({}, {})，目标 ({}, {})",
                        anchor.x, anchor.y, target.x, target.y
                    ));
                }
                let (waypoint, kind) = if distance > approach_distance {
                    next_move_waypoint(pending, anchor, target)
                } else if anchor != target {
                    (
                        approach_waypoint(anchor, target, TRANSFER_STEP_TILES),
                        MoveKind::Direct,
                    )
                } else {
                    let (dx, dy) = self.next_random_direction();
                    let waypoint = MapPoint::new(
                        (i64::from(anchor.x) + i64::from(dx) * 2).max(0) as u32,
                        (i64::from(anchor.y) + i64::from(dy) * 2).max(0) as u32,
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
            if let Some(last_move) = pending.last_movement_click_at_ms
                && now_ms.saturating_sub(last_move) < MOVEMENT_ACTION_READY_MS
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
            self.map_transition_pending = false;
            return Ok(None);
        }
        let waiting = pending.map_wait_started_at.is_some();
        if !awaited_stop && !waiting && !self.map_transition_pending {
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
        if waiting {
            self.refresh_decision_snapshot(world, now_ms);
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
            return Ok(None);
        };
        let normalize = |value: &str| {
            value
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect::<String>()
        };
        if normalize(&current) == normalize(required) {
            pending.map_wait_started_at = None;
            pending.map_wait_next_poll_ms = None;
            self.map_transition_pending = false;
            return Ok(None);
        }
        if pending.map_wait_started_at.is_none() {
            if !awaited_stop && !self.map_transition_pending {
                return Ok(None);
            }
            pending.map_wait_started_at = Some(now_ms);
            pending.map_wait_next_poll_ms = Some(now_ms.saturating_add(STAGE_MAP_WAIT_POLL_MS));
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
        match self.observe_position(world, now_ms) {
            Some(actual) => {
                if wait.last_position == Some(actual) {
                    let same_since = wait.same_since_ms.unwrap_or(now_ms);
                    if now_ms.saturating_sub(same_since) >= ACTION_STOP_CONFIRM_MS {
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
            None if elapsed >= ACTION_STOP_TIMEOUT_MS => {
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
            None => {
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
            || world.is_auto_grinding()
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
            let observed = self.observe_position(world, now_ms);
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

    /// 以人物屏幕锚点为中心随机选一个方向，偏移 3 个地图格生成右键移动点。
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
        let step_tiles = 3i64;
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
                    return LeaseOutcome::Acquired;
                }
                if scheduler.is_queued(instance_id) {
                    return LeaseOutcome::Queued;
                }
                match scheduler.request(
                    LeaseRequest::normal(instance_id.clone(), self.services.lease_duration_ms),
                    now_ms,
                ) {
                    Ok(LeaseDecision::Granted(_)) => LeaseOutcome::Acquired,
                    Ok(LeaseDecision::Queued) => LeaseOutcome::Queued,
                    Err(error) => LeaseOutcome::Failed(error.to_string()),
                }
            }
            Err(_) => LeaseOutcome::Failed("调度器不可用".to_string()),
        }
    }

    /// 传送寻路期间刷新人物坐标；识别失败返回 `None`，由调用方沿用估算位置。
    fn observe_position(&mut self, world: &mut ExecutionWorld, now_ms: i64) -> Option<MapPoint> {
        let Some(template_id) = world.active_template_id.clone() else {
            world.position_recognized = false;
            return None;
        };
        // 使用独立的识别历史，避免模板配置「沿用上次有效值」时把旧坐标误当成当前真实位置。
        let mut history = super::recognition::RecognitionHistory::default();
        let snapshot = {
            let ExecutionWorld {
                plan,
                window_handle,
                window_fingerprint,
                ..
            } = world;
            self.services.recognizer.snapshot(
                plan.as_ref(),
                &template_id,
                &[RecognitionItemId::CharacterPosition],
                window_handle,
                window_fingerprint,
                &mut history,
                now_ms,
            )
        };
        let Some(position) = snapshot_position(&snapshot) else {
            world.position_recognized = false;
            return None;
        };
        if let Ok(baseline) = world.player_anchor()
            && map_distance(baseline, position) > TRANSFER_MAX_OBSERVATION_JUMP_TILES
        {
            // 单次移动最多 2 格；跳变过大通常是 OCR 误读，忽略并保留推算位置。
            // 但步骤点击可能导致传送/切换地图：连续两次识别到同一新坐标时确认为真实位置。
            if self.allow_position_jump {
                if self.position_jump_candidate == Some(position) {
                    self.position_jump_candidate = None;
                    self.allow_position_jump = false;
                    world.update_estimated_position(position);
                    world.position_recognized = true;
                    return Some(position);
                }
                self.position_jump_candidate = Some(position);
            } else {
                self.position_jump_candidate = None;
            }
            world.position_recognized = false;
            return None;
        }
        self.position_jump_candidate = None;
        world.update_estimated_position(position);
        world.position_recognized = true;
        Some(position)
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
fn resolve_obstacle(
    pending: &mut PendingInput,
    actual: MapPoint,
    target: MapPoint,
) -> Result<(), String> {
    let after = map_distance(actual, target);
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
    let kind = pending.last_click_kind.take().unwrap_or(MoveKind::Direct);
    let moved = map_distance(from, actual) > 0.5;
    if moved {
        pending.stuck_moves = 0;
    } else {
        pending.stuck_moves = pending.stuck_moves.saturating_add(1);
        if pending.stuck_moves >= MAX_TRANSFER_STUCK_MOVES {
            return Err(format!(
                "传送寻路无进展，人物停在 ({}, {})，目标 ({}, {})",
                actual.x, actual.y, target.x, target.y
            ));
        }
    }
    match kind {
        MoveKind::Direct => {
            let before = map_distance(from, target);
            if moved && after <= before - 0.5 {
                // 直行成功接近目标，说明已绕过当前障碍，清除绕障记忆。
                pending.detour_side = 0;
                pending.tried_detour_sides = 0;
            } else if let Some(side) =
                next_untried_detour_side(pending.tried_detour_sides)
            {
                pending.detour_side = side;
            } else {
                return Err(format!(
                    "传送寻路无进展：障碍物各绕行方向均已尝试，人物停在 ({}, {})，目标 ({}, {})",
                    actual.x, actual.y, target.x, target.y
                ));
            }
        }
        MoveKind::Detour => {
            let side = pending.detour_side;
            if moved {
                // 侧移成功说明该方向可走，不应记为“不能走”；先尝试直行，
                // 若仍受阻会继续沿用同一侧方向绕行，避免反向跳回上一坐标。
                pending.detour_side = 0;
            } else {
                pending.tried_detour_sides |= detour_side_bit(side);
                if let Some(next) =
                    next_untried_detour_side(pending.tried_detour_sides)
                {
                    pending.detour_side = next;
                } else {
                    return Err(format!(
                        "传送寻路无进展：障碍物各绕行方向均已尝试，人物停在 ({}, {})，目标 ({}, {})",
                        actual.x, actual.y, target.x, target.y
                    ));
                }
            }
        }
    }
    Ok(())
}

/// 绕障方向记录：1 / -1 / 2 / -2 分别对应一个位。
fn detour_side_bit(side: i8) -> u8 {
    match side {
        1 => 0b0001,
        -1 => 0b0010,
        2 => 0b0100,
        -2 => 0b1000,
        _ => 0,
    }
}

/// 当前障碍尚未尝试过的下一个绕行方向：垂直正向 → 垂直反向 → 主轴 → 次轴。
fn next_untried_detour_side(tried: u8) -> Option<i8> {
    [1i8, -1, 2, -2]
        .into_iter()
        .find(|side| tried & detour_side_bit(*side) == 0)
}

/// 侧移候选顺序：垂直正向 → 垂直反向 → 沿目标主轴 → 沿目标次轴，循环尝试。
fn next_detour_side(side: i8) -> i8 {
    match side {
        1 => -1,
        -1 => 2,
        2 => -2,
        _ => 1,
    }
}

/// 计算下一步移动点：正常朝目标走 2 格；被阻挡时依次尝试垂直侧移与轴向绕行。
fn next_move_waypoint(
    pending: &mut PendingInput,
    anchor: MapPoint,
    target: MapPoint,
) -> (MapPoint, MoveKind) {
    if pending.detour_side == 0 {
        return (
            approach_waypoint(anchor, target, TRANSFER_STEP_TILES),
            MoveKind::Direct,
        );
    }
    let mut side = pending.detour_side;
    for _ in 0..4 {
        let waypoint = detour_waypoint(anchor, target, side, TRANSFER_STEP_TILES);
        if waypoint != anchor {
            pending.detour_side = side;
            return (waypoint, MoveKind::Detour);
        }
        side = next_detour_side(side);
    }
    (anchor, MoveKind::Detour)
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
    } else {
        // 按屏幕方向（横向 72px、纵向 48px）判断 8 方向中的横向/纵向/斜向。
        let screen_x = adx * 3;
        let screen_y = ady * 2;
        if screen_y * 5 <= screen_x * 2 {
            (sx, 0)
        } else if screen_x * 5 <= screen_y * 2 {
            (0, sy)
        } else {
            (sx, sy)
        }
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

/// 沿人物 → 目标方向前进指定格数的中间点。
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

/// 绕行中间点：side = ±1 为垂直于目标方向的侧移，±2 为沿目标主/次轴的移动。
fn detour_waypoint(current: MapPoint, target: MapPoint, side: i8, step: f64) -> MapPoint {
    match side {
        2 => axis_detour_waypoint(current, target, true, step),
        -2 => axis_detour_waypoint(current, target, false, step),
        _ => perpendicular_detour_waypoint(current, target, side, step),
    }
}

/// 垂直于目标方向的侧移中间点（用于绕过障碍）。
fn perpendicular_detour_waypoint(
    current: MapPoint,
    target: MapPoint,
    side: i8,
    step: f64,
) -> MapPoint {
    let dx = target.x as f64 - current.x as f64;
    let dy = target.y as f64 - current.y as f64;
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        return current;
    }
    let sign = if side >= 0 { 1.0 } else { -1.0 };
    let px = -dy / len * sign;
    let py = dx / len * sign;
    nearest_step_point(
        current,
        current.x as f64 + px * step,
        current.y as f64 + py * step,
        step,
    )
}

/// 沿目标主轴（primary=true）或次轴移动指定格数的中间点。
fn axis_detour_waypoint(
    current: MapPoint,
    target: MapPoint,
    primary: bool,
    step: f64,
) -> MapPoint {
    let dx = i64::from(target.x) - i64::from(current.x);
    let dy = i64::from(target.y) - i64::from(current.y);
    let x_is_primary = dx.abs() >= dy.abs();
    let use_x = if primary {
        x_is_primary
    } else {
        !x_is_primary
    };
    let max_step = step.abs().round() as i64;
    if use_x {
        if dx == 0 {
            return current;
        }
        let next_x = i64::from(current.x) + dx.clamp(-max_step, max_step);
        MapPoint::new(next_x.max(0) as u32, current.y)
    } else {
        if dy == 0 {
            return current;
        }
        let next_y = i64::from(current.y) + dy.clamp(-max_step, max_step);
        MapPoint::new(current.x, next_y.max(0) as u32)
    }
}

/// 在不超过 `max_step` 的相邻格点中找最接近理想坐标的点，确保每次移动不超过 2 格。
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
    click: Option<ScreenPoint>,
    events: &[InputEvent],
) -> Result<(), String> {
    if let Some(point) = click {
        if events.is_empty() {
            input.click(point)?;
        } else {
            input.move_pointer(point)?;
        }
    }
    for event in events {
        match event {
            InputEvent::Key { key, pressed } => input.key(key, *pressed)?,
            InputEvent::MouseButton { button, pressed } => input.mouse_button(*button, *pressed)?,
        }
    }
    Ok(())
}
