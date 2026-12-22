//! 运行时管理器：多实例扫描分配、生命周期、冻结与事件流。
//!
//! 管理服务级状态（[`AppRuntime`]）、按周期扫描窗口并分配合适方案、
//! 创建与驱动每实例的 [`InstanceExecutor`]，并把执行事件汇入事件缓冲。

use std::collections::HashMap;
use std::sync::Arc;

use crate::plan::{Plan, TimeOfDay};

use super::AppRuntime;
use super::checkpoint::{CheckpointStore, MemoryCheckpointStore};
use super::driver::ExecutionServices;
use super::error::RuntimeError;
use super::event::{EventBuffer, EventLevel, RuntimeEvent, RuntimeEventKind};
use super::executor::{InstanceConfig, InstanceExecutor};
use super::executor_actor::ManagedExecutor;
use super::instance::{CheckpointKey, Instance, InstanceId, RuntimeCheckpoint, RuntimeStatus};
use super::logging;
use super::recognition::Snapshot;
use super::scanner::{WindowAssignment, WindowSource, assign_windows};
use super::state::{InstanceState, RuntimeState};

/// 运行时管理器配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeManagerConfig {
    /// 内部扫描上限；正式运行默认不限制实例数量。
    pub window_limit: usize,
    /// 没有可用绑定间隔时的默认扫描周期（毫秒）。
    pub default_scan_interval_ms: i64,
    /// 随机轮转种子。
    pub random_seed: u64,
    /// 实例执行异常后的重试退避（毫秒）。
    pub instance_restart_backoff_ms: i64,
    /// 实例执行异常后的最大重试次数；超过后冻结该实例。
    pub max_instance_restarts: u32,
}

impl Default for RuntimeManagerConfig {
    fn default() -> Self {
        Self {
            window_limit: usize::MAX,
            default_scan_interval_ms: 60_000,
            random_seed: 0x5EED,
            instance_restart_backoff_ms: 3_000,
            max_instance_restarts: 3,
        }
    }
}

/// 实例执行方式：内联同步（默认）或每实例独立执行线程。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExecutorMode {
    Inline,
    Threaded,
}

/// 运行时管理器。
pub struct RuntimeManager {
    runtime: super::AppRuntime,
    plans: Vec<Plan>,
    services: Arc<ExecutionServices>,
    windows: Box<dyn WindowSource>,
    executors: HashMap<InstanceId, ManagedExecutor>,
    checkpoints: Arc<dyn CheckpointStore>,
    last_saved_progress: HashMap<InstanceId, RuntimeCheckpoint>,
    bindings: HashMap<InstanceId, WindowAssignment>,
    failures: HashMap<InstanceId, InstanceFailure>,
    events: EventBuffer,
    last_scan_ms: Option<i64>,
    next_instance_seq: u64,
    config: RuntimeManagerConfig,
    executor_mode: ExecutorMode,
}

/// 异常实例的退避重试记录。
struct InstanceFailure {
    attempts: u32,
    retry_at_ms: i64,
}

impl RuntimeManager {
    /// 构造运行时管理器；`master_switch` 为持久化的总开关状态。
    pub fn new(
        config: RuntimeManagerConfig,
        plans: Vec<Plan>,
        services: Arc<ExecutionServices>,
        windows: Box<dyn WindowSource>,
        master_switch: bool,
    ) -> Self {
        let mut runtime = AppRuntime::new(master_switch);
        if master_switch {
            let _ = runtime.start();
        }
        let manager = Self {
            runtime,
            plans,
            services,
            windows,
            executors: HashMap::new(),
            checkpoints: Arc::new(MemoryCheckpointStore::new()),
            last_saved_progress: HashMap::new(),
            bindings: HashMap::new(),
            failures: HashMap::new(),
            events: EventBuffer::default(),
            last_scan_ms: None,
            next_instance_seq: 1,
            config,
            executor_mode: ExecutorMode::Inline,
        };
        logging::info(
            None,
            format!(
                "运行时管理器初始化：方案数={} 窗口上限={} 默认扫描间隔={}ms 重启退避={}ms 最大重启={} master_switch={}",
                manager.plans.len(),
                manager.config.window_limit,
                manager.config.default_scan_interval_ms,
                manager.config.instance_restart_backoff_ms,
                manager.config.max_instance_restarts,
                master_switch
            ),
        );
        manager
    }

    /// 为每个实例启用独立执行线程（Actor 模型）。
    ///
    /// 管理器 `tick` 只投递最新时钟与生命周期控制、非阻塞 drain 结果，
    /// 截图/OCR 与键鼠注入不再占用服务循环和运行时全局锁。
    pub fn with_threaded_executors(mut self) -> Self {
        self.executor_mode = ExecutorMode::Threaded;
        logging::info(None, "运行时管理器启用实例独立执行线程（Actor 模式）");
        self
    }

    /// 使用指定检查点存储（默认内存存储）。
    pub fn with_checkpoint_store(mut self, store: Arc<dyn CheckpointStore>) -> Self {
        self.checkpoints = store;
        self
    }

    /// 更新运行时使用的方案快照；路线或模板改变时重建已绑定实例。
    pub fn update_plans(&mut self, plans: Vec<Plan>, now_ms: i64) {
        if self.plans == plans {
            return;
        }
        logging::info(
            None,
            format!("更新方案快照：方案数={}，下一帧重新扫描窗口", plans.len()),
        );
        let changed_instances: Vec<InstanceId> = self
            .runtime
            .instances()
            .iter()
            .filter(|instance| {
                let previous = self.plans.iter().find(|plan| plan.id == instance.plan_id);
                let current = plans.iter().find(|plan| plan.id == instance.plan_id);
                matches!((previous, current), (Some(previous), Some(current))
                    if current.enabled
                        && (previous.route_plan != current.route_plan
                            || previous.map_templates != current.map_templates))
            })
            .map(|instance| instance.id.clone())
            .collect();
        self.plans = plans;
        for id in changed_instances {
            let _ = self.rebuild_instance(&id, now_ms, true);
        }
        self.last_scan_ms = None;
    }

    /// 暂停服务：立即取消所有实例的排队/持有租约，停止扫描与执行（人为干预/急停）。
    pub fn pause_runtime(&mut self, now_ms: i64) -> Result<(), RuntimeError> {
        let from = self.runtime.state();
        self.runtime.pause()?;
        let to = self.runtime.state();
        logging::info(
            None,
            format!(
                "暂停运行时：状态 {from:?} -> {to:?}，实例数={} now={now_ms}",
                self.executors.len()
            ),
        );
        if from != to {
            self.push_event(
                now_ms,
                None,
                RuntimeEventKind::ServiceStateChanged { from, to },
            );
        }
        let ids: Vec<InstanceId> = self.executors.keys().cloned().collect();
        for id in ids {
            self.persist_progress_now(&id, now_ms);
        }
        for executor in self.executors.values_mut() {
            executor.suspend(now_ms);
        }
        let _ = self.services.input.release_all();
        Ok(())
    }

    /// 恢复服务：继续扫描与执行；地图可校验的实例先回退到检查点重新确认。
    pub fn resume_runtime(&mut self, now_ms: i64) -> Result<(), RuntimeError> {
        let from = self.runtime.state();
        self.runtime.resume()?;
        let to = self.runtime.state();
        logging::info(
            None,
            format!(
                "恢复运行时：状态 {from:?} -> {to:?}，实例数={} now={now_ms}",
                self.executors.len()
            ),
        );
        if from != to {
            self.push_event(
                now_ms,
                None,
                RuntimeEventKind::ServiceStateChanged { from, to },
            );
        }
        for executor in self.executors.values_mut() {
            executor.rewind_for_resume(now_ms);
        }
        Ok(())
    }

    /// 重新开始指定实例：清除检查点并从路线起点重建执行器。
    pub fn restart_instance(&mut self, id: &InstanceId, now_ms: i64) -> Result<(), RuntimeError> {
        self.rebuild_instance(id, now_ms, false)
    }

    fn rebuild_instance(
        &mut self,
        id: &InstanceId,
        now_ms: i64,
        preserve_progress: bool,
    ) -> Result<(), RuntimeError> {
        logging::info(
            Some(id),
            format!("重建实例：保留进度={preserve_progress} now={now_ms}"),
        );
        if preserve_progress {
            self.persist_progress_now(id, now_ms);
        }
        let Some(instance) = self.runtime.instance(id) else {
            return Err(RuntimeError::InstanceNotFound(id.clone()));
        };
        let key = CheckpointKey {
            fingerprint: instance.fingerprint.clone(),
            plan_id: instance.plan_id.clone(),
        };
        let resume = if preserve_progress {
            self.checkpoints.load(&key)
        } else {
            self.checkpoints.remove(&key);
            None
        };
        self.last_saved_progress.remove(id);
        self.failures.remove(id);
        if let Some(mut executor) = self.executors.remove(id) {
            executor.abort(now_ms);
        }
        self.cancel_lease(id, now_ms);
        if let Some(instance) = self.runtime.instance_mut(id) {
            instance.progress = resume.clone();
            instance.frozen = false;
        }
        let state = self.runtime.instance(id).map(|instance| instance.state);
        let Some(binding) = self.bindings.get(id).cloned() else {
            return Ok(());
        };
        let Some(plan) = self
            .plans
            .iter()
            .find(|plan| plan.id == binding.plan_id)
            .cloned()
        else {
            return Ok(());
        };
        let config = InstanceConfig {
            instance_id: id.clone(),
            plan: Arc::new(plan),
            window_handle: binding.handle,
            window_fingerprint: binding.fingerprint,
            view: binding.view,
            seed: self.config.random_seed.wrapping_add(self.next_instance_seq),
        };
        match self.create_managed_executor(config, resume, key) {
            Ok(executor) => {
                self.executors.insert(id.clone(), executor);
                if state == Some(InstanceState::Abnormal) {
                    let _ = self.transition_instance(id, InstanceState::Starting, now_ms);
                    let _ = self.transition_instance(id, InstanceState::Running, now_ms);
                }
            }
            Err(error) => {
                logging::error(Some(id), format!("实例重启失败：{error}"));
                if state == Some(InstanceState::Running) {
                    let _ = self.transition_instance(id, InstanceState::Abnormal, now_ms);
                }
                self.push_event(
                    now_ms,
                    Some(id.clone()),
                    RuntimeEventKind::Notification {
                        level: EventLevel::Error,
                        message: format!("实例重启失败：{error}"),
                    },
                );
            }
        }
        Ok(())
    }

    /// 设置总开关：开 = 恢复已有实例并重新扫描；关 = 停止扫描与全部实例。
    pub fn set_master_switch(&mut self, on: bool, now_ms: i64) -> Result<(), RuntimeError> {
        if on && self.runtime.state() == RuntimeState::Paused {
            return self.resume_runtime(now_ms);
        }
        let from = self.runtime.state();
        self.runtime.set_master_switch(on)?;
        let to = self.runtime.state();
        logging::info(
            None,
            format!("设置总开关：on={on} 状态 {from:?} -> {to:?} now={now_ms}"),
        );
        if from != to {
            self.push_event(
                now_ms,
                None,
                RuntimeEventKind::ServiceStateChanged { from, to },
            );
        }
        if on {
            self.last_scan_ms = None;
            let ids: Vec<InstanceId> = self
                .runtime
                .instances()
                .iter()
                .map(|instance| instance.id.clone())
                .collect();
            for id in ids {
                self.resume_instance(&id, now_ms);
            }
        } else {
            self.stop_all_instances(now_ms);
        }
        Ok(())
    }

    /// 冻结指定实例：停止输入与执行，保留行为树状态与挂起输入。
    pub fn freeze_instance(&mut self, id: &InstanceId, now_ms: i64) -> Result<(), RuntimeError> {
        let instance = self
            .runtime
            .instance(id)
            .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?;
        let from = instance.state;
        if from == InstanceState::Frozen {
            return Ok(());
        }
        if from != InstanceState::Running {
            return Err(RuntimeError::InvalidInstanceState {
                from,
                to: InstanceState::Frozen,
            });
        }
        logging::info(Some(id), format!("冻结实例：state={from:?} now={now_ms}"));
        if let Some(executor) = self.executors.get_mut(id) {
            executor.suspend(now_ms);
        }
        self.persist_progress_now(id, now_ms);
        self.runtime.freeze_instance(id)?;
        self.push_event(
            now_ms,
            Some(id.clone()),
            RuntimeEventKind::InstanceStateChanged {
                from,
                to: InstanceState::Frozen,
            },
        );
        Ok(())
    }

    /// 解冻指定实例：恢复执行。
    pub fn unfreeze_instance(&mut self, id: &InstanceId, now_ms: i64) -> Result<(), RuntimeError> {
        let instance = self
            .runtime
            .instance(id)
            .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?;
        let from = instance.state;
        let was_frozen = instance.frozen;
        self.runtime.unfreeze_instance(id)?;
        logging::info(Some(id), format!("解冻实例：state={from:?} now={now_ms}"));
        if let Some(executor) = self.executors.get_mut(id) {
            executor.rewind_for_resume(now_ms);
        }
        let to = self
            .runtime
            .instance(id)
            .map_or(from, |instance| instance.state);
        if (was_frozen || from == InstanceState::Frozen) && from != to {
            self.push_event(
                now_ms,
                Some(id.clone()),
                RuntimeEventKind::InstanceStateChanged { from, to },
            );
        }
        Ok(())
    }

    /// 停止指定实例：终止当前轮次并回到待运行。
    pub fn stop_instance(&mut self, id: &InstanceId, now_ms: i64) -> Result<(), RuntimeError> {
        let Some(instance) = self.runtime.instance(id) else {
            return Err(RuntimeError::InstanceNotFound(id.clone()));
        };
        let state = instance.state;
        if state == InstanceState::Idle {
            return Ok(());
        }
        logging::info(Some(id), format!("停止实例：state={state:?} now={now_ms}"));
        if let Some(executor) = self.executors.get_mut(id) {
            executor.abort(now_ms);
        }
        self.persist_progress_now(id, now_ms);
        self.executors.remove(id);
        self.last_saved_progress.remove(id);
        self.cancel_lease(id, now_ms);
        self.failures.remove(id);
        match state {
            InstanceState::Running | InstanceState::Frozen => {
                self.transition_instance(id, InstanceState::Stopping, now_ms)?;
                self.transition_instance(id, InstanceState::Idle, now_ms)?;
            }
            InstanceState::Starting | InstanceState::Stopping | InstanceState::Abnormal => {
                self.transition_instance(id, InstanceState::Idle, now_ms)?;
            }
            InstanceState::Idle => {}
        }
        if let Some(instance) = self.runtime.instance_mut(id) {
            instance.frozen = false;
        }
        Ok(())
    }

    /// 立即触发一次窗口扫描（仅在服务运行中生效），用于工作台手动「重新扫描」。
    pub fn rescan_windows(&mut self, now_ms: i64) {
        if self.runtime.state() != RuntimeState::Running {
            return;
        }
        logging::info(None, format!("手动触发窗口重新扫描：now={now_ms}"));
        self.scan(now_ms);
    }

    /// 推进一帧：按周期扫描窗口，并驱动全部运行中的非冻结实例。
    pub fn tick(&mut self, now_ms: i64, time_of_day: TimeOfDay) {
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            let _ = scheduler.tick(now_ms);
        }
        if self.runtime.state() != RuntimeState::Running {
            return;
        }
        logging::debug(
            None,
            format!(
                "管理器 tick：now_ms={now_ms} time_of_day={time_of_day:?} 实例数={}",
                self.runtime.instances().len()
            ),
        );
        self.maybe_scan(now_ms);
        self.retry_abnormal_instances(now_ms);
        self.tick_instances(now_ms, time_of_day);
    }

    /// 给 UI 的状态快照。
    pub fn status(&self) -> RuntimeStatus {
        let mut status = self.runtime.status();
        for instance in &mut status.instances {
            if let Some(window_title) = self
                .bindings
                .get(&instance.id)
                .map(|binding| binding.title.clone())
            {
                instance.window_title = Some(window_title);
            }
        }
        status
    }

    /// 读取指定实例最近一次识别快照。
    pub fn snapshot(&self, id: &InstanceId) -> Option<Snapshot> {
        self.executors
            .get(id)
            .and_then(|executor| executor.snapshot())
    }

    /// 低频刷新所有运行中实例的 HUD 识别快照（1–2 Hz，仅供界面展示）。
    pub fn refresh_hud_snapshots(&mut self, now_ms: i64) {
        if self.runtime.state() != RuntimeState::Running {
            return;
        }
        let ids: Vec<InstanceId> = self.executors.keys().cloned().collect();
        for id in ids {
            let running = self.runtime.instance(&id).is_some_and(|instance| {
                instance.state == InstanceState::Running && !instance.frozen
            });
            if !running {
                continue;
            }
            if let Some(executor) = self.executors.get_mut(&id) {
                logging::debug(Some(&id), format!("请求刷新 HUD 快照：now={now_ms}"));
                executor.refresh_hud_snapshot(now_ms);
            }
        }
    }

    /// 启动指定实例：待运行 / 异常 / 冻结实例恢复到运行态（保留检查点）。
    pub fn start_instance(&mut self, id: &InstanceId, now_ms: i64) -> Result<(), RuntimeError> {
        let Some(instance) = self.runtime.instance(id) else {
            return Err(RuntimeError::InstanceNotFound(id.clone()));
        };
        let state = instance.state;
        let frozen = instance.frozen;
        let fingerprint = instance.fingerprint.clone();
        let plan_id = instance.plan_id.clone();
        if state == InstanceState::Running && !frozen {
            return Ok(());
        }
        logging::info(
            Some(id),
            format!("开始启动实例：state={state:?} frozen={frozen} now={now_ms}"),
        );
        if state == InstanceState::Frozen {
            self.unfreeze_instance(id, now_ms)?;
        } else {
            if frozen && let Some(instance) = self.runtime.instance_mut(id) {
                instance.frozen = false;
            }
            self.failures.remove(id);
            match state {
                InstanceState::Idle | InstanceState::Abnormal => {
                    let _ = self.transition_instance(id, InstanceState::Starting, now_ms);
                    let _ = self.transition_instance(id, InstanceState::Running, now_ms);
                }
                InstanceState::Starting => {
                    let _ = self.transition_instance(id, InstanceState::Running, now_ms);
                }
                InstanceState::Stopping => {
                    let _ = self.transition_instance(id, InstanceState::Idle, now_ms);
                    let _ = self.transition_instance(id, InstanceState::Starting, now_ms);
                    let _ = self.transition_instance(id, InstanceState::Running, now_ms);
                }
                InstanceState::Running | InstanceState::Frozen => {}
            }
        }
        if !self.executors.contains_key(id) {
            let key = CheckpointKey {
                fingerprint,
                plan_id,
            };
            let resume = self.checkpoints.load(&key);
            let binding = self.bindings.get(id).cloned();
            if let Some(binding) = binding {
                match self.build_executor_with_resume(id, &binding, resume) {
                    Ok(executor) => {
                        self.executors.insert(id.clone(), executor);
                    }
                    Err(error) => {
                        self.push_event(
                            now_ms,
                            Some(id.clone()),
                            RuntimeEventKind::Notification {
                                level: EventLevel::Error,
                                message: format!("实例启动失败：{error}"),
                            },
                        );
                    }
                }
            }
        }
        Ok(())
    }

    fn build_executor_with_resume(
        &self,
        id: &InstanceId,
        binding: &WindowAssignment,
        resume: Option<RuntimeCheckpoint>,
    ) -> Result<ManagedExecutor, String> {
        let plan = self
            .plans
            .iter()
            .find(|plan| plan.id == binding.plan_id)
            .cloned()
            .ok_or_else(|| "方案不存在".to_string())?;
        let config = InstanceConfig {
            instance_id: id.clone(),
            plan: Arc::new(plan),
            window_handle: binding.handle.clone(),
            window_fingerprint: binding.fingerprint.clone(),
            view: binding.view,
            seed: self.config.random_seed.wrapping_add(self.next_instance_seq),
        };
        let key = CheckpointKey {
            fingerprint: binding.fingerprint.clone(),
            plan_id: binding.plan_id.clone(),
        };
        self.create_managed_executor(config, resume, key)
    }

    fn create_managed_executor(
        &self,
        config: InstanceConfig,
        resume: Option<RuntimeCheckpoint>,
        key: CheckpointKey,
    ) -> Result<ManagedExecutor, String> {
        let instance_id = config.instance_id.clone();
        let executor =
            InstanceExecutor::new_with_checkpoint(config, Arc::clone(&self.services), resume)
                .map_err(|error| {
                    let message = error.to_string();
                    logging::error(Some(&instance_id), format!("实例执行器创建失败：{message}"));
                    message
                })?
                .with_progress_sink(self.checkpoint_sink(key));
        match self.executor_mode {
            ExecutorMode::Inline => Ok(ManagedExecutor::inline(executor)),
            ExecutorMode::Threaded => ManagedExecutor::spawn(executor).map_err(|error| {
                logging::error(Some(&instance_id), format!("实例执行线程启动失败：{error}"));
                error
            }),
        }
    }

    /// 为实例构造检查点即时写入回调。
    fn checkpoint_sink(&self, key: CheckpointKey) -> Arc<dyn Fn(&RuntimeCheckpoint) + Send + Sync> {
        let store = Arc::clone(&self.checkpoints);
        Arc::new(move |checkpoint: &RuntimeCheckpoint| {
            store.save(&key, checkpoint);
        })
    }

    /// 人为中断/暂停/停止时立即保存实例当前所在的路线、环节与步骤。
    fn persist_progress_now(&mut self, id: &InstanceId, now_ms: i64) {
        let Some(mut progress) = self
            .executors
            .get(id)
            .and_then(|executor| executor.progress())
        else {
            return;
        };
        logging::debug(
            Some(id),
            format!(
                "保存当前进度快照：路线={} 环节={} 步骤={} 轮次={} now={now_ms}",
                progress.route_id.0,
                progress.stage_id.0,
                progress.step_index + 1,
                progress.round
            ),
        );
        progress.saved_at = now_ms;
        let Some(instance) = self.runtime.instance_mut(id) else {
            return;
        };
        instance.progress = Some(progress.clone());
        let key = CheckpointKey {
            fingerprint: instance.fingerprint.clone(),
            plan_id: instance.plan_id.clone(),
        };
        if self.last_saved_progress.get(id) != Some(&progress) {
            self.checkpoints.save(&key, &progress);
            self.last_saved_progress.insert(id.clone(), progress);
        }
    }

    /// 当前事件缓冲中的最近事件。
    pub fn events(&self) -> Vec<RuntimeEvent> {
        self.events.recent().cloned().collect()
    }

    /// 追加一条通知事件。
    pub fn notify(&mut self, at_ms: i64, level: EventLevel, message: impl Into<String>) {
        self.push_event(
            at_ms,
            None,
            RuntimeEventKind::Notification {
                level,
                message: message.into(),
            },
        );
    }

    /// 应用托盘服务动作：start 恢复/开启服务，pause 暂停服务，stop 关闭总开关。
    pub fn apply_service_action(&mut self, action: &str, now_ms: i64) {
        match action {
            "start" => {
                let _ = self.set_master_switch(true, now_ms);
            }
            "pause" => {
                let _ = self.pause_runtime(now_ms);
            }
            "stop" => {
                let _ = self.set_master_switch(false, now_ms);
            }
            _ => {}
        }
    }

    /// 扫描周期：取启用方案绑定配置的最小非零间隔，否则用默认值。
    fn scan_interval_ms(&self) -> i64 {
        self.plans
            .iter()
            .filter(|plan| plan.enabled)
            .map(|plan| plan.window_binding.scan_interval_seconds)
            .filter(|seconds| *seconds > 0)
            .min()
            .map(|seconds| i64::from(seconds) * 1000)
            .unwrap_or(self.config.default_scan_interval_ms)
    }

    fn maybe_scan(&mut self, now_ms: i64) {
        let interval = self.scan_interval_ms();
        let due = self
            .last_scan_ms
            .is_none_or(|last_scan_ms| now_ms - last_scan_ms >= interval);
        if due {
            self.scan(now_ms);
        }
    }

    fn scan(&mut self, now_ms: i64) {
        self.last_scan_ms = Some(now_ms);
        let windows = self.windows.scan_windows();
        let assignments = assign_windows(&self.plans, &windows, self.config.window_limit);
        logging::info(
            None,
            format!(
                "扫描窗口：now={now_ms} 可见窗口数={} 分配数={} 方案数={}",
                windows.len(),
                assignments.len(),
                self.plans.len()
            ),
        );

        let lost: Vec<(InstanceId, String)> = self
            .runtime
            .instances()
            .iter()
            .filter(|instance| {
                !assignments.iter().any(|assignment| {
                    assignment.fingerprint == instance.fingerprint
                        && assignment.plan_id == instance.plan_id
                })
            })
            .map(|instance| (instance.id.clone(), instance.fingerprint.clone()))
            .collect();
        for (id, fingerprint) in lost {
            logging::warn(
                Some(&id),
                format!("窗口丢失或不再匹配，移除实例：指纹={fingerprint} now={now_ms}"),
            );
            if let Some(executor) = self.executors.get_mut(&id) {
                executor.abort(now_ms);
            }
            self.cancel_lease(&id, now_ms);
            self.executors.remove(&id);
            self.bindings.remove(&id);
            self.last_saved_progress.remove(&id);
            self.failures.remove(&id);
            self.runtime.remove_instance(&id);
            self.push_event(
                now_ms,
                Some(id),
                RuntimeEventKind::InstanceLost {
                    fingerprint,
                    reason: "窗口丢失或不再匹配".to_string(),
                },
            );
        }

        for assignment in assignments {
            let existing = self
                .runtime
                .instances()
                .iter()
                .find(|instance| {
                    instance.fingerprint == assignment.fingerprint
                        && instance.plan_id == assignment.plan_id
                })
                .map(|instance| instance.id.clone());
            if let Some(id) = existing {
                self.bindings.insert(id.clone(), assignment.clone());
                if let Some(executor) = self.executors.get_mut(&id) {
                    logging::debug(
                        Some(&id),
                        format!(
                            "同步已有实例窗口：handle={} fingerprint={}",
                            assignment.handle, assignment.fingerprint
                        ),
                    );
                    executor.update_window(assignment.handle.clone(), assignment.view);
                }
                continue;
            }
            if let Err(error) = self.windows.prewarm_window(&assignment.handle) {
                logging::warn(
                    None,
                    format!(
                        "窗口截图预热失败：handle={} error={error}",
                        assignment.handle
                    ),
                );
                self.push_event(
                    now_ms,
                    None,
                    RuntimeEventKind::Notification {
                        level: EventLevel::Warn,
                        message: format!("窗口截图尚不可用，等待重新扫描：{error}"),
                    },
                );
                continue;
            }
            self.create_instance(&assignment, now_ms);
        }
    }

    fn create_instance(&mut self, assignment: &WindowAssignment, now_ms: i64) {
        let Some(plan) = self
            .plans
            .iter()
            .find(|plan| plan.id == assignment.plan_id)
            .cloned()
        else {
            return;
        };
        let id = InstanceId::from(format!("i-{}", self.next_instance_seq));
        self.next_instance_seq = self.next_instance_seq.saturating_add(1);
        logging::info(
            Some(&id),
            format!(
                "创建实例：指纹={} 方案={} handle={} now={now_ms}",
                assignment.fingerprint, assignment.plan_id.0, assignment.handle
            ),
        );
        let key = CheckpointKey {
            fingerprint: assignment.fingerprint.clone(),
            plan_id: assignment.plan_id.clone(),
        };
        let resume = self.checkpoints.load(&key);
        let config = InstanceConfig {
            instance_id: id.clone(),
            plan: Arc::new(plan),
            window_handle: assignment.handle.clone(),
            window_fingerprint: assignment.fingerprint.clone(),
            view: assignment.view,
            seed: self.config.random_seed.wrapping_add(self.next_instance_seq),
        };
        match self.create_managed_executor(config, resume, key) {
            Ok(executor) => {
                let mut instance = Instance::new(
                    id.clone(),
                    assignment.fingerprint.clone(),
                    assignment.plan_id.clone(),
                );
                self.push_event(
                    now_ms,
                    Some(id.clone()),
                    RuntimeEventKind::InstanceBound {
                        fingerprint: assignment.fingerprint.clone(),
                        plan_id: assignment.plan_id.clone(),
                    },
                );
                let transitioned = instance
                    .state
                    .transition_to(InstanceState::Starting)
                    .and_then(|()| {
                        self.push_event(
                            now_ms,
                            Some(id.clone()),
                            RuntimeEventKind::InstanceStateChanged {
                                from: InstanceState::Idle,
                                to: InstanceState::Starting,
                            },
                        );
                        instance.state.transition_to(InstanceState::Running)
                    })
                    .map(|()| {
                        self.push_event(
                            now_ms,
                            Some(id.clone()),
                            RuntimeEventKind::InstanceStateChanged {
                                from: InstanceState::Starting,
                                to: InstanceState::Running,
                            },
                        );
                    });
                if transitioned.is_ok() {
                    self.runtime.add_instance(instance);
                    self.bindings.insert(id.clone(), assignment.clone());
                    self.executors.insert(id, executor);
                }
            }
            Err(error) => {
                logging::error(Some(&id), format!("实例启动失败：{error}"));
                self.push_event(
                    now_ms,
                    None,
                    RuntimeEventKind::Notification {
                        level: EventLevel::Error,
                        message: format!("实例启动失败：{error}"),
                    },
                );
            }
        }
    }

    /// 恢复已有实例到运行态：解冻、待运行或异常实例按状态机迁移。
    fn resume_instance(&mut self, id: &InstanceId, now_ms: i64) {
        let Some(instance) = self.runtime.instance(id) else {
            return;
        };
        let state = instance.state;
        let frozen = instance.frozen;
        if frozen && state != InstanceState::Frozen {
            if let Some(instance) = self.runtime.instance_mut(id) {
                instance.frozen = false;
            }
        }
        match state {
            InstanceState::Running => {}
            InstanceState::Idle | InstanceState::Abnormal => {
                let _ = self
                    .transition_instance(id, InstanceState::Starting, now_ms)
                    .and_then(|()| self.transition_instance(id, InstanceState::Running, now_ms));
            }
            InstanceState::Starting => {
                let _ = self.transition_instance(id, InstanceState::Running, now_ms);
            }
            InstanceState::Frozen => {
                let _ = self.unfreeze_instance(id, now_ms);
            }
            InstanceState::Stopping => {
                let _ = self
                    .transition_instance(id, InstanceState::Idle, now_ms)
                    .and_then(|()| self.transition_instance(id, InstanceState::Starting, now_ms))
                    .and_then(|()| self.transition_instance(id, InstanceState::Running, now_ms));
            }
        }
        if let Some(executor) = self.executors.get_mut(id) {
            executor.rewind_for_resume(now_ms);
        }
    }

    fn stop_all_instances(&mut self, now_ms: i64) {
        logging::info(
            None,
            format!("停止全部实例：实例数={} now={now_ms}", self.executors.len()),
        );
        let ids: Vec<InstanceId> = self
            .runtime
            .instances()
            .iter()
            .map(|instance| instance.id.clone())
            .collect();
        for id in ids {
            self.persist_progress_now(&id, now_ms);
            if let Some(executor) = self.executors.get_mut(&id) {
                executor.abort(now_ms);
            }
            self.cancel_lease(&id, now_ms);
            let Some(state) = self.runtime.instance(&id).map(|instance| instance.state) else {
                continue;
            };
            match state {
                InstanceState::Running | InstanceState::Frozen => {
                    let _ = self.transition_instance(&id, InstanceState::Stopping, now_ms);
                    let _ = self.transition_instance(&id, InstanceState::Idle, now_ms);
                }
                InstanceState::Starting | InstanceState::Stopping | InstanceState::Abnormal => {
                    let _ = self.transition_instance(&id, InstanceState::Idle, now_ms);
                }
                InstanceState::Idle => {}
            }
            if let Some(instance) = self.runtime.instance_mut(&id) {
                instance.frozen = false;
            }
            self.failures.remove(&id);
        }
        let _ = self.services.input.release_all();
    }

    fn tick_instances(&mut self, now_ms: i64, time_of_day: TimeOfDay) {
        let ids: Vec<InstanceId> = self
            .runtime
            .instances()
            .iter()
            .filter(|instance| instance.state == InstanceState::Running && !instance.frozen)
            .map(|instance| instance.id.clone())
            .collect();
        for id in ids {
            match self.tick_one_instance(&id, now_ms, time_of_day) {
                Ok(()) => {
                    self.failures.remove(&id);
                }
                Err(reason) => self.handle_instance_failure(&id, reason, now_ms),
            }
        }
    }

    fn tick_one_instance(
        &mut self,
        id: &InstanceId,
        now_ms: i64,
        time_of_day: TimeOfDay,
    ) -> Result<(), String> {
        let output = {
            let Some(executor) = self.executors.get_mut(id) else {
                return Ok(());
            };
            executor.tick(now_ms, time_of_day)?;
            executor.take_output()
        };
        for event in output.events {
            logging::debug(Some(id), format!("运行时事件：{:?}", event.kind));
            self.events.push(event);
        }
        if let Some(progress) = output.progress {
            let key = if let Some(instance) = self.runtime.instance_mut(id) {
                instance.progress = Some(progress.clone());
                Some(CheckpointKey {
                    fingerprint: instance.fingerprint.clone(),
                    plan_id: instance.plan_id.clone(),
                })
            } else {
                None
            };
            if let Some(key) = key
                && self.last_saved_progress.get(id) != Some(&progress)
            {
                logging::debug(
                    Some(id),
                    format!(
                        "保存检查点：路线={} 环节={} 步骤={} 轮次={}",
                        progress.route_id.0,
                        progress.stage_id.0,
                        progress.step_index + 1,
                        progress.round
                    ),
                );
                self.checkpoints.save(&key, &progress);
                self.last_saved_progress.insert(id.clone(), progress);
            }
        }
        if let Some(reason) = output.error {
            return Err(reason);
        }
        Ok(())
    }

    /// 处理单实例执行 panic：隔离故障（卸载执行器、释放租约与按键），
    /// 置 `Abnormal` 并按退避安排重试；超过上限后冻结该实例。
    fn handle_instance_failure(&mut self, id: &InstanceId, reason: String, now_ms: i64) {
        logging::error(
            Some(id),
            format!("实例执行失败，隔离故障并卸载执行器：reason={reason} now={now_ms}"),
        );
        self.executors.remove(id);
        self.cancel_lease(id, now_ms);
        let _ = self.services.input.release_all();
        let Some(state) = self.runtime.instance(id).map(|instance| instance.state) else {
            self.failures.remove(id);
            return;
        };
        if state == InstanceState::Running {
            let _ = self.transition_instance(id, InstanceState::Abnormal, now_ms);
        }
        let attempts = self
            .failures
            .get(id)
            .map_or(0, |failure| failure.attempts)
            .saturating_add(1);
        if attempts > self.config.max_instance_restarts {
            logging::error(
                Some(id),
                format!("实例连续异常超过上限，冻结实例：attempts={attempts} reason={reason}"),
            );
            if let Some(instance) = self.runtime.instance_mut(id) {
                instance.frozen = true;
            }
            self.failures.remove(id);
            self.push_event(
                now_ms,
                Some(id.clone()),
                RuntimeEventKind::Notification {
                    level: EventLevel::Error,
                    message: format!("实例执行连续异常，已冻结：{reason}"),
                },
            );
        } else {
            logging::warn(
                Some(id),
                format!(
                    "安排异常实例退避重试：attempts={attempts} 退避={}ms now={now_ms}",
                    self.config.instance_restart_backoff_ms
                ),
            );
            self.failures.insert(
                id.clone(),
                InstanceFailure {
                    attempts,
                    retry_at_ms: now_ms.saturating_add(self.config.instance_restart_backoff_ms),
                },
            );
            self.push_event(
                now_ms,
                Some(id.clone()),
                RuntimeEventKind::Notification {
                    level: EventLevel::Error,
                    message: format!("实例执行异常，将重试（第 {attempts} 次）：{reason}"),
                },
            );
        }
    }

    /// 重试已到退避时间的异常实例：重建执行器并走 `Abnormal → Starting → Running`。
    fn retry_abnormal_instances(&mut self, now_ms: i64) {
        let due: Vec<InstanceId> = self
            .failures
            .iter()
            .filter(|(_, failure)| failure.retry_at_ms <= now_ms)
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            let Some(instance) = self.runtime.instance(&id) else {
                self.failures.remove(&id);
                continue;
            };
            if instance.state != InstanceState::Abnormal || instance.frozen {
                self.failures.remove(&id);
                continue;
            }
            let Some(binding) = self.bindings.get(&id).cloned() else {
                self.failures.remove(&id);
                continue;
            };
            let Some(plan) = self
                .plans
                .iter()
                .find(|plan| plan.id == binding.plan_id)
                .cloned()
            else {
                continue;
            };
            let key = CheckpointKey {
                fingerprint: binding.fingerprint.clone(),
                plan_id: binding.plan_id.clone(),
            };
            let resume = self.checkpoints.load(&key);
            let config = InstanceConfig {
                instance_id: id.clone(),
                plan: Arc::new(plan),
                window_handle: binding.handle,
                window_fingerprint: binding.fingerprint,
                view: binding.view,
                seed: self.config.random_seed.wrapping_add(self.next_instance_seq),
            };
            match self.create_managed_executor(config, resume, key) {
                Ok(executor) => {
                    logging::info(
                        Some(&id),
                        format!("异常实例退避重试：重建执行器 now={now_ms}"),
                    );
                    self.executors.insert(id.clone(), executor);
                    let _ = self.transition_instance(&id, InstanceState::Starting, now_ms);
                    let _ = self.transition_instance(&id, InstanceState::Running, now_ms);
                }
                Err(error) => {
                    logging::error(Some(&id), format!("异常实例重建失败：{error}"));
                    if let Some(instance) = self.runtime.instance_mut(&id) {
                        instance.frozen = true;
                    }
                    self.failures.remove(&id);
                    self.push_event(
                        now_ms,
                        Some(id.clone()),
                        RuntimeEventKind::Notification {
                            level: EventLevel::Error,
                            message: format!("实例重启失败：{error}"),
                        },
                    );
                }
            }
        }
    }

    fn transition_instance(
        &mut self,
        id: &InstanceId,
        next: InstanceState,
        now_ms: i64,
    ) -> Result<(), RuntimeError> {
        let from = {
            let instance = self
                .runtime
                .instance_mut(id)
                .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?;
            let from = instance.state;
            instance.state.transition_to(next)?;
            from
        };
        if from != next {
            logging::info(
                Some(id),
                format!("实例状态变化：{from:?} -> {next:?} now={now_ms}"),
            );
            self.push_event(
                now_ms,
                Some(id.clone()),
                RuntimeEventKind::InstanceStateChanged { from, to: next },
            );
        }
        Ok(())
    }

    fn cancel_lease(&self, id: &InstanceId, now_ms: i64) {
        if let Ok(mut scheduler) = self.services.scheduler.lock() {
            scheduler.cancel(id, now_ms);
        }
    }

    fn push_event(&mut self, at_ms: i64, instance_id: Option<InstanceId>, kind: RuntimeEventKind) {
        self.events
            .push(RuntimeEvent::new(at_ms, instance_id, kind));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    use legend_coords::ScreenPoint;

    use crate::plan::{
        FailureFallback, InputEvent, MatchCondition, MatchField, MatchOperator, MouseButton, Plan,
        Point, RecognitionConfig, RecognitionItemConfig, RecognitionItemId, Rect, Route, RouteId,
        RuleGroup, RuleLogic, Stage, StageId, StageKind, Step, TextParseRule, TextRecognition,
        TimeOfDay, WindowBinding,
    };
    use crate::runtime::{
        CheckpointKey, ExecutionServices, InstanceState, MemoryCheckpointStore, RecognitionHistory,
        RecognitionResult, RuntimeEventKind, RuntimeState, Snapshot, SnapshotRecognizer,
    };
    use crate::window_scan::ScannedWindow;

    use super::*;
    use crate::runtime::scanner::RuntimeWindow;
    use crate::runtime::world::WindowView;

    #[derive(Clone)]
    struct RecordingInput {
        calls: Arc<Mutex<Vec<ScreenPoint>>>,
        keys: Arc<Mutex<Vec<(String, bool)>>>,
        released: Arc<AtomicUsize>,
    }

    impl RecordingInput {
        fn new() -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                keys: Arc::new(Mutex::new(Vec::new())),
                released: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn calls(&self) -> Vec<ScreenPoint> {
            self.calls.lock().expect("锁可用").clone()
        }

        fn keys(&self) -> Vec<(String, bool)> {
            self.keys.lock().expect("锁可用").clone()
        }

        fn released(&self) -> usize {
            self.released.load(Ordering::SeqCst)
        }
    }

    impl crate::runtime::InputDriver for RecordingInput {
        fn click(&self, point: ScreenPoint) -> Result<(), String> {
            self.calls.lock().expect("锁可用").push(point);
            Ok(())
        }

        fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
            self.keys
                .lock()
                .expect("锁可用")
                .push((key.to_string(), pressed));
            Ok(())
        }

        fn mouse_button(&self, _button: MouseButton, _pressed: bool) -> Result<(), String> {
            Ok(())
        }

        fn release_all(&self) -> Result<(), String> {
            self.released.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct SnapshotCall {
        handle: String,
        now_ms: i64,
    }

    #[derive(Clone)]
    struct PlayerSnapshot {
        calls: Arc<Mutex<Vec<SnapshotCall>>>,
        map_name: Arc<Mutex<Option<String>>>,
    }

    impl PlayerSnapshot {
        fn new() -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                map_name: Arc::new(Mutex::new(None)),
            }
        }

        fn calls(&self) -> Vec<SnapshotCall> {
            self.calls.lock().expect("锁可用").clone()
        }

        fn set_map(&self, map_name: Option<&str>) {
            *self.map_name.lock().expect("锁可用") = map_name.map(str::to_string);
        }
    }

    impl SnapshotRecognizer for PlayerSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &crate::plan::TemplateId,
            _items: &[crate::plan::RecognitionItemId],
            window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            self.calls.lock().expect("锁可用").push(SnapshotCall {
                handle: window_handle.to_string(),
                now_ms,
            });
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            let value = RecognitionResult::Text {
                value: "100:100".into(),
            };
            snapshot.insert(
                crate::plan::RecognitionItemId::CharacterPosition,
                value.clone(),
            );
            let _ = history.resolve(
                crate::plan::RecognitionItemId::CharacterPosition,
                Some(value),
                Default::default(),
            );
            if let Some(map_name) = self.map_name.lock().expect("锁可用").clone() {
                let map = RecognitionResult::Text { value: map_name };
                snapshot.insert(RecognitionItemId::CurrentMap, map.clone());
                let _ =
                    history.resolve(RecognitionItemId::CurrentMap, Some(map), Default::default());
            }
            snapshot
        }
    }

    #[derive(Clone)]
    struct TestWindows {
        windows: Arc<Mutex<Vec<RuntimeWindow>>>,
        calls: Arc<AtomicUsize>,
        warmup_failures: Arc<AtomicUsize>,
    }

    impl TestWindows {
        fn new(windows: Vec<RuntimeWindow>) -> Self {
            Self {
                windows: Arc::new(Mutex::new(windows)),
                calls: Arc::new(AtomicUsize::new(0)),
                warmup_failures: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn set(&self, windows: Vec<RuntimeWindow>) {
            *self.windows.lock().expect("锁可用") = windows;
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn fail_next_warmups(&self, count: usize) {
            self.warmup_failures.store(count, Ordering::SeqCst);
        }
    }

    impl WindowSource for TestWindows {
        fn scan_windows(&self) -> Vec<RuntimeWindow> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.windows.lock().expect("锁可用").clone()
        }

        fn prewarm_window(&self, _handle: &str) -> Result<(), String> {
            self.warmup_failures
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |remaining| {
                    (remaining > 0).then(|| remaining - 1)
                })
                .map(|_| Err("首帧尚未就绪".to_string()))
                .unwrap_or(Ok(()))
        }
    }

    fn binding_for(process: &str) -> WindowBinding {
        let mut binding = WindowBinding::default();
        binding.scan_interval_seconds = 1;
        binding.match_rules.groups = vec![RuleGroup {
            id: format!("g-{process}").into(),
            name: "主窗口".into(),
            logic: RuleLogic::And,
            conditions: vec![MatchCondition {
                field: MatchField::ProcessName,
                operator: MatchOperator::Prefix,
                value: process.into(),
            }],
        }];
        binding
    }

    fn route_step(step: Step) -> Route {
        Route {
            template_id: None,
            id: "r1".into(),
            name: "路线".into(),
            enabled: true,
            time_window: None,
            stages: vec![Stage {
                id: "s1".into(),
                name: "环节".into(),
                kind: StageKind::Other,
                map_name: "测试地图".into(),
                template_id: None,
                steps: vec![step],
            }],
        }
    }

    fn click_step(delay_ms: Option<u64>) -> Step {
        Step {
            id: "st1".into(),
            name: "点击".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: Some(Point { x: 102, y: 101 }),
            delay_ms,
            input: None,
        }
    }

    fn plan_with(process: &str, step: Step) -> Plan {
        let mut plan = Plan::new("p1", "测试方案");
        plan.window_binding = binding_for(process);
        plan.route_plan.routes = vec![route_step(step)];
        plan
    }

    fn runtime_window(fingerprint: &str, process: &str, handle: &str) -> RuntimeWindow {
        RuntimeWindow {
            scanned: ScannedWindow {
                fingerprint: fingerprint.into(),
                process_name: process.into(),
                process_path: format!("E:/Games/{process}"),
                app_name: process.trim_end_matches(".exe").into(),
                title: format!("{process} · 测试区"),
                class_name: "LegendWindow".into(),
                handle: handle.into(),
                width: 1024,
                height: 768,
                visible: true,
                minimized: false,
                responsive: true,
            },
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 100,
                origin_y: 50,
            },
        }
    }

    fn key_stage(id: &str, key: &str, delay_ms: Option<u64>) -> Stage {
        Stage {
            id: id.into(),
            name: id.into(),
            kind: StageKind::Other,
            map_name: "测试地图".into(),
            template_id: None,
            steps: vec![Step {
                id: format!("{id}-step").into(),
                name: format!("{id}-step").into(),
                is_ui_operation: false,
                screen_point: None,
                coordinate: None,
                delay_ms,
                input: Some(vec![
                    InputEvent::Key {
                        key: key.into(),
                        pressed: true,
                    },
                    InputEvent::Key {
                        key: key.into(),
                        pressed: false,
                    },
                ]),
            }],
        }
    }

    fn plan_with_stages(process: &str, stages: Vec<Stage>) -> Plan {
        let mut plan = plan_with(process, click_step(None));
        plan.route_plan.routes = vec![Route {
            template_id: None,
            id: "r1".into(),
            name: "路线".into(),
            enabled: true,
            time_window: None,
            stages,
        }];
        plan
    }

    fn noon() -> TimeOfDay {
        TimeOfDay::new(12, 0).expect("正午")
    }

    struct Harness {
        manager: RuntimeManager,
        input: RecordingInput,
        snapshot: PlayerSnapshot,
        windows: TestWindows,
        services: Arc<ExecutionServices>,
    }

    fn harness(plans: Vec<Plan>, windows: Vec<RuntimeWindow>, master_switch: bool) -> Harness {
        let input = RecordingInput::new();
        let snapshot = PlayerSnapshot::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot.clone(),
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let windows = TestWindows::new(windows);
        let manager = RuntimeManager::new(
            RuntimeManagerConfig::default(),
            plans,
            services.clone(),
            Box::new(windows.clone()),
            master_switch,
        );
        Harness {
            manager,
            input,
            snapshot,
            windows,
            services,
        }
    }

    fn kinds(manager: &RuntimeManager) -> Vec<RuntimeEventKind> {
        manager
            .events()
            .into_iter()
            .map(|event| event.kind)
            .collect()
    }

    struct Gate {
        open: Mutex<bool>,
        condvar: Condvar,
    }

    impl Gate {
        fn new() -> Self {
            Self {
                open: Mutex::new(false),
                condvar: Condvar::new(),
            }
        }

        fn open(&self) {
            *self.open.lock().expect("锁可用") = true;
            self.condvar.notify_all();
        }

        fn wait_open(&self, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            let mut open = self.open.lock().expect("锁可用");
            while !*open {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return false;
                }
                let (guard, _) = self
                    .condvar
                    .wait_timeout(open, remaining)
                    .expect("等待条件变量");
                open = guard;
            }
            true
        }

        fn wait_until_open(&self) {
            let mut open = self.open.lock().expect("锁可用");
            while !*open {
                open = self.condvar.wait(open).expect("等待条件变量");
            }
        }
    }

    #[derive(Clone)]
    struct BlockingInput {
        clicks: Arc<Mutex<Vec<ThreadId>>>,
        started: Arc<Gate>,
        release: Arc<Gate>,
    }

    impl BlockingInput {
        fn new() -> Self {
            Self {
                clicks: Arc::new(Mutex::new(Vec::new())),
                started: Arc::new(Gate::new()),
                release: Arc::new(Gate::new()),
            }
        }
    }

    impl crate::runtime::InputDriver for BlockingInput {
        fn click(&self, _point: ScreenPoint) -> Result<(), String> {
            self.clicks
                .lock()
                .expect("锁可用")
                .push(std::thread::current().id());
            self.started.open();
            self.release.wait_until_open();
            Ok(())
        }

        fn key(&self, _key: &str, _pressed: bool) -> Result<(), String> {
            Ok(())
        }

        fn mouse_button(&self, _button: MouseButton, _pressed: bool) -> Result<(), String> {
            Ok(())
        }
    }

    struct PanicSnapshot;

    impl SnapshotRecognizer for PanicSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &crate::plan::TemplateId,
            _items: &[crate::plan::RecognitionItemId],
            _window_handle: &str,
            _window_fingerprint: &str,
            _history: &mut RecognitionHistory,
            _now_ms: i64,
        ) -> Snapshot {
            panic!("执行线程识别崩溃");
        }
    }

    fn threaded_manager(
        plans: Vec<Plan>,
        windows: Vec<RuntimeWindow>,
        services: Arc<ExecutionServices>,
        master_switch: bool,
    ) -> (RuntimeManager, TestWindows) {
        let windows = TestWindows::new(windows);
        let manager = RuntimeManager::new(
            RuntimeManagerConfig::default(),
            plans,
            services,
            Box::new(windows.clone()),
            master_switch,
        )
        .with_threaded_executors();
        (manager, windows)
    }

    fn wait_for<F>(manager: &mut RuntimeManager, mut predicate: F) -> bool
    where
        F: FnMut(&mut RuntimeManager) -> bool,
    {
        let deadline = Instant::now() + Duration::from_secs(3);
        let start = Instant::now();
        while Instant::now() < deadline {
            let now_ms = start.elapsed().as_millis() as i64;
            manager.tick(now_ms, noon());
            if predicate(manager) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn threaded_executor_runs_steps_off_tick_thread_without_blocking_manager_tick() {
        let input = BlockingInput::new();
        let snapshot = PlayerSnapshot::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let (mut manager, _windows) = threaded_manager(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            services,
            true,
        );
        let main_thread = std::thread::current().id();

        let first_tick = Instant::now();
        manager.tick(0, noon());
        assert!(
            first_tick.elapsed() < Duration::from_millis(300),
            "manager.tick 不得同步等待实例执行"
        );
        assert!(
            input.started.wait_open(Duration::from_secs(2)),
            "实例执行线程应开始执行步骤"
        );
        let second_tick = Instant::now();
        manager.tick(50, noon());
        assert!(
            second_tick.elapsed() < Duration::from_millis(300),
            "实例执行线程阻塞在输入注入时 manager.tick 仍不得阻塞"
        );

        input.release.open();
        assert!(
            wait_for(&mut manager, |manager| kinds(manager).iter().any(
                |kind| matches!(
                    kind,
                    RuntimeEventKind::StepSucceeded { .. } | RuntimeEventKind::RoundSettled { .. }
                )
            )),
            "实例执行完成后事件应回到管理器"
        );
        let threads = input.clicks.lock().expect("锁可用").clone();
        assert!(!threads.is_empty(), "应记录到输入注入");
        assert!(
            threads.iter().all(|thread| *thread != main_thread),
            "输入注入必须在实例执行线程完成"
        );
        assert!(
            manager.snapshot(&InstanceId::from("i-1")).is_some(),
            "执行线程应发布识别快照"
        );
    }

    #[test]
    fn threaded_executor_publishes_progress_events_and_stops_cleanly() {
        let input = RecordingInput::new();
        let snapshot = PlayerSnapshot::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let (mut manager, _windows) = threaded_manager(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            services,
            true,
        );

        assert!(wait_for(&mut manager, |manager| kinds(manager).iter().any(
            |kind| matches!(kind, RuntimeEventKind::RoundSettled { .. })
        )));
        let status = manager.status();
        assert_eq!(status.instances[0].state, InstanceState::Running);
        assert!(
            status.instances[0].progress.is_some(),
            "执行线程进度应回写实例状态"
        );
        let id = InstanceId::from("i-1");
        assert!(manager.snapshot(&id).is_some());

        manager.refresh_hud_snapshots(12_345);
        assert!(
            wait_for(&mut manager, |manager| manager
                .snapshot(&id)
                .is_some_and(|snapshot| snapshot.captured_at_ms == 12_345)),
            "HUD 刷新控制消息应驱动执行线程并发布最新快照"
        );

        manager.stop_instance(&id, 1_000).expect("停止实例");
        assert_eq!(manager.status().instances[0].state, InstanceState::Idle);
        assert!(manager.executors.is_empty(), "停止后应卸载执行线程句柄");
    }

    #[test]
    fn threaded_executor_logs_actor_lifecycle_and_tick() {
        let input = RecordingInput::new();
        let snapshot = PlayerSnapshot::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            snapshot,
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let (mut manager, _windows) = threaded_manager(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("LogActor", "Mir2.exe", "0x1")],
            services,
            true,
        );
        let (_, logs) = crate::runtime::logging::test_capture::capture(|| {
            assert!(wait_for(&mut manager, |manager| kinds(manager).iter().any(
                |kind| matches!(kind, RuntimeEventKind::RoundSettled { .. })
            )));
        });
        assert!(
            logs.iter()
                .any(|line| line.contains("执行线程启动") && line.contains("i-1")),
            "缺少执行线程启动日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("执行线程收到 tick") && line.contains("[i-1]")),
            "缺少执行线程 tick 日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("执行线程 tick 完成") && line.contains("[i-1]")),
            "缺少执行线程 tick 完成日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("开始轮次") && line.contains("[i-1]")),
            "缺少轮次日志: {logs:?}"
        );
    }

    #[test]
    fn threaded_executor_panic_is_isolated_and_reported_to_manager() {
        let input = RecordingInput::new();
        let services = Arc::new(ExecutionServices::new(
            input,
            PanicSnapshot,
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let (mut manager, _windows) = threaded_manager(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            services,
            true,
        );

        assert!(
            wait_for(&mut manager, |manager| {
                manager
                    .status()
                    .instances
                    .first()
                    .is_some_and(|instance| instance.state == InstanceState::Abnormal)
            }),
            "执行线程 panic 应被隔离并让实例进入异常态"
        );
        let events = manager.events();
        assert!(
            events.iter().any(|event| matches!(
                &event.kind,
                RuntimeEventKind::Notification { message, .. }
                    if message.contains("执行异常")
            )),
            "应记录异常通知: {events:?}"
        );
    }

    #[test]
    fn manager_does_nothing_while_master_switch_is_off() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            false,
        );

        harness.manager.tick(0, noon());

        assert_eq!(harness.windows.calls(), 0);
        let status = harness.manager.status();
        assert!(!status.master_switch);
        assert_eq!(status.state, RuntimeState::Stopped);
        assert!(status.instances.is_empty());
        assert!(harness.input.calls().is_empty());
        assert!(harness.manager.events().is_empty());
    }

    #[test]
    fn manager_waits_for_capture_warmup_before_starting_instance() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.windows.fail_next_warmups(1);

        harness.manager.tick(100, noon());
        assert!(harness.manager.status().instances.is_empty());
        assert!(harness.snapshot.calls().is_empty());
        assert!(harness.input.calls().is_empty());

        harness.manager.tick(1_200, noon());
        assert_eq!(harness.manager.status().instances.len(), 1);
        assert_eq!(harness.snapshot.calls().len(), 1);
    }

    #[test]
    fn manager_scans_creates_instances_and_runs_them_when_switched_on() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            false,
        );

        harness
            .manager
            .set_master_switch(true, 0)
            .expect("开启总开关");
        assert_eq!(harness.manager.status().state, RuntimeState::Running);

        harness.manager.tick(100, noon());

        assert_eq!(harness.windows.calls(), 1);
        let status = harness.manager.status();
        assert_eq!(status.instances.len(), 1);
        assert_eq!(status.instances[0].fingerprint, "A");
        assert_eq!(status.instances[0].plan_id, "p1".into());
        assert_eq!(status.instances[0].state, InstanceState::Running);
        assert_eq!(status.instances[0].id, InstanceId::from("i-1"));
        assert!(
            status.instances[0]
                .progress
                .as_ref()
                .is_some_and(
                    |progress| progress.stage_id == "s1".into() && progress.step_index == 1
                )
        );
        assert_eq!(harness.input.calls().len(), 1);
        assert_eq!(harness.snapshot.calls().len(), 1);
        assert_eq!(harness.snapshot.calls()[0].handle, "0x1");
        assert!(
            harness
                .services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );

        let events = kinds(&harness.manager);
        assert!(matches!(
            events.first(),
            Some(RuntimeEventKind::ServiceStateChanged {
                from: RuntimeState::Stopped,
                to: RuntimeState::Running,
            })
        ));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceBound { fingerprint, plan_id }
                if fingerprint == "A" && plan_id == &crate::plan::PlanId::from("p1")
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Idle,
                to: InstanceState::Starting,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Starting,
                to: InstanceState::Running,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::StepSucceeded { stage_id, step_index: 0 } if stage_id == &crate::plan::StageId::from("s1")
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundSettled {
                round: 1,
                steps_completed: 1,
                ..
            }
        )));
    }

    #[test]
    fn manager_rescan_windows_scans_immediately_only_while_running() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(100, noon());
        assert_eq!(harness.windows.calls(), 1);

        harness.windows.set(vec![
            runtime_window("A", "Mir2.exe", "0x1"),
            runtime_window("B", "Mir2.exe", "0x2"),
        ]);
        harness.manager.rescan_windows(200);
        assert_eq!(harness.windows.calls(), 2);
        assert_eq!(harness.manager.status().instances.len(), 2);

        harness.manager.pause_runtime(300).expect("暂停");
        harness.windows.set(vec![]);
        harness.manager.rescan_windows(400);
        assert_eq!(harness.windows.calls(), 2, "暂停状态不触发扫描");
    }

    #[test]
    fn manager_rescans_on_interval_and_reuses_existing_instances() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );

        harness.manager.tick(100, noon());
        assert_eq!(harness.windows.calls(), 1);
        assert_eq!(harness.manager.status().instances.len(), 1);

        harness.windows.set(vec![
            runtime_window("A", "Mir2.exe", "0x1"),
            runtime_window("B", "Mir2.exe", "0x2"),
        ]);
        harness.manager.tick(200, noon());
        assert_eq!(harness.windows.calls(), 1, "未到扫描周期不扫描");
        assert_eq!(harness.manager.status().instances.len(), 1);

        harness.manager.tick(1_100, noon());
        assert_eq!(harness.windows.calls(), 2);
        let status = harness.manager.status();
        assert_eq!(status.instances.len(), 2);
        assert_eq!(status.instances[0].id, InstanceId::from("i-1"));
        assert_eq!(status.instances[1].id, InstanceId::from("i-2"));
        assert_eq!(status.instances[1].fingerprint, "B");
    }

    #[test]
    fn manager_updates_window_handle_and_view_on_rescan() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(100, noon());
        assert_eq!(harness.snapshot.calls().last().expect("快照").handle, "0x1");

        let mut moved = runtime_window("A", "Mir2.exe", "0x9999");
        moved.view.origin_x = 300;
        moved.view.origin_y = 200;
        harness.windows.set(vec![moved]);
        harness.manager.tick(1_100, noon());
        harness.manager.tick(1_200, noon());

        let calls = harness.snapshot.calls();
        assert_eq!(calls.last().expect("快照").handle, "0x9999");
        // 新视图 origin 参与坐标投影：screen = origin + client(629, 334)
        assert_eq!(
            harness.input.calls().last().copied(),
            Some(ScreenPoint::new(929, 534))
        );
    }

    #[test]
    fn manager_removes_lost_windows_and_keeps_other_instances() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![
                runtime_window("A", "Mir2.exe", "0x1"),
                runtime_window("B", "Mir2.exe", "0x2"),
            ],
            true,
        );
        harness.manager.tick(100, noon());
        assert_eq!(harness.manager.status().instances.len(), 2);

        harness
            .windows
            .set(vec![runtime_window("B", "Mir2.exe", "0x2")]);
        harness.manager.tick(1_100, noon());

        let status = harness.manager.status();
        assert_eq!(status.instances.len(), 1);
        assert_eq!(status.instances[0].fingerprint, "B");
        assert_eq!(status.instances[0].id, InstanceId::from("i-2"));
        assert!(kinds(&harness.manager).iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceLost { fingerprint, .. } if fingerprint == "A"
        )));
    }

    #[test]
    fn manager_freezes_and_unfreezes_an_instance() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        assert_eq!(harness.input.calls().len(), 1);
        let id = InstanceId::from("i-1");
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Running
        );

        harness.manager.freeze_instance(&id, 10).expect("冻结");
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Frozen
        );
        harness.manager.tick(1_000, noon());
        assert_eq!(harness.input.calls().len(), 1, "冻结期间不执行步骤");

        harness.manager.unfreeze_instance(&id, 1_010).expect("解冻");
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Running
        );
        harness.manager.tick(1_010, noon());
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundSettled {
                steps_completed: 1,
                ..
            }
        )));
        assert_eq!(harness.input.calls().len(), 1);

        harness.manager.tick(1_020, noon());
        assert_eq!(harness.input.calls().len(), 2, "新一轮重新执行步骤");
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Running,
                to: InstanceState::Frozen,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Frozen,
                to: InstanceState::Running,
            }
        )));
    }

    #[test]
    fn manager_stops_instances_when_master_switch_turns_off_and_restarts() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        assert_eq!(harness.input.calls().len(), 1);

        harness
            .manager
            .set_master_switch(false, 100)
            .expect("关闭总开关");
        assert_eq!(harness.manager.status().state, RuntimeState::Stopped);
        let status = harness.manager.status();
        assert_eq!(status.instances[0].state, InstanceState::Idle);
        assert!(!status.instances[0].frozen);
        assert!(
            harness
                .services
                .scheduler
                .lock()
                .expect("锁可用")
                .active()
                .is_none()
        );
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::ServiceStateChanged {
                from: RuntimeState::Running,
                to: RuntimeState::Stopped,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Running,
                to: InstanceState::Stopping,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Stopping,
                to: InstanceState::Idle,
            }
        )));

        harness.manager.tick(1_000, noon());
        assert_eq!(harness.input.calls().len(), 1, "关闭后不再执行");

        harness
            .manager
            .set_master_switch(true, 1_100)
            .expect("重新开启");
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Running
        );
        harness.manager.tick(1_100, noon());
        assert_eq!(harness.input.calls().len(), 2, "重新开启后继续执行");
        let events = kinds(&harness.manager);
        assert!(
            events
                .iter()
                .any(|kind| matches!(kind, RuntimeEventKind::RoundStarted { round: 2, .. }))
        );
    }

    #[test]
    fn manager_persists_progress_and_resumes_after_restart() {
        let plan = plan_with_stages(
            "Mir2",
            vec![key_stage("s1", "A", None), key_stage("s2", "B", Some(500))],
        );
        let store = Arc::new(MemoryCheckpointStore::new());
        let mut first = harness(
            vec![plan.clone()],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        first.manager = first.manager.with_checkpoint_store(store.clone());

        first.manager.tick(0, noon());
        assert_eq!(
            first.input.keys(),
            vec![
                ("A".to_string(), true),
                ("A".to_string(), false),
                ("B".to_string(), true),
                ("B".to_string(), false),
            ]
        );
        let key = CheckpointKey {
            fingerprint: "A".into(),
            plan_id: "p1".into(),
        };
        let saved = store.load(&key).expect("应保存检查点");
        assert_eq!(saved.plan_id, "p1".into());
        assert_eq!(saved.route_id, RouteId::from("r1"));
        assert_eq!(saved.stage_id, StageId::from("s2"));
        assert_eq!(saved.step_index, 0);
        assert_eq!(saved.round, 1);
        assert_eq!(saved.saved_at, 0);

        // 模拟重启：新管理器共享同一检查点存储。
        let mut second = harness(
            vec![plan],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        second.manager = second.manager.with_checkpoint_store(store.clone());
        second.manager.tick(1_000, noon());
        assert_eq!(
            second.input.keys(),
            vec![("B".to_string(), true), ("B".to_string(), false),],
            "重启后从 s2 开头续跑，跳过 s1"
        );
        second.manager.tick(1_500, noon());
        let events = kinds(&second.manager);
        assert!(
            events
                .iter()
                .any(|kind| matches!(kind, RuntimeEventKind::RoundStarted { round: 1, .. }))
        );
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundSettled {
                round: 1,
                steps_completed: 2,
                ..
            }
        )));
        let updated = store.load(&key).expect("续跑后更新检查点");
        assert_eq!(updated.stage_id, StageId::from("s2"));
        assert_eq!(updated.step_index, 1);
        assert_eq!(updated.saved_at, 1_500);
    }

    #[test]
    fn manager_restart_instance_clears_checkpoint_and_restarts_route() {
        let plan = plan_with_stages(
            "Mir2",
            vec![key_stage("s1", "A", None), key_stage("s2", "B", Some(500))],
        );
        let store = Arc::new(MemoryCheckpointStore::new());
        let mut harness = harness(
            vec![plan],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager = harness.manager.with_checkpoint_store(store.clone());
        harness.manager.tick(0, noon());
        let key = CheckpointKey {
            fingerprint: "A".into(),
            plan_id: "p1".into(),
        };
        assert_eq!(
            store.load(&key).expect("检查点").stage_id,
            StageId::from("s2")
        );

        let id = InstanceId::from("i-1");
        harness
            .manager
            .restart_instance(&id, 100)
            .expect("重新开始");
        assert_eq!(store.load(&key), None, "重新开始应清除检查点");
        assert!(harness.manager.status().instances[0].progress.is_none());
        assert!(matches!(
            harness
                .manager
                .restart_instance(&InstanceId::from("missing"), 100),
            Err(RuntimeError::InstanceNotFound(_))
        ));

        harness.manager.tick(100, noon());
        let keys = harness.input.keys();
        assert_eq!(keys.len(), 8);
        assert_eq!(keys[4], ("A".to_string(), true), "重新开始从路线起点执行");
        assert_eq!(keys[5], ("A".to_string(), false));
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundStarted { route_id, round: 1 }
                if route_id == &RouteId::from("r1")
        )));
        let fresh = store.load(&key).expect("新一轮保存检查点");
        assert_eq!(fresh.stage_id, StageId::from("s2"));
        assert_eq!(fresh.round, 1);
        assert_eq!(fresh.saved_at, 100);
    }

    #[test]
    fn manager_pause_runtime_cancels_leases_and_stops_execution_until_resumed() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        assert_eq!(harness.input.calls().len(), 1);
        assert_eq!(harness.manager.status().state, RuntimeState::Running);

        harness.manager.pause_runtime(100).expect("暂停服务");
        assert_eq!(harness.manager.status().state, RuntimeState::Paused);
        harness.manager.tick(1_000, noon());
        assert_eq!(harness.input.calls().len(), 1, "暂停期间不执行步骤");
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::ServiceStateChanged {
                from: RuntimeState::Running,
                to: RuntimeState::Paused,
            }
        )));

        harness.manager.resume_runtime(1_100).expect("恢复服务");
        assert_eq!(harness.manager.status().state, RuntimeState::Running);
        harness.manager.tick(1_100, noon());
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundSettled {
                steps_completed: 1,
                ..
            }
        )));

        // 暂停与恢复的错误状态迁移。
        assert!(harness.manager.pause_runtime(1_200).is_ok());
        assert!(matches!(harness.manager.pause_runtime(1_300), Ok(())));
        assert!(harness.manager.resume_runtime(1_400).is_ok());
        assert!(matches!(
            harness.manager.resume_runtime(1_500),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));
    }

    #[test]
    fn manager_pause_and_master_off_release_pressed_inputs() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        assert_eq!(harness.input.released(), 0);

        harness.manager.pause_runtime(10).expect("暂停");
        assert_eq!(harness.input.released(), 1);
        harness.manager.resume_runtime(20).expect("恢复");
        harness.manager.set_master_switch(false, 30).expect("关闭");
        assert_eq!(harness.input.released(), 2);
    }

    #[test]
    fn manager_pause_runtime_cancels_queued_leases_and_resumes_them() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        {
            let mut scheduler = harness.services.scheduler.lock().expect("锁可用");
            assert!(matches!(
                scheduler.request(crate::runtime::LeaseRequest::normal("other", 10_000), 0),
                Ok(crate::runtime::LeaseDecision::Granted(_))
            ));
        }
        harness.manager.tick(100, noon());
        assert!(harness.input.calls().is_empty(), "等待租约时不注入输入");
        assert!(
            harness
                .services
                .scheduler
                .lock()
                .expect("锁可用")
                .is_queued(&InstanceId::from("i-1"))
        );

        harness.manager.pause_runtime(150).expect("暂停");
        assert!(
            !harness
                .services
                .scheduler
                .lock()
                .expect("锁可用")
                .is_queued(&InstanceId::from("i-1")),
            "暂停应立即撤销排队中的租约请求"
        );
        assert!(harness.input.calls().is_empty());

        harness.manager.resume_runtime(200).expect("恢复");
        harness.manager.tick(200, noon());
        assert!(
            harness
                .services
                .scheduler
                .lock()
                .expect("锁可用")
                .is_queued(&InstanceId::from("i-1")),
            "恢复后重新排队"
        );
        harness
            .services
            .scheduler
            .lock()
            .expect("锁可用")
            .release(&InstanceId::from("other"), 250)
            .expect("释放他人的租约");
        harness.manager.tick(300, noon());
        assert_eq!(harness.input.calls().len(), 1, "获得租约后继续注入");
    }

    #[test]
    fn manager_update_plans_rescans_and_drops_removed_plans() {
        let plan = plan_with("Mir2", click_step(None));
        let mut harness = harness(
            vec![plan.clone()],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(100, noon());
        assert_eq!(harness.manager.status().instances.len(), 1);

        let mut disabled = plan.clone();
        disabled.enabled = false;
        harness.manager.update_plans(vec![disabled], 150);
        harness.manager.tick(150, noon());
        assert!(harness.manager.status().instances.is_empty());
        assert!(kinds(&harness.manager).iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceLost { fingerprint, .. } if fingerprint == "A"
        )));

        harness.manager.update_plans(vec![plan], 200);
        harness.manager.tick(200, noon());
        assert_eq!(harness.manager.status().instances.len(), 1);
        assert_eq!(harness.manager.status().instances[0].fingerprint, "A");
    }

    #[test]
    fn editing_a_route_preserves_its_running_stage() {
        let mut plan = map_aware_plan(plan_with_stages(
            "Mir2",
            vec![
                key_stage_on_map("s1", "起点", "盟重省", "A", None),
                key_stage_on_map("s2", "目标", "魔灵大陆", "B", Some(500)),
            ],
        ));
        let mut harness = harness(
            vec![plan.clone()],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.snapshot.set_map(Some("魔灵大陆"));
        harness.manager.tick(100, noon());
        assert_eq!(harness.manager.status().instances[0].progress.as_ref().unwrap().stage_id, StageId::from("s2"));

        plan.route_plan.routes[0].stages[0].name = "起点已修改".into();
        harness.manager.update_plans(vec![plan], 150);
        assert_eq!(harness.manager.status().instances[0].progress.as_ref().unwrap().stage_id, StageId::from("s2"));
        harness.manager.tick(150, noon());
        assert_eq!(harness.manager.status().instances[0].progress.as_ref().unwrap().stage_id, StageId::from("s2"));
        assert!(harness.input.keys().iter().all(|(key, _)| key == "B"));
    }

    #[test]
    fn route_enable_changes_rebuild_a_running_instance() {
        let mut plan = plan_with_stages("Mir2", vec![key_stage("s1", "A", None)]);
        let mut second = plan.route_plan.routes[0].clone();
        second.id = "r2".into();
        second.name = "路线二".into();
        second.enabled = false;
        second.stages = vec![key_stage("s2", "B", None)];
        plan.route_plan.routes.push(second);
        let mut harness = harness(
            vec![plan.clone()],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(100, noon());
        assert!(kinds(&harness.manager).iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundStarted { route_id, .. } if route_id.0 == "r1"
        )));

        plan.route_plan.routes[0].enabled = false;
        plan.route_plan.routes[1].enabled = true;
        harness.manager.update_plans(vec![plan], 150);
        harness.manager.tick(150, noon());
        assert!(kinds(&harness.manager).iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundStarted { route_id, .. } if route_id.0 == "r2"
        )));
    }

    struct PanicOnceSnapshot {
        calls: AtomicUsize,
    }

    impl PanicOnceSnapshot {
        fn new() -> Self {
            Self {
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl SnapshotRecognizer for PanicOnceSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &crate::plan::TemplateId,
            _items: &[crate::plan::RecognitionItemId],
            _window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("模拟识别崩溃");
            }
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            let value = RecognitionResult::Text {
                value: "100:100".into(),
            };
            snapshot.insert(
                crate::plan::RecognitionItemId::CharacterPosition,
                value.clone(),
            );
            let _ = history.resolve(
                crate::plan::RecognitionItemId::CharacterPosition,
                Some(value),
                Default::default(),
            );
            snapshot
        }
    }

    struct AlwaysPanicSnapshot;

    impl SnapshotRecognizer for AlwaysPanicSnapshot {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &crate::plan::TemplateId,
            _items: &[crate::plan::RecognitionItemId],
            _window_handle: &str,
            _window_fingerprint: &str,
            _history: &mut RecognitionHistory,
            _now_ms: i64,
        ) -> Snapshot {
            panic!("持续崩溃");
        }
    }

    #[test]
    fn manager_isolates_instance_panics_and_retries_with_backoff() {
        let input = RecordingInput::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            PanicOnceSnapshot::new(),
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let windows = TestWindows::new(vec![
            runtime_window("A", "Mir2.exe", "0x1"),
            runtime_window("B", "Mir2.exe", "0x2"),
        ]);
        let config = RuntimeManagerConfig {
            instance_restart_backoff_ms: 1_000,
            max_instance_restarts: 2,
            ..RuntimeManagerConfig::default()
        };
        let mut manager = RuntimeManager::new(
            config,
            vec![plan_with("Mir2", click_step(None))],
            services.clone(),
            Box::new(windows),
            true,
        );

        manager.tick(0, noon());
        let status = manager.status();
        assert_eq!(status.instances.len(), 2);
        assert_eq!(status.instances[0].state, InstanceState::Abnormal);
        assert_eq!(status.instances[1].state, InstanceState::Running);
        assert_eq!(input.calls().len(), 1, "其他实例不受影响继续执行");
        let events = kinds(&manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Running,
                to: InstanceState::Abnormal,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::Notification { message, .. } if message.contains("将重试")
        )));

        manager.tick(500, noon());
        assert_eq!(manager.status().instances[0].state, InstanceState::Abnormal);
        assert_eq!(input.calls().len(), 2, "退避期内不重试异常实例");

        manager.tick(1_000, noon());
        let status = manager.status();
        assert_eq!(status.instances[0].state, InstanceState::Running);
        assert_eq!(input.calls().len(), 4, "重试实例恢复执行");
        let events = kinds(&manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Abnormal,
                to: InstanceState::Starting,
            }
        )));
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::InstanceStateChanged {
                from: InstanceState::Starting,
                to: InstanceState::Running,
            }
        )));
    }

    #[test]
    fn manager_freezes_an_instance_after_repeated_panics() {
        let input = RecordingInput::new();
        let services = Arc::new(ExecutionServices::new(
            input.clone(),
            AlwaysPanicSnapshot,
            crate::runtime::DEFAULT_LEASE_DURATION_MS,
        ));
        let windows = TestWindows::new(vec![runtime_window("A", "Mir2.exe", "0x1")]);
        let config = RuntimeManagerConfig {
            instance_restart_backoff_ms: 100,
            max_instance_restarts: 1,
            ..RuntimeManagerConfig::default()
        };
        let mut manager = RuntimeManager::new(
            config,
            vec![plan_with("Mir2", click_step(None))],
            services,
            Box::new(windows),
            true,
        );

        manager.tick(0, noon());
        assert_eq!(manager.status().instances[0].state, InstanceState::Abnormal);
        assert!(!manager.status().instances[0].frozen);

        manager.tick(100, noon());
        let status = manager.status();
        assert_eq!(status.instances[0].state, InstanceState::Abnormal);
        assert!(status.instances[0].frozen, "超过重试次数后冻结该实例");
        let events = kinds(&manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::Notification { message, .. } if message.contains("已冻结")
        )));
        let notifications = events
            .iter()
            .filter(|kind| matches!(kind, RuntimeEventKind::Notification { .. }))
            .count();
        assert_eq!(notifications, 2, "一次重试通知 + 一次冻结通知");

        manager.tick(1_000, noon());
        assert_eq!(manager.status().instances[0].state, InstanceState::Abnormal);
        assert!(manager.status().instances[0].frozen);
        assert!(input.calls().is_empty());
        let events = kinds(&manager);
        let notifications_after = events
            .iter()
            .filter(|kind| matches!(kind, RuntimeEventKind::Notification { .. }))
            .count();
        assert_eq!(notifications_after, 2, "冻结后不再重试");
    }

    #[test]
    fn manager_tray_actions_control_service_lifecycle() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        assert_eq!(harness.manager.status().state, RuntimeState::Running);
        assert_eq!(harness.input.calls().len(), 1);

        harness.manager.apply_service_action("pause", 10);
        assert_eq!(harness.manager.status().state, RuntimeState::Paused);
        assert!(harness.manager.status().master_switch);
        harness.manager.tick(20, noon());
        assert_eq!(harness.input.calls().len(), 1);

        harness.manager.apply_service_action("start", 30);
        assert_eq!(harness.manager.status().state, RuntimeState::Running);
        harness.manager.tick(600, noon());
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::RoundSettled {
                steps_completed: 1,
                ..
            }
        )));

        harness.manager.apply_service_action("stop", 700);
        let status = harness.manager.status();
        assert_eq!(status.state, RuntimeState::Stopped);
        assert!(!status.master_switch);
        assert_eq!(status.instances[0].state, InstanceState::Idle);

        harness.manager.apply_service_action("start", 800);
        assert_eq!(harness.manager.status().state, RuntimeState::Running);
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Running
        );
        harness.manager.apply_service_action("unknown", 900);
        assert_eq!(harness.manager.status().state, RuntimeState::Running);
    }

    #[test]
    fn manager_exposes_window_title_and_latest_snapshot() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(None))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());

        let status = harness.manager.status();
        assert_eq!(
            status.instances[0].window_title.as_deref(),
            Some("Mir2.exe · 测试区")
        );
        let snapshot = harness
            .manager
            .snapshot(&InstanceId::from("i-1"))
            .expect("应有最近识别快照");
        assert_eq!(
            snapshot.get(crate::plan::RecognitionItemId::CharacterPosition),
            Some(&RecognitionResult::Text {
                value: "100:100".into()
            })
        );
        assert!(
            harness
                .manager
                .snapshot(&InstanceId::from("missing"))
                .is_none()
        );
    }

    #[test]
    fn refresh_hud_snapshots_updates_running_instances_only() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Running
        );
        let before = harness.snapshot.calls().len();

        harness.manager.refresh_hud_snapshots(1_500);
        let calls = harness.snapshot.calls();
        assert!(calls.len() > before, "运行中实例应刷新 HUD");
        assert_eq!(calls.last().expect("HUD 识别调用").now_ms, 1_500);
        let hud = harness
            .manager
            .snapshot(&InstanceId::from("i-1"))
            .expect("HUD 快照");
        assert_eq!(hud.captured_at_ms, 1_500);

        harness.manager.apply_service_action("pause", 1_600);
        let paused_calls = harness.snapshot.calls().len();
        harness.manager.refresh_hud_snapshots(1_700);
        assert_eq!(
            harness.snapshot.calls().len(),
            paused_calls,
            "服务暂停时不刷新 HUD"
        );
    }

    #[test]
    fn manager_start_instance_restarts_stopped_instances() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        let id = InstanceId::from("i-1");
        harness.manager.stop_instance(&id, 100).expect("停止实例");
        assert_eq!(
            harness.manager.status().instances[0].state,
            InstanceState::Idle
        );

        harness.manager.start_instance(&id, 200).expect("启动实例");
        let status = harness.manager.status();
        assert_eq!(status.instances[0].state, InstanceState::Running);
        assert!(!status.instances[0].frozen);
        harness.manager.tick(200, noon());
        assert_eq!(harness.input.calls().len(), 2, "重新启动后继续执行");
        assert!(matches!(
            harness
                .manager
                .start_instance(&InstanceId::from("missing"), 300),
            Err(RuntimeError::InstanceNotFound(_))
        ));
    }

    #[test]
    fn manager_records_notification_events() {
        let mut manager = RuntimeManager::new(
            RuntimeManagerConfig::default(),
            Vec::new(),
            Arc::new(ExecutionServices::new(
                RecordingInput::new(),
                PlayerSnapshot::new(),
                crate::runtime::DEFAULT_LEASE_DURATION_MS,
            )),
            Box::new(TestWindows::new(Vec::new())),
            false,
        );

        manager.notify(
            500,
            crate::runtime::EventLevel::Warn,
            "已暂停：全局急停热键",
        );

        let events = manager.events();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].kind,
            RuntimeEventKind::Notification {
                level: crate::runtime::EventLevel::Warn,
                message: "已暂停：全局急停热键".to_string(),
            }
        );
    }

    #[test]
    fn manager_stop_instance_returns_it_to_idle() {
        let mut harness = harness(
            vec![plan_with("Mir2", click_step(Some(500)))],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager.tick(0, noon());
        let id = InstanceId::from("i-1");

        harness.manager.stop_instance(&id, 100).expect("停止实例");

        let status = harness.manager.status();
        assert_eq!(status.instances.len(), 1);
        assert_eq!(status.instances[0].state, InstanceState::Idle);
        harness.manager.tick(1_000, noon());
        assert_eq!(harness.input.calls().len(), 1, "停止后不再执行");
        assert!(matches!(
            harness
                .manager
                .stop_instance(&InstanceId::from("missing"), 1_100),
            Err(RuntimeError::InstanceNotFound(_))
        ));
    }

    fn key_stage_on_map(
        id: &str,
        name: &str,
        map_name: &str,
        key: &str,
        delay_ms: Option<u64>,
    ) -> Stage {
        Stage {
            id: id.into(),
            name: name.into(),
            kind: StageKind::Other,
            map_name: map_name.into(),
            template_id: None,
            steps: vec![Step {
                id: format!("{id}-step").into(),
                name: format!("{id}-step").into(),
                is_ui_operation: false,
                screen_point: None,
                coordinate: None,
                delay_ms,
                input: Some(vec![
                    InputEvent::Key {
                        key: key.into(),
                        pressed: true,
                    },
                    InputEvent::Key {
                        key: key.into(),
                        pressed: false,
                    },
                ]),
            }],
        }
    }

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

    #[test]
    fn manager_pause_persists_current_route_stage_and_step_location() {
        let plan = plan_with_stages(
            "Mir2",
            vec![
                key_stage("s1", "A", None),
                key_stage_on_map("s2", "魔灵大陆挂机", "魔灵大陆", "B", Some(500)),
            ],
        );
        let store = Arc::new(MemoryCheckpointStore::new());
        let mut harness = harness(
            vec![plan],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager = harness.manager.with_checkpoint_store(store.clone());
        harness.manager.tick(0, noon());
        let key = CheckpointKey {
            fingerprint: "A".into(),
            plan_id: "p1".into(),
        };
        let saved = store.load(&key).expect("步骤开始即保存检查点");
        assert_eq!(saved.route_id, RouteId::from("r1"));
        assert_eq!(saved.stage_id, StageId::from("s2"));
        assert_eq!(saved.step_index, 0);

        harness.manager.pause_runtime(250).expect("人为中断暂停");
        let interrupted = store.load(&key).expect("暂停时应立即落盘当前位置");
        assert_eq!(interrupted.route_id, RouteId::from("r1"));
        assert_eq!(interrupted.stage_id, StageId::from("s2"));
        assert_eq!(interrupted.step_index, 0);
        assert_eq!(interrupted.saved_at, 250);
    }

    #[test]
    fn manager_start_after_stop_resumes_from_checkpoint_step_instead_of_route_start() {
        let plan = plan_with_stages(
            "Mir2",
            vec![key_stage("s1", "A", None), key_stage("s2", "B", Some(500))],
        );
        let store = Arc::new(MemoryCheckpointStore::new());
        let mut harness = harness(
            vec![plan],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.manager = harness.manager.with_checkpoint_store(store.clone());
        harness.manager.tick(0, noon());
        assert_eq!(
            harness.input.keys(),
            vec![
                ("A".to_string(), true),
                ("A".to_string(), false),
                ("B".to_string(), true),
                ("B".to_string(), false),
            ]
        );
        let id = InstanceId::from("i-1");
        harness.manager.stop_instance(&id, 100).expect("停止实例");
        harness.manager.start_instance(&id, 200).expect("继续实例");
        harness.manager.tick(200, noon());
        let keys = harness.input.keys();
        assert_eq!(
            &keys[4..],
            &[("B".to_string(), true), ("B".to_string(), false),],
            "继续时应从检查点所在环节步骤开始，不重复已完成的 s1"
        );
    }

    #[test]
    fn manager_resume_after_pause_rewinds_route_when_human_changed_map_back() {
        let plan = map_aware_plan(plan_with_stages(
            "Mir2",
            vec![
                key_stage_on_map("s1", "盟重省传送", "盟重省", "A", None),
                key_stage_on_map("s2", "魔灵大陆挂机", "魔灵大陆", "B", Some(500)),
            ],
        ));
        let mut harness = harness(
            vec![plan],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        harness.snapshot.set_map(Some("魔灵大陆"));
        harness.manager.tick(0, noon());
        assert_eq!(
            harness.input.keys(),
            vec![("B".to_string(), true), ("B".to_string(), false),],
            "启动时已经位于目标地图，应直接执行挂机环节"
        );
        harness.manager.pause_runtime(100).expect("人为中断暂停");
        // 人为操作把角色带回起始地图后再继续。
        harness.snapshot.set_map(Some("盟重省"));
        harness.manager.resume_runtime(200).expect("恢复");
        harness.manager.tick(200, noon());
        let keys = harness.input.keys();
        assert_eq!(
            &keys[2..],
            &[
                ("A".to_string(), true),
                ("A".to_string(), false),
                ("B".to_string(), true),
                ("B".to_string(), false),
            ],
            "地图与检查点不一致时应从路线起点重新执行"
        );
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::Log { message, .. }
                if message.contains("恢复冲突") && message.contains("盟重省")
        )));
    }

    #[test]
    fn manager_resume_from_checkpoint_with_matching_map_continues_from_checkpoint_step() {
        let plan = map_aware_plan(plan_with_stages(
            "Mir2",
            vec![
                key_stage_on_map("s1", "盟重省传送", "盟重省", "A", None),
                key_stage_on_map("s2", "魔灵大陆挂机", "魔灵大陆", "B", None),
            ],
        ));
        let mut harness = harness(
            vec![plan],
            vec![runtime_window("A", "Mir2.exe", "0x1")],
            true,
        );
        let key = CheckpointKey {
            fingerprint: "A".into(),
            plan_id: "p1".into(),
        };
        let store = Arc::new(MemoryCheckpointStore::new());
        store.save(
            &key,
            &RuntimeCheckpoint {
                plan_id: "p1".into(),
                route_id: "r1".into(),
                stage_id: "s2".into(),
                step_index: 0,
                round: 2,
                saved_at: 50,
            },
        );
        harness.manager = harness.manager.with_checkpoint_store(store);
        harness.snapshot.set_map(Some("魔灵大陆"));
        harness.manager.tick(0, noon());
        assert_eq!(
            harness.input.keys(),
            vec![("B".to_string(), true), ("B".to_string(), false),],
            "地图与检查点一致时从检查点步骤继续，不重复之前的环节"
        );
        let events = kinds(&harness.manager);
        assert!(events.iter().any(|kind| matches!(
            kind,
            RuntimeEventKind::Log { message, .. }
                if message.contains("恢复确认") && message.contains("s2")
        )));
    }
}
