//! 单实例执行器：驱动方案行为树，管理路线轮转、轮次、事件与检查点。
//!
//! 执行器把一帧拆成两半：执行层 [`super::ExecutionDriver`] 在 tick 之外消费
//! 决策层发出的命令（租约 / 输入 / 识别），决策层（playact 行为树）只读执行
//! 世界并输出命令与状态。

use std::sync::Arc;

use playact::{BehaviorTree, Status, Time};

use crate::plan::{Plan, RouteId, RouteRotationMode, TimeOfDay};

use super::behavior::{CompileError, compile_plan};
use super::driver::{ExecutionDriver, ExecutionServices};
use super::event::{RuntimeEvent, RuntimeEventKind};
use super::instance::{InstanceId, RuntimeCheckpoint};
use super::world::{ExecutionWorld, WindowView};

/// 单次 tick 内决策层与执行层的最大往返次数；超过后留待下一帧继续。
const MAX_COMMAND_ROUNDS_PER_TICK: usize = 256;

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
}

struct ActiveRound {
    route_id: RouteId,
    round: u32,
    started_at_ms: i64,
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
        let world = ExecutionWorld::new(instance_id, window_handle, window_fingerprint, view, plan);
        let driver = ExecutionDriver::new(services);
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
        })
    }

    /// 推进一帧：必要时开始新一轮，然后泵动执行层与决策树直到稳定。
    pub fn tick(&mut self, now_ms: i64, time_of_day: TimeOfDay) -> ExecutorTick {
        let _ = self.driver.expire_lease(now_ms);
        if self.active_round.is_none() {
            let Some(index) = self.select_route(time_of_day) else {
                return ExecutorTick::Idle;
            };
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
                    self.finish_round(&active, now_ms);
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

    /// 最近一次决策点识别快照。
    pub fn snapshot(&self) -> Option<&super::recognition::Snapshot> {
        self.world.snapshot.as_ref()
    }

    /// 更新窗口句柄与视图（同一指纹的窗口重启或移动后由扫描同步）。
    pub fn update_window(&mut self, window_handle: String, view: WindowView) {
        self.world.window_handle = window_handle;
        self.world.view = view;
    }

    /// 冻结时暂停：取消排队 / 持有租约，保留行为树与挂起输入。
    pub fn suspend(&mut self, now_ms: i64) {
        let instance_id = self.world.instance_id.clone();
        self.driver.suspend(&instance_id, now_ms);
    }

    /// 中止当前轮次：abort 行为树、清理挂起输入 / 租约并清空当前轮。
    pub fn abort(&mut self, now_ms: i64) {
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
        let mut resume_stage = None;
        let mut next_round = self.round.saturating_add(1);
        if let Some(checkpoint) = self.pending_resume.take()
            && checkpoint.route_id == route.id
        {
            next_round = checkpoint.round.max(1);
            if route
                .stages
                .iter()
                .any(|stage| stage.id == checkpoint.stage_id)
            {
                resume_stage = Some(checkpoint.stage_id);
            }
        }
        self.world.route = Arc::new(route.clone());
        self.world.round = next_round;
        self.round = next_round;
        self.world.selected_route = Some(route.id.clone());
        self.world.resume_stage = resume_stage.clone();
        self.world.snapshot = None;
        self.world.steps_completed = 0;
        self.world.commands.clear();
        self.world.feedback = None;
        self.tree.reset();
        let initial_stage = resume_stage
            .as_ref()
            .and_then(|stage_id| route.stages.iter().find(|stage| &stage.id == stage_id))
            .or_else(|| route.stages.first());
        if let Some(stage) = initial_stage {
            self.world.progress = Some(RuntimeCheckpoint {
                plan_id: plan.id.clone(),
                route_id: route.id.clone(),
                stage_id: stage.id.clone(),
                step_index: 0,
                round: self.world.round,
                saved_at: now_ms,
            });
        }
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
        self.world.emit(
            now_ms,
            RuntimeEventKind::RoundSettled {
                route_id: active.route_id.clone(),
                round: active.round,
                steps_completed: self.world.steps_completed,
                duration_ms: (now_ms - active.started_at_ms).max(0),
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, VecDeque};
    use std::sync::{Arc, Mutex};

    use legend_coords::ScreenPoint;

    use crate::plan::{
        InputEvent, MouseButton, Plan, Point, Route, Stage, StageKind, Step, TimeOfDay, TimeWindow,
    };
    use crate::runtime::{
        InputDriver, InstanceId, RecognitionHistory, RecognitionResult, RuntimeEventKind, Snapshot,
        SnapshotRecognizer,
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
    }

    impl TestSnapshot {
        fn empty() -> Self {
            Self {
                values: BTreeMap::new(),
                calls: Arc::new(Mutex::new(Vec::new())),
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
    }

    fn coordinate_step(id: &str, x: u32, y: u32) -> Step {
        Step {
            id: id.into(),
            name: id.into(),
            coordinate: Some(Point { x, y }),
            delay_ms: None,
            input: None,
        }
    }

    fn input_step(id: &str, events: Vec<InputEvent>, delay_ms: Option<u64>) -> Step {
        Step {
            id: id.into(),
            name: id.into(),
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

    fn route(id: &str, stages: Vec<Stage>) -> Route {
        Route {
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
    fn route_rotation_cycles_enabled_routes_sequentially() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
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
                route_id: RouteId::from("r2"),
                round: 2
            }
        );
        let events = executor.take_events();
        assert_eq!(
            events[0].kind,
            RuntimeEventKind::RoundStarted {
                route_id: RouteId::from("r2"),
                round: 2,
            }
        );
        assert_eq!(
            executor.tick(200, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r1"),
                round: 3
            }
        );
        assert_eq!(
            executor.tick(300, TimeOfDay::new(23, 0).expect("深夜")),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 4
            }
        );
        assert_eq!(
            executor.tick(400, TimeOfDay::new(23, 0).expect("深夜")),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("night"),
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
    fn loop_forever_false_runs_each_enabled_route_once() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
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
        assert_eq!(
            executor.tick(100, noon()),
            ExecutorTick::RoundCompleted {
                route_id: RouteId::from("r2"),
                round: 2
            }
        );
        executor.take_events();
        assert_eq!(executor.tick(200, noon()), ExecutorTick::Idle);
        assert!(executor.take_events().is_empty());
        assert_eq!(input.calls().len(), 4);
    }

    #[test]
    fn random_rotation_picks_only_enabled_eligible_routes() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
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

        let mut picked = Vec::new();
        for round in 1..=16 {
            let ExecutorTick::RoundCompleted { route_id, round: n } =
                executor.tick(i64::from(round) * 100, noon())
            else {
                panic!("第 {round} 轮应完成");
            };
            assert_eq!(n, round);
            picked.push(route_id.0);
            executor.take_events();
        }

        assert!(picked.iter().all(|id| id == "r1" || id == "r2"));
        assert!(picked.iter().any(|id| id == "r1"));
        assert!(picked.iter().any(|id| id == "r2"));
    }

    #[test]
    fn step_fails_when_target_is_out_of_view() {
        let input = RecordingInput::new();
        let snapshot = TestSnapshot::with_player(100, 100);
        let services = services(&input, &snapshot);
        let mut plan = plan_with(vec![route(
            "r1",
            vec![stage("s1", vec![coordinate_step("st1", 300, 100)])],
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
        let snapshot = TestSnapshot::empty();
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
}
