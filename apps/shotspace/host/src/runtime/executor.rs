//! 单实例执行器：驱动方案行为树，管理路线轮转、轮次、事件与检查点。
//!
//! 执行器把一帧拆成两半：执行层 [`super::ExecutionDriver`] 消费决策层发出的命令
//! （租约 / 输入 / 识别作业调度），其中截图与 OCR 在 tick 外的执行线程完成、
//! tick 仅非阻塞 poll Ack；决策层（playact 行为树）只读执行世界并输出命令与状态。
//! 生产环境可把整个执行器放入独立实例线程（Actor 模式），由管理器非阻塞收发。

use std::sync::Arc;

use playact::{BehaviorTree, Status, Time};

use crate::plan::{
    Plan, RecognitionItemId, RouteId, RouteRotationMode, Stage, StageKind, TemplateId, TimeOfDay,
};

use super::behavior::{CompileError, compile_plan};
use super::command::RuntimeCommand;
use super::driver::{ExecutionDriver, ExecutionServices};
use super::event::{EventLevel, RuntimeEvent, RuntimeEventKind};
use super::instance::{InstanceId, RuntimeCheckpoint};
use super::logging;
use super::recognition::{BooleanOutcome, RecognitionHistory, RecognitionResult, Snapshot};
use super::world::{ExecutionWorld, WindowView};

/// 单次 tick 内决策层与执行层的最大往返次数；超过后留待下一帧继续。
const MAX_COMMAND_ROUNDS_PER_TICK: usize = 256;
const TERMINAL_UI_RETRY_DELAY_MS: i64 = 4_000;
const TERMINAL_UI_CANCEL_CONFIRM_MS: i64 = 10_000;
const TERMINAL_UI_MAX_RETRIES: u8 = 1;

/// 实例执行器构造配置。
pub struct InstanceConfig {
    /// 运行时实例 ID。
    pub instance_id: InstanceId,
    /// 绑定的方案（共享只读快照）。
    pub plan: Arc<Plan>,
    /// 游戏窗口句柄（十六进制）。
    pub window_handle: String,
    /// 窗口指纹。
    pub window_fingerprint: String,
    /// 当前窗口视图。
    pub view: WindowView,
    /// 随机轮转种子。
    pub seed: u64,
}

/// 单次执行器 tick 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutorTick {
    /// 当前轮次仍在执行（或刚进入等待）。
    Running,
    /// 当前轮次完成（路线执行成功）。
    RoundCompleted {
        /// 本轮路线。
        route_id: RouteId,
        /// 轮次（从 1 开始）。
        round: u32,
    },
    /// 当前轮次失败（环节重试耗尽）。
    RoundFailed {
        /// 本轮路线。
        route_id: RouteId,
        /// 轮次（从 1 开始）。
        round: u32,
    },
    /// 没有满足条件的路线，或已完成全部轮次。
    Idle,
}

/// 单实例执行器。
pub struct InstanceExecutor {
    world: ExecutionWorld,
    tree: BehaviorTree<ExecutionWorld>,
    driver: ExecutionDriver,
    next_index: usize,
    used_routes: Vec<RouteId>,
    rng: u64,
    round: u32,
    active_round: Option<ActiveRound>,
    last_tick_ms: Option<i64>,
    pending_resume: Option<RuntimeCheckpoint>,
    resume_validated: bool,
    progress_sink: Option<Arc<dyn Fn(&RuntimeCheckpoint) + Send + Sync>>,
    last_persisted_progress: Option<RuntimeCheckpoint>,
    hud_snapshot: Option<Snapshot>,
    current_route_index: Option<usize>,
    death_pending_switch: bool,
    switch_next_route: bool,
    auto_grind_suspended: bool,
    terminal_ui_confirmed_active: bool,
    terminal_ui_false_since_ms: Option<i64>,
    terminal_ui_false_sample_ms: Option<i64>,
    terminal_ui_false_samples: u8,
    terminal_ui_retry_count: u8,
    terminal_ui_retry_exhausted_logged: bool,
    last_seen_map: Option<String>,
    resume_probe_pending: bool,
    resume_probe_retry_at_ms: i64,
    round_map_probe_pending: bool,
    round_map_retry_at_ms: i64,
    hud_history: RecognitionHistory,
    hud_job_id: Option<u64>,
    hud_requested_at_ms: i64,
    hud_epoch: u64,
}

struct ActiveRound {
    route_id: RouteId,
    round: u32,
    started_at_ms: i64,
}

/// 轮次边界当前地图识别结果。
enum RoundMapCheck {
    /// 识别 Ack 尚未返回，等待下一帧。
    Pending,
    /// 识别完成（可能无结果）。
    Ready(Option<String>),
}

impl InstanceExecutor {
    /// 按方案编译行为树并构造执行器。
    pub fn new(
        config: InstanceConfig,
        services: Arc<ExecutionServices>,
    ) -> Result<Self, CompileError> {
        Self::new_with_checkpoint(config, services, None)
    }

    /// 带检查点构造执行器：第一轮从检查点的路线与环节开头续跑。
    pub fn new_with_checkpoint(
        config: InstanceConfig,
        services: Arc<ExecutionServices>,
        checkpoint: Option<RuntimeCheckpoint>,
    ) -> Result<Self, CompileError> {
        let InstanceConfig {
            instance_id,
            plan,
            window_handle,
            window_fingerprint,
            view,
            seed,
        } = config;
        let tree = compile_plan(&plan)?;
        logging::info(
            Some(&instance_id),
            format!(
                "实例执行器初始化：方案={} 路线数={} 窗口={} 指纹={} seed={} 续跑={}",
                plan.id.0,
                plan.route_plan.routes.len(),
                window_handle,
                window_fingerprint,
                seed,
                checkpoint.is_some()
            ),
        );
        let world = ExecutionWorld::new(instance_id, window_handle, window_fingerprint, view, plan);
        let driver = ExecutionDriver::new_with_seed(services, seed);
        let rng = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Ok(Self {
            world,
            tree,
            driver,
            next_index: 0,
            used_routes: Vec::new(),
            rng,
            round: 0,
            active_round: None,
            last_tick_ms: None,
            pending_resume: checkpoint,
            resume_validated: false,
            progress_sink: None,
            last_persisted_progress: None,
            hud_snapshot: None,
            current_route_index: None,
            death_pending_switch: false,
            switch_next_route: false,
            auto_grind_suspended: false,
            terminal_ui_confirmed_active: false,
            terminal_ui_false_since_ms: None,
            terminal_ui_false_sample_ms: None,
            terminal_ui_false_samples: 0,
            terminal_ui_retry_count: 0,
            terminal_ui_retry_exhausted_logged: false,
            last_seen_map: None,
            resume_probe_pending: false,
            resume_probe_retry_at_ms: 0,
            round_map_probe_pending: false,
            round_map_retry_at_ms: 0,
            hud_history: RecognitionHistory::default(),
            hud_job_id: None,
            hud_requested_at_ms: 0,
            hud_epoch: 1,
        })
    }

    /// 挂载检查点即时写入回调：步骤开始/完成或失败更新进度时立即保存，不等整帧结束。
    pub fn with_progress_sink(
        mut self,
        sink: Arc<dyn Fn(&RuntimeCheckpoint) + Send + Sync>,
    ) -> Self {
        self.progress_sink = Some(sink);
        self
    }

    /// 方案是否配置了当前地图识别，可在恢复时做地图一致性确认。
    pub fn supports_map_validation(&self) -> bool {
        plan_supports_map_validation(&self.world.plan)
    }

    /// 当前执行器所属实例 ID。
    pub fn instance_id(&self) -> &InstanceId {
        &self.world.instance_id
    }

    /// 将当前进度去重后交给检查点回调。
    fn persist_progress(&mut self) {
        let Some(progress) = self.world.progress.clone() else {
            return;
        };
        if self.last_persisted_progress.as_ref() == Some(&progress) {
            return;
        }
        if let Some(sink) = &self.progress_sink {
            sink(&progress);
        }
        self.last_persisted_progress = Some(progress);
    }

    /// 推进一帧：必要时开始新一轮，然后泵动执行层与决策树直到稳定。
    pub fn tick(&mut self, now_ms: i64, time_of_day: TimeOfDay) -> ExecutorTick {
        let _ = self.driver.expire_lease(now_ms);
        self.poll_hud_snapshot();
        self.observe_death_and_revive(now_ms);
        if self.death_pending_switch {
            return ExecutorTick::Running;
        }
        if !self.driver.is_temporary_grind_recovering() && self.is_auto_grinding_active() {
            if self.completed_terminal_ui_target_map().is_some()
                && self.world.progress.as_ref().zip(self.snapshot())
                    .is_some_and(|(progress, snapshot)| snapshot.captured_at_ms > progress.saved_at)
            {
                self.terminal_ui_confirmed_active = true;
                self.terminal_ui_retry_count = 0;
                self.terminal_ui_retry_exhausted_logged = false;
                self.terminal_ui_false_samples = 0;
                self.terminal_ui_false_since_ms = None;
                self.terminal_ui_false_sample_ms = None;
            }
            if !self.auto_grind_suspended {
                logging::info(
                    Some(&self.world.instance_id),
                    format!("检测到自动挂机状态，暂停执行器推进 now={now_ms}"),
                );
            }
            self.auto_grind_suspended = true;
            return ExecutorTick::Running;
        }
        if self.auto_grind_suspended {
            logging::debug(
                Some(&self.world.instance_id),
                format!("自动挂机已结束，刷新决策快照 now={now_ms}"),
            );
            if !self
                .driver
                .refresh_decision_snapshot_after_auto_grind(&mut self.world, now_ms)
            {
                return ExecutorTick::Running;
            }
            self.auto_grind_suspended = false;
        }
        if self.active_round.is_none() && self.pending_resume.is_some() && !self.resume_validated {
            if !self.validate_resume_checkpoint(now_ms, time_of_day) {
                return ExecutorTick::Running;
            }
        }
        if self.active_round.is_none()
            && !self.switch_next_route
            && let Some(target_map) = self.completed_terminal_ui_target_map()
        {
            // 挂机按钮是开关。切图后当前地图快照可能仍是旧地图；不能据此
            // 开始下一轮并再次点击终点按钮。只有明确需要切换路线才离开此状态。
            if !self.retry_unconfirmed_terminal_ui(now_ms, &target_map) {
                return ExecutorTick::Running;
            }
        }
        if self.active_round.is_none() {
            let switching = self.switch_next_route;
            let stay_current = if switching || self.pending_resume.is_some() {
                None
            } else if let Some(index) = self.current_route_index {
                // 角色存活时完成一轮仍留在当前路线。当前路线已关闭、时段
                // 已结束或单轮模式已完成时，等待明确的切换事件。
                if !self.route_eligible(index, time_of_day)
                    || (!self.world.plan.route_plan.rotation.loop_forever
                        && self.used_routes.contains(&self.world.plan.route_plan.routes[index].id))
                {
                    return ExecutorTick::Idle;
                }
                Some(index)
            } else {
                None
            };
            let needs_map_probe = self.pending_resume.is_none()
                && self.has_eligible_route(time_of_day)
                && plan_supports_map_validation(&self.world.plan);
            let current_map = if needs_map_probe {
                match self.poll_or_start_current_map(now_ms) {
                    RoundMapCheck::Pending => return ExecutorTick::Running,
                    RoundMapCheck::Ready(map) => map,
                }
            } else {
                if self.round_map_probe_pending {
                    self.driver.discard_recognition();
                    self.round_map_probe_pending = false;
                }
                None
            };
            let selected = match stay_current {
                Some(index) => Some(index),
                None => self.select_route(time_of_day),
            };
            let Some(mut index) = selected else {
                return ExecutorTick::Idle;
            };
            if let Some(current_map) = current_map.as_deref() {
                if (switching || self.round == 0)
                    && !self.route_contains_map(index, current_map)
                {
                    let selected_route_id = self.world.plan.route_plan.routes[index].id.clone();
                    if let Some((matching_index, _)) =
                        self.route_stage_for_map(current_map, time_of_day, &selected_route_id)
                    {
                        index = matching_index;
                    } else if let Some(current_index) = self.current_route_index
                        && self.route_eligible(current_index, time_of_day)
                        && self.route_contains_map(current_index, current_map)
                    {
                        index = current_index;
                    }
                }
                self.adjust_round_map(index, current_map, now_ms);
            }
            self.switch_next_route = false;
            self.start_round(index, now_ms);
        }

        let dt = self
            .last_tick_ms
            .map_or(0, |last| (now_ms - last).max(0) as u64);
        self.last_tick_ms = Some(now_ms);
        let time = Time::from_millis(now_ms.max(0) as u64, dt);

        for _ in 0..MAX_COMMAND_ROUNDS_PER_TICK {
            let _ = self.driver.advance(&mut self.world, now_ms);
            let status = self.tree.tick(&mut self.world, time);
            self.persist_progress();
            match status {
                Status::Success => {
                    let active = self.active_round.take().expect("轮次处于活动状态");
                    self.finish_round(&active, now_ms);
                    return ExecutorTick::RoundCompleted {
                        route_id: active.route_id,
                        round: active.round,
                    };
                }
                Status::Failure => {
                    let active = self.active_round.take().expect("轮次处于活动状态");
                    logging::warn(
                        Some(&self.world.instance_id),
                        format!(
                            "轮次失败：路线={} 轮次={} 已完成步骤={} now={now_ms}",
                            active.route_id.0, active.round, self.world.steps_completed
                        ),
                    );
                    self.finish_round(&active, now_ms);
                    self.handle_failed_round_life_state(now_ms);
                    return ExecutorTick::RoundFailed {
                        route_id: active.route_id,
                        round: active.round,
                    };
                }
                Status::Running => {
                    let commands = std::mem::take(&mut self.world.commands);
                    if commands.is_empty() {
                        return ExecutorTick::Running;
                    }
                    let progressed = self.driver.submit(commands, &mut self.world, now_ms);
                    if !progressed {
                        return ExecutorTick::Running;
                    }
                }
                Status::Skipped => {
                    logging::debug(
                        Some(&self.world.instance_id),
                        format!("行为树本轮返回 Skipped，保持运行等待下一帧 now={now_ms}"),
                    );
                    return ExecutorTick::Running;
                }
                _ => {
                    logging::warn(
                        Some(&self.world.instance_id),
                        format!("行为树返回未知状态，保持运行等待下一帧 now={now_ms}"),
                    );
                    return ExecutorTick::Running;
                }
            }
        }
        ExecutorTick::Running
    }

    /// 取走并清空当前累积的运行时事件。
    pub fn take_events(&mut self) -> Vec<RuntimeEvent> {
        std::mem::take(&mut self.world.events)
    }

    /// 当前进度检查点。
    pub fn progress(&self) -> Option<&RuntimeCheckpoint> {
        self.world.progress.as_ref()
    }

    /// 最近一次 HUD 识别快照；尚无 HUD 刷新时回落到最近一次决策点快照。
    pub fn snapshot(&self) -> Option<&super::recognition::Snapshot> {
        match (self.hud_snapshot.as_ref(), self.world.snapshot.as_ref()) {
            (Some(hud), Some(decision)) if decision.captured_at_ms > hud.captured_at_ms => {
                Some(decision)
            }
            (Some(hud), _) => Some(hud),
            (None, decision) => decision,
        }
    }

    /// 低频刷新 HUD 快照（不影响路径决策使用的执行世界快照）。
    ///
    /// 只提交识别作业，不阻塞 tick；内联识别后端会在提交后立即收取 Ack，
    /// 线程池后端则在之后的 tick 中通过 `poll_hud_snapshot` 非阻塞写回。
    pub fn refresh_hud_snapshot(&mut self, now_ms: i64) {
        self.poll_hud_snapshot();
        if self.hud_job_id.is_some() {
            if now_ms.saturating_sub(self.hud_requested_at_ms)
                < self.driver.recognition_timeout_ms()
            {
                logging::debug(
                    Some(&self.world.instance_id),
                    format!("HUD 识别作业在途，合并本次刷新 now={now_ms}"),
                );
                return;
            }
            logging::warn(
                Some(&self.world.instance_id),
                format!(
                    "HUD 识别超时未返回 Ack，丢弃旧作业 now={now_ms} 已等待={}ms",
                    now_ms.saturating_sub(self.hud_requested_at_ms)
                ),
            );
            self.hud_job_id = None;
        }
        let template_id = self
            .world
            .active_template_id
            .clone()
            .or_else(|| {
                self.world
                    .plan
                    .default_template()
                    .map(|template| template.id.clone())
            });
        let Some(template_id) = template_id else {
            logging::debug(
                Some(&self.world.instance_id),
                "跳过 HUD 刷新：缺少可用模板",
            );
            return;
        };
        match self.driver.submit_hud_recognition(
            &self.world,
            &template_id,
            self.hud_history.clone(),
            now_ms,
            self.hud_epoch,
        ) {
            Ok(job_id) => {
                logging::debug(
                    Some(&self.world.instance_id),
                    format!(
                        "提交 HUD 识别作业：job={job_id} template={template_id:?} epoch={} now={now_ms}",
                        self.hud_epoch
                    ),
                );
                self.hud_job_id = Some(job_id);
                self.hud_requested_at_ms = now_ms;
                self.poll_hud_snapshot();
            }
            Err(error) => {
                logging::warn(
                    Some(&self.world.instance_id),
                    format!("提交 HUD 识别作业失败：{error}"),
                );
            }
        }
    }

    /// 非阻塞收取 HUD 识别 Ack；过期的作业/代次/窗口快照被丢弃。
    fn poll_hud_snapshot(&mut self) {
        let Some(expected_job) = self.hud_job_id else {
            return;
        };
        while let Some(ack) = self.driver.try_recv_hud_recognition(&self.world) {
            if ack.job_id != expected_job || ack.epoch != self.hud_epoch {
                logging::debug(
                    Some(&self.world.instance_id),
                    format!(
                        "丢弃过期 HUD 识别 Ack：job={} expected_job={} epoch={} expected_epoch={}",
                        ack.job_id, expected_job, ack.epoch, self.hud_epoch
                    ),
                );
                continue;
            }
            logging::debug(
                Some(&self.world.instance_id),
                format!(
                    "收到 HUD 识别 Ack：job={} captured_at={} values={}",
                    ack.job_id,
                    ack.snapshot.captured_at_ms,
                    ack.snapshot.values.len()
                ),
            );
            self.hud_history = ack.history;
            self.hud_snapshot = Some(ack.snapshot);
            self.hud_job_id = None;
            return;
        }
    }

    /// 更新窗口句柄与视图（同一指纹的窗口重启或移动后由扫描同步）。
    pub fn update_window(&mut self, window_handle: String, view: WindowView) {
        let handle_changed = self.world.window_handle != window_handle;
        let view_changed = self.world.view != view;
        if !handle_changed && !view_changed {
            logging::debug(
                Some(&self.world.instance_id),
                format!("窗口未变化，跳过更新：handle={window_handle} view={view:?}"),
            );
            return;
        }
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "更新实例窗口：handle {} -> {} view={view:?}",
                self.world.window_handle, window_handle
            ),
        );
        if handle_changed {
            self.world.window_handle = window_handle;
            self.driver.window_changed();
            self.hud_epoch = self.hud_epoch.wrapping_add(1);
            self.hud_job_id = None;
        }
        self.world.view = view;
    }

    /// 冻结时暂停：取消排队 / 持有租约，保留行为树与挂起输入。
    pub fn suspend(&mut self, now_ms: i64) {
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "暂停实例执行器：now={now_ms} active_round={} round={}",
                self.active_round.is_some(),
                self.round
            ),
        );
        let instance_id = self.world.instance_id.clone();
        self.driver.suspend(&instance_id, now_ms);
        self.resume_probe_pending = false;
        self.resume_probe_retry_at_ms = 0;
        self.round_map_probe_pending = false;
        self.round_map_retry_at_ms = 0;
        self.hud_epoch = self.hud_epoch.wrapping_add(1);
        self.hud_job_id = None;
    }

    /// 中止当前轮次：abort 行为树、清理挂起输入 / 租约并清空当前轮。
    pub fn abort(&mut self, now_ms: i64) {
        let Some(active) = self.active_round.take() else {
            logging::debug(
                Some(&self.world.instance_id),
                format!("中止实例执行器：当前无活动轮次 now={now_ms}"),
            );
            return;
        };
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "中止当前轮次：路线={} 轮次={} now={now_ms}",
                active.route_id.0, active.round
            ),
        );
        let time = Time::from_millis(now_ms.max(0) as u64, 0);
        let _ = self.tree.abort(&mut self.world, time);
        self.tree.reset();
        self.world.commands.clear();
        self.world.feedback = None;
        self.hud_snapshot = None;
        self.death_pending_switch = false;
        self.switch_next_route = false;
        self.auto_grind_suspended = false;
        self.terminal_ui_confirmed_active = false;
        self.terminal_ui_false_since_ms = None;
        self.resume_probe_pending = false;
        self.resume_probe_retry_at_ms = 0;
        self.round_map_probe_pending = false;
        self.round_map_retry_at_ms = 0;
        self.hud_epoch = self.hud_epoch.wrapping_add(1);
        self.hud_job_id = None;
        let instance_id = self.world.instance_id.clone();
        self.driver.cancel(&instance_id, now_ms);
    }

    /// 恢复前结合当前地图与方案信息确认检查点；冲突时仍在原路线重定位。
    ///
    /// 返回 `false` 表示地图识别 Ack 尚未返回，调用方应保持运行态等待下一帧。
    fn validate_resume_checkpoint(&mut self, now_ms: i64, time_of_day: TimeOfDay) -> bool {
        self.driver.request_recovery_position_check();
        let Some(checkpoint) = self.pending_resume.clone() else {
            return self.finish_resume_validation();
        };
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "开始恢复校验：路线={} 环节={} 步骤={} 轮次={} now={now_ms}",
                checkpoint.route_id.0,
                checkpoint.stage_id.0,
                checkpoint.step_index + 1,
                checkpoint.round
            ),
        );
        let plan = Arc::clone(&self.world.plan);
        let Some(route) = plan
            .route_plan
            .routes
            .iter()
            .find(|route| route.id == checkpoint.route_id)
            .cloned()
        else {
            // 路线已不存在：保留现有行为，按轮转策略正常选路线。
            return self.finish_resume_validation();
        };
        let Some(stage) = route
            .stages
            .iter()
            .find(|stage| stage.id == checkpoint.stage_id)
            .cloned()
        else {
            if plan_supports_map_validation(&plan) {
                self.world.emit(
                    now_ms,
                    RuntimeEventKind::Log {
                        level: EventLevel::Warn,
                        message: format!(
                            "恢复冲突：检查点环节 {} 已不在路线 {}「{}」中，从路线起点重新开始",
                            checkpoint.stage_id.0, route.id.0, route.name
                        ),
                    },
                );
            }
            return self.finish_resume_validation();
        };
        let Some(template_id) = stage_template_id(&plan, &stage) else {
            return self.finish_resume_validation();
        };
        if plan
            .effective_config(&template_id, RecognitionItemId::CurrentMap)
            .is_none()
        {
            return self.finish_resume_validation();
        }
        if !self.resume_probe_pending {
            if now_ms < self.resume_probe_retry_at_ms {
                return false;
            }
            logging::debug(
                Some(&self.world.instance_id),
                format!("提交恢复校验地图识别：template={template_id:?} now={now_ms}"),
            );
            self.driver.submit(
                vec![RuntimeCommand::Recognize {
                    template_id,
                    items: vec![RecognitionItemId::CurrentMap],
                }],
                &mut self.world,
                now_ms,
            );
            self.resume_probe_pending = true;
        }
        if !self.driver.poll_recognition(&mut self.world, now_ms) {
            return false;
        }
        self.resume_probe_pending = false;
        self.world.feedback = None;
        let Some(current_map) = self
            .world
            .snapshot
            .as_ref()
            .and_then(snapshot_map_text)
        else {
            self.resume_probe_retry_at_ms = now_ms.saturating_add(1_000);
            logging::debug(
                Some(&self.world.instance_id),
                "恢复校验未识别到当前地图，保留检查点并继续等待",
            );
            return false;
        };
        self.resume_probe_retry_at_ms = 0;
        let normalized_current = normalize_map_name(&current_map);
        if normalized_current == normalize_map_name(&stage.map_name) {
            if route.stages.last().is_some_and(|last| last.id == stage.id)
                && (checkpoint.step_index as usize) >= stage.steps.len()
                && stage.steps.last().is_some_and(|step| step.is_ui_operation)
                && let Some(index) = plan
                    .route_plan
                    .routes
                    .iter()
                    .position(|item| item.id == route.id)
                && self.route_eligible(index, time_of_day)
            {
                // 检查点只证明点击指令已发送；后续用新的挂机识别快照核实。
                self.current_route_index = Some(index);
                self.world.route = Arc::new(route.clone());
                self.world.selected_route = Some(route.id.clone());
                self.world.round = checkpoint.round;
                self.round = checkpoint.round;
                self.world.progress = Some(checkpoint.clone());
                self.pending_resume = None;
                self.world.emit(
                    now_ms,
                    RuntimeEventKind::Log {
                        level: EventLevel::Info,
                        message: format!(
                            "终点地图「{current_map}」的 UI 步骤已有检查点，正在核实挂机状态"
                        ),
                    },
                );
                return self.finish_resume_validation();
            }
            let step_number = checkpoint.step_index + 1;
            let step_name = stage
                .steps
                .get(checkpoint.step_index as usize)
                .map_or("", |step| step.name.as_str());
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Info,
                    message: format!(
                        "恢复确认：当前地图「{current_map}」与检查点一致，路线 {}「{}」环节 {}「{}」步骤 {:02}「{}」，从该步骤继续",
                        route.id.0,
                        route.name,
                        stage.id.0,
                        stage.name,
                        step_number,
                        step_name
                    ),
                },
            );
            return self.finish_resume_validation();
        }
        let conflict = format!(
            "恢复冲突：当前地图「{current_map}」与检查点环节 {}「{}」地图「{}」不一致",
            stage.id.0, stage.name, stage.map_name
        );
        if let Some((stage_index, target_stage)) = route.stages.iter().enumerate().find(|(_, stage)| {
            let map = normalize_map_name(&stage.map_name);
            !map.is_empty() && map == normalized_current
        }) {
            let first_step = target_stage.steps.first().map_or("", |step| step.name.as_str());
            self.pending_resume = Some(RuntimeCheckpoint {
                plan_id: plan.id.clone(),
                route_id: route.id.clone(),
                stage_id: target_stage.id.clone(),
                step_index: 0,
                round: checkpoint.round,
                saved_at: now_ms,
            });
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Warn,
                    message: format!(
                        "{conflict}，已重新从路线 {}「{}」环节 {:02} {}「{}」步骤 01「{first_step}」开始",
                        route.id.0,
                        route.name,
                        stage_index + 1,
                        target_stage.id.0,
                        target_stage.name
                    ),
                },
            );
            return self.finish_resume_validation();
        }
        if let Some(target_stage) = route.stages.first() {
            let first_step = target_stage.steps.first().map_or("", |step| step.name.as_str());
            self.pending_resume = Some(RuntimeCheckpoint {
                plan_id: plan.id.clone(),
                route_id: route.id.clone(),
                stage_id: target_stage.id.clone(),
                step_index: 0,
                round: checkpoint.round,
                saved_at: now_ms,
            });
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Warn,
                    message: format!(
                        "{conflict}，继续原路线 {}「{}」，从首环节 {}「{}」步骤 01「{first_step}」重新进图",
                        route.id.0,
                        route.name,
                        target_stage.id.0,
                        target_stage.name
                    ),
                },
            );
            return self.finish_resume_validation();
        }
        self.pending_resume = None;
        self.world.emit(
            now_ms,
            RuntimeEventKind::Log {
                level: EventLevel::Warn,
                message: format!("{conflict}，原路线没有可用环节，等待方案配置"),
            },
        );
        self.finish_resume_validation()
    }

    fn finish_resume_validation(&mut self) -> bool {
        self.resume_probe_pending = false;
        self.resume_probe_retry_at_ms = 0;
        self.resume_validated = true;
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "恢复校验完成：续跑起点 route={:?} stage={:?} step={}",
                self.pending_resume.as_ref().map(|resume| resume.route_id.0.as_str()),
                self.pending_resume.as_ref().map(|resume| resume.stage_id.0.as_str()),
                self.pending_resume
                    .as_ref()
                    .map(|resume| resume.step_index)
                    .unwrap_or(0)
            ),
        );
        true
    }

    /// 按轮转策略从方案中挑选包含当前地图环节的路线，并返回该路线内最早匹配的环节。
    fn route_stage_for_map(
        &mut self,
        normalized_current_map: &str,
        time_of_day: TimeOfDay,
        after_route_id: &RouteId,
    ) -> Option<(usize, usize)> {
        let plan = Arc::clone(&self.world.plan);
        let routes = &plan.route_plan.routes;
        let loop_forever = plan.route_plan.rotation.loop_forever;
        let candidates: Vec<(usize, usize)> = routes
            .iter()
            .enumerate()
            .filter(|(_, route)| {
                route.enabled
                    && !route.stages.is_empty()
                    && route
                        .time_window
                        .is_none_or(|window| window.contains(time_of_day))
                    && (loop_forever || !self.used_routes.contains(&route.id))
            })
            .filter_map(|(route_index, route)| {
                route
                    .stages
                    .iter()
                    .position(|stage| {
                        let map = normalize_map_name(&stage.map_name);
                        !map.is_empty() && map == normalized_current_map
                    })
                    .map(|stage_index| (route_index, stage_index))
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        match plan.route_plan.rotation.mode {
            RouteRotationMode::Sequential | RouteRotationMode::Ai => {
                let after = routes
                    .iter()
                    .position(|route| &route.id == after_route_id)
                    .map_or(self.next_index, |index| index + 1);
                let start = after % routes.len().max(1);
                candidates
                    .iter()
                    .copied()
                    .find(|(route_index, _)| *route_index >= start)
                    .or_else(|| candidates.first().copied())
            }
            RouteRotationMode::Random => {
                let pick = (self.next_random() % candidates.len() as u64) as usize;
                Some(candidates[pick])
            }
        }
    }

    /// 暂停/冻结后恢复前调用：地图可校验的方案从检查点位置重新确认并继续，
    /// 避免把中断期间被手动改变的地图状态带入后续步骤。
    pub fn rewind_for_resume(&mut self, now_ms: i64) {
        if !self.supports_map_validation() {
            return;
        }
        let Some(progress) = self.world.progress.clone() else {
            return;
        };
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "恢复前回退到检查点：路线={} 环节={} 步骤={} 轮次={} now={now_ms}",
                progress.route_id.0,
                progress.stage_id.0,
                progress.step_index + 1,
                progress.round
            ),
        );
        if self.active_round.take().is_some() {
            let time = Time::from_millis(now_ms.max(0) as u64, 0);
            let _ = self.tree.abort(&mut self.world, time);
        }
        self.tree.reset();
        self.world.commands.clear();
        self.world.feedback = None;
        let instance_id = self.world.instance_id.clone();
        self.driver.cancel(&instance_id, now_ms);
        self.world.resume_stage = None;
        self.world.resume_step_index = 0;
        self.world.selected_route = None;
        self.pending_resume = Some(progress);
        self.resume_validated = false;
        self.death_pending_switch = false;
        self.switch_next_route = false;
        self.auto_grind_suspended = false;
        self.resume_probe_pending = false;
        self.resume_probe_retry_at_ms = 0;
        self.round_map_probe_pending = false;
        self.round_map_retry_at_ms = 0;
        self.hud_epoch = self.hud_epoch.wrapping_add(1);
        self.hud_job_id = None;
    }

    /// 最近快照是否确认角色已处于自动挂机状态。
    fn is_auto_grinding_active(&self) -> bool {
        self.snapshot().is_some_and(|snapshot| {
            self.world.auto_grind_guard_relevant_with(snapshot)
                && snapshot_auto_grinding(snapshot)
                && snapshot_map_text(snapshot).is_some_and(|map| {
                    let map = normalize_map_name(&map);
                    self.active_stage_map().as_deref() == Some(map.as_str())
                })
        })
    }

    /// 最后一步 UI 动作已成功完成时，返回其目标地图。
    fn completed_terminal_ui_target_map(&self) -> Option<String> {
        let checkpoint = self.world.progress.as_ref()?;
        let route = self
            .world
            .plan
            .route_plan
            .routes
            .iter()
            .find(|route| route.id == checkpoint.route_id)?;
        let stage = route.stages.last()?;
        if checkpoint.stage_id != stage.id
            || (checkpoint.step_index as usize) < stage.steps.len()
            || !stage.steps.last()?.is_ui_operation
        {
            return None;
        }
        let map = normalize_map_name(&stage.map_name);
        (!map.is_empty()).then_some(map)
    }

    /// 挂机按钮是开关：未经确认的首次点击不重试；已确认后持续关闭才恢复一次。
    fn retry_unconfirmed_terminal_ui(&mut self, now_ms: i64, target_map: &str) -> bool {
        let Some(snapshot) = self.snapshot() else {
            return false;
        };
        if !snapshot_map_text(snapshot)
            .is_some_and(|map| normalize_map_name(&map) == target_map)
        {
            self.terminal_ui_false_since_ms = None;
            self.terminal_ui_false_sample_ms = None;
            self.terminal_ui_false_samples = 0;
            return false;
        }
        let sample_ms = snapshot.captured_at_ms;
        let state = snapshot.get(RecognitionItemId::AutoGrind);
        let false_state = matches!(state, Some(RecognitionResult::Boolean { value: BooleanOutcome::False }));
        if !false_state || now_ms.saturating_sub(sample_ms) > TERMINAL_UI_RETRY_DELAY_MS {
            self.terminal_ui_false_since_ms = None;
            self.terminal_ui_false_sample_ms = None;
            self.terminal_ui_false_samples = 0;
            return false;
        }
        if self.terminal_ui_false_sample_ms != Some(sample_ms) {
            self.terminal_ui_false_since_ms.get_or_insert(sample_ms);
            self.terminal_ui_false_sample_ms = Some(sample_ms);
            self.terminal_ui_false_samples = self.terminal_ui_false_samples.saturating_add(1);
        }
        let Some(checkpoint) = self.world.progress.as_ref() else {
            return false;
        };
        if self.terminal_ui_false_samples < 2
            || sample_ms <= checkpoint.saved_at
            || now_ms.saturating_sub(checkpoint.saved_at) < TERMINAL_UI_RETRY_DELAY_MS
        {
            return false;
        }
        if !self.terminal_ui_confirmed_active {
            if !self.terminal_ui_retry_exhausted_logged {
                self.terminal_ui_retry_exhausted_logged = true;
                self.world.emit(now_ms, RuntimeEventKind::Log {
                    level: EventLevel::Warn,
                    message: format!("终点地图「{target_map}」已发送挂机点击，但识别未确认；为避免再次点击关闭挂机，已暂停自动重试，请检查自动挂机识别项"),
                });
            }
            return false;
        }
        if sample_ms.saturating_sub(self.terminal_ui_false_since_ms.unwrap_or(sample_ms))
            < TERMINAL_UI_CANCEL_CONFIRM_MS
        {
            return false;
        }
        self.terminal_ui_false_samples = 0;
        self.terminal_ui_false_since_ms = None;
        self.terminal_ui_false_sample_ms = None;
        if self.terminal_ui_retry_count >= TERMINAL_UI_MAX_RETRIES {
            if !self.terminal_ui_retry_exhausted_logged {
                self.terminal_ui_retry_exhausted_logged = true;
                self.world.emit(now_ms, RuntimeEventKind::Log {
                    level: EventLevel::Warn,
                    message: format!("终点地图「{target_map}」挂机状态持续未确认，已停止自动重试，请检查挂机动作与识别项"),
                });
            }
            return false;
        }
        let Some(route) = self.world.plan.route_plan.routes.iter().find(|route| route.id == checkpoint.route_id) else {
            return false;
        };
        let Some(stage) = route.stages.last() else {
            return false;
        };
        let mut retry_checkpoint = checkpoint.clone();
        retry_checkpoint.step_index = stage.steps.len().saturating_sub(1) as u32;
        retry_checkpoint.saved_at = now_ms;
        self.pending_resume = Some(retry_checkpoint);
        self.terminal_ui_retry_count += 1;
        self.world.emit(now_ms, RuntimeEventKind::Log {
            level: EventLevel::Warn,
            message: format!("终点地图「{target_map}」挂机已连续关闭，尝试恢复 UI 动作（第 {}/{} 次）", self.terminal_ui_retry_count, TERMINAL_UI_MAX_RETRIES),
        });
        true
    }

    /// 读取最近快照中的生命状态：(是否死亡, 是否已在安全区回城复活)。
    /// 每个路线的第一个环节地图就是线路起始地图/回城点：回到该地图并确认复活可用后视为已回城复活。
    fn current_life_state(&self) -> Option<(bool, bool)> {
        let snapshot = self.snapshot()?;
        let is_dead = snapshot_is_dead(snapshot);
        let map_known = snapshot_map_text(snapshot)
            .is_some_and(|map| self.is_safe_zone_map(&map));
        Some((is_dead, !is_dead && map_known))
    }

    /// 判断地图名是否属于任一启用路线首环节的回城点/安全区地图。
    fn is_safe_zone_map(&self, map_name: &str) -> bool {
        let normalized = normalize_map_name(map_name);
        if normalized.is_empty() {
            return false;
        }
        self.world
            .plan
            .route_plan
            .routes
            .iter()
            .filter(|route| route.enabled && !route.stages.is_empty())
            .filter_map(|route| route.stages.first())
            .any(|stage| normalize_map_name(&stage.map_name) == normalized)
    }

    /// 当前活动轮次所在环节要求的地图（规范化）。
    fn active_stage_map(&self) -> Option<String> {
        let progress = self.world.progress.as_ref()?;
        let stage = self
            .world
            .route
            .stages
            .iter()
            .find(|stage| stage.id == progress.stage_id)?;
        let map = normalize_map_name(&stage.map_name);
        (!map.is_empty()).then_some(map)
    }

    /// 检测到死亡后中止当前轮次并等待复活，不立即开启后续路线。
    fn abort_round_for_death(&mut self, now_ms: i64) {
        if self.active_round.take().is_none() {
            return;
        }
        let time = Time::from_millis(now_ms.max(0) as u64, 0);
        let _ = self.tree.abort(&mut self.world, time);
        self.tree.reset();
        self.world.commands.clear();
        self.world.feedback = None;
        let instance_id = self.world.instance_id.clone();
        self.driver.cancel(&instance_id, now_ms);
    }

    /// 根据最新快照处理死亡/复活/回城状态变化：
    /// 回到线路起始地图时按轮转策略切换下一路线；死亡时等待复活可用后再切换。
    fn observe_death_and_revive(&mut self, now_ms: i64) {
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        let is_dead = snapshot_is_dead(snapshot);
        let revive_available = snapshot_revive_available(snapshot);
        let current_map = snapshot_map_text(snapshot)
            .map(|map| normalize_map_name(&map))
            .filter(|map| !map.is_empty());
        let on_start_map = current_map
            .as_deref()
            .is_some_and(|map| self.is_safe_zone_map(map));
        if is_dead {
            self.last_seen_map = current_map.clone();
            if !self.death_pending_switch {
                self.death_pending_switch = true;
                if self.completed_terminal_ui_target_map().is_some() {
                    if let Some(progress) = self.world.progress.as_mut() {
                        progress.step_index = 0;
                        progress.saved_at = now_ms;
                    }
                    self.persist_progress();
                }
                logging::warn(
                    Some(&self.world.instance_id),
                    format!("检测到角色死亡状态：now={now_ms}，中止当前轮次等待复活可用"),
                );
                self.abort_round_for_death(now_ms);
                self.world.emit(
                    now_ms,
                    RuntimeEventKind::Log {
                        level: EventLevel::Warn,
                        message: "检测到角色死亡，中止当前轮次并等待复活可用后切换下一条路线"
                            .to_string(),
                    },
                );
            }
            return;
        }
        if self.death_pending_switch {
            self.last_seen_map = current_map.clone();
            if !on_start_map {
                if !revive_available {
                    logging::debug(
                        Some(&self.world.instance_id),
                        format!("等待复活可用：now={now_ms} map={current_map:?}"),
                    );
                    return;
                }
                self.death_pending_switch = false;
                logging::info(
                    Some(&self.world.instance_id),
                    format!(
                        "角色已复活但不在线路起始地图：now={now_ms} map={current_map:?}，继续当前路线"
                    ),
                );
                return;
            }
            self.death_pending_switch = false;
            self.switch_next_route = true;
            logging::info(
                Some(&self.world.instance_id),
                format!("检测到安全区回城复活：now={now_ms}，准备切换下一路线"),
            );
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Info,
                    message: "角色已在安全区回城复活，切换下一条路线".to_string(),
                },
            );
            return;
        }
        let expected = self.active_stage_map();
        let previous_map = self.last_seen_map.clone();
        let returned_to_start = on_start_map
            && expected
                .as_deref()
                .is_some_and(|expected| current_map.as_deref() != Some(expected))
            && previous_map
                .as_deref()
                .is_some_and(|previous| Some(previous) != current_map.as_deref());
        if returned_to_start {
            let current = current_map.as_deref().unwrap_or_default();
            self.last_seen_map = current_map.clone();
            self.abort_round_for_death(now_ms);
            self.switch_next_route = true;
            logging::warn(
                Some(&self.world.instance_id),
                format!(
                    "检测到角色回到线路起始地图「{current}」：now={now_ms}，切换下一路线"
                ),
            );
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Warn,
                    message: format!(
                        "检测到角色已回到线路起始地图/安全区（当前地图「{current}」），切换下一条路线"
                    ),
                },
            );
            return;
        }
        self.last_seen_map = current_map;
    }

    /// 轮次失败时按死亡/城中复活组合条件决定是否切换下一条路线；
    /// 普通失败不切换路线，下一轮继续按当前路线重新执行。
    fn handle_failed_round_life_state(&mut self, now_ms: i64) {
        let Some((is_dead, revived_in_city)) = self.current_life_state() else {
            return;
        };
        if is_dead {
            if !self.death_pending_switch {
                self.death_pending_switch = true;
                self.world.emit(
                    now_ms,
                    RuntimeEventKind::Log {
                        level: EventLevel::Warn,
                        message: "回合失败且检测到角色死亡，等待回城复活后切换下一条路线"
                            .to_string(),
                    },
                );
            }
            return;
        }
        if self.death_pending_switch && revived_in_city {
            self.death_pending_switch = false;
            self.switch_next_route = true;
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Info,
                    message: "角色已在安全区回城复活，切换下一条路线".to_string(),
                },
            );
        } else if !self.death_pending_switch && revived_in_city {
            self.switch_next_route = true;
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Info,
                    message: "回合失败且角色已在安全区城中复活，切换下一条路线".to_string(),
                },
            );
        }
    }

    fn route_eligible(&self, index: usize, time_of_day: TimeOfDay) -> bool {
        self.world
            .plan
            .route_plan
            .routes
            .get(index)
            .is_some_and(|route| {
                route.enabled
                    && !route.stages.is_empty()
                    && route
                        .time_window
                        .is_none_or(|window| window.contains(time_of_day))
            })
    }

    fn route_contains_map(&self, index: usize, normalized_map: &str) -> bool {
        self.world
            .plan
            .route_plan
            .routes
            .get(index)
            .is_some_and(|route| {
                route.stages.iter().any(|stage| {
                    let stage_map = normalize_map_name(&stage.map_name);
                    !stage_map.is_empty() && stage_map == normalized_map
                })
            })
    }

    /// 当前方案在指定时段是否至少有一条可轮转路线。
    fn has_eligible_route(&self, time_of_day: TimeOfDay) -> bool {
        let plan = &self.world.plan;
        let loop_forever = plan.route_plan.rotation.loop_forever;
        plan.route_plan.routes.iter().any(|route| {
            route.enabled
                && !route.stages.is_empty()
                && route
                    .time_window
                    .is_none_or(|window| window.contains(time_of_day))
                && (loop_forever || !self.used_routes.contains(&route.id))
        })
    }

    /// 发起或推进当前地图识别（规范化后）；方案未配置当前地图识别时直接返回 `Ready(None)`。
    fn poll_or_start_current_map(&mut self, now_ms: i64) -> RoundMapCheck {
        let plan = Arc::clone(&self.world.plan);
        let Some(template_id) = current_map_template(&plan) else {
            self.round_map_probe_pending = false;
            return RoundMapCheck::Ready(None);
        };
        if !self.round_map_probe_pending {
            if now_ms < self.round_map_retry_at_ms {
                return RoundMapCheck::Pending;
            }
            logging::debug(
                Some(&self.world.instance_id),
                format!("提交轮次边界当前地图识别：template={template_id:?} now={now_ms}"),
            );
            self.driver.submit(
                vec![RuntimeCommand::Recognize {
                    template_id,
                    items: vec![RecognitionItemId::CurrentMap],
                }],
                &mut self.world,
                now_ms,
            );
            self.round_map_probe_pending = true;
        }
        if !self.driver.poll_recognition(&mut self.world, now_ms) {
            return RoundMapCheck::Pending;
        }
        self.round_map_probe_pending = false;
        self.world.feedback = None;
        let current_map = self
            .world
            .snapshot
            .as_ref()
            .and_then(snapshot_map_text);
        let Some(current_map) = current_map else {
            logging::debug(
                Some(&self.world.instance_id),
                "轮次边界当前地图识别完成：无有效地图文本",
            );
            self.round_map_retry_at_ms = now_ms.saturating_add(1_000);
            return RoundMapCheck::Pending;
        };
        self.round_map_retry_at_ms = 0;
        let normalized = normalize_map_name(&current_map);
        logging::debug(
            Some(&self.world.instance_id),
            format!("轮次边界当前地图：map=「{current_map}」 now={now_ms}"),
        );
        RoundMapCheck::Ready((!normalized.is_empty()).then_some(normalized))
    }

    /// 轮次边界按路线策略选择下一条路线；
    /// 若当前地图是所选路线内某个环节地图，则从该环节第一步重新开始。
    fn adjust_round_map(&mut self, index: usize, current_map: &str, now_ms: i64) {
        let plan = Arc::clone(&self.world.plan);
        let route = &plan.route_plan.routes[index];
        let first_map = route
            .stages
            .first()
            .map(|stage| normalize_map_name(&stage.map_name))
            .unwrap_or_default();
        let matching_map = |stage: &&Stage| normalize_map_name(&stage.map_name) == current_map;
        let target_stage = route.stages.iter().rev().find(|stage| {
            matching_map(stage)
                && (stage.kind == StageKind::Grind
                    || stage.steps.iter().any(|step| step.is_ui_operation))
        });
        if let Some(stage) = target_stage.or_else(|| route.stages.iter().find(matching_map)) {
            if route.stages.first().is_some_and(|first| first.id == stage.id) {
                return;
            }
            let first_step = stage.steps.first().map_or("", |step| step.name.as_str());
            self.world.emit(
                now_ms,
                RuntimeEventKind::Log {
                    level: EventLevel::Info,
                    message: format!(
                        "当前地图定位：地图「{current_map}」匹配路线 {}「{}」环节 {}「{}」，从步骤 01「{first_step}」开始",
                        route.id.0, route.name, stage.id.0, stage.name
                    ),
                },
            );
            self.set_map_round_resume(&route.id, &stage.id, now_ms);
            return;
        }
        if first_map.is_empty() {
            return;
        }
        self.world.emit(
            now_ms,
            RuntimeEventKind::Log {
                level: EventLevel::Warn,
                message: format!(
                    "当前地图「{current_map}」不在路线 {}「{}」的环节地图中，重新按当前路线起点执行",
                    route.id.0, route.name
                ),
            },
        );
    }

    /// 写入本轮地图定位结果，由 `start_round` 从匹配环节第一步开始执行。
    fn set_map_round_resume(&mut self, route_id: &RouteId, stage_id: &crate::plan::StageId, now_ms: i64) {
        self.pending_resume = Some(RuntimeCheckpoint {
            plan_id: self.world.plan.id.clone(),
            route_id: route_id.clone(),
            stage_id: stage_id.clone(),
            step_index: 0,
            round: self.round.saturating_add(1),
            saved_at: now_ms,
        });
    }

    /// 按轮转模式与生效时段选择下一条路线；没有可执行路线时返回 `None`。
    fn select_route(&mut self, time_of_day: TimeOfDay) -> Option<usize> {
        let plan = Arc::clone(&self.world.plan);
        if let Some(checkpoint) = &self.pending_resume
            && let Some(index) = plan.route_plan.routes.iter().position(|route| {
                route.id == checkpoint.route_id
                    && route.enabled
                    && !route.stages.is_empty()
                    && route
                        .time_window
                        .is_none_or(|window| window.contains(time_of_day))
            })
        {
            return Some(index);
        }
        let routes = &plan.route_plan.routes;
        let loop_forever = plan.route_plan.rotation.loop_forever;
        let candidates: Vec<usize> = routes
            .iter()
            .enumerate()
            .filter(|(_, route)| {
                route.enabled
                    && !route.stages.is_empty()
                    && route
                        .time_window
                        .is_none_or(|window| window.contains(time_of_day))
                    && (loop_forever || !self.used_routes.contains(&route.id))
            })
            .map(|(index, _)| index)
            .collect();
        if candidates.is_empty() {
            return None;
        }

        match plan.route_plan.rotation.mode {
            RouteRotationMode::Sequential | RouteRotationMode::Ai => {
                let start = self.next_index % routes.len().max(1);
                candidates
                    .iter()
                    .copied()
                    .find(|index| *index >= start)
                    .or_else(|| candidates.first().copied())
            }
            RouteRotationMode::Random => {
                let pick = (self.next_random() % candidates.len() as u64) as usize;
                Some(candidates[pick])
            }
        }
    }

    /// 开始一轮：锁定选中路线、重置行为树并写入轮次开始事件与初始检查点。
    fn start_round(&mut self, index: usize, now_ms: i64) {
        let plan = Arc::clone(&self.world.plan);
        let route = plan.route_plan.routes[index].clone();
        if self.switch_next_route || self.current_route_index != Some(index) {
            self.terminal_ui_confirmed_active = false;
            self.terminal_ui_false_since_ms = None;
            self.terminal_ui_retry_count = 0;
            self.terminal_ui_retry_exhausted_logged = false;
            self.terminal_ui_false_samples = 0;
            self.terminal_ui_false_sample_ms = None;
        }
        let mut resume_stage = None;
        let mut resume_step_index = 0u32;
        let mut next_round = self.round.saturating_add(1);
        if let Some(checkpoint) = self.pending_resume.take()
            && checkpoint.route_id == route.id
        {
            next_round = checkpoint.round.max(1);
            if let Some(stage_index) = route
                .stages
                .iter()
                .position(|stage| stage.id == checkpoint.stage_id)
            {
                let stage = &route.stages[stage_index];
                if (checkpoint.step_index as usize) < stage.steps.len() {
                    resume_stage = Some(stage.id.clone());
                    resume_step_index = checkpoint.step_index;
                } else if let Some(next_stage) = route.stages.get(stage_index + 1) {
                    resume_stage = Some(next_stage.id.clone());
                    resume_step_index = 0;
                } else {
                    // 检查点已经越过路线最后一个步骤：进入下一轮，从路线起点重新开始。
                    next_round = next_round.saturating_add(1);
                    resume_stage = route.stages.first().map(|stage| stage.id.clone());
                    resume_step_index = 0;
                }
            }
        }
        self.world.route = Arc::new(route.clone());
        self.world.round = next_round;
        self.round = next_round;
        self.current_route_index = Some(index);
        self.world.selected_route = Some(route.id.clone());
        self.world.resume_stage = resume_stage.clone();
        self.world.resume_step_index = if resume_stage.is_some() {
            resume_step_index
        } else {
            0
        };
        self.world.snapshot = None;
        self.world.steps_completed = 0;
        self.world.commands.clear();
        self.world.feedback = None;
        self.resume_validated = false;
        self.tree.reset();
        let initial_stage = resume_stage
            .as_ref()
            .and_then(|stage_id| route.stages.iter().find(|stage| &stage.id == stage_id))
            .or_else(|| route.stages.first());
        let initial_step_index = if resume_stage.is_some() {
            resume_step_index
        } else {
            0
        };
        if let Some(stage) = initial_stage {
            self.world.progress = Some(RuntimeCheckpoint {
                plan_id: plan.id.clone(),
                route_id: route.id.clone(),
                stage_id: stage.id.clone(),
                step_index: initial_step_index,
                round: self.world.round,
                saved_at: now_ms,
            });
        }
        let resume_log = resume_stage
            .as_ref()
            .map(|stage| stage.0.as_str())
            .unwrap_or("-");
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "开始轮次：路线={} 名称「{}」 轮次={} 续跑环节={resume_log} 续跑步数={} 起始步骤={} now={now_ms}",
                route.id.0,
                route.name,
                self.world.round,
                self.world.resume_step_index,
                initial_step_index + 1
            ),
        );
        self.world.emit(
            now_ms,
            RuntimeEventKind::RoundStarted {
                route_id: route.id.clone(),
                round: self.world.round,
            },
        );
        self.next_index = (index + 1) % plan.route_plan.routes.len().max(1);
        self.active_round = Some(ActiveRound {
            route_id: route.id,
            round: self.world.round,
            started_at_ms: now_ms,
        });
    }

    /// 结束当前轮：写入轮次结算事件并记录单次执行路线。
    fn finish_round(&mut self, active: &ActiveRound, now_ms: i64) {
        let duration_ms = (now_ms - active.started_at_ms).max(0);
        logging::info(
            Some(&self.world.instance_id),
            format!(
                "轮次结束：路线={} 轮次={} 完成步骤={} 用时={duration_ms}ms now={now_ms}",
                active.route_id.0, active.round, self.world.steps_completed
            ),
        );
        self.world.emit(
            now_ms,
            RuntimeEventKind::RoundSettled {
                route_id: active.route_id.clone(),
                round: active.round,
                steps_completed: self.world.steps_completed,
                duration_ms,
            },
        );
        if !self.world.plan.route_plan.rotation.loop_forever {
            self.used_routes.push(active.route_id.clone());
        }
    }

    /// 确定性随机数（xorshift64*），用于随机轮转。
    fn next_random(&mut self) -> u64 {
        let mut value = self.rng;
        value ^= value >> 12;
        value ^= value << 25;
        value ^= value >> 27;
        self.rng = value;
        value.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// 方案是否至少有一个生效模板配置了当前地图识别，可在恢复时做地图确认。
fn plan_supports_map_validation(plan: &Plan) -> bool {
    current_map_template(plan).is_some()
}

/// 优先使用配置了当前地图识别的默认模板；否则取首个配置了该识别的环节模板。
fn current_map_template(plan: &Plan) -> Option<TemplateId> {
    let configured = |template_id: &TemplateId| {
        plan.effective_config(template_id, RecognitionItemId::CurrentMap)
            .is_some()
    };
    plan.route_plan
        .routes
        .iter()
        .find_map(|route| {
            route.template_id.as_ref()
                .filter(|id| configured(id))
                .cloned()
                .or_else(|| route.stages.iter().find_map(|stage| {
                    let template_id = stage_template_id(plan, stage)?;
                    configured(&template_id).then_some(template_id)
                }))
        })
        .or_else(|| plan.default_template().filter(|template| configured(&template.id)).map(|template| template.id.clone()))
}

/// 环节使用的地图模板：环节绑定优先，否则回落到默认模板。
fn stage_template_id(plan: &Plan, stage: &Stage) -> Option<TemplateId> {
    stage
        .template_id
        .clone()
        .or_else(|| plan.route_plan.routes.iter()
            .find(|route| route.stages.iter().any(|item| item.id == stage.id))
            .and_then(|route| route.template_id.clone()))
        .or_else(|| plan.default_template().map(|template| template.id.clone()))
}

/// 从快照读取自动挂机识别结果；仅明确识别为真时视为已挂机。
fn snapshot_auto_grinding(snapshot: &Snapshot) -> bool {
    matches!(
        snapshot.get(RecognitionItemId::AutoGrind),
        Some(RecognitionResult::Boolean {
            value: BooleanOutcome::True
        })
    )
}

/// 从快照读取死亡状态；仅明确识别为真时视为死亡。
fn snapshot_is_dead(snapshot: &Snapshot) -> bool {
    matches!(
        snapshot.get(RecognitionItemId::IsDead),
        Some(RecognitionResult::Boolean {
            value: BooleanOutcome::True
        })
    )
}

/// 从快照读取复活可用状态；仅在明确识别为不可用时视为等待复活。
fn snapshot_revive_available(snapshot: &Snapshot) -> bool {
    !matches!(
        snapshot.get(RecognitionItemId::ReviveAvailable),
        Some(RecognitionResult::Boolean {
            value: BooleanOutcome::False
        })
    )
}

/// 从快照中读取有效的当前地图文本。
fn snapshot_map_text(snapshot: &Snapshot) -> Option<String> {
    match snapshot.get(RecognitionItemId::CurrentMap) {
        Some(RecognitionResult::Text { value }) => {
            let trimmed = value.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        _ => None,
    }
}

/// 地图名比较前去掉空白字符（OCR 可能夹带空格或换行）。
fn normalize_map_name(value: &str) -> String {
    super::map_name::normalize_map_name(value)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use legend_coords::ScreenPoint;

    use crate::plan::{
        FailureFallback, InputEvent, MouseButton, Plan, Point, RecognitionConfig,
        RecognitionItemConfig, RecognitionItemId, Rect, Route, Stage, StageKind, Step,
        TextParseRule, TextRecognition, TimeOfDay, TimeWindow,
    };
    use crate::runtime::{
        BooleanOutcome, FrameSignature, InputDriver, InstanceId, RecognitionAck,
        RecognitionDispatcher, RecognitionHistory, RecognitionHub, RecognitionJob,
        RecognitionLane, RecognitionResult, RuntimeEventKind, Snapshot, SnapshotRecognizer,
    };

    use super::*;

    #[derive(Debug, Clone, PartialEq, Eq)]
    enum InputCall {
        Click(ScreenPoint),
        Key(String, bool),
        Mouse(MouseButton, bool),
    }

    #[derive(Clone)]
    struct RecordingInput {
        calls: Arc<Mutex<Vec<InputCall>>>,
        script: Arc<Mutex<VecDeque<bool>>>,
    }

    impl RecordingInput {
        fn new() -> Self {
            Self::scripted(vec![])
        }

        fn scripted(script: Vec<bool>) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                script: Arc::new(Mutex::new(script.into())),
            }
        }

        fn calls(&self) -> Vec<InputCall> {
            self.calls.lock().expect("锁可用").clone()
        }

        fn record(&self, call: InputCall) -> Result<(), String> {
            self.calls.lock().expect("锁可用").push(call);
            let fails = self
                .script
                .lock()
                .expect("锁可用")
                .pop_front()
                .unwrap_or(false);
            if fails {
                Err("输入注入失败".to_string())
            } else {
                Ok(())
            }
        }
    }

    impl InputDriver for RecordingInput {
        fn click(&self, point: ScreenPoint) -> Result<(), String> {
            self.record(InputCall::Click(point))
        }

        fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
            self.record(InputCall::Key(key.to_string(), pressed))
        }

        fn mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), String> {
            self.record(InputCall::Mouse(button, pressed))
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct SnapshotCall {
        template_id: crate::plan::TemplateId,
        items: Vec<crate::plan::RecognitionItemId>,
        handle: String,
        fingerprint: String,
        now_ms: i64,
    }

    #[derive(Clone)]
    struct TestSnapshot {
        values: BTreeMap<crate::plan::RecognitionItemId, RecognitionResult>,
        calls: Arc<Mutex<Vec<SnapshotCall>>>,
        recoverable: bool,
        recoveries: Arc<AtomicUsize>,
    }

    impl TestSnapshot {
        fn empty() -> Self {
            Self {
                values: BTreeMap::new(),
                calls: Arc::new(Mutex::new(Vec::new())),
                recoverable: false,
                recoveries: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn with_player(x: u32, y: u32) -> Self {
            let mut snapshot = Self::empty();
            snapshot.values.insert(
                crate::plan::RecognitionItemId::CharacterPosition,
                RecognitionResult::Text {
                    value: format!("{x}:{y}"),
                },
            );
            snapshot
        }

        fn calls(&self) -> Vec<SnapshotCall> {
            self.calls.lock().expect("锁可用").clone()
        }

        fn with_capture_recovery(mut self) -> Self {
            self.recoverable = true;
            self
        }
    }

    impl SnapshotRecognizer for TestSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            template_id: &crate::plan::TemplateId,
            items: &[crate::plan::RecognitionItemId],
            window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            self.calls.lock().expect("锁可用").push(SnapshotCall {
                template_id: template_id.clone(),
                items: items.to_vec(),
                handle: window_handle.to_string(),
                fingerprint: window_fingerprint.to_string(),
                now_ms,
            });
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            for (item, result) in &self.values {
                snapshot.insert(*item, result.clone());
                let _ = history.resolve(*item, Some(result.clone()), Default::default());
            }
            snapshot
        }

        fn recover_capture(&self, _window_handle: &str) -> bool {
            if !self.recoverable {
                return false;
            }
            self.recoveries.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    fn coordinate_step(id: &str, x: u32, y: u32) -> Step {
        Step {
            id: id.into(),
            name: id.into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: Some(Point { x, y }),
            delay_ms: None,
            input: None,
        }
    }

    fn input_step(id: &str, events: Vec<InputEvent>, delay_ms: Option<u64>) -> Step {
        Step {
            id: id.into(),
            name: id.into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms,
            input: Some(events),
        }
    }

    fn key_events(key: &str) -> Vec<InputEvent> {
        vec![
            InputEvent::Key {
                key: key.into(),
                pressed: true,
            },
            InputEvent::Key {
                key: key.into(),
                pressed: false,
            },
        ]
    }

    fn key_input_calls(key: &str) -> Vec<InputCall> {
        vec![
            InputCall::Key(key.into(), true),
            InputCall::Key(key.into(), false),
        ]
    }

    fn key_step(id: &str) -> Step {
        input_step(id, key_events("F2"), None)
    }

    fn stage(id: &str, steps: Vec<Step>) -> Stage {
        Stage {
            id: id.into(),
            name: id.into(),
            kind: StageKind::Other,
            map_name: "测试地图".into(),
            template_id: None,
            steps,
        }
    }

    fn stage_on_map(id: &str, name: &str, map_name: &str, steps: Vec<Step>) -> Stage {
        Stage {
            id: id.into(),
            name: name.into(),
            kind: StageKind::Other,
            map_name: map_name.into(),
            template_id: None,
            steps,
        }
    }

    /// 启用「当前地图」识别配置的方案，用于恢复时的地图一致性确认。
    fn map_aware_plan(mut plan: Plan) -> Plan {
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.is_default)
            .expect("默认模板");
        template.recognition_items.push(RecognitionItemConfig {
            item: RecognitionItemId::CurrentMap,
            config: RecognitionConfig::Text(TextRecognition {
                roi: Rect {
                    x: 0,
                    y: 0,
                    width: 10,
                    height: 10,
                },
                parse: TextParseRule::Whole {
                    trim: true,
                    strip_wrapper: None,
                    max_chars: None,
                },
            }),
            fallback: FailureFallback::default(),
        });
        plan
    }

    #[derive(Clone)]
    struct MapSnapshot {
        map_name: Arc<Mutex<Option<String>>>,
        auto_grind: Arc<Mutex<Option<bool>>>,
        is_dead: Arc<Mutex<Option<bool>>>,
        revive_available: Arc<Mutex<Option<bool>>>,
    }

    impl MapSnapshot {
        fn new(map_name: &str) -> Self {
            Self {
                map_name: Arc::new(Mutex::new(Some(map_name.to_string()))),
                auto_grind: Arc::new(Mutex::new(None)),
                is_dead: Arc::new(Mutex::new(Some(false))),
                revive_available: Arc::new(Mutex::new(Some(true))),
            }
        }

        fn set_map(&self, map_name: &str) {
            *self.map_name.lock().expect("锁可用") = Some(map_name.to_string());
        }

        fn set_dead(&self, dead: bool) {
            *self.is_dead.lock().expect("锁可用") = Some(dead);
        }

        fn set_auto_grind(&self, enabled: bool) {
            *self.auto_grind.lock().expect("锁可用") = Some(enabled);
        }

        fn set_revive_available(&self, available: bool) {
            *self.revive_available.lock().expect("锁可用") = Some(available);
        }
    }

    impl SnapshotRecognizer for MapSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &crate::plan::TemplateId,
            _items: &[RecognitionItemId],
            _window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            let position = RecognitionResult::Text {
                value: "100:100".into(),
            };
            snapshot.insert(RecognitionItemId::CharacterPosition, position.clone());
            let _ = history.resolve(
                RecognitionItemId::CharacterPosition,
                Some(position),
                Default::default(),
            );
            if let Some(map_name) = self.map_name.lock().expect("锁可用").clone() {
                let map = RecognitionResult::Text { value: map_name };
                snapshot.insert(RecognitionItemId::CurrentMap, map.clone());
                let _ = history.resolve(
                    RecognitionItemId::CurrentMap,
                    Some(map),
                    Default::default(),
                );
            }
            if let Some(enabled) = *self.auto_grind.lock().expect("锁可用") {
                let value = RecognitionResult::Boolean {
                    value: if enabled { BooleanOutcome::True } else { BooleanOutcome::False },
                };
                snapshot.insert(RecognitionItemId::AutoGrind, value.clone());
                let _ = history.resolve(RecognitionItemId::AutoGrind, Some(value), Default::default());
            }
            if let Some(dead) = *self.is_dead.lock().expect("锁可用") {
                let value = RecognitionResult::Boolean {
                    value: if dead {
                        BooleanOutcome::True
                    } else {
                        BooleanOutcome::False
                    },
                };
                snapshot.insert(RecognitionItemId::IsDead, value.clone());
                let _ = history.resolve(RecognitionItemId::IsDead, Some(value), Default::default());
            }
            if let Some(available) = *self.revive_available.lock().expect("锁可用") {
                let value = RecognitionResult::Boolean {
                    value: if available {
                        BooleanOutcome::True
                    } else {
                        BooleanOutcome::False
                    },
                };
                snapshot.insert(RecognitionItemId::ReviveAvailable, value.clone());
                let _ = history.resolve(
                    RecognitionItemId::ReviveAvailable,
                    Some(value),
                    Default::default(),
                );
            }
            snapshot
        }
    }

    fn route(id: &str, stages: Vec<Stage>) -> Route {
        Route {
            template_id: None,
            id: id.into(),
            name: id.into(),
            enabled: true,
            time_window: None,
            stages,
        }
    }

    fn plan_with(routes: Vec<Route>) -> Plan {
        let mut plan = Plan::new("p1", "测试方案");
        plan.route_plan.routes = routes;
        plan
    }

    fn noon() -> TimeOfDay {
        TimeOfDay::new(12, 0).expect("正午")
    }

    fn view() -> WindowView {
        WindowView {
            width: 1024,
            height: 768,
            origin_x: 0,
            origin_y: 0,
        }
    }

    fn services(input: &RecordingInput, snapshot: &TestSnapshot) -> Arc<ExecutionServices> {
        Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ))
    }

    struct ManualDispatcher {
        submitted: Mutex<Vec<RecognitionJob>>,
        completed: Mutex<VecDeque<RecognitionAck>>,
    }

    impl ManualDispatcher {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                submitted: Mutex::new(Vec::new()),
                completed: Mutex::new(VecDeque::new()),
            })
        }

        fn submitted(&self) -> Vec<RecognitionJob> {
            self.submitted.lock().expect("锁可用").clone()
        }

        fn jobs_for_lane(&self, lane: RecognitionLane) -> Vec<RecognitionJob> {
            self.submitted()
                .into_iter()
                .filter(|job| job.lane == lane)
                .collect()
        }

        fn complete(
            &self,
            job: &RecognitionJob,
            captured_at_ms: i64,
            values: &[(RecognitionItemId, RecognitionResult)],
        ) {
            let mut snapshot = Snapshot::new(job.window_fingerprint.clone(), captured_at_ms);
            let mut history = job.history.clone();
            for (item, result) in values {
                snapshot.insert(*item, result.clone());
                let _ = history.resolve(*item, Some(result.clone()), Default::default());
            }
            self.completed
                .lock()
                .expect("锁可用")
                .push_back(RecognitionAck {
                    job_id: job.job_id,
                    lane: job.lane,
                    instance_id: job.instance_id.clone(),
                    epoch: job.epoch,
                    snapshot,
                    history,
                });
        }
    }

    impl RecognitionDispatcher for ManualDispatcher {
        fn submit(&self, job: RecognitionJob) -> Result<(), String> {
            self.submitted.lock().expect("锁可用").push(job);
            Ok(())
        }

        fn try_recv(&self) -> Option<RecognitionAck> {
            self.completed.lock().expect("锁可用").pop_front()
        }
    }

    fn manual_services_with_input(
        input: impl InputDriver + 'static,
        snapshot: &TestSnapshot,
        dispatcher: &Arc<ManualDispatcher>,
    ) -> Arc<ExecutionServices> {
        Arc::new(
            ExecutionServices::new(
                input,
                snapshot.clone(),
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_recognition_hub(RecognitionHub::new(
                Arc::clone(dispatcher) as Arc<dyn RecognitionDispatcher>,
            )),
        )
    }

    fn manual_services(
        input: &RecordingInput,
        snapshot: &TestSnapshot,
        dispatcher: &Arc<ManualDispatcher>,
    ) -> Arc<ExecutionServices> {
        manual_services_with_input(input.clone(), snapshot, dispatcher)
    }

    fn player_value(x: u32, y: u32) -> RecognitionResult {
        RecognitionResult::Text {
            value: format!("{x}:{y}"),
        }
    }

    #[derive(Clone)]
    struct TransferRecordingInput {
        moves: Arc<Mutex<Vec<String>>>,
    }

    impl TransferRecordingInput {
        fn new() -> Self {
            Self {
                moves: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn move_count(&self) -> usize {
            self.moves.lock().expect("锁可用").len()
        }
    }

    impl InputDriver for TransferRecordingInput {
        fn click(&self, _point: ScreenPoint) -> Result<(), String> {
            Ok(())
        }

        fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
            self.moves
                .lock()
                .expect("锁可用")
                .push(format!("{},{}", point.x, point.y));
            Ok(())
        }

        fn transfer_move_click(&self, point: ScreenPoint) -> Result<(), String> {
            self.right_click(point)
        }

        fn key(&self, _key: &str, _pressed: bool) -> Result<(), String> {
            Ok(())
        }

        fn mouse_button(
            &self,
            _button: MouseButton,
            _pressed: bool,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn skipped_tree_root_keeps_round_running_without_failure() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);
        executor.tree = playact::BehaviorTreeBuilder::<ExecutionWorld>::new("skipped")
            .action("skip", |_| Status::Skipped)
            .build()
            .expect("构建跳过行为树");

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty());
        assert!(executor.active_round.is_some(), "Skipped 不应结束当前轮次");
        let events = executor.take_events();
        assert!(
            !events
                .iter()
                .any(|event| matches!(event.kind, RuntimeEventKind::StepFailed { .. })),
            "Skipped 不是失败，不应产生 StepFailed 事件: {events:?}"
        );
    }

    #[test]
    fn executor_tick_submits_recognition_job_without_blocking_and_applies_ack_later() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 1, "首次 tick 应只提交一个决策识别作业");
        assert_eq!(jobs[0].requested_at_ms, 0);
        assert_eq!(jobs[0].instance_id, InstanceId::from("i-1"));
        assert_eq!(jobs[0].window_handle, "0x1234");
        assert_eq!(jobs[0].window_fingerprint, "fp-1");
        assert!(
            snapshot.calls().is_empty(),
            "识别必须交给执行后端而不是在 tick 线程直接调用"
        );
        assert!(input.calls().is_empty(), "Ack 未回写前不得继续注入输入");
        assert!(executor.snapshot().is_none(), "Ack 未回写前不应有快照");
        assert!(executor.take_events().iter().all(|event| !matches!(
            event.kind,
            RuntimeEventKind::StepSucceeded { .. }
        )));

        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Decision).len(),
            1,
            "等待 Ack 期间不得重复提交识别"
        );

        dispatcher.complete(
            &jobs[0],
            50,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(
            input.calls(),
            vec![InputCall::Click(ScreenPoint::new(629, 334))]
        );
        assert_eq!(executor.snapshot().expect("决策快照").captured_at_ms, 50);
    }

    #[test]
    fn transfer_settle_position_probe_waits_for_ack_without_blocking_moves() {
        let input = TransferRecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services_with_input(input.clone(), &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 110, 100)])],
        )]);
        let mut executor = executor_with(plan, services);

        executor.tick(0, noon());
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 1);
        dispatcher.complete(
            &jobs[0],
            0,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );

        assert_eq!(executor.tick(10, noon()), ExecutorTick::Running);
        assert_eq!(input.move_count(), 1, "首次决策后应右键移动一次");

        assert_eq!(executor.tick(300, noon()), ExecutorTick::Running);
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 2, "停稳等待应提交人物坐标观测作业");
        assert_eq!(jobs[1].items, vec![RecognitionItemId::CharacterPosition]);
        assert_eq!(input.move_count(), 1, "坐标观测未返回前不得继续移动");

        assert_eq!(executor.tick(400, noon()), ExecutorTick::Running);
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Decision).len(),
            2,
            "等待坐标观测 Ack 期间不得重复提交"
        );
        assert_eq!(input.move_count(), 1);

        dispatcher.complete(
            &jobs[1],
            400,
            &[(RecognitionItemId::CharacterPosition, player_value(102, 100))],
        );
        assert_eq!(executor.tick(500, noon()), ExecutorTick::Running);
        assert_eq!(input.move_count(), 1, "第一次观测尚未确认停稳，继续等待");

        assert_eq!(executor.tick(700, noon()), ExecutorTick::Running);
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 3, "停稳轮询间隔到后再次提交坐标观测");
        assert_eq!(input.move_count(), 1);

        dispatcher.complete(
            &jobs[2],
            700,
            &[(RecognitionItemId::CharacterPosition, player_value(102, 100))],
        );
        assert_eq!(executor.tick(800, noon()), ExecutorTick::Running);
        assert_eq!(
            input.move_count(),
            2,
            "坐标稳定后应继续朝目标执行下一次右键移动"
        );
    }

    #[test]
    fn hud_refresh_is_latest_only_and_ack_is_drained_without_blocking_tick() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        executor.refresh_hud_snapshot(100);
        let hud_jobs = dispatcher.jobs_for_lane(RecognitionLane::Hud);
        assert_eq!(hud_jobs.len(), 1, "HUD 刷新应提交到独立通道");
        assert_eq!(hud_jobs[0].requested_at_ms, 100);
        assert!(executor.snapshot().is_none(), "HUD Ack 未返回前不得写回快照");

        executor.refresh_hud_snapshot(200);
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Hud).len(),
            1,
            "HUD 作业在途期间应合并刷新请求"
        );

        dispatcher.complete(
            &hud_jobs[0],
            100,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );
        assert_eq!(executor.tick(250, noon()), ExecutorTick::Running);
        let hud = executor.snapshot().expect("HUD 快照");
        assert_eq!(hud.captured_at_ms, 100);
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Decision).len(),
            1,
            "HUD Ack 不应影响决策识别的独立通道"
        );
    }

    #[test]
    fn async_resume_validation_waits_for_map_ack_before_starting_round() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map(
                    "s1",
                    "盟重省传送",
                    "盟重省",
                    vec![input_step("st-a", key_events("A"), None)],
                ),
                stage_on_map(
                    "s2",
                    "魔灵大陆挂机",
                    "魔灵大陆",
                    vec![input_step("st-b", key_events("B"), None)],
                ),
            ],
        )]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 1, "恢复校验应先提交当前地图识别");
        assert_eq!(jobs[0].items, vec![RecognitionItemId::CurrentMap]);
        assert!(input.calls().is_empty(), "地图 Ack 未返回前不得开始执行步骤");

        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Decision).len(),
            1,
            "等待 Ack 期间不得重复提交恢复校验识别"
        );
        assert!(input.calls().is_empty());

        dispatcher.complete(
            &jobs[0],
            50,
            &[(
                RecognitionItemId::CurrentMap,
                RecognitionResult::Text {
                    value: "魔灵大陆".into(),
                },
            )],
        );
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("恢复确认")
                    && message.contains("魔灵大陆")
                    && message.contains("s2")
            }),
            "地图确认后应写恢复确认日志：{logs:?}"
        );
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 2, "确认完成后才进入步骤识别");
        assert_eq!(input.calls().len(), 0);
        dispatcher.complete(
            &jobs[1],
            100,
            &[(
                RecognitionItemId::CurrentMap,
                RecognitionResult::Text {
                    value: "魔灵大陆".into(),
                },
            )],
        );
        assert_eq!(
            executor.tick(150, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ]
        );
    }

    #[test]
    fn threaded_recognition_services_complete_round_across_ticks() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = Arc::new(
            ExecutionServices::new(
                input.clone(),
                snapshot.clone(),
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_threaded_recognition(1, 8)
            .expect("启动识别线程池"),
        );
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut now_ms = 10;
        let completed = loop {
            match executor.tick(now_ms, noon()) {
                ExecutorTick::RoundCompleted { .. } => break true,
                _ => {
                    if std::time::Instant::now() >= deadline {
                        break false;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    now_ms += 10;
                }
            }
        };
        assert!(completed, "识别工作线程完成后应驱动步骤完成");
        assert_eq!(
            input.calls(),
            vec![InputCall::Click(ScreenPoint::new(629, 334))]
        );
    }

    #[test]
    fn executor_discards_stale_recognition_ack_after_abort() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 1);
        executor.abort(10);
        dispatcher.complete(
            &jobs[0],
            10,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert!(
            input.calls().is_empty(),
            "过期 Ack 不得触发新一轮步骤输入"
        );
        assert!(
            executor.world.snapshot.is_none(),
            "过期 Ack 不得写回执行世界"
        );
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Decision).len(),
            2,
            "中止后新一轮应提交新的识别作业"
        );
    }

    #[test]
    fn recognition_timeout_fails_step_without_waiting_forever() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(
            dispatcher.jobs_for_lane(RecognitionLane::Decision).len(),
            1
        );
        assert_eq!(
            executor.tick(
                crate::runtime::DEFAULT_RECOGNITION_TIMEOUT_MS + 1,
                noon()
            ),
            ExecutorTick::Running
        );
        let events = executor.take_events();
        assert!(
            events.iter().any(|event| matches!(
                &event.kind,
                RuntimeEventKind::StepFailed { reason, .. } if reason.contains("识别超时")
            )),
            "识别超时应以步骤失败收场: {events:?}"
        );
        assert!(input.calls().is_empty());
    }

    #[test]
    fn recognition_timeout_restarts_capture_and_discards_old_ack() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100).with_capture_recovery();
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let first = dispatcher.jobs_for_lane(RecognitionLane::Decision)[0].clone();
        assert_eq!(executor.tick(15_000, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.recoveries.load(Ordering::SeqCst), 1);
        assert_eq!(executor.tick(15_001, noon()), ExecutorTick::Running);
        let second = dispatcher.jobs_for_lane(RecognitionLane::Decision)[1].clone();
        assert_ne!(first.epoch, second.epoch);

        dispatcher.complete(
            &first,
            15_002,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );
        assert_eq!(executor.tick(15_002, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty());
        dispatcher.complete(
            &second,
            15_003,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );
        assert_eq!(
            executor.tick(15_003, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert_eq!(snapshot.recoveries.load(Ordering::SeqCst), 1);
    }

    struct RejectingDispatcher {
        blocked: AtomicBool,
        inner: Arc<ManualDispatcher>,
    }

    impl RecognitionDispatcher for RejectingDispatcher {
        fn submit(&self, job: RecognitionJob) -> Result<(), String> {
            if self.blocked.load(Ordering::SeqCst) {
                return Err("识别队列已满".to_string());
            }
            self.inner.submit(job)
        }

        fn try_recv(&self) -> Option<RecognitionAck> {
            self.inner.try_recv()
        }
    }

    #[test]
    fn rejected_recognition_job_is_retried_later_without_losing_command() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let inner = ManualDispatcher::new();
        let rejecting = Arc::new(RejectingDispatcher {
            blocked: AtomicBool::new(true),
            inner: Arc::clone(&inner),
        });
        let services = Arc::new(
            ExecutionServices::new(
                input.clone(),
                snapshot.clone(),
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_recognition_hub(RecognitionHub::new(
                Arc::clone(&rejecting) as Arc<dyn RecognitionDispatcher>,
            )),
        );
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert!(
            inner.jobs_for_lane(RecognitionLane::Decision).is_empty(),
            "队列拒绝时不得阻塞，也不得丢弃识别命令"
        );
        assert!(input.calls().is_empty());

        rejecting.blocked.store(false, Ordering::SeqCst);
        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        let jobs = inner.jobs_for_lane(RecognitionLane::Decision);
        assert_eq!(jobs.len(), 1, "下一帧应重试提交暂存的识别命令");
        assert_eq!(jobs[0].requested_at_ms, 0, "保留命令原始请求时间");

        inner.complete(
            &jobs[0],
            50,
            &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
        );
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
    }

    #[test]
    fn permanently_rejected_recognition_command_times_out_instead_of_hanging() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = Arc::new(
            ExecutionServices::new(
                input.clone(),
                snapshot.clone(),
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_recognition_hub(RecognitionHub::new(
                Arc::new(PermanentlyRejectingDispatcher) as Arc<dyn RecognitionDispatcher>,
            )),
        );
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(
            executor.tick(
                crate::runtime::DEFAULT_RECOGNITION_TIMEOUT_MS + 1,
                noon()
            ),
            ExecutorTick::Running
        );
        let events = executor.take_events();
        assert!(
            events.iter().any(|event| matches!(
                &event.kind,
                RuntimeEventKind::StepFailed { reason, .. } if reason.contains("识别超时")
            )),
            "长期队列满导致命令无法提交时也应超时失败: {events:?}"
        );
        assert!(input.calls().is_empty());
    }

    #[test]
    fn async_execution_logs_round_recognition_ack_and_input_actions() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let dispatcher = ManualDispatcher::new();
        let services = manual_services(&input, &snapshot, &dispatcher);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        let (_, logs) = crate::runtime::logging::test_capture::capture(|| {
            assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
            let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
            assert_eq!(jobs.len(), 1);
            dispatcher.complete(
                &jobs[0],
                50,
                &[(RecognitionItemId::CharacterPosition, player_value(100, 100))],
            );
            assert_eq!(
                executor.tick(100, noon()),
                ExecutorTick::RoundCompleted {
                    route_id: RouteId::from("r1"),
                    round: 1
                }
            );
            jobs[0].job_id
        });
        // job_id 在闭包后不可再用：直接按日志特征断言
        assert!(
            logs.iter()
                .any(|line| line.contains("[i-1]") && line.contains("提交识别请求")),
            "缺少识别请求提交日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("[i-1]") && line.contains("收到识别 Ack")),
            "缺少识别 Ack 日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("[i-1]") && line.contains("开始轮次") && line.contains("r1")),
            "缺少轮次开始日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("[i-1]") && line.contains("注入输入") && line.contains("点击")),
            "缺少输入注入日志: {logs:?}"
        );
    }

    #[derive(Clone)]
    struct PopupSnapshot {
        signatures: Arc<Mutex<VecDeque<Option<FrameSignature>>>>,
        recoveries: Arc<AtomicUsize>,
        visible_after_recovery: Option<usize>,
    }

    impl PopupSnapshot {
        fn new(signatures: Vec<Option<FrameSignature>>) -> Self {
            Self {
                signatures: Arc::new(Mutex::new(signatures.into())),
                recoveries: Arc::new(AtomicUsize::new(0)),
                visible_after_recovery: None,
            }
        }

        fn visible_after_recovery(mut self, count: usize) -> Self {
            self.visible_after_recovery = Some(count);
            self
        }

        fn recovery_count(&self) -> usize {
            self.recoveries.load(Ordering::SeqCst)
        }
    }

    impl SnapshotRecognizer for PopupSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &crate::plan::TemplateId,
            _items: &[RecognitionItemId],
            _window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            let value = player_value(100, 100);
            snapshot.insert(RecognitionItemId::CharacterPosition, value.clone());
            let _ = history.resolve(
                RecognitionItemId::CharacterPosition,
                Some(value),
                Default::default(),
            );
            snapshot
        }

        fn frame_signature(&self, _window_handle: &str) -> Option<FrameSignature> {
            if self.visible_after_recovery.is_some_and(|count| self.recovery_count() >= count) {
                return Some(popup_frame());
            }
            self.signatures
                .lock()
                .expect("锁可用")
                .pop_front()
                .flatten()
        }

        fn recover_capture(&self, _window_handle: &str) -> bool {
            if self.visible_after_recovery.is_none() {
                return false;
            }
            self.recoveries.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    fn frame_signature_with_rect(rect: Option<(u32, u32, u32, u32)>) -> FrameSignature {
        let mut image = image::RgbaImage::from_pixel(128, 96, image::Rgba([0, 0, 0, 255]));
        if let Some((x, y, width, height)) = rect {
            for py in y..y + height {
                for px in x..x + width {
                    image.put_pixel(px, py, image::Rgba([255, 255, 255, 255]));
                }
            }
        }
        FrameSignature::from_image(&image)
    }

    fn flat_frame() -> FrameSignature {
        frame_signature_with_rect(None)
    }

    fn popup_frame() -> FrameSignature {
        frame_signature_with_rect(Some((20, 16, 80, 60)))
    }

    /// 模拟整屏分散的镜头/动画变化（约 8.3% 采样格），并非集中弹窗。
    fn broad_camera_shift_frame() -> FrameSignature {
        let mut image = image::RgbaImage::from_pixel(640, 480, image::Rgba([0, 0, 0, 255]));
        for gy in (0..48u32).step_by(3) {
            for gx in (0..64u32).step_by(4) {
                for py in gy * 10..gy * 10 + 10 {
                    for px in gx * 10..gx * 10 + 10 {
                        image.put_pixel(px, py, image::Rgba([255, 255, 255, 255]));
                    }
                }
            }
        }
        FrameSignature::from_image(&image)
    }

    fn popup_plan() -> Plan {
        let interact = Step {
            id: "st-interact".into(),
            name: "点击传送阵".into(),
            is_ui_operation: false,
            screen_point: Some(Point { x: 242, y: 265 }),
            coordinate: Some(Point { x: 101, y: 100 }),
            delay_ms: None,
            input: None,
        };
        let ui = Step {
            id: "st-popup".into(),
            name: "点击弹窗".into(),
            is_ui_operation: true,
            screen_point: Some(Point { x: 616, y: 232 }),
            coordinate: Some(Point { x: 101, y: 100 }),
            delay_ms: None,
            input: None,
        };
        plan_with(vec![route("r1", vec![stage("s1", vec![interact, ui])])])
    }

    #[test]
    fn popup_click_waits_for_screen_change_after_interaction_click() {
        let input = RecordingInput::new();
        let snapshot = PopupSnapshot::new(vec![
            Some(flat_frame()),
            Some(flat_frame()),
            Some(popup_frame()),
        ]);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut executor = executor_with(popup_plan(), services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(
            input.calls().len(),
            1,
            "交互步骤点击应立即执行，弹窗点击必须等待画面变化"
        );
        assert!(executor.take_events().iter().all(|event| !matches!(
            &event.kind,
            RuntimeEventKind::StepSucceeded { step_index: 1, .. }
        )));

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(
            input.calls().len(),
            1,
            "弹窗画面尚未变化前不得执行 UI 点击"
        );

        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 2);
        assert_eq!(
            input.calls()[1],
            InputCall::Click(ScreenPoint::new(616, 232))
        );
    }

    #[test]
    fn popup_click_wait_survives_window_sync_when_handle_is_unchanged() {
        let input = RecordingInput::new();
        let snapshot = PopupSnapshot::new(vec![
            Some(flat_frame()),
            Some(flat_frame()),
            Some(popup_frame()),
        ]);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut executor = executor_with(popup_plan(), services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(input.calls().len(), 1);

        // 扫描线程会周期性同步同一窗口的视图，不能因此丢掉已开始的弹窗等待。
        executor.update_window("0x1234".into(), view());

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(
            input.calls().len(),
            1,
            "窗口同步后画面尚未变化前仍不得执行 UI 点击"
        );

        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 2);
        assert_eq!(
            input.calls()[1],
            InputCall::Click(ScreenPoint::new(616, 232))
        );
    }

    #[test]
    fn async_map_transition_check_waits_after_delayed_refresh_ack() {
        let input = RecordingInput::new();
        let dispatcher = ManualDispatcher::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = manual_services(&input, &snapshot, &dispatcher);
        let ui_step = Step {
            id: "st-ui".into(),
            name: "点击弹窗".into(),
            is_ui_operation: true,
            screen_point: Some(Point { x: 900, y: 300 }),
            coordinate: Some(Point { x: 100, y: 100 }),
            delay_ms: None,
            input: None,
        };
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map("s1", "盟重省传送", "盟重省", vec![ui_step]),
                stage_on_map(
                    "s2",
                    "魔灵大陆挂机",
                    "魔灵大陆",
                    vec![coordinate_step("st-target", 104, 100)],
                ),
            ],
        )]));
        let mut executor = executor_with(plan, services);

        let mut map_name = "盟重省".to_string();
        let mut completed_jobs = 0usize;
        let mut now_ms = 0i64;
        let mut complete_new_jobs = |now_ms: i64, map_name: &str| {
            let jobs = dispatcher.jobs_for_lane(RecognitionLane::Decision);
            for job in jobs.iter().skip(completed_jobs) {
                let mut values = Vec::new();
                if job.items.contains(&RecognitionItemId::CharacterPosition) {
                    values.push((
                        RecognitionItemId::CharacterPosition,
                        player_value(100, 100),
                    ));
                }
                if job.items.contains(&RecognitionItemId::CurrentMap) {
                    values.push((
                        RecognitionItemId::CurrentMap,
                        RecognitionResult::Text {
                            value: map_name.to_string(),
                        },
                    ));
                }
                dispatcher.complete(job, now_ms, &values);
            }
            completed_jobs = jobs.len();
        };

        // 第一阶段点击后，异步识别刷新返回旧地图，不应在旧地图继续执行下一阶段步骤。
        for _ in 0..40 {
            let outcome = executor.tick(now_ms, noon());
            complete_new_jobs(now_ms, &map_name);
            now_ms += 50;
            if matches!(outcome, ExecutorTick::RoundCompleted { .. }) {
                break;
            }
        }
        assert_eq!(
            input.calls(),
            vec![InputCall::Click(ScreenPoint::new(900, 300))],
            "地图仍为盟重省时不得在旧地图执行魔灵大陆阶段步骤"
        );

        map_name = "魔灵大陆".into();
        let mut completed = false;
        for _ in 0..120 {
            if matches!(
                executor.tick(now_ms, noon()),
                ExecutorTick::RoundCompleted { .. }
            ) {
                completed = true;
                break;
            }
            complete_new_jobs(now_ms, &map_name);
            now_ms += 50;
        }
        assert!(completed, "地图切换到魔灵大陆后应继续完成后续步骤");
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Click(ScreenPoint::new(900, 300)),
                InputCall::Click(ScreenPoint::new(725, 302)),
            ],
            "应等地图切换后才执行下一阶段目标点击"
        );
    }

    #[test]
    fn popup_click_ignores_broad_screen_shift_and_waits_for_actual_popup() {
        let input = RecordingInput::new();
        let snapshot = PopupSnapshot::new(vec![
            Some(flat_frame()),
            Some(broad_camera_shift_frame()),
            Some(popup_frame()),
        ]);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut executor = executor_with(popup_plan(), services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(input.calls().len(), 1);
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(
            input.calls().len(),
            1,
            "整屏分散变化不应被误判为弹窗出现而提前点击"
        );
        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 2);
        assert_eq!(
            input.calls()[1],
            InputCall::Click(ScreenPoint::new(616, 232))
        );
    }

    #[test]
    fn popup_click_fails_without_clicking_world_when_popup_never_appears() {
        let input = RecordingInput::new();
        let mut signatures = vec![Some(flat_frame())];
        signatures.extend(std::iter::repeat_with(|| Some(flat_frame())).take(100));
        let snapshot = PopupSnapshot::new(signatures);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut plan = popup_plan();
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(input.calls().len(), 1);
        let mut now_ms = 0;
        loop {
            now_ms += 150;
            let result = executor.tick(now_ms, noon());
            if matches!(result, ExecutorTick::RoundFailed { .. }) {
                break;
            }
            assert!(
                now_ms <= crate::runtime::POPUP_WAIT_TIMEOUT_MS + 300,
                "等待弹窗超时后应失败而不是无限等待"
            );
        }
        assert_eq!(
            input.calls().len(),
            1,
            "弹窗未出现时不得在游戏世界执行 UI 点击"
        );
        let events = executor.take_events();
        assert!(
            events.iter().any(|event| matches!(
                &event.kind,
                RuntimeEventKind::StepFailed { reason, .. }
                    if reason.contains("等待弹窗出现超时")
            )),
            "超时原因应写入步骤失败事件: {events:?}"
        );
    }

    #[test]
    fn popup_capture_restarts_at_ten_second_intervals_then_clicks_when_visible() {
        let input = RecordingInput::new();
        let snapshot = PopupSnapshot::new(vec![Some(flat_frame()); 8])
            .visible_after_recovery(3);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut executor = executor_with(popup_plan(), services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(input.calls().len(), 1);
        assert_eq!(executor.tick(5_000, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.recovery_count(), 1);
        assert_eq!(executor.tick(14_999, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.recovery_count(), 1);
        assert_eq!(executor.tick(15_000, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.recovery_count(), 2);
        assert_eq!(executor.tick(24_999, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.recovery_count(), 2);
        assert_eq!(executor.tick(25_000, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.recovery_count(), 3);
        assert_eq!(input.calls().len(), 1, "恢复期间不得盲点 UI");
        assert_eq!(
            executor.tick(25_150, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert_eq!(input.calls().len(), 2);
    }

    #[test]
    fn popup_capture_recovery_stops_after_three_attempts_without_clicking() {
        let input = RecordingInput::new();
        let snapshot = PopupSnapshot::new(vec![Some(flat_frame()); 8])
            .visible_after_recovery(usize::MAX);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut plan = popup_plan();
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        for now_ms in [5_000, 15_000, 25_000] {
            assert_eq!(executor.tick(now_ms, noon()), ExecutorTick::Running);
        }
        assert_eq!(snapshot.recovery_count(), 3);
        assert!(matches!(
            executor.tick(35_000, noon()),
            ExecutorTick::RoundFailed { .. }
        ));
        assert_eq!(input.calls().len(), 1);
    }

    #[test]
    fn popup_click_falls_back_when_frame_signature_is_unavailable() {
        let input = RecordingInput::new();
        let snapshot = PopupSnapshot::new(vec![None]);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut executor = executor_with(popup_plan(), services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(
            input.calls().len(),
            2,
            "无法采集画面签名时保持原有直接点击行为"
        );
    }

    struct PermanentlyRejectingDispatcher;

    impl RecognitionDispatcher for PermanentlyRejectingDispatcher {
        fn submit(&self, _job: RecognitionJob) -> Result<(), String> {
            Err("识别队列已满".to_string())
        }

        fn try_recv(&self) -> Option<RecognitionAck> {
            None
        }
    }

    fn executor_with(plan: Plan, services: Arc<ExecutionServices>) -> InstanceExecutor {
        InstanceExecutor::new(
            InstanceConfig {
                instance_id: InstanceId::from("i-1"),
                plan: Arc::new(plan),
                window_handle: "0x1234".into(),
                window_fingerprint: "fp-1".into(),
                view: view(),
                seed: 42,
            },
            services,
        )
        .expect("编译方案")
    }

    #[test]
    fn coordinate_step_clicks_mapped_screen_point_and_settles_round() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services.clone());

        let outcome = executor.tick(1_000, noon());

        assert_eq!(
            outcome,
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(
            input.calls(),
            vec![InputCall::Click(ScreenPoint::new(629, 334))]
        );
        let calls = snapshot.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].template_id,
            crate::plan::TemplateId::from("default")
        );
        assert_eq!(calls[0].handle, "0x1234");
        assert_eq!(calls[0].fingerprint, "fp-1");
        assert_eq!(calls[0].now_ms, 1_000);
        assert!(
            calls[0]
                .items
                .contains(&crate::plan::RecognitionItemId::CharacterPosition)
        );

        let scheduler = services.scheduler.lock().expect("锁可用");
        assert!(scheduler.active().is_none(), "步骤结束后应释放租约");
        assert_eq!(scheduler.queue().count(), 0);
        drop(scheduler);

        let events = executor.take_events();
        assert_eq!(events.len(), 3);
        assert_eq!(
            events[0].kind,
            RuntimeEventKind::RoundStarted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert_eq!(
            events[1].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 0,
            }
        );
        assert_eq!(
            events[2].kind,
            RuntimeEventKind::RoundSettled {
                route_id: RouteId::from("r1"),
                round: 1,
                steps_completed: 1,
                duration_ms: 0,
            }
        );
        for event in &events {
            assert_eq!(event.instance_id, Some(InstanceId::from("i-1")));
            assert_eq!(event.at_ms, 1_000);
        }

        let progress = executor.progress().expect("进度检查点");
        assert_eq!(progress.plan_id, "p1".into());
        assert_eq!(progress.route_id, "r1".into());
        assert_eq!(progress.stage_id, "s1".into());
        assert_eq!(progress.step_index, 1);
        assert_eq!(progress.round, 1);
        assert_eq!(progress.saved_at, 1_000);
    }

    #[test]
    fn executor_exposes_the_latest_snapshot() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);
        assert!(executor.snapshot().is_none());

        executor.tick(0, noon());

        let latest = executor.snapshot().expect("步骤开始后应有快照");
        assert_eq!(
            latest.get(crate::plan::RecognitionItemId::CharacterPosition),
            Some(&RecognitionResult::Text {
                value: "100:100".into()
            })
        );
    }

    #[test]
    fn refresh_hud_snapshot_updates_display_snapshot_without_overwriting_decision_snapshot() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);
        executor.tick(0, noon());
        assert_eq!(
            executor
                .world
                .snapshot
                .as_ref()
                .expect("决策快照")
                .captured_at_ms,
            0
        );

        executor.refresh_hud_snapshot(1_500);
        let latest = executor.snapshot().expect("HUD 快照");
        assert_eq!(latest.captured_at_ms, 1_500);
        assert_eq!(
            latest.get(crate::plan::RecognitionItemId::CharacterPosition),
            Some(&RecognitionResult::Text {
                value: "100:100".into()
            })
        );
        assert_eq!(
            executor
                .world
                .snapshot
                .as_ref()
                .expect("决策快照")
                .captured_at_ms,
            0,
            "HUD 刷新不得覆盖决策快照"
        );

        let fresh_decision = Snapshot::new("fp-1", 1_700);
        executor.world.snapshot = Some(fresh_decision);
        assert_eq!(
            executor.snapshot().expect("展示快照").captured_at_ms,
            1_700,
            "决策快照更新时界面应展示更新的快照"
        );
    }

    #[test]
    fn input_events_are_replayed_in_recorded_order() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let events = vec![
            InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            },
            InputEvent::Key {
                key: "F2".into(),
                pressed: false,
            },
            InputEvent::MouseButton {
                button: MouseButton::Left,
                pressed: true,
            },
            InputEvent::MouseButton {
                button: MouseButton::Left,
                pressed: false,
            },
        ];
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![input_step("st1", events, None)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(500, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("F2".into(), true),
                InputCall::Key("F2".into(), false),
                InputCall::Mouse(MouseButton::Left, true),
                InputCall::Mouse(MouseButton::Left, false),
            ]
        );
    }

    #[test]
    fn stage_template_binding_is_used_for_step_recognition() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let mut plan = plan_with(vec![route(
            "r1",
            vec![Stage {
                template_id: Some("tpl-gom".into()),
                ..stage("s1", vec![key_step("st1")])
            }],
        )]);
        plan.map_templates.push(crate::plan::MapTemplate {
            id: "tpl-gom".into(),
            name: "蜈蚣洞".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: Vec::new(),
        });
        let mut executor = executor_with(plan, services);

        executor.tick(500, noon());

        let calls = snapshot.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].template_id, "tpl-gom".into());
    }

    #[test]
    fn delay_step_releases_the_lease_while_waiting() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let step = Step {
            delay_ms: Some(500),
            ..coordinate_step("st1", 102, 101)
        };
        let plan = plan_with(vec![route("r1", vec![stage("s1", vec![step])])]);
        let mut executor = executor_with(plan, services.clone());

        assert_eq!(executor.tick(1_000, noon()), ExecutorTick::Running);
        let first = executor.take_events();
        assert_eq!(first.len(), 1);
        assert!(matches!(
            first[0].kind,
            RuntimeEventKind::RoundStarted {
                route_id: _,
                round: 1
            }
        ));
        assert_eq!(input.calls().len(), 1, "输入只注入一次");
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none(),
            "等待延迟期间不应持有租约"
        );

        assert_eq!(executor.tick(1_499, noon()), ExecutorTick::Running);
        assert!(executor.take_events().is_empty());
        assert_eq!(input.calls().len(), 1, "等待期间不重复注入");
        assert_eq!(snapshot.calls().len(), 1, "等待期间不重复识别");

        assert_eq!(
            executor.tick(1_500, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let events = executor.take_events();
        assert_eq!(events.len(), 2);
        assert_eq!(
            events[0].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 0,
            }
        );
        assert_eq!(
            events[1].kind,
            RuntimeEventKind::RoundSettled {
                route_id: RouteId::from("r1"),
                round: 1,
                steps_completed: 1,
                duration_ms: 500,
            }
        );
        assert_eq!(input.calls().len(), 1);
    }

    #[test]
    fn delay_only_step_does_not_touch_lease_or_input() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::empty();
        let services = services(&input, &snapshot);
        let step = Step {
            id: "st1".into(),
            name: "st1".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: Some(200),
            input: None,
        };
        let plan = plan_with(vec![route("r1", vec![stage("s1", vec![step])])]);
        let mut executor = executor_with(plan, services.clone());

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(snapshot.calls().len(), 1, "步骤开始仍是一次决策点");
        assert!(input.calls().is_empty());
        let scheduler = services.scheduler.lock().expect("锁可用");
        assert!(scheduler.active().is_none());
        assert_eq!(scheduler.queue().count(), 0);
        drop(scheduler);

        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert!(input.calls().is_empty());
    }

    #[test]
    fn failed_step_retries_at_stage_level_and_releases_lease_each_attempt() {
        let input = RecordingInput::scripted(vec![true, true, true]);
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services.clone());

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let events = executor.take_events();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            &events[1].kind,
            RuntimeEventKind::StepFailed {
                stage_id,
                step_index: 0,
                attempt: 1,
                max_attempts: 3,
                reason,
            } if stage_id == &crate::plan::StageId::from("s1") && reason.contains("输入注入失败")
        ));
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );
        assert_eq!(input.calls().len(), 1);

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        let events = executor.take_events();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0].kind,
            RuntimeEventKind::StepFailed {
                attempt: 2,
                max_attempts: 3,
                ..
            }
        ));

        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let events = executor.take_events();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            &events[0].kind,
            RuntimeEventKind::StepFailed {
                attempt: 3,
                max_attempts: 3,
                ..
            }
        ));
        assert_eq!(
            events[1].kind,
            RuntimeEventKind::RoundSettled {
                route_id: RouteId::from("r1"),
                round: 1,
                steps_completed: 0,
                duration_ms: 200,
            }
        );
        assert_eq!(input.calls().len(), 3);
        assert_eq!(snapshot.calls().len(), 3, "每次重试都重新取决策点快照");
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );
        assert_eq!(executor.progress().expect("进度").step_index, 0);
    }

    #[test]
    fn stage_retry_restarts_from_the_first_step_and_recovers() {
        // 调用顺序：A+ A- B+(失败) → 重试 A+ A- B+ B-
        let input = RecordingInput::scripted(vec![false, false, true, false, false, false, false]);
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage(
                "s1",
                vec![
                    input_step("st-a", key_events("A"), None),
                    input_step("st-b", key_events("B"), None),
                ],
            )],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        let first = executor.take_events();
        assert_eq!(first.len(), 3);
        assert_eq!(
            first[1].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 0,
            }
        );
        assert!(matches!(
            &first[2].kind,
            RuntimeEventKind::StepFailed {
                stage_id,
                step_index: 1,
                attempt: 1,
                max_attempts: 3,
                ..
            } if stage_id == &crate::plan::StageId::from("s1")
        ));
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
            ]
        );

        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let second = executor.take_events();
        assert_eq!(second.len(), 3);
        assert_eq!(
            second[0].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 0,
            }
        );
        assert_eq!(
            second[1].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 1,
            }
        );
        assert_eq!(
            second[2].kind,
            RuntimeEventKind::RoundSettled {
                route_id: RouteId::from("r1"),
                round: 1,
                steps_completed: 2,
                duration_ms: 100,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ]
        );
    }

    #[test]
    fn multi_stage_route_runs_stages_in_order_and_reports_progress() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![
                stage("s1", vec![key_step("st1"), key_step("st2")]),
                stage("s2", vec![key_step("st3")]),
            ],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let events = executor.take_events();
        assert_eq!(events.len(), 5);
        assert_eq!(
            events[1].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 0,
            }
        );
        assert_eq!(
            events[2].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 1,
            }
        );
        assert_eq!(
            events[3].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s2".into(),
                step_index: 0,
            }
        );
        assert_eq!(
            events[4].kind,
            RuntimeEventKind::RoundSettled {
                route_id: RouteId::from("r1"),
                round: 1,
                steps_completed: 3,
                duration_ms: 0,
            }
        );
        let progress = executor.progress().expect("进度检查点");
        assert_eq!(progress.stage_id, "s2".into());
        assert_eq!(progress.step_index, 1);
    }

    #[test]
    fn normal_round_completion_keeps_current_route_even_when_other_routes_are_eligible() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("测试地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let window = TimeWindow {
            start: TimeOfDay::new(22, 0).expect("时刻"),
            end: TimeOfDay::new(2, 0).expect("时刻"),
        };
        let plan = plan_with(vec![
            route("r1", vec![stage("s1", vec![key_step("a")])]),
            Route {
                enabled: false,
                ..route("disabled", vec![stage("s2", vec![key_step("b")])])
            },
            route("r2", vec![stage("s3", vec![key_step("c")])]),
            Route {
                time_window: Some(window),
                ..route("night", vec![stage("s4", vec![key_step("d")])])
            },
        ]);
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        executor.take_events();
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2
            },
            "角色存活且未回城时完成路线仍应留在原路线"
        );
        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 3
            },
            "继续在当前路线运行"
        );
        assert_eq!(
            executor.tick(300, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 4
            }
        );
        assert_eq!(
            executor.tick(400, TimeOfDay::new(23, 0).expect("深夜")),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 5
            }
        );
    }

    #[test]
    fn time_window_can_leave_the_executor_idle() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let window = TimeWindow {
            start: TimeOfDay::new(22, 0).expect("时刻"),
            end: TimeOfDay::new(2, 0).expect("时刻"),
        };
        let plan = plan_with(vec![Route {
            time_window: Some(window),
            ..route("night", vec![stage("s1", vec![key_step("st1")])])
        }]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Idle);
        assert!(input.calls().is_empty());
        assert!(snapshot.calls().is_empty());
        assert!(executor.take_events().is_empty());
    }

    #[test]
    fn loop_forever_false_stops_after_current_route_without_switching() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("测试地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut plan = plan_with(vec![
            route("r1", vec![stage("s1", vec![key_step("a")])]),
            route("r2", vec![stage("s2", vec![key_step("b")])]),
        ]);
        plan.route_plan.rotation.loop_forever = false;
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        executor.take_events();
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Idle);
        assert_eq!(executor.tick(200, noon()), ExecutorTick::Idle);
        assert_eq!(input.calls().len(), 2);
    }

    #[test]
    fn random_rotation_picks_only_enabled_eligible_routes_on_death_switch() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("测试地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let window = TimeWindow {
            start: TimeOfDay::new(22, 0).expect("时刻"),
            end: TimeOfDay::new(2, 0).expect("时刻"),
        };
        let mut plan = plan_with(vec![
            route("r1", vec![stage("s1", vec![key_step("a")])]),
            Route {
                enabled: false,
                ..route("disabled", vec![stage("s2", vec![key_step("b")])])
            },
            route("r2", vec![stage("s3", vec![key_step("c")])]),
            Route {
                time_window: Some(window),
                ..route("night", vec![stage("s4", vec![key_step("d")])])
            },
        ]);
        plan.route_plan.rotation.mode = crate::plan::RouteRotationMode::Random;
        let mut executor = executor_with(plan, services);

        let ExecutorTick::RoundCompleted { route_id, round } = executor.tick(0, noon()) else {
            panic!("首轮应完成");
        };
        assert_eq!(round, 1);
        let mut picked = vec![route_id.0];
        executor.take_events();

        for step in 0..16_i64 {
            let now = 100 + step * 100;
            snapshot.set_dead(true);
            executor.refresh_hud_snapshot(now);
            assert_eq!(executor.tick(now, noon()), ExecutorTick::Running);
            snapshot.set_dead(false);
            executor.refresh_hud_snapshot(now + 20);
            let ExecutorTick::RoundCompleted { route_id, round: n } =
                executor.tick(now + 30, noon())
            else {
                panic!("第 {step} 次死亡复活切换后应完成");
            };
            assert_eq!(n, u32::try_from(step).expect("轮次") + 2);
            picked.push(route_id.0);
            executor.take_events();
        }

        assert!(picked.iter().all(|id| id == "r1" || id == "r2"));
        assert!(picked.iter().any(|id| id == "r1"));
        assert!(picked.iter().any(|id| id == "r2"));
    }

    #[test]
    fn death_return_to_safe_zone_map_switches_next_route() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("神灵大陆");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map("s1", "盟重省", "盟重省", vec![key_step("A")]),
                    stage_on_map("s2", "魔灵大陆", "魔灵大陆", vec![key_step("B")]),
                    stage_on_map(
                        "s3",
                        "神灵大陆",
                        "神灵大陆",
                        vec![input_step("st-c", key_events("C"), Some(500))],
                    ),
                ],
            ),
            route(
                "r2",
                vec![stage_on_map(
                    "s4",
                    "魔灵大陆",
                    "魔灵大陆",
                    vec![input_step("st-d", key_events("D"), None)],
                )],
            ),
        ]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        executor.take_events();

        // 角色在神灵大陆死亡，回城到安全区（路线首环节地图盟重省）。
        snapshot.set_revive_available(false);
        snapshot.set_map("盟重省");
        executor.refresh_hud_snapshot(100);
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 2,
            },
            "回到路线首环节安全区地图后应切换到下一条路线"
        );
        let calls = input.calls();
        assert!(
            calls
                .iter()
                .any(|call| matches!(call, InputCall::Key(key, true) if key == "D")),
            "应执行下一条路线步骤：{calls:?}"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("安全区") && message.contains("切换下一条路线")
            }),
            "应记录回城安全区与路线切换日志：{logs:?}"
        );
    }

    #[test]
    fn return_to_route_start_map_from_another_start_map_switches_next_route() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("魔灵大陆");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map("s1", "盟重省", "盟重省", vec![key_step("A")]),
                    stage_on_map(
                        "s2",
                        "魔灵大陆",
                        "魔灵大陆",
                        vec![input_step("st-b", key_events("B"), Some(500))],
                    ),
                    stage_on_map(
                        "s3",
                        "神灵大陆",
                        "神灵大陆",
                        vec![input_step("st-c", key_events("C"), None)],
                    ),
                ],
            ),
            route(
                "r2",
                vec![stage_on_map(
                    "s4",
                    "魔灵大陆挂机",
                    "魔灵大陆",
                    vec![input_step("st-d", key_events("D"), None)],
                )],
            ),
        ]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        executor.take_events();

        // 角色在魔灵大陆（同时是 r2 起始地图）正常回城到 r1 起始地图盟重省。
        snapshot.set_map("盟重省");
        executor.refresh_hud_snapshot(100);
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 2,
            },
            "从其他起始/安全区地图回到当前线路起始地图时也应切换下一条路线"
        );
        let calls = input.calls();
        assert!(
            calls
                .iter()
                .any(|call| matches!(call, InputCall::Key(key, true) if key == "D")),
            "应执行下一条路线步骤：{calls:?}"
        );
    }

    #[test]
    fn death_revive_waits_until_returning_to_start_map_before_switching_route() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("测试地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = plan_with(vec![
            route(
                "r1",
                vec![stage(
                    "s1",
                    vec![input_step("st-a", key_events("A"), Some(500))],
                )],
            ),
            route(
                "r2",
                vec![stage(
                    "s2",
                    vec![input_step("st-b", key_events("B"), None)],
                )],
            ),
        ]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        executor.take_events();

        snapshot.set_dead(true);
        snapshot.set_revive_available(false);
        executor.refresh_hud_snapshot(100);
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert!(
            !input
                .calls()
                .iter()
                .any(|call| matches!(call, InputCall::Key(key, _) if key == "B")),
            "死亡后不应切换路线"
        );

        snapshot.set_dead(false);
        snapshot.set_revive_available(false);
        snapshot.set_map("野外");
        executor.refresh_hud_snapshot(150);
        assert_eq!(
            executor.tick(150, noon()),
            ExecutorTick::Running,
            "角色尚未回到路线起始地图时不得切换路线"
        );
        assert!(
            !input
                .calls()
                .iter()
                .any(|call| matches!(call, InputCall::Key(key, _) if key == "B")),
            "仍在其他地图时不得切换路线"
        );

        snapshot.set_map("测试地图");
        executor.refresh_hud_snapshot(200);
        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 2,
            },
            "角色已回到起始地图且未死亡时应切换，即使复活状态不可用"
        );
        assert!(
            input
                .calls()
                .iter()
                .any(|call| matches!(call, InputCall::Key(key, _) if key == "B")),
            "切换后应执行下一条路线: {:?}",
            input.calls()
        );
    }

    #[test]
    fn resume_conflict_in_route_start_map_keeps_checkpoint_route() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("盟重省");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map(
                        "s1",
                        "盟重省传送",
                        "盟重省",
                        vec![input_step("st-a", key_events("A"), None)],
                    ),
                    stage_on_map(
                        "s2",
                        "神灵大陆挂机",
                        "神灵大陆",
                        vec![input_step("st-b", key_events("B"), None)],
                    ),
                ],
            ),
            route(
                "r2",
                vec![stage_on_map(
                    "s3",
                    "魔灵大陆挂机",
                    "魔灵大陆",
                    vec![input_step("st-c", key_events("C"), None)],
                )],
            ),
        ]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            },
            "继续服务时应保持检查点路线"
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ],
            "应从原路线当前地图环节恢复"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("恢复冲突")
                    && message.contains("路线 r1")
                    && message.contains("r1")
            }),
            "保持路线应记录冲突处理结果：{logs:?}"
        );
    }

    #[test]
    fn death_during_active_round_aborts_and_waits_revive_before_switching() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("测试地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = plan_with(vec![
            route(
                "r1",
                vec![stage(
                    "s1",
                    vec![input_step("st-a", key_events("A"), Some(500))],
                )],
            ),
            route("r2", vec![stage("s2", vec![key_step("B")])]),
        ]);
        let mut executor = executor_with(plan, services);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        snapshot.set_dead(true);
        executor.refresh_hud_snapshot(100);
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::Running,
            "死亡后应中止当前轮次并等待复活，不应直接开始下一路线"
        );
        assert_eq!(input.calls().len(), 2, "死亡后不应继续执行当前路线步骤");
        let events = executor.take_events();
        assert!(events.iter().any(|event| matches!(
            &event.kind,
            RuntimeEventKind::Log { message, .. } if message.contains("死亡")
        )));

        snapshot.set_dead(false);
        snapshot.set_revive_available(true);
        executor.refresh_hud_snapshot(200);
        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 2,
            },
            "复活完成后才切换并执行下一条路线"
        );
        assert_eq!(input.calls().len(), 4);
    }

    #[test]
    fn failure_in_city_revive_switches_next_route_but_normal_failure_keeps_route() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("野外");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map("s0", "安全区", "安全区", vec![key_step("A")]),
                    stage_on_map(
                        "s1",
                        "野外",
                        "野外",
                        vec![Step {
                            is_ui_operation: true,
                            screen_point: None,
                            ..coordinate_step("st-bad", 300, 100)
                        }],
                    ),
                ],
            ),
            route(
                "r2",
                vec![stage_on_map("s2", "安全区", "安全区", vec![key_step("B")])],
            ),
        ]);
        let mut plan = plan;
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert!(
            !input.calls().iter().any(|call| matches!(call, InputCall::Key(key, _) if key == "B")),
            "回合失败且不在回城点安全区地图时不应切换路线"
        );
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 2,
            },
            "普通失败应继续按当前路线重新执行"
        );

        snapshot.set_map("安全区");
        snapshot.set_dead(false);
        executor.refresh_hud_snapshot(150);
        assert_eq!(
            executor.tick(150, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 3,
            },
            "回到线路起始地图后应立即按轮转策略切换到下一条路线"
        );
        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 4,
            },
            "回城切到路线二后，存活完成路线二仍应留在线路二"
        );
    }

    #[test]
    fn step_fails_when_target_is_out_of_view() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let mut plan = plan_with(vec![route(
            "r1",
            vec![stage(
                "s1",
                vec![Step {
                    is_ui_operation: true,
                    screen_point: None,
                    ..coordinate_step("st1", 300, 100)
                }],
            )],
        )]);
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services.clone());

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let events = executor.take_events();
        assert!(matches!(
            &events[1].kind,
            RuntimeEventKind::StepFailed {
                max_attempts: 1,
                reason,
                ..
            } if reason.contains("超出可视区域")
        ));
        assert!(input.calls().is_empty());
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );
    }

    struct FixedForeground(bool);

    impl crate::runtime::ForegroundGuard for FixedForeground {
        fn is_foreground(&self, _window_handle: &str) -> bool {
            self.0
        }
    }

    struct ActivatingForeground;

    impl crate::runtime::ForegroundGuard for ActivatingForeground {
        fn is_foreground(&self, _window_handle: &str) -> bool {
            false
        }

        fn ensure_foreground(&self, _window_handle: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn driver_activates_foreground_before_injecting_input() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = Arc::new(
            ExecutionServices::new(
                input.clone(),
                snapshot,
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_foreground_guard(ActivatingForeground),
        );
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 1);
    }

    #[test]
    fn step_fails_without_injecting_when_target_window_is_not_foreground() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = Arc::new(
            ExecutionServices::new(
                input.clone(),
                snapshot.clone(),
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_foreground_guard(FixedForeground(false)),
        );
        let mut plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services.clone());

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let events = executor.take_events();
        assert!(matches!(
            &events[1].kind,
            RuntimeEventKind::StepFailed { reason, .. } if reason.contains("目标窗口不在前台")
        ));
        assert!(input.calls().is_empty(), "前台不匹配时不得注入任何输入");
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );

        let services = Arc::new(
            ExecutionServices::new(
                input.clone(),
                snapshot,
                super::super::driver::DEFAULT_LEASE_DURATION_MS,
            )
            .with_foreground_guard(FixedForeground(true)),
        );
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services);
        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 1);
    }

    #[test]
    fn step_fails_when_player_anchor_is_unknown() {
        let input = RecordingInput::new();
        let mut snapshot = TestSnapshot::empty();
        snapshot.values.insert(
            RecognitionItemId::AutoGrind,
            RecognitionResult::Boolean {
                value: BooleanOutcome::True,
            },
        );
        let services = services(&input, &snapshot);
        let mut plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        let events = executor.take_events();
        assert!(matches!(
            &events[1].kind,
            RuntimeEventKind::StepFailed { reason, .. } if reason.contains("人物坐标无法判定")
        ));
        assert_eq!(snapshot.calls().len(), 1);
        assert!(input.calls().is_empty());
    }

    #[test]
    fn step_waits_for_foreground_lease_before_injecting_input() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services.clone());
        {
            let mut scheduler = services.scheduler.lock().expect("锁可用");
            assert!(matches!(
                scheduler.request(crate::runtime::LeaseRequest::normal("other", 10_000), 0),
                Ok(crate::runtime::LeaseDecision::Granted(_))
            ));
        }

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty(), "未获租约不得注入输入");
        assert_eq!(snapshot.calls().len(), 1, "等待租约期间不重复识别");
        let events = executor.take_events();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0].kind,
            RuntimeEventKind::RoundStarted { round: 1, .. }
        ));
        {
            let mut scheduler = services.scheduler.lock().expect("锁可用");
            assert_eq!(
                scheduler.active().map(|lease| lease.instance_id.0.as_str()),
                Some("other")
            );
            assert!(scheduler.is_queued(&InstanceId::from("i-1")));
            scheduler
                .release(&InstanceId::from("other"), 150)
                .expect("释放");
        }

        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(
            input.calls(),
            vec![InputCall::Click(ScreenPoint::new(629, 334))]
        );
        assert_eq!(snapshot.calls().len(), 1);
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );
        let events = executor.take_events();
        assert_eq!(events.len(), 2);
        assert!(matches!(
            events[1].kind,
            RuntimeEventKind::RoundSettled {
                steps_completed: 1,
                duration_ms: 100,
                ..
            }
        ));
    }

    #[test]
    fn watchdog_expires_holder_and_hands_lease_to_waiting_step() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services.clone());
        {
            let mut scheduler = services.scheduler.lock().expect("锁可用");
            assert!(matches!(
                scheduler.request(crate::runtime::LeaseRequest::normal("other", 100), 0),
                Ok(crate::runtime::LeaseDecision::Granted(_))
            ));
        }

        assert_eq!(executor.tick(50, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty());
        assert_eq!(
            executor.tick(150, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 1);
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );
    }

    #[test]
    fn executor_resumes_from_the_checkpoint_stage_and_round() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![
                stage("s1", vec![input_step("st-a", key_events("A"), None)]),
                stage("s2", vec![input_step("st-b", key_events("B"), None)]),
            ],
        )]);
        let checkpoint = crate::runtime::RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 3,
            saved_at: 50,
        };
        let mut executor = InstanceExecutor::new_with_checkpoint(
            InstanceConfig {
                instance_id: InstanceId::from("i-1"),
                plan: Arc::new(plan),
                window_handle: "0x1234".into(),
                window_fingerprint: "fp-1".into(),
                view: view(),
                seed: 42,
            },
            services,
            Some(checkpoint),
        )
        .expect("编译方案");

        assert_eq!(
            executor.tick(1_000, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 3
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ],
            "只执行检查点所在环节，前面的环节被跳过"
        );
        assert_eq!(snapshot.calls().len(), 1);
        let events = executor.take_events();
        assert_eq!(events.len(), 3);
        assert_eq!(
            events[0].kind,
            RuntimeEventKind::RoundStarted {
                route_id: RouteId::from("r1"),
                round: 3,
            }
        );
        assert_eq!(
            events[1].kind,
            RuntimeEventKind::StepSucceeded {
                stage_id: "s2".into(),
                step_index: 0,
            }
        );
        assert_eq!(
            events[2].kind,
            RuntimeEventKind::RoundSettled {
                route_id: RouteId::from("r1"),
                round: 3,
                steps_completed: 2,
                duration_ms: 0,
            }
        );
        let progress = executor.progress().expect("进度检查点");
        assert_eq!(progress.stage_id, "s2".into());
        assert_eq!(progress.step_index, 1);
        assert_eq!(progress.round, 3);

        // 续跑后的下一轮恢复完整路线与后续轮次。
        assert_eq!(
            executor.tick(1_100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 4
            }
        );
        assert_eq!(input.calls().len(), 6);
    }

    #[test]
    fn executor_falls_back_to_route_start_when_checkpoint_stage_is_missing() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![
                stage("s1", vec![input_step("st-a", key_events("A"), None)]),
                stage("s2", vec![input_step("st-b", key_events("B"), None)]),
            ],
        )]);
        let checkpoint = crate::runtime::RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "gone".into(),
            step_index: 0,
            round: 5,
            saved_at: 50,
        };
        let mut executor = InstanceExecutor::new_with_checkpoint(
            InstanceConfig {
                instance_id: InstanceId::from("i-1"),
                plan: Arc::new(plan),
                window_handle: "0x1234".into(),
                window_fingerprint: "fp-1".into(),
                view: view(),
                seed: 42,
            },
            services,
            Some(checkpoint),
        )
        .expect("编译方案");

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 5
            }
        );
        assert_eq!(input.calls().len(), 4, "从路线起点执行全部环节");
    }

    #[test]
    fn executor_falls_back_to_normal_rotation_when_checkpoint_route_is_missing() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![
                stage("s1", vec![input_step("st-a", key_events("A"), None)]),
                stage("s2", vec![input_step("st-b", key_events("B"), None)]),
            ],
        )]);
        let checkpoint = crate::runtime::RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "missing".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 7,
            saved_at: 50,
        };
        let mut executor = InstanceExecutor::new_with_checkpoint(
            InstanceConfig {
                instance_id: InstanceId::from("i-1"),
                plan: Arc::new(plan),
                window_handle: "0x1234".into(),
                window_fingerprint: "fp-1".into(),
                view: view(),
                seed: 42,
            },
            services,
            Some(checkpoint),
        )
        .expect("编译方案");

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1
            }
        );
        assert_eq!(input.calls().len(), 4);
    }

    #[test]
    fn abort_cancels_the_queued_lease_and_clears_the_round() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 102, 101)])],
        )]);
        let mut executor = executor_with(plan, services.clone());
        {
            let mut scheduler = services.scheduler.lock().expect("锁可用");
            assert!(matches!(
                scheduler.request(crate::runtime::LeaseRequest::normal("other", 10_000), 0),
                Ok(crate::runtime::LeaseDecision::Granted(_))
            ));
        }

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        executor.take_events();
        executor.abort(50);
        {
            let scheduler = services.scheduler.lock().expect("锁可用");
            assert!(!scheduler.is_queued(&InstanceId::from("i-1")));
            assert_eq!(
                scheduler.active().map(|lease| lease.instance_id.0.as_str()),
                Some("other")
            );
        }
        assert!(executor.take_events().is_empty());

        // 中止后下一帧重新开始新轮次并重新排队。
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert!(
            services
                .scheduler
                .lock()
                .expect("锁可用")
                .is_queued(&InstanceId::from("i-1"))
        );
        assert!(input.calls().is_empty());
        let events = executor.take_events();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].kind,
            RuntimeEventKind::RoundStarted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
    }

    fn executor_with_checkpoint(
        plan: Plan,
        services: Arc<ExecutionServices>,
        checkpoint: RuntimeCheckpoint,
    ) -> InstanceExecutor {
        InstanceExecutor::new_with_checkpoint(
            InstanceConfig {
                instance_id: InstanceId::from("i-1"),
                plan: Arc::new(plan),
                window_handle: "0x1234".into(),
                window_fingerprint: "fp-1".into(),
                view: view(),
                seed: 42,
            },
            services,
            Some(checkpoint),
        )
        .expect("编译方案")
    }

    fn log_messages(executor: &mut InstanceExecutor) -> Vec<String> {
        executor
            .take_events()
            .into_iter()
            .filter_map(|event| match event.kind {
                RuntimeEventKind::Log { message, .. } => Some(message),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn executor_resumes_from_the_exact_checkpoint_step_index() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let plan = plan_with(vec![route(
            "r1",
            vec![stage(
                "s1",
                vec![
                    input_step("st-a", key_events("A"), None),
                    input_step("st-b", key_events("B"), None),
                    input_step("st-c", key_events("C"), None),
                ],
            )],
        )]);
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s1".into(),
            step_index: 1,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
                InputCall::Key("C".into(), true),
                InputCall::Key("C".into(), false),
            ],
            "应从检查点的第二步开始，只跳过已完成的步骤"
        );
    }

    #[test]
    fn executor_confirms_resume_map_and_logs_route_stage_step() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("魔灵大陆");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map(
                    "s1",
                    "盟重省传送",
                    "盟重省",
                    vec![input_step("st-a", key_events("A"), None)],
                ),
                stage_on_map(
                    "s2",
                    "魔灵大陆挂机",
                    "魔灵大陆",
                    vec![input_step("st-b", key_events("B"), None)],
                ),
            ],
        )]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ],
            "地图与检查点一致时应从检查点所在步骤继续"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("恢复确认")
                    && message.contains("魔灵大陆")
                    && message.contains("r1")
                    && message.contains("s2")
            }),
            "恢复确认应写明路线、环节、步骤与当前地图：{logs:?}"
        );
    }

    #[test]
    fn missing_map_during_resume_keeps_checkpoint_until_map_is_recognized() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        *snapshot.map_name.lock().expect("锁可用") = None;
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map("s1", "起点", "起点地图", vec![input_step("a", key_events("A"), None)]),
                stage_on_map("s2", "终点", "目标地图", vec![input_step("b", key_events("B"), None)]),
            ],
        )]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert!(executor.pending_resume.is_some());
        assert!(input.calls().is_empty());
        snapshot.set_map("目标地图");
        assert_eq!(executor.tick(500, noon()), ExecutorTick::Running);
        assert_eq!(
            executor.tick(1_000, noon()),
            ExecutorTick::RoundCompleted { route_id: "r1".into(), round: 2 }
        );
        assert_eq!(input.calls(), vec![InputCall::Key("B".into(), true), InputCall::Key("B".into(), false)]);
    }

    #[test]
    fn missing_map_at_round_start_does_not_start_route_actions() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        *snapshot.map_name.lock().expect("锁可用") = None;
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![stage_on_map(
                "s1", "终点", "目标地图", vec![input_step("a", key_events("A"), None)],
            )],
        )]));
        let mut executor = InstanceExecutor::new(
            InstanceConfig {
                instance_id: "instance-1".into(),
                plan: Arc::new(plan),
                window_handle: "window-1".into(),
                window_fingerprint: "fingerprint-1".into(),
                view: view(),
                seed: 1,
            },
            services,
        ).expect("执行器配置有效");

        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty());
        snapshot.set_map("目标地图");
        assert_eq!(executor.tick(500, noon()), ExecutorTick::Running);
        assert_eq!(
            executor.tick(1_000, noon()),
            ExecutorTick::RoundCompleted { route_id: "r1".into(), round: 1 }
        );
        assert_eq!(input.calls(), vec![InputCall::Key("A".into(), true), InputCall::Key("A".into(), false)]);
    }

    #[test]
    fn executor_rewinds_to_route_start_when_map_mismatches_checkpoint() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("盟重省");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map(
                    "s1",
                    "盟重省传送",
                    "盟重省",
                    vec![input_step("st-a", key_events("A"), None)],
                ),
                stage_on_map(
                    "s2",
                    "魔灵大陆挂机",
                    "魔灵大陆",
                    vec![input_step("st-b", key_events("B"), None)],
                ),
            ],
        )]));
        // 检查点停在第二张地图的环节，但人物被手动带回起始地图。
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ],
            "当前地图回到路线起点时应从路线起点环节步骤重新开始"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("恢复冲突")
                    && message.contains("盟重省")
                    && message.contains("s1")
            }),
            "地图冲突应记录冲突原因与重开的路线位置：{logs:?}"
        );
    }

    #[test]
    fn executor_keeps_checkpoint_route_when_current_map_is_not_on_route() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("盟重省");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map(
                        "s1",
                        "魔灵大陆准备",
                        "魔灵大陆",
                        vec![input_step("st-a", key_events("A"), None)],
                    ),
                    stage_on_map(
                        "s2",
                        "魔灵大陆挂机",
                        "魔灵大陆",
                        vec![input_step("st-b", key_events("B"), None)],
                    ),
                ],
            ),
            route(
                "r2",
                vec![stage_on_map(
                    "s3",
                    "盟重省传送",
                    "盟重省",
                    vec![input_step("st-c", key_events("C"), None)],
                )],
            ),
        ]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ],
            "继续服务应从原路线起点重新进图"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("恢复冲突")
                    && message.contains("原路线")
                    && message.contains("r1")
            }),
            "保持路线应记录冲突处理结果：{logs:?}"
        );
    }

    #[test]
    fn completed_terminal_ui_action_waits_instead_of_clicking_again() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let mut executor = executor_with(plan, services);

        assert!(matches!(executor.tick(0, noon()), ExecutorTick::RoundCompleted { .. }));
        assert_eq!(input.calls(), key_input_calls("G"));
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(2_000, noon()), ExecutorTick::Running);
        assert_eq!(input.calls(), key_input_calls("G"));
        assert_eq!(executor.progress().map(|progress| progress.step_index), Some(1));
    }

    #[test]
    fn completed_terminal_ui_does_not_restart_when_map_snapshot_is_stale() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("切割地图");
        snapshot.set_auto_grind(false);
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![stage_on_map("s1", "挂机", "切割地图", vec![grind_step])],
        )]));
        let mut executor = executor_with(plan, services);

        assert!(matches!(executor.tick(0, noon()), ExecutorTick::RoundCompleted { .. }));
        let mut stale = Snapshot::new("fp-1", 100);
        stale.insert(RecognitionItemId::CurrentMap, RecognitionResult::Text {
            value: "盟重省".into(),
        });
        stale.insert(RecognitionItemId::AutoGrind, RecognitionResult::Boolean {
            value: BooleanOutcome::False,
        });
        executor.hud_snapshot = Some(stale);

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(200, noon()), ExecutorTick::Running);
        assert_eq!(input.calls(), key_input_calls("G"), "旧地图快照不得让终点开关再次点击");
        assert_eq!(executor.progress().map(|progress| progress.step_index), Some(1));
    }

    #[test]
    fn completed_terminal_ui_action_stays_complete_after_restart() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: plan.id.clone(),
            route_id: "r1".into(),
            stage_id: "s1".into(),
            step_index: 1,
            round: 1,
            saved_at: 0,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(executor.tick(2_000, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty());
        assert_eq!(executor.progress().map(|progress| progress.step_index), Some(1));
    }

    #[test]
    fn completed_terminal_ui_action_does_not_toggle_again_without_initial_confirmation() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        snapshot.set_auto_grind(false);
        let services = Arc::new(ExecutionServices::new(
            input.clone(), snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: plan.id.clone(), route_id: "r1".into(), stage_id: "s1".into(),
            step_index: 1, round: 1, saved_at: 0,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty(), "单次未挂机快照不能触发开关");
        executor.refresh_hud_snapshot(4_100);
        assert_eq!(executor.tick(4_100, noon()), ExecutorTick::Running);
        executor.refresh_hud_snapshot(15_000);
        assert_eq!(executor.tick(15_000, noon()), ExecutorTick::Running);
        assert!(input.calls().is_empty(), "初次点击可能已经生效，识别一直为假也不得反复按开关");
        assert!(log_messages(&mut executor).iter().any(|message| message.contains("避免再次点击关闭挂机")));
    }

    #[test]
    fn confirmed_terminal_grind_ignores_one_false_snapshot() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(), snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1", vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let mut executor = executor_with(plan, services);
        assert!(matches!(executor.tick(0, noon()), ExecutorTick::RoundCompleted { .. }));
        snapshot.set_auto_grind(true);
        executor.refresh_hud_snapshot(1_000);
        assert_eq!(executor.tick(1_000, noon()), ExecutorTick::Running);
        snapshot.set_auto_grind(false);
        executor.refresh_hud_snapshot(7_000);
        assert_eq!(executor.tick(7_000, noon()), ExecutorTick::Running);
        snapshot.set_auto_grind(true);
        executor.refresh_hud_snapshot(8_000);
        assert_eq!(executor.tick(8_000, noon()), ExecutorTick::Running);
        assert_eq!(input.calls(), key_input_calls("G"));
    }

    #[test]
    fn terminal_grind_uses_fresh_hud_when_decision_map_is_stale() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(), snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1", vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let mut executor = executor_with(plan, services);
        assert!(matches!(executor.tick(0, noon()), ExecutorTick::RoundCompleted { .. }));

        let mut stale = Snapshot::new("window", 1_000);
        stale.insert(RecognitionItemId::CurrentMap, RecognitionResult::Unknown);
        executor.world.snapshot = Some(stale);
        let mut fresh = Snapshot::new("window", 2_000);
        fresh.insert(RecognitionItemId::CurrentMap, RecognitionResult::Text { value: "目标地图".into() });
        fresh.insert(RecognitionItemId::AutoGrind, RecognitionResult::Boolean { value: BooleanOutcome::True });
        executor.hud_snapshot = Some(fresh);

        assert!(executor.is_auto_grinding_active());
        executor.world.progress.as_mut().expect("进度").step_index = 0;
        assert!(!executor.is_auto_grinding_active(), "终点 UI 步骤尚未完成时继续寻路");
        executor.world.progress.as_mut().expect("进度").step_index = 1;
        assert_eq!(executor.tick(2_000, noon()), ExecutorTick::Running);
        assert_eq!(input.calls(), key_input_calls("G"));
    }

    #[test]
    fn confirmed_terminal_grind_restores_after_manual_cancel() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        let services = Arc::new(ExecutionServices::new(
            input.clone(), snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1", vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let mut executor = executor_with(plan, services);
        assert!(matches!(executor.tick(0, noon()), ExecutorTick::RoundCompleted { .. }));
        snapshot.set_auto_grind(true);
        executor.refresh_hud_snapshot(1_000);
        assert_eq!(executor.tick(1_000, noon()), ExecutorTick::Running);
        snapshot.set_auto_grind(false);
        executor.refresh_hud_snapshot(7_000);
        assert_eq!(executor.tick(7_000, noon()), ExecutorTick::Running);
        executor.refresh_hud_snapshot(12_000);
        assert_eq!(executor.tick(12_000, noon()), ExecutorTick::Running);
        executor.refresh_hud_snapshot(18_000);
        assert!(matches!(executor.tick(18_000, noon()), ExecutorTick::RoundCompleted { .. }));
        assert_eq!(input.calls(), [key_input_calls("G"), key_input_calls("G")].concat());
        executor.refresh_hud_snapshot(29_000);
        assert_eq!(executor.tick(29_000, noon()), ExecutorTick::Running);
        executor.refresh_hud_snapshot(40_000);
        assert_eq!(executor.tick(40_000, noon()), ExecutorTick::Running);
        assert_eq!(input.calls(), [key_input_calls("G"), key_input_calls("G")].concat(), "恢复点击后识别仍失败时不能继续反复切换");
    }

    #[test]
    fn death_clears_completed_terminal_ui_action() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("目标地图");
        let services = Arc::new(ExecutionServices::new(
            input,
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![stage_on_map("s1", "挂机", "目标地图", vec![grind_step])],
        )]));
        let mut executor = executor_with(plan, services);

        assert!(matches!(executor.tick(0, noon()), ExecutorTick::RoundCompleted { .. }));
        assert_eq!(executor.progress().map(|progress| progress.step_index), Some(1));
        snapshot.set_dead(true);
        executor.world.snapshot = Some(snapshot.snapshot(
            &executor.world.plan,
            &executor.world.plan.map_templates[0].id,
            &[RecognitionItemId::CurrentMap],
            &executor.world.window_handle,
            &executor.world.window_fingerprint,
            &mut RecognitionHistory::default(),
            100,
        ));
        assert_eq!(executor.tick(100, noon()), ExecutorTick::Running);
        assert_eq!(executor.progress().map(|progress| progress.step_index), Some(0));
    }

    #[test]
    fn initial_map_skips_entry_stages_only_when_already_on_target_map() {
        let mut target_stage = stage_on_map(
            "s-target",
            "目标地图挂机",
            "目标地图",
            vec![input_step("st-grind", key_events("G"), None)],
        );
        target_stage.kind = StageKind::Grind;
        let plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map(
                    "s-entry",
                    "进图",
                    "起点地图",
                    vec![input_step("st-entry", key_events("T"), None)],
                ),
                target_stage,
            ],
        )]));

        let at_target_input = RecordingInput::new();
        let at_target_services = Arc::new(ExecutionServices::new(
            at_target_input.clone(),
            MapSnapshot::new("目标地图"),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut at_target = executor_with(plan.clone(), at_target_services);
        assert_eq!(
            at_target.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert_eq!(at_target_input.calls(), key_input_calls("G"));

        let at_entry_input = RecordingInput::new();
        let at_entry_services = Arc::new(ExecutionServices::new(
            at_entry_input.clone(),
            MapSnapshot::new("起点地图"),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut at_entry = executor_with(plan, at_entry_services);
        assert_eq!(
            at_entry.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert_eq!(
            at_entry_input.calls(),
            [key_input_calls("T"), key_input_calls("G")].concat()
        );

        let mut same_map_target = stage_on_map(
            "s-grind",
            "当前地图挂机",
            "目标地图",
            vec![input_step("st-grind", key_events("G"), None)],
        );
        same_map_target.kind = StageKind::Grind;
        let same_map_plan = map_aware_plan(plan_with(vec![route(
            "r1",
            vec![
                stage_on_map(
                    "s-prep",
                    "同地图准备",
                    "目标地图",
                    vec![input_step("st-prep", key_events("T"), None)],
                ),
                same_map_target,
            ],
        )]));
        let same_map_input = RecordingInput::new();
        let same_map_services = Arc::new(ExecutionServices::new(
            same_map_input.clone(),
            MapSnapshot::new("目标地图"),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut same_map = executor_with(same_map_plan, same_map_services);
        assert_eq!(
            same_map.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        assert_eq!(same_map_input.calls(), key_input_calls("G"));
    }

    #[test]
    fn final_ui_action_waits_until_the_fifth_continent_is_confirmed() {
        let mut grind_step = input_step("grind", key_events("G"), None);
        grind_step.is_ui_operation = true;
        let plan = map_aware_plan(plan_with(vec![route(
            "five-continents",
            vec![
                stage_on_map("third", "第三大陆传送", "第三大陆", vec![
                    input_step("transfer", key_events("T"), None),
                ]),
                stage_on_map("fifth", "第五大陆挂机", "第五大陆", vec![grind_step]),
            ],
        )]));
        let input = RecordingInput::new();
        let map = MapSnapshot::new("第三大陆");
        let services = Arc::new(ExecutionServices::new(
            input.clone(), map.clone(), super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let mut executor = executor_with(plan, services);
        assert_eq!(executor.tick(0, noon()), ExecutorTick::Running);
        assert_eq!(input.calls(), key_input_calls("T"));

        for now in [250, 500, 750] {
            let _ = executor.tick(now, noon());
            assert_eq!(input.calls(), key_input_calls("T"));
        }
        map.set_map("第五大陆");
        for now in [1_000, 1_250, 1_500, 1_750] {
            let _ = executor.tick(now, noon());
        }
        assert!(input.calls().starts_with(&[key_input_calls("T"), key_input_calls("G")].concat()));
    }

    #[test]
    fn initial_map_selects_the_enabled_route_containing_the_target_map() {
        let input = RecordingInput::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            MapSnapshot::new("目标地图二"),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![
            route(
                "r1",
                vec![stage_on_map(
                    "s1",
                    "目标地图一挂机",
                    "目标地图一",
                    vec![input_step("st1", key_events("A"), None)],
                )],
            ),
            route(
                "r2",
                vec![stage_on_map(
                    "s2",
                    "目标地图二挂机",
                    "目标地图二",
                    vec![input_step("st2", key_events("B"), None)],
                )],
            ),
        ]));
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 1,
            }
        );
        assert_eq!(input.calls(), key_input_calls("B"));
    }

    #[test]
    fn executor_keeps_current_map_stage_when_next_rotated_route_does_not_cover_map() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("盟重省");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map(
                        "s1",
                        "盟重省传送",
                        "盟重省",
                        vec![input_step("st-a", key_events("A"), None)],
                    ),
                    stage_on_map(
                        "s2",
                        "魔灵大陆传送",
                        "魔灵大陆",
                        vec![input_step("st-b", key_events("B"), None)],
                    ),
                    stage_on_map(
                        "s3",
                        "神灵大陆挂机",
                        "神灵大陆",
                        vec![input_step("st-c", key_events("C"), None)],
                    ),
                ],
            ),
            route(
                "r2",
                vec![stage_on_map(
                    "s4",
                    "第四大陆怪",
                    "魔灵大陆",
                    vec![input_step("st-d", key_events("D"), None)],
                )],
            ),
        ]));
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        executor.take_events();
        // 第一轮按步骤传送到了神灵大陆；下一轮轮转本应切到 r2（魔灵大陆）。
        snapshot.set_map("神灵大陆");
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            },
            "下一条轮转路线 r2 不包含当前地图时，不应切换到 r2 在错误地图上执行"
        );
        let calls = input.calls();
        assert_eq!(
            calls,
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
                InputCall::Key("C".into(), true),
                InputCall::Key("C".into(), false),
                InputCall::Key("C".into(), true),
                InputCall::Key("C".into(), false),
            ],
            "应继续在当前地图对应的神灵大陆环节执行，而不是执行其他地图的步骤"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("当前地图定位")
                    && message.contains("神灵大陆")
                    && message.contains("s3")
            }),
            "应记录轮转时的地图冲突与定位到的环节：{logs:?}"
        );
    }

    #[test]
    fn executor_does_not_switch_to_other_route_on_resume_map_conflict() {
        let input = RecordingInput::new();
        let snapshot = MapSnapshot::new("盟重省");
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = map_aware_plan(plan_with(vec![
            route(
                "r1",
                vec![
                    stage_on_map(
                        "s1",
                        "魔灵大陆准备",
                        "魔灵大陆",
                        vec![input_step("st-a", key_events("A"), None)],
                    ),
                    stage_on_map(
                        "s2",
                        "魔灵大陆挂机",
                        "魔灵大陆",
                        vec![input_step("st-b", key_events("B"), None)],
                    ),
                ],
            ),
            route(
                "r2",
                vec![
                    stage_on_map(
                        "s3",
                        "魔灵大陆挂机",
                        "魔灵大陆",
                        vec![input_step("st-c", key_events("C"), None)],
                    ),
                    stage_on_map(
                        "s4",
                        "盟重省回城",
                        "盟重省",
                        vec![input_step("st-d", key_events("D"), None)],
                    ),
                ],
            ),
        ]));
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s2".into(),
            step_index: 0,
            round: 2,
            saved_at: 50,
        };
        let mut executor = executor_with_checkpoint(plan, services, checkpoint);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 2,
            }
        );
        assert_eq!(
            input.calls(),
            vec![
                InputCall::Key("A".into(), true),
                InputCall::Key("A".into(), false),
                InputCall::Key("B".into(), true),
                InputCall::Key("B".into(), false),
            ],
            "地图冲突时也应保持原路线"
        );
        let logs = log_messages(&mut executor);
        assert!(
            logs.iter().any(|message| {
                message.contains("恢复冲突")
                    && message.contains("原路线")
                    && message.contains("r1")
                    && message.contains("s1")
            }),
            "应记录原路线重新进图位置：{logs:?}"
        );
    }

    #[test]
    fn step_failure_reason_contains_route_stage_and_step_location() {
        let input = RecordingInput::scripted(vec![true]);
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let mut plan = plan_with(vec![Route {
            template_id: None,
            id: "r1".into(),
            name: "白天路线".into(),
            enabled: true,
            time_window: None,
            stages: vec![stage_on_map(
                "s1",
                "传送环节",
                "测试地图",
                vec![input_step("st-a", key_events("A"), None)],
            )],
        }]);
        plan.route_plan.rotation.retries = 0;
        let mut executor = executor_with(plan, services);

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundFailed {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        let events = executor.take_events();
        let reason = events
            .iter()
            .find_map(|event| match &event.kind {
                RuntimeEventKind::StepFailed { reason, .. } => Some(reason.clone()),
                _ => None,
            })
            .expect("步骤失败事件");
        assert!(
            reason.contains("白天路线")
                && reason.contains("传送环节")
                && reason.contains("步骤 01")
                && reason.contains("输入注入失败"),
            "失败原因应包含路线、环节、步骤位置与原始原因：{reason}"
        );
    }

    #[derive(Clone)]
    struct SinkInput {
        events: Arc<Mutex<Vec<String>>>,
    }

    impl InputDriver for SinkInput {
        fn click(&self, _point: ScreenPoint) -> Result<(), String> {
            self.events.lock().expect("锁可用").push("input:click".into());
            Ok(())
        }

        fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
            self.events
                .lock()
                .expect("锁可用")
                .push(format!("input:key:{key}:{pressed}"));
            Ok(())
        }

        fn mouse_button(&self, _button: MouseButton, _pressed: bool) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn progress_sink_persists_current_step_before_input_is_injected() {
        let events = Arc::new(Mutex::new(Vec::<String>::new()));
        let input = SinkInput {
            events: Arc::clone(&events),
        };
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = Arc::new(ExecutionServices::new(
            input,
            snapshot,
            super::super::driver::DEFAULT_LEASE_DURATION_MS,
        ));
        let plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![key_step("st-a")])],
        )]);
        let sink_events = Arc::clone(&events);
        let executor = InstanceExecutor::new(
            InstanceConfig {
                instance_id: InstanceId::from("i-1"),
                plan: Arc::new(plan),
                window_handle: "0x1234".into(),
                window_fingerprint: "fp-1".into(),
                view: view(),
                seed: 42,
            },
            services,
        )
        .expect("编译方案")
        .with_progress_sink(Arc::new(move |checkpoint| {
            sink_events
                .lock()
                .expect("锁可用")
                .push(format!(
                    "progress:{}:{}:{}",
                    checkpoint.route_id.0, checkpoint.stage_id.0, checkpoint.step_index
                ));
        }));
        let mut executor = executor;

        assert_eq!(
            executor.tick(0, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 1,
            }
        );
        let events = events.lock().expect("锁可用").clone();
        let progress_index = events
            .iter()
            .position(|event| event == "progress:r1:s1:0")
            .expect("输入前应保存当前步骤检查点");
        let input_index = events
            .iter()
            .position(|event| event.starts_with("input:key:F2:true"))
            .expect("步骤输入");
        assert!(
            progress_index < input_index,
            "检查点应在注入输入前写入：{events:?}"
        );
    }
}
