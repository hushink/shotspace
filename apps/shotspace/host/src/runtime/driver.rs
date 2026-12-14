//! 执行驱动：消费决策层命令，独占租约 / 输入 / 识别资源并把结果写回世界。
//!
//! 决策层（行为树）只输出 [`RuntimeCommand`]；本模块在 tick 之外执行命令：
//! 识别命令同步取快照并写回世界；输入命令解析坐标、申请步骤级前台租约、
//! 注入键鼠、释放租约，然后把 [`ExecutionFeedback`] 写回世界。

use std::sync::{Arc, Mutex};

use legend_coords::{CoordinateMapper, MapPoint, ScreenPoint, ViewContext};

use crate::plan::{InputEvent, RecognitionItemId, TemplateId};

use super::command::{ExecutionFeedback, RuntimeCommand};
use super::instance::InstanceId;
use super::recognizer::SnapshotRecognizer;
use super::scheduler::{ForegroundScheduler, LeaseDecision, LeaseRequest, LeaseStep};
use super::world::ExecutionWorld;

/// 默认步骤级租约上限（毫秒）。
pub const DEFAULT_LEASE_DURATION_MS: i64 = 5_000;

/// 输入注入抽象：坐标点击与键鼠事件。
///
/// 真实实现由平台输入注入提供；测试使用记录型 mock。
pub trait InputDriver: Send + Sync {
    /// 在桌面屏幕坐标处左键单击。
    fn click(&self, point: ScreenPoint) -> Result<(), String>;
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
}

/// 每实例一个的执行驱动：持有共享资源与待执行输入批次。
pub struct ExecutionDriver {
    services: Arc<ExecutionServices>,
    pending_input: Option<PendingInput>,
}

impl ExecutionDriver {
    /// 绑定共享执行资源。
    pub fn new(services: Arc<ExecutionServices>) -> Self {
        Self {
            services,
            pending_input: None,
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
                RuntimeCommand::InjectInput { click, events } => {
                    self.pending_input = Some(PendingInput { click, events });
                    progressed |= self.run_pending_input(world, now_ms);
                }
            }
        }
        progressed
    }

    /// 取消挂起批次与实例的排队 / 持有租约（停止或冻结时调用）。
    pub fn cancel(&mut self, instance_id: &InstanceId, now_ms: i64) {
        self.pending_input = None;
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(instance_id, now_ms);
        }
    }

    /// 暂停执行：取消实例的排队 / 持有租约，但保留挂起输入批次供解冻后继续。
    pub fn suspend(&mut self, instance_id: &InstanceId, now_ms: i64) {
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(instance_id, now_ms);
        }
    }

    /// 执行识别命令：按模板批量识别并把快照写入执行世界。
    fn execute_recognize(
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
        world.snapshot = Some(snapshot);
        world.set_feedback(ExecutionFeedback::SnapshotReady);
    }

    /// 尝试执行挂起的输入批次：先解析坐标，再申请租约并注入。
    fn run_pending_input(&mut self, world: &mut ExecutionWorld, now_ms: i64) -> bool {
        let Some(pending) = self.pending_input.take() else {
            return false;
        };

        // 坐标解析在申请前台之前完成；无法判定 / 不可见直接失败，不占租约。
        let click = match pending.click {
            Some(target) => match resolve_screen_point(world, target) {
                Ok(point) => Some(point),
                Err(reason) => {
                    world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                    return true;
                }
            },
            None => None,
        };

        let lease = match self.services.scheduler.lock() {
            Ok(mut scheduler) => {
                let instance_id = &world.instance_id;
                if scheduler
                    .active()
                    .is_some_and(|lease| &lease.instance_id == instance_id)
                {
                    Ok(true)
                } else if scheduler.is_queued(instance_id) {
                    Ok(false)
                } else {
                    match scheduler.request(
                        LeaseRequest::normal(instance_id.clone(), self.services.lease_duration_ms),
                        now_ms,
                    ) {
                        Ok(LeaseDecision::Granted(_)) => Ok(true),
                        Ok(LeaseDecision::Queued) => Ok(false),
                        Err(error) => Err(error.to_string()),
                    }
                }
            }
            Err(_) => Err("调度器不可用".to_string()),
        };

        match lease {
            Ok(true) => {}
            Ok(false) => {
                self.pending_input = Some(pending);
                return false;
            }
            Err(reason) => {
                world.set_feedback(ExecutionFeedback::InputDone(Err(reason)));
                return true;
            }
        }

        let foreground = self
            .services
            .foreground
            .as_ref()
            .map_or(Ok(()), |guard| guard.ensure_foreground(&world.window_handle));
        let result = match foreground {
            Ok(()) => inject_input(self.services.input.as_ref(), click, &pending.events),
            Err(reason) => Err(reason),
        };
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            let _ = scheduler.release(&world.instance_id, now_ms);
        }
        world.set_feedback(ExecutionFeedback::InputDone(result));
        true
    }
}

/// 把地图格点击目标投影为屏幕坐标（人物坐标来自最近一次快照）。
fn resolve_screen_point(world: &ExecutionWorld, target: MapPoint) -> Result<ScreenPoint, String> {
    let player = world.player_anchor()?;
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
fn inject_input(
    input: &dyn InputDriver,
    click: Option<ScreenPoint>,
    events: &[InputEvent],
) -> Result<(), String> {
    if let Some(point) = click {
        input.click(point)?;
    }
    for event in events {
        match event {
            InputEvent::Key { key, pressed } => input.key(key, *pressed)?,
            InputEvent::MouseButton { button, pressed } => input.mouse_button(*button, *pressed)?,
        }
    }
    Ok(())
}
