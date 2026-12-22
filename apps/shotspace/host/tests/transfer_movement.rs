use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use legend_coords::{CoordinateMapper, MapPoint, ScreenPoint, ViewContext};
use shotspace_lib::plan::{
    FailureFallback, InputEvent, MouseButton, Plan, Point, RecognitionConfig, RecognitionItemConfig,
    RecognitionItemId, Rect, Route, Stage, StageKind, Step, TemplateId, TextParseRule,
    TextRecognition, TimeOfDay,
};
use shotspace_lib::runtime::{
    ACTION_STOP_CONFIRM_MS, BooleanOutcome, ExecutionServices, ExecutionWorld, ForegroundGuard,
    InputDriver, InstanceConfig, InstanceExecutor, InstanceId, RecognitionHistory,
    RecognitionResult, RuntimeCheckpoint, RuntimeEventKind, Snapshot, SnapshotRecognizer,
    TRANSFER_MOVE_INTERVAL_MS, TRANSFER_SETTLE_POLL_MS, TRANSFER_SETTLE_STUCK_POLLS, WindowView,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum InputCall {
    Left(ScreenPoint),
    Move(ScreenPoint),
    Right(ScreenPoint),
    Key(String, bool),
    Mouse(MouseButton, bool),
}

#[derive(Clone)]
struct RecordingInput {
    calls: Arc<Mutex<Vec<InputCall>>>,
    transfer_clicks: Arc<Mutex<Vec<ScreenPoint>>>,
    targets: Arc<Mutex<Vec<ScreenPoint>>>,
}

impl RecordingInput {
    fn new() -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            transfer_clicks: Arc::new(Mutex::new(Vec::new())),
            targets: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn calls(&self) -> Vec<InputCall> {
        self.calls.lock().expect("锁可用").clone()
    }

    fn targets(&self) -> Vec<ScreenPoint> {
        self.targets.lock().expect("锁可用").clone()
    }

    fn transfer_clicks(&self) -> Vec<ScreenPoint> {
        self.transfer_clicks.lock().expect("锁可用").clone()
    }

    fn push(&self, call: InputCall) -> Result<(), String> {
        self.calls.lock().expect("锁可用").push(call);
        Ok(())
    }
}

impl InputDriver for RecordingInput {
    fn click(&self, point: ScreenPoint) -> Result<(), String> {
        self.push(InputCall::Left(point))
    }

    fn transfer_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.transfer_clicks.lock().expect("锁可用").push(point);
        self.click(point)
    }

    fn move_pointer(&self, point: ScreenPoint) -> Result<(), String> {
        self.push(InputCall::Move(point))
    }

    fn right_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.push(InputCall::Right(point))
    }

    fn mark_target(&self, point: ScreenPoint) {
        self.targets.lock().expect("锁可用").push(point);
    }

    fn key(&self, key: &str, pressed: bool) -> Result<(), String> {
        self.push(InputCall::Key(key.to_string(), pressed))
    }

    fn mouse_button(&self, button: MouseButton, pressed: bool) -> Result<(), String> {
        self.push(InputCall::Mouse(button, pressed))
    }
}

#[derive(Clone)]
struct ScriptedSnapshot {
    players: Arc<Mutex<VecDeque<Option<(u32, u32)>>>>,
    auto_grind: Arc<Mutex<bool>>,
    map_name: Arc<Mutex<String>>,
    calls: Arc<Mutex<Vec<(i64, Vec<RecognitionItemId>)>>>,
}

impl ScriptedSnapshot {
    fn new(players: Vec<Option<(u32, u32)>>) -> Self {
        Self {
            players: Arc::new(Mutex::new(players.into())),
            auto_grind: Arc::new(Mutex::new(false)),
            map_name: Arc::new(Mutex::new("测试地图".to_string())),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn in_auto_grind(players: Vec<Option<(u32, u32)>>) -> Self {
        Self {
            players: Arc::new(Mutex::new(players.into())),
            auto_grind: Arc::new(Mutex::new(true)),
            map_name: Arc::new(Mutex::new("测试地图".to_string())),
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn set_auto_grind(&self, enabled: bool) {
        *self.auto_grind.lock().expect("锁可用") = enabled;
    }

    fn set_players(&self, players: Vec<Option<(u32, u32)>>) {
        *self.players.lock().expect("锁可用") = players.into();
    }

    fn set_map(&self, map_name: &str) {
        *self.map_name.lock().expect("锁可用") = map_name.to_string();
    }

    fn calls(&self) -> Vec<(i64, Vec<RecognitionItemId>)> {
        self.calls.lock().expect("锁可用").clone()
    }
}

impl SnapshotRecognizer for ScriptedSnapshot {
    fn snapshot(
        &self,
        _plan: &Plan,
        _template_id: &shotspace_lib::plan::TemplateId,
        items: &[RecognitionItemId],
        window_handle: &str,
        window_fingerprint: &str,
        history: &mut RecognitionHistory,
        now_ms: i64,
    ) -> Snapshot {
        self.calls
            .lock()
            .expect("锁可用")
            .push((now_ms, items.to_vec()));
        let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
        let map = RecognitionResult::Text {
            value: self.map_name.lock().expect("锁可用").clone(),
        };
        snapshot.insert(RecognitionItemId::CurrentMap, map.clone());
        let _ = history.resolve(RecognitionItemId::CurrentMap, Some(map), Default::default());
        let auto_grind_enabled = *self.auto_grind.lock().expect("锁可用");
        let auto_grind = RecognitionResult::Boolean {
            value: if auto_grind_enabled {
                BooleanOutcome::True
            } else {
                BooleanOutcome::False
            },
        };
        snapshot.insert(RecognitionItemId::AutoGrind, auto_grind.clone());
        let _ = history.resolve(
            RecognitionItemId::AutoGrind,
            Some(auto_grind),
            Default::default(),
        );
        let next = self.players.lock().expect("锁可用").pop_front().flatten();
        if let Some((x, y)) = next {
            let value = RecognitionResult::Text {
                value: format!("{x}:{y}"),
            };
            snapshot.insert(RecognitionItemId::CharacterPosition, value.clone());
            let _ = history.resolve(
                RecognitionItemId::CharacterPosition,
                Some(value),
                Default::default(),
            );
        }
        let _ = window_handle;
        snapshot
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

fn ui_coordinate_step(id: &str, x: u32, y: u32) -> Step {
    Step {
        is_ui_operation: true,
        screen_point: None,
        ..coordinate_step(id, x, y)
    }
}

fn stage(id: &str, kind: StageKind, steps: Vec<Step>) -> Stage {
    Stage {
        id: id.into(),
        name: id.into(),
        kind,
        map_name: "测试地图".into(),
        template_id: None,
        steps,
    }
}

fn stage_on_map_with_steps(id: &str, name: &str, map_name: &str, steps: Vec<Step>) -> Stage {
    Stage {
        id: id.into(),
        name: name.into(),
        kind: StageKind::Transfer,
        map_name: map_name.into(),
        template_id: None,
        steps,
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

fn noexcept() -> TimeOfDay {
    TimeOfDay::new(12, 0).expect("正午")
}

fn executor_with(
    plan: Plan,
    input: &RecordingInput,
    snapshot: ScriptedSnapshot,
) -> InstanceExecutor {
    let services = Arc::new(ExecutionServices::new(input.clone(), snapshot, 5_000));
    InstanceExecutor::new(
        InstanceConfig {
            instance_id: InstanceId::from("i-1"),
            plan: Arc::new(plan),
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 0,
                origin_y: 0,
            },
            seed: 42,
        },
        services,
    )
    .expect("编译方案")
}

fn screen_for(anchor: MapPoint, target: MapPoint) -> ScreenPoint {
    CoordinateMapper::default()
        .map_to_screen(ViewContext::new(anchor, 1024, 768, 0, 0), target)
        .expect("可见目标")
}

#[test]
fn transfer_stage_right_clicks_until_within_four_tiles_then_clicks_target() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        Some((102, 100)),
        Some((102, 100)),
        Some((104, 100)),
        Some((104, 100)),
        Some((106, 100)),
        Some((106, 100)),
        Some((108, 100)),
        Some((108, 100)),
        Some((110, 100)),
        Some((110, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))]
    );

    // 最小等待时间未到，不重复点击，也不轮询识别。
    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS - 50, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 1);

    let t1 = TRANSFER_MOVE_INTERVAL_MS;
    let t2 = t1 + TRANSFER_SETTLE_POLL_MS;
    let t3 = t2 + TRANSFER_MOVE_INTERVAL_MS;
    let t4 = t3 + TRANSFER_SETTLE_POLL_MS;
    let t5 = t4 + TRANSFER_MOVE_INTERVAL_MS;
    let t6 = t5 + TRANSFER_SETTLE_POLL_MS;
    let t7 = t6 + TRANSFER_MOVE_INTERVAL_MS;
    let t8 = t7 + TRANSFER_SETTLE_POLL_MS;
    let t9 = t8 + TRANSFER_MOVE_INTERVAL_MS;
    let t10 = t9 + TRANSFER_SETTLE_POLL_MS;

    let right_count = |input: &RecordingInput| {
        input
            .calls()
            .into_iter()
            .filter(|call| matches!(call, InputCall::Right(_)))
            .count()
    };

    // 第一次观测到移动后的位置，等待第二次确认停稳。
    assert_eq!(
        executor.tick(t1, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(right_count(&input), 1);
    // 第二次位置一致 → 停稳 → 给出第二次右键。
    assert_eq!(
        executor.tick(t2, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(right_count(&input), 2);
    assert_eq!(
        executor.tick(t3, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(t4, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(right_count(&input), 3);
    assert_eq!(
        executor.tick(t5, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(t6, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(right_count(&input), 4);
    assert_eq!(
        executor.tick(t7, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(t8, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(right_count(&input), 5);
    assert!(
        !input
            .calls()
            .iter()
            .any(|call| matches!(call, InputCall::Left(_))),
        "距离仍大于 4 格时不应点击目标"
    );
    assert_eq!(
        executor.tick(t9, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert!(
        !input
            .calls()
            .iter()
            .any(|call| matches!(call, InputCall::Left(_))),
        "进入目标附近范围后仍需确认人物停稳，才能执行步骤动作"
    );
    assert_eq!(
        executor.tick(t10, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        },
        "人物停稳确认完成后应立即执行步骤动作，不再额外等待动作就绪时间"
    );
    let calls = input.calls();
    assert_eq!(
        calls.last(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(110, 100),
            MapPoint::new(114, 100)
        )))
    );
}

#[test]
fn transfer_settle_waits_for_coordinate_when_ocr_fails_instead_of_chaining_clicks() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![None; 3]);
    players.extend(vec![Some((100, 100)); 24]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))]
    );

    for now in (50..=600).step_by(50) {
        let _ = executor.tick(now, noexcept());
    }
    assert_eq!(
        input.calls().len(),
        1,
        "坐标识别失败时应等待重新识别，不能按推算位置连续点击下一格"
    );

    let mut now = 650;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 2
    {
        let _ = executor.tick(now, noexcept());
        now += 50;
        assert!(now <= 5_000, "重新识别到坐标后应继续寻路");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights[1],
        screen_for(MapPoint::new(100, 100), MapPoint::new(104, 104)),
        "确认人物仍在原位置后应基于真实位置按连线方向绕行"
    );
}

#[test]
fn repeated_implausible_ocr_jump_farther_from_target_is_ignored() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![Some((150, 100)); 2]);
    players.extend(vec![Some((100, 100)); 24]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut now = 50;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 2
    {
        let _ = executor.tick(now, noexcept());
        now += 50;
        assert!(now <= 5_000, "忽略误读后应继续寻路");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights[1],
        screen_for(MapPoint::new(100, 100), MapPoint::new(104, 104)),
        "连续误读到远离目标的位置时应忽略，不能把估算位置带偏"
    );
}

#[test]
fn repeated_full_coordinate_recovers_from_truncated_ocr_baseline() {
    let input = RecordingInput::new();
    let mut players = vec![Some((23, 3))];
    players.extend(vec![Some((23, 41)); 120]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 20, 21)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);
    for now in (0..=8_000).step_by(50) {
        executor.tick(now, noexcept());
    }
    let rights: Vec<ScreenPoint> = input.calls().into_iter().filter_map(|call| match call {
        InputCall::Right(point) => Some(point),
        _ => None,
    }).collect();
    assert!(rights.len() >= 2, "稳定识别出完整坐标后应继续寻路");
    assert!(
        rights.iter().skip(1).any(|point| point.y < rights[0].y),
        "从误读的 (23,3) 校正为 (23,41) 后，寻路方向应由向南改为向北：{rights:?}"
    );
}

#[test]
fn pathfinding_resyncs_to_repeated_new_ocr_position_after_initial_misread() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 10)),
        Some((100, 172)),
        Some((100, 174)),
        Some((100, 174)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 100, 158)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(100, 10),
            MapPoint::new(100, 16)
        )))
    );
    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(
            TRANSFER_MOVE_INTERVAL_MS * 2,
            noexcept()
        ),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(
            TRANSFER_MOVE_INTERVAL_MS * 2 + TRANSFER_SETTLE_POLL_MS,
            noexcept()
        ),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(100, 174),
            MapPoint::new(100, 168)
        ))),
        "连续两次接近的新坐标应校正当前位置，并把方向从向南修正为朝目标的向北"
    );
}

#[test]
fn transfer_stage_stops_immediately_when_target_rounds_to_within_four_tiles() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 104, 101)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        },
        "距离约 4.1 格（四舍五入为 4 格）时应直接执行步骤动作，不再移动靠近目标"
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(104, 101)
        ))],
        "进入约 4 格范围后不应再走近到 2 格附近"
    );
}

#[test]
fn transfer_pathfinding_click_waypoint_stays_six_tiles_along_line() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 105, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))],
        "寻路右键点击点应保持在人物与目标连线约 6 格处，即使目标本身在 5 格内"
    );
}

#[test]
fn interaction_step_waits_briefly_after_movement_settles_before_acting() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        Some((102, 100)),
        Some((102, 100)),
        Some((104, 100)),
        Some((104, 100)),
    ]);
    let interaction_step = Step {
        id: "step-interact".into(),
        name: "点击传送阵".into(),
        is_ui_operation: false,
        screen_point: Some(Point { x: 917, y: 302 }),
        coordinate: Some(Point { x: 108, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let popup_step = Step {
        id: "step-popup".into(),
        name: "点击弹窗".into(),
        is_ui_operation: true,
        screen_point: Some(Point { x: 900, y: 300 }),
        coordinate: Some(Point { x: 100, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![interaction_step, popup_step],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let second_move_at = TRANSFER_MOVE_INTERVAL_MS + TRANSFER_SETTLE_POLL_MS;
    assert_eq!(
        executor.tick(second_move_at, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 2, "停稳后先发起第二次寻路右键");
    let second_poll_at = second_move_at + TRANSFER_MOVE_INTERVAL_MS;
    let settled_at = second_poll_at + TRANSFER_SETTLE_POLL_MS;
    assert_eq!(
        executor.tick(second_poll_at, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(settled_at, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().len(),
        2,
        "停稳确认后需短暂缓冲，避免游戏仍处于移动收尾状态而忽略交互点击"
    );
    assert_eq!(
        executor.tick(settled_at + 499, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 2);
    assert_eq!(
        executor.tick(settled_at + 500, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 3);
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(104, 100),
            MapPoint::new(108, 100)
        ))),
        "缓冲结束后才点击交互目标"
    );
}

#[test]
fn transfer_stage_stops_immediately_when_target_is_within_four_tiles() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 104, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(104, 100)
        ))]
    );
}

#[test]
fn recognition_failure_moves_toward_target_using_estimate_until_position_recognized() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        None,
        None,
        Some((104, 100)),
        Some((104, 100)),
        Some((106, 100)),
        Some((106, 100)),
        Some((108, 100)),
        Some((108, 100)),
        Some((110, 100)),
        Some((110, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![
                coordinate_step("step-1", 104, 100),
                coordinate_step("step-2", 114, 100),
            ],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    // 第一步在 4 格内直接左键，并记住人物位置 (100,100)；
    // 第二步识别不到坐标，先按已知位置估算目标方向持续向右移动，
    // 直到识别到新坐标 (104,100) 后再按新位置寻路。
    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let calls = input.calls();
    assert_eq!(
        calls,
        vec![
            InputCall::Left(screen_for(MapPoint::new(100, 100), MapPoint::new(104, 100))),
            InputCall::Right(screen_for(MapPoint::new(100, 100), MapPoint::new(106, 100))),
        ]
    );

    let mut now = TRANSFER_MOVE_INTERVAL_MS;
    while !matches!(
        executor.tick(now, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted { .. }
    ) {
        now += TRANSFER_MOVE_INTERVAL_MS;
        assert!(now < 30_000, "寻路应在有限步内完成");
    }
    let calls = input.calls();
    assert_eq!(
        calls.last(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(110, 100),
            MapPoint::new(114, 100)
        )))
    );
    let events = executor.take_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event.kind, RuntimeEventKind::RoundSettled { round: 1, .. }))
    );
}

#[test]
fn recognition_failure_keeps_moving_toward_nearby_target_until_position_recognized() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        None,
        Some((102, 100)),
        Some((102, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![
                coordinate_step("step-1", 100, 100),
                coordinate_step("step-2", 104, 100),
            ],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let calls = input.calls();
    assert_eq!(
        calls,
        vec![
            InputCall::Left(screen_for(MapPoint::new(100, 100), MapPoint::new(100, 100))),
            InputCall::Right(screen_for(MapPoint::new(100, 100), MapPoint::new(104, 100))),
        ],
        "目标虽在 4 格内，但人物坐标识别失败时应先朝目标方向移动等待重新识别，不能直接执行动作"
    );

    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 2);
    assert_eq!(
        executor.tick(
            TRANSFER_MOVE_INTERVAL_MS + TRANSFER_SETTLE_POLL_MS,
            noexcept()
        ),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        },
        "识别到新坐标并确认停稳后应立即执行步骤动作"
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(102, 100),
            MapPoint::new(104, 100)
        ))),
        "识别到新坐标并停稳后再执行步骤动作"
    );
}

#[test]
fn ui_operation_step_clicks_visible_target_directly_regardless_of_stage_kind() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![ui_coordinate_step("step-1", 108, 101)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(108, 101)
        ))]
    );
}

#[test]
fn loot_stage_ui_operation_step_clicks_visible_target_directly() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Loot,
            vec![ui_coordinate_step("step-1", 108, 101)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(108, 101)
        ))]
    );
}

#[test]
fn ui_operation_step_in_transfer_stage_clicks_directly_without_pathfinding() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![ui_coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(108, 100)
        ))],
        "UI 操作步骤应直接换算屏幕坐标并左键，不因环节类型是传送而寻路"
    );
    assert_eq!(
        input.transfer_clicks(),
        vec![screen_for(MapPoint::new(100, 100), MapPoint::new(108, 100))],
        "进图弹窗按钮必须走实体点击通道"
    );
}

#[test]
fn transfer_stage_map_entry_uses_physical_click_channel() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 102, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);
    let _ = executor.tick(0, noexcept());
    assert_eq!(
        input.transfer_clicks(),
        vec![screen_for(MapPoint::new(100, 100), MapPoint::new(102, 100))],
        "地图入口点击必须走实体点击通道"
    );
}

#[test]
fn non_ui_operation_step_pathfinds_before_acting_even_in_grind_stage() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))],
        "非 UI 操作步骤必须先向目标附近移动，与环节类型无关"
    );
}

#[test]
fn non_ui_operation_step_with_recorded_input_approaches_target_before_replaying() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let step = Step {
        id: "step-1".into(),
        name: "靠近后按键".into(),
        is_ui_operation: false,
        screen_point: None,
        coordinate: Some(Point { x: 108, y: 100 }),
        delay_ms: None,
        input: Some(vec![
            InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            },
            InputEvent::Key {
                key: "F2".into(),
                pressed: false,
            },
        ]),
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Other, vec![step])],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))],
        "非 UI 操作步骤即使录入了键鼠，也应先向目标附近移动"
    );
}

#[test]
fn ui_operation_step_with_recorded_keyboard_moves_and_replays_at_target() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let step = Step {
        id: "step-1".into(),
        name: "UI 按键".into(),
        is_ui_operation: true,
        screen_point: None,
        coordinate: Some(Point { x: 108, y: 100 }),
        delay_ms: None,
        input: Some(vec![
            InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            },
            InputEvent::Key {
                key: "F2".into(),
                pressed: false,
            },
        ]),
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Transfer, vec![step])],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Move(screen_for(
                MapPoint::new(100, 100),
                MapPoint::new(108, 100)
            )),
            InputCall::Key("F2".into(), true),
            InputCall::Key("F2".into(), false),
        ],
        "UI 操作步骤应直接移动到换算后的屏幕坐标并回放录制键鼠"
    );
}

#[test]
fn obstacle_detour_success_keeps_side_direction_without_backtracking() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    // direct 1 原地未动，确认受阻
    players.extend(vec![Some((100, 100)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    // side 1 成功侧移 2 格
    players.extend(vec![Some((100, 102)), Some((100, 102))]);
    // 再次直行仍受阻
    players.extend(vec![Some((100, 102)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 4
    {
        now += 50;
        let _ = executor.tick(now, noexcept());
        assert!(now < 30_000, "应完成障碍绕行尝试");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights[1],
        screen_for(MapPoint::new(100, 100), MapPoint::new(104, 104)),
        "第一次绕障应优先尝试最接近人物→目标连线的方向"
    );
    assert_eq!(
        rights[3],
        screen_for(MapPoint::new(100, 102), MapPoint::new(104, 106)),
        "侧移成功不应被记为不能走，再次受阻后应继续按连线方向重新选择绕行"
    );
}

#[test]
fn obstacle_memory_skips_failed_detour_direction() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    // 直行受阻
    players.extend(vec![Some((100, 100)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    // 侧移方向 1 也失败（原地不动）
    players.extend(vec![Some((100, 100)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 3
    {
        now += 50;
        let _ = executor.tick(now, noexcept());
        assert!(now < 30_000, "应完成障碍绕行尝试");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights[1],
        screen_for(MapPoint::new(100, 100), MapPoint::new(104, 104)),
        "受阻后先尝试最接近目标连线的斜向绕行"
    );
    assert_eq!(
        rights[2],
        screen_for(MapPoint::new(100, 100), MapPoint::new(104, 96)),
        "该方向移动失败后应记为不能走，下一步改试另一侧更接近连线且未受阻的方向"
    );
}

#[test]
fn obstacle_memory_clears_after_direct_progress() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![Some((100, 100)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    players.extend(vec![Some((100, 102)), Some((100, 102))]);
    players.extend(vec![Some((102, 102)), Some((102, 102))]);
    players.extend(vec![Some((102, 102)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 5
    {
        now += 50;
        let _ = executor.tick(now, noexcept());
        assert!(now < 30_000, "应完成障碍绕行与直行推进");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights[4],
        screen_for(MapPoint::new(102, 102), MapPoint::new(106, 98)),
        "绕过障碍并直行推进后应清除绕障记录，下次受阻重新按连线方向尝试绕行"
    );
}

#[test]
fn transfer_stage_detours_sideways_when_blocked_by_obstacle() {
    let input = RecordingInput::new();
    // 第一次识别在 (100,100)；移动后多次仍识别到 (100,100)，确认前方被阻挡；
    // 侧移后连续两次识别到 (100,102)，恢复朝目标前进。
    let mut players = vec![Some((100, 100))];
    players.extend(vec![Some((100, 100)); TRANSFER_SETTLE_STUCK_POLLS as usize]);
    players.extend(vec![Some((100, 102)), Some((100, 102))]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        )))
    );

    for poll in 0..TRANSFER_SETTLE_STUCK_POLLS {
        let now = TRANSFER_MOVE_INTERVAL_MS
            + i64::from(poll) * TRANSFER_SETTLE_POLL_MS;
        assert_eq!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::Running
        );
        if poll + 1 < TRANSFER_SETTLE_STUCK_POLLS {
            assert_eq!(
                input.calls().len(),
                1,
                "原地读数未达到阻挡确认次数前不应提前绕行"
            );
        }
    }
    let t_blocked = TRANSFER_MOVE_INTERVAL_MS
        + i64::from(TRANSFER_SETTLE_STUCK_POLLS - 1) * TRANSFER_SETTLE_POLL_MS;
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(104, 104)
        ))),
        "被障碍挡住时应优先按接近目标连线的方向右键绕行"
    );

    let t_detour_poll = t_blocked + TRANSFER_MOVE_INTERVAL_MS;
    let t_detour_stable = t_detour_poll + TRANSFER_SETTLE_POLL_MS;
    assert_eq!(
        executor.tick(t_detour_poll, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(t_detour_stable, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(100, 102),
            MapPoint::new(105, 101)
        ))),
        "绕过障碍后应恢复朝目标方向移动"
    );
}

#[test]
fn transfer_dead_reckoning_predicts_two_map_steps_in_click_direction() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![None; 40]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 104)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let first_waypoint = screen_for(MapPoint::new(100, 100), MapPoint::new(105, 103));
    assert_eq!(input.calls(), vec![InputCall::Right(first_waypoint)]);

    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 2
    {
        now += 50;
        let _ = executor.tick(now, noexcept());
        assert!(now < 10_000, "超时后应按推算位置继续寻路");
    }
    let calls = input.calls();
    assert_eq!(
        calls.last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(102, 102),
            MapPoint::new(107, 104)
        ))),
        "点击偏移 (+5,+3) 按游戏 8 方向规则应斜向移动 2 格到 (102,102)，而不是点击点 (105,103)"
    );
    assert_eq!(
        input.targets().last(),
        Some(&screen_for(MapPoint::new(102, 102), MapPoint::new(108, 104))),
        "目标标记投影应基于推算后的当前位置 (102,102)"
    );
}

#[test]
fn transfer_stage_waits_until_character_stops_before_next_click() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        Some((102, 100)),
        Some((103, 100)),
        Some((104, 100)),
        Some((104, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut now = TRANSFER_MOVE_INTERVAL_MS;
    let mut checks = 0;
    while checks < 3 {
        assert_eq!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::Running
        );
        assert_eq!(
            input.calls().len(),
            1,
            "人物位置仍在变化时不应进行下一次操作"
        );
        now += TRANSFER_SETTLE_POLL_MS;
        checks += 1;
    }
    assert_eq!(
        executor.tick(now, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().len(),
        2,
        "连续两次识别到同一位置（停稳）后才执行下一次右键"
    );
    assert!(matches!(input.calls().last(), Some(InputCall::Right(_))));
}

#[test]
fn transfer_pathfinding_completes_for_distances_far_beyond_64_clicks() {
    let input = RecordingInput::new();
    let mut player_positions = vec![Some((100, 100))];
    for step in 1..=68u32 {
        let position = Some((100 + step * 2, 100));
        player_positions.push(position);
        player_positions.push(position);
    }
    let snapshot = ScriptedSnapshot::new(player_positions);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 240, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);
    let mut completed = false;
    for now in (0..=120_000).step_by(50) {
        if matches!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::RoundCompleted { .. }
        ) {
            completed = true;
            break;
        }
    }
    assert!(completed, "较长距离的传送寻路不应被 64 步上限截断");
    let rights = input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count();
    assert_eq!(rights, 68);
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(236, 100),
            MapPoint::new(240, 100)
        )))
    );
}

#[test]
fn transfer_right_click_uses_global_screen_coordinates_with_window_origin() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let services = Arc::new(ExecutionServices::new(input.clone(), snapshot, 5_000));
    let mut executor = InstanceExecutor::new(
        InstanceConfig {
            instance_id: InstanceId::from("i-1"),
            plan: Arc::new(plan),
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 120,
                origin_y: 80,
            },
            seed: 42,
        },
        services,
    )
    .expect("编译方案");

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let relative = screen_for(MapPoint::new(100, 100), MapPoint::new(106, 100));
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(ScreenPoint::new(
            relative.x + 120,
            relative.y + 80
        ))]
    );
}

#[test]
fn transfer_pathfinding_emits_start_and_progress_events() {
    let input = RecordingInput::new();
    let mut player_positions = vec![Some((100, 100))];
    for step in 1..=12u32 {
        let position = Some((100 + step * 2, 100));
        player_positions.push(position);
        player_positions.push(position);
    }
    let snapshot = ScriptedSnapshot::new(player_positions);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 130, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut logs = Vec::new();
    for now in (0..=30_000).step_by(50) {
        let outcome = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::Log { message, .. } = event.kind {
                logs.push(message);
            }
        }
        if matches!(
            outcome,
            shotspace_lib::runtime::ExecutorTick::RoundCompleted { .. }
        ) {
            break;
        }
    }

    assert!(
        logs.iter()
            .any(|message| message.contains("传送寻路开始")
                && message.contains("(100, 100)")
                && message.contains("(130, 100)")
                && message.contains("距离 30 格")),
        "寻路开始时应写入包含起点/目标/距离的事件：{logs:?}"
    );
    assert!(
        logs.iter().any(|message| message.contains("传送寻路：已移动 10 次")
            && message.contains("(120, 100)")
            && message.contains("距离 10 格")),
        "寻路过程中应周期写入进度事件：{logs:?}"
    );
}

#[test]
fn transfer_stage_fails_when_character_cannot_move() {
    let input = RecordingInput::new();
    let player_positions = vec![Some((100, 100)); 300];
    let snapshot = ScriptedSnapshot::new(player_positions);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failure = None;
    for now in (0..=30_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind
                && reason.contains("无进展")
            {
                failure = Some(reason);
            }
        }
        if failure.is_some() {
            break;
        }
    }

    assert!(
        failure.is_some(),
        "人物连续多次未移动时应停止寻路并报告失败，而不是静默循环"
    );
}

#[test]
fn transfer_stage_fails_when_movement_never_approaches_target() {
    let input = RecordingInput::new();
    let mut player_positions = vec![Some((100, 100))];
    for step in 1..=30u32 {
        let position = Some((100u32.saturating_sub(step * 2), 100));
        player_positions.push(position);
        player_positions.push(position);
    }
    let snapshot = ScriptedSnapshot::new(player_positions);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failure = None;
    for now in (0..=60_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind
                && reason.contains("未接近目标")
            {
                failure = Some(reason);
            }
        }
        if failure.is_some() {
            break;
        }
    }

    assert!(
        failure.is_some(),
        "人物持续远离目标时应停止寻路并报告失败，避免长时间空转"
    );
}

#[test]
fn transfer_pathfinding_tries_all_eight_unique_directions_before_failing() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 400]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 92, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failure = None;
    for now in (0..=30_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind
                && reason.contains("无进展")
            {
                failure = Some(reason);
            }
        }
        if failure.is_some() {
            break;
        }
    }
    assert!(failure.is_some(), "所有方向均受阻时应停止寻路并报告失败");

    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    let anchor = MapPoint::new(100, 100);
    let expected: Vec<ScreenPoint> = [
        (94, 100),
        (100, 94),
        (100, 106),
        (96, 104),
        (96, 96),
        (104, 104),
        (104, 96),
        (106, 100),
    ]
    .into_iter()
    .map(|(x, y)| screen_for(anchor, MapPoint::new(x, y)))
    .collect();
    assert_eq!(
        rights.len(),
        8,
        "受阻时应尝试全部 8 个方向且不重复尝试已失败的点击: {rights:?}"
    );
    let unique: std::collections::BTreeSet<(i32, i32)> =
        rights.iter().map(|point| (point.x, point.y)).collect();
    assert_eq!(unique.len(), rights.len(), "绕障过程中不得重复点击同一方向");
    let expected_set: std::collections::BTreeSet<(i32, i32)> = expected
        .into_iter()
        .map(|point| (point.x, point.y))
        .collect();
    assert_eq!(
        unique, expected_set,
        "受阻时应覆盖 8 个方向而不是反复点击同一侧或正前方"
    );
}

#[test]
fn transfer_pathfinding_non_axis_target_attempts_east_direction_when_blocked() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((135, 174)); 400]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 123, 158)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failed = false;
    for now in (0..=30_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind
                && reason.contains("无进展")
            {
                failed = true;
            }
        }
        if failed {
            break;
        }
    }
    assert!(failed, "所有方向受阻后应结束步骤");
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    let anchor = MapPoint::new(135, 174);
    assert!(
        rights.contains(&screen_for(anchor, MapPoint::new(141, 174))),
        "非坐标轴目标受阻时也必须尝试正东方向，不能因错误落点预测被过滤: {rights:?}"
    );
}

#[test]
fn transfer_pathfinding_does_not_immediately_return_to_stuck_anchor() {
    let input = RecordingInput::new();
    // 5 次受阻尝试（正前方/上/下/左上/左下）各需 4 次原地读数确认，加首次决策快照；
    // 第 6 次向右后方退开成功，再点向被卡住的原位置应被绕开。
    let mut players = vec![Some((100, 100)); 21];
    players.push(Some((102, 100)));
    players.push(Some((102, 100)));
    players.extend(vec![Some((102, 100)); 30]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 92, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 7
    {
        let _ = executor.tick(now, noexcept());
        now += 50;
        assert!(now < 30_000, "应先退开后继续绕行");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights[5],
        screen_for(MapPoint::new(100, 100), MapPoint::new(104, 104)),
        "五次受阻后应继续尝试尚未使用且更接近目标的绕行方向"
    );
    assert_ne!(
        rights[6],
        screen_for(MapPoint::new(102, 100), MapPoint::new(96, 100)),
        "退开后不应立刻直线走回已知卡死位置，应继续侧移绕行"
    );
}

struct PermissionDeniedGuard;

impl ForegroundGuard for PermissionDeniedGuard {
    fn is_foreground(&self, _window_handle: &str) -> bool {
        true
    }

    fn ensure_input_allowed(&self, _window_handle: &str) -> Result<(), String> {
        Err("目标游戏以管理员权限运行，请以管理员身份启动传奇助手".to_string())
    }
}

#[test]
fn permission_error_is_reported_before_any_input_is_injected() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![coordinate_step("step-1", 102, 100)],
        )],
    )]);
    let services = Arc::new(
        ExecutionServices::new(input.clone(), snapshot, 5_000)
            .with_foreground_guard(PermissionDeniedGuard),
    );
    let mut executor = InstanceExecutor::new(
        InstanceConfig {
            instance_id: InstanceId::from("i-1"),
            plan: Arc::new(plan),
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 0,
                origin_y: 0,
            },
            seed: 42,
        },
        services,
    )
    .expect("编译方案");

    let _ = executor.tick(0, noexcept());
    assert!(input.calls().is_empty(), "权限不足时不应注入任何键鼠事件");
    let events = executor.take_events();
    assert!(
        events.iter().any(|event| matches!(
            &event.kind,
            RuntimeEventKind::StepFailed { reason, .. } if reason.contains("管理员权限")
        )),
        "应把权限错误写入步骤失败事件：{events:?}"
    );
}

#[test]
fn coordinate_only_step_defaults_to_left_click() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![coordinate_step("step-1", 102, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(102, 100)
        ))]
    );
}

#[test]
fn coordinate_with_recorded_keyboard_moves_pointer_and_replays_keys_without_default_click() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let step = Step {
        id: "step-1".into(),
        name: "点击并按键".into(),
        is_ui_operation: false,
        screen_point: None,
        coordinate: Some(Point { x: 102, y: 100 }),
        delay_ms: None,
        input: Some(vec![
            InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            },
            InputEvent::Key {
                key: "F2".into(),
                pressed: false,
            },
        ]),
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Grind, vec![step])],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Move(screen_for(MapPoint::new(100, 100), MapPoint::new(102, 100))),
            InputCall::Key("F2".into(), true),
            InputCall::Key("F2".into(), false),
        ],
        "同时录入键鼠时不应额外插入默认左键点击"
    );
}

#[test]
fn coordinate_with_recorded_mouse_uses_recorded_buttons_at_that_point() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let step = Step {
        id: "step-1".into(),
        name: "右键动作".into(),
        is_ui_operation: false,
        screen_point: None,
        coordinate: Some(Point { x: 102, y: 100 }),
        delay_ms: None,
        input: Some(vec![
            InputEvent::MouseButton {
                button: MouseButton::Right,
                pressed: true,
            },
            InputEvent::MouseButton {
                button: MouseButton::Right,
                pressed: false,
            },
        ]),
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Grind, vec![step])],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Move(screen_for(MapPoint::new(100, 100), MapPoint::new(102, 100))),
            InputCall::Mouse(MouseButton::Right, true),
            InputCall::Mouse(MouseButton::Right, false),
        ],
        "应按录制内容在目标坐标执行右键，而不是默认左键"
    );
}

#[test]
fn recorded_delay_waits_before_next_step_operation() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)), Some((100, 100))]);
    let delayed = Step {
        id: "step-1".into(),
        name: "带延迟步骤".into(),
        is_ui_operation: false,
        screen_point: None,
        coordinate: Some(Point { x: 102, y: 100 }),
        delay_ms: Some(500),
        input: Some(vec![
            InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            },
            InputEvent::Key {
                key: "F2".into(),
                pressed: false,
            },
        ]),
    };
    let next = coordinate_step("step-2", 103, 100);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Grind, vec![delayed, next])],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(1_000, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let first_calls = input.calls();
    assert_eq!(
        first_calls,
        vec![
            InputCall::Move(screen_for(MapPoint::new(100, 100), MapPoint::new(102, 100))),
            InputCall::Key("F2".into(), true),
            InputCall::Key("F2".into(), false),
        ]
    );
    assert_eq!(
        executor.tick(1_499, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls(), first_calls, "延迟期间不应执行下一步操作");
    assert_eq!(
        executor.tick(1_500, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(103, 100)
        )))
    );
}

#[test]
fn transfer_pathfinding_marks_visible_step_target_for_debug_overlay() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let calls = input.calls();
    assert_eq!(
        input.targets(),
        vec![screen_for(MapPoint::new(100, 100), MapPoint::new(108, 100))],
        "寻路时应标出可视范围内的步骤目标点"
    );
    assert_eq!(
        calls,
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))],
        "随后右键点击朝目标方向的连线中间点（6 格）"
    );
}

#[derive(Clone)]
struct TransferMoveInput {
    moves: Arc<Mutex<Vec<ScreenPoint>>>,
    clicks: Arc<Mutex<Vec<ScreenPoint>>>,
}

impl InputDriver for TransferMoveInput {
    fn click(&self, point: ScreenPoint) -> Result<(), String> {
        self.clicks.lock().expect("锁可用").push(point);
        Ok(())
    }

    fn right_click(&self, _point: ScreenPoint) -> Result<(), String> {
        Err("传送寻路不应直接使用右键".to_string())
    }

    fn transfer_move_click(&self, point: ScreenPoint) -> Result<(), String> {
        self.moves.lock().expect("锁可用").push(point);
        Ok(())
    }

    fn key(&self, _key: &str, _pressed: bool) -> Result<(), String> {
        Ok(())
    }

    fn mouse_button(&self, _button: MouseButton, _pressed: bool) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn transfer_pathfinding_uses_transfer_move_click() {
    let input = TransferMoveInput {
        moves: Arc::new(Mutex::new(Vec::new())),
        clicks: Arc::new(Mutex::new(Vec::new())),
    };
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let services = Arc::new(ExecutionServices::new(input.clone(), snapshot, 5_000));
    let mut executor = InstanceExecutor::new(
        InstanceConfig {
            instance_id: InstanceId::from("i-1"),
            plan: Arc::new(plan),
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 0,
                origin_y: 0,
            },
            seed: 42,
        },
        services,
    )
    .expect("编译方案");

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.moves.lock().expect("锁可用").as_slice(),
        &[screen_for(MapPoint::new(100, 100), MapPoint::new(106, 100))]
    );
    assert!(input.clicks.lock().expect("锁可用").is_empty());
}

#[test]
fn transfer_pathfinding_falls_back_to_axis_detours_when_side_detours_are_blocked() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 200]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 104)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);
    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 5
    {
        let _ = executor.tick(now, noexcept());
        now += 50;
        assert!(now < 20_000, "应依次尝试多种绕行方向");
    }
    let rights: Vec<ScreenPoint> = input
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            InputCall::Right(point) => Some(point),
            _ => None,
        })
        .collect();
    assert_eq!(
        rights,
        vec![
            screen_for(MapPoint::new(100, 100), MapPoint::new(105, 103)),
            screen_for(MapPoint::new(100, 100), MapPoint::new(106, 100)),
            screen_for(MapPoint::new(100, 100), MapPoint::new(100, 106)),
            screen_for(MapPoint::new(100, 100), MapPoint::new(104, 96)),
            screen_for(MapPoint::new(100, 100), MapPoint::new(96, 104)),
        ],
        "受阻后应按接近人物→目标连线的方向依次尝试绕行"
    );
}

#[test]
fn world_prefers_live_recognized_position_and_keeps_estimate_when_snapshot_is_unknown() {    let mut world = ExecutionWorld::new(
        InstanceId::from("i-1"),
        "0x1".into(),
        "fp".into(),
        WindowView {
            width: 1024,
            height: 768,
            origin_x: 0,
            origin_y: 0,
        },
        Arc::new(plan_with(vec![])),
    );
    let mut known = Snapshot::new("fp", 1);
    known.insert(
        RecognitionItemId::CharacterPosition,
        RecognitionResult::Text {
            value: "120:80".into(),
        },
    );
    world.ingest_snapshot(known);
    assert_eq!(world.player_anchor(), Ok(MapPoint::new(120, 80)));

    world.update_estimated_position(MapPoint::new(124, 80));
    assert_eq!(world.player_anchor(), Ok(MapPoint::new(124, 80)));

    world.ingest_snapshot(Snapshot::new("fp", 2));
    assert_eq!(
        world.player_anchor(),
        Ok(MapPoint::new(124, 80)),
        "识别失败时沿用已跟踪的估算位置"
    );
}

#[test]
fn transfer_target_marker_tracks_fixed_target_as_view_scrolls_with_player() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        Some((102, 100)),
        Some((102, 100)),
        Some((102, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.targets(),
        vec![screen_for(MapPoint::new(100, 100), MapPoint::new(108, 100))],
        "初始应标出固定地图目标在当前镜头下的屏幕位置"
    );

    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let moved_marker = screen_for(MapPoint::new(102, 100), MapPoint::new(108, 100));
    assert_ne!(
        moved_marker,
        screen_for(MapPoint::new(100, 100), MapPoint::new(108, 100))
    );
    assert!(
        input.targets().contains(&moved_marker),
        "人物移动导致镜头变化后，目标标记应按固定目标地图坐标重新投影：{:?}",
        input.targets()
    );
}

#[test]
fn transfer_ignores_implausible_ocr_jump_while_dead_reckoning() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![Some((110, 100)); 60]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 110, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let first_waypoint = screen_for(MapPoint::new(100, 100), MapPoint::new(106, 100));
    assert_eq!(input.calls(), vec![InputCall::Right(first_waypoint)]);

    let mut now = 0;
    while input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count()
        < 2
    {
        now += 50;
        assert_eq!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::Running
        );
        assert!(now < 5_000, "超时后应按推算位置继续寻路");
    }
    let calls = input.calls();
    assert_eq!(
        calls.last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(102, 100),
            MapPoint::new(108, 100)
        ))),
        "跳变过大的 OCR 误读应被忽略，按已推算位置继续移动"
    );
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, InputCall::Left(_))),
        "不应把误读坐标当成到达目标而直接点击目标"
    );
    assert_eq!(
        input.targets().last(),
        Some(&screen_for(MapPoint::new(102, 100), MapPoint::new(110, 100))),
        "目标地图坐标保持固定，镜头变化后只改变其屏幕投影"
    );
}

#[test]
fn immobilized_on_target_map_temporarily_grinds_then_resumes_pathfinding() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 100]);
    let grind_button = ScreenPoint::new(800, 200);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![
                coordinate_step("walk-to-final-position", 120, 100),
                Step {
                    id: "auto-grind".into(),
                    name: "开启挂机".into(),
                    is_ui_operation: true,
                    screen_point: Some(Point { x: 800, y: 200 }),
                    coordinate: None,
                    delay_ms: None,
                    input: None,
                },
            ],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot.clone());
    let mut now = 0;
    while input.calls().iter().filter(|call| **call == InputCall::Left(grind_button)).count() == 0 {
        executor.tick(now, noexcept());
        now += TRANSFER_MOVE_INTERVAL_MS;
        assert!(now < 15_000, "原地受阻后应临时开启挂机");
    }
    assert!(input.calls().iter().any(|call| matches!(call, InputCall::Right(_))));
    assert_eq!(executor.progress().map(|p| p.step_index), Some(0));

    // 临时挂机期间人物恢复移动：关闭挂机，但仍停留在去终点坐标的步骤。
    snapshot.set_auto_grind(true);
    snapshot.set_players(vec![Some((102, 100)); 10]);
    let right_before = input.calls().iter().filter(|call| matches!(call, InputCall::Right(_))).count();
    while input.calls().iter().filter(|call| **call == InputCall::Left(grind_button)).count() < 2 {
        executor.tick(now, noexcept());
        now += TRANSFER_MOVE_INTERVAL_MS;
        assert!(now < 20_000, "恢复移动后应关闭临时挂机");
    }
    snapshot.set_auto_grind(false);
    assert_eq!(executor.progress().map(|p| p.step_index), Some(0));
    while input.calls().iter().filter(|call| matches!(call, InputCall::Right(_))).count() == right_before {
        executor.tick(now, noexcept());
        now += TRANSFER_MOVE_INTERVAL_MS;
        assert!(now < 25_000, "关闭临时挂机后应继续前往终点");
    }
}

#[test]
fn temporary_grind_never_clicks_target_button_on_a_different_map() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 100]);
    snapshot.set_map("其他地图");
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![
                coordinate_step("walk", 120, 100),
                Step {
                    id: "auto-grind".into(),
                    name: "开启挂机".into(),
                    is_ui_operation: true,
                    screen_point: Some(Point { x: 800, y: 200 }),
                    coordinate: None,
                    delay_ms: None,
                    input: None,
                },
            ],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);
    for now in (0..15_000).step_by(TRANSFER_MOVE_INTERVAL_MS as usize) {
        executor.tick(now, noexcept());
    }
    assert!(input.calls().iter().any(|call| matches!(call, InputCall::Right(_))));
    assert!(!input.calls().contains(&InputCall::Left(ScreenPoint::new(800, 200))));
}

#[test]
fn transfer_reanchors_after_repeated_stable_position_farther_from_target() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![Some((112, 100)); 120]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 106, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);
    let corrected_move =
        InputCall::Right(screen_for(MapPoint::new(112, 100), MapPoint::new(106, 100)));

    for now in (0..=8_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        if input.calls().contains(&corrected_move) {
            return;
        }
    }
    panic!(
        "稳定读到新坐标后应从真实位置重新寻路，实际输入：{:?}",
        input.calls()
    );
}

#[test]
fn transfer_does_not_reanchor_to_repeated_truncated_ocr_coordinate() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 173))];
    players.extend(vec![Some((100, 17)); 120]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 106, 173)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    for now in (0..=8_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
    }
    assert!(
        !input.calls().contains(&InputCall::Right(screen_for(
            MapPoint::new(100, 17),
            MapPoint::new(100, 23),
        ))),
        "OCR 漏读百位时不能按错误坐标反向寻路：{:?}",
        input.calls()
    );
}

#[test]
fn transfer_refuses_blind_interaction_when_coordinate_ocr_stays_unavailable() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![None; 120]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 108, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failure = None;
    for now in (0..=20_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind
                && reason.contains("停止盲点")
            {
                failure = Some(reason);
            }
        }
        if failure.is_some() {
            break;
        }
    }
    assert!(
        failure.is_some(),
        "坐标 OCR 长期不可用时应停止盲点，实际输入：{:?}",
        input.calls(),
    );
    assert!(!input.calls().iter().any(|call| matches!(call, InputCall::Left(_))));
}

#[test]
fn transfer_stops_unverified_movement_before_drifting_far_from_the_player() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![None; 200]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 130, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failure = None;
    for now in (0..=20_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind
                && reason.contains("停止盲点")
            {
                failure = Some(reason);
            }
        }
        if failure.is_some() {
            break;
        }
    }

    assert!(failure.is_some(), "失去坐标确认后应停止推算寻路");
    let moves = input
        .calls()
        .into_iter()
        .filter(|call| matches!(call, InputCall::Right(_)))
        .count();
    assert!(moves <= 3, "停止前最多允许三次未确认的移动，实际 {moves} 次");
}

#[test]
fn transfer_dialog_step_clicks_directly_without_pathfinding_or_movement() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)), Some((100, 100))]);
    let dialog_step = Step {
        id: "step-2".into(),
        name: "点击弹窗-第二大陆".into(),
        is_ui_operation: true,
        screen_point: None,
        coordinate: Some(Point { x: 108, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 101, 100), dialog_step],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    let calls = input.calls();
    assert_eq!(
        calls,
        vec![
            InputCall::Left(screen_for(MapPoint::new(100, 100), MapPoint::new(101, 100))),
            InputCall::Left(screen_for(MapPoint::new(100, 100), MapPoint::new(108, 100))),
        ],
        "弹窗选项坐标属于界面点击，不应触发传送寻路移动"
    );
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, InputCall::Right(_) | InputCall::Move(_))),
        "弹窗步骤不应出现右键寻路移动"
    );
}

#[test]
fn pathfinding_next_move_follows_settle_promptly_without_long_pause() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        Some((102, 100)),
        Some((102, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut next_click_at = None;
    for now in (20..=1_000).step_by(20) {
        let _ = executor.tick(now, noexcept());
        if input.calls().len() >= 2 {
            next_click_at = Some(now);
            break;
        }
    }
    assert!(
        matches!(next_click_at, Some(now) if now <= 500),
        "人物停稳后应尽快发起下一次移动，避免明显停顿感：{next_click_at:?}"
    );
}

#[test]
fn non_grind_recognition_failure_moves_randomly_then_resumes_pathfinding() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        None,
        Some((102, 100)),
        Some((102, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let calls = input.calls();
    assert_eq!(calls.len(), 1, "识别失败时应先随机移动一次");
    assert!(
        matches!(calls[0], InputCall::Right(_)),
        "随机移动应使用右键移动：{calls:?}"
    );
    assert_ne!(
        calls[0],
        InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(102, 100)
        )),
        "识别失败时不应按旧位置继续寻路，而应先随机移动"
    );
    let events = executor.take_events();
    assert!(
        events.iter().any(|event| matches!(
            &event.kind,
            RuntimeEventKind::Log { message, .. } if message.contains("随机移动")
        )),
        "随机移动应写入日志：{events:?}"
    );

    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(
            TRANSFER_MOVE_INTERVAL_MS + TRANSFER_SETTLE_POLL_MS,
            noexcept()
        ),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(102, 100),
            MapPoint::new(108, 100)
        ))),
        "识别恢复后应从新位置继续寻路"
    );
}

#[test]
fn random_moves_continue_until_position_recognized_then_follow_target_direction() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        None,
        None,
        None,
        None,
        None,
        Some((104, 100)),
        Some((104, 100)),
    ]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 1);
    for step in 1..=4 {
        let now = i64::from(step) * TRANSFER_MOVE_INTERVAL_MS;
        assert_eq!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::Running
        );
        assert_eq!(
            input.calls().len(),
            step as usize + 1,
            "未识别到人物坐标时应持续随机移动"
        );
    }
    assert_eq!(
        executor.tick(5 * TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(
            5 * TRANSFER_MOVE_INTERVAL_MS + TRANSFER_SETTLE_POLL_MS,
            noexcept()
        ),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Right(screen_for(
            MapPoint::new(104, 100),
            MapPoint::new(110, 100)
        ))),
        "识别到新人物坐标后应按规则 1 朝目标方向移动"
    );
}

#[test]
fn non_grind_recognition_failure_eventually_fails_after_random_moves() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![None; 200]);
    let mut plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    plan.route_plan.rotation.retries = 0;
    let mut executor = executor_with(plan, &input, snapshot);

    let mut failure = None;
    for now in (0..=30_000).step_by(50) {
        let outcome = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::StepFailed { reason, .. } = event.kind {
                failure = Some(reason);
            }
        }
        if matches!(
            outcome,
            shotspace_lib::runtime::ExecutorTick::RoundFailed { .. }
        ) {
            break;
        }
    }

    assert!(
        failure
            .as_deref()
            .is_some_and(|reason| reason.contains("人物坐标识别失败")),
        "随机移动后仍无法识别时应报告失败：{failure:?}"
    );
    let calls = input.calls();
    assert!(
        calls
            .iter()
            .filter(|call| matches!(call, InputCall::Right(_)))
            .count()
            >= 1,
        "失败前应尝试随机移动：{calls:?}"
    );
    assert!(!calls.iter().any(|call| matches!(call, InputCall::Left(_))));
}

#[test]
fn known_position_pathfinding_recognition_failure_continues_dead_reckoning_without_leaving_path() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![None; 200]);
    let snapshot = ScriptedSnapshot::new(players);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 114, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))]
    );

    let mut second_right = None;
    let mut logs = Vec::new();
    for now in (50..=5_000).step_by(50) {
        let _ = executor.tick(now, noexcept());
        for event in executor.take_events() {
            if let RuntimeEventKind::Log { message, .. } = event.kind {
                logs.push(message);
            }
        }
        let rights: Vec<ScreenPoint> = input
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                InputCall::Right(point) => Some(point),
                _ => None,
            })
            .collect();
        if rights.len() >= 2 {
            second_right = Some(rights[1]);
            break;
        }
    }

    let second_right = second_right.expect("已有位置估算时应继续沿路径移动");
    assert_eq!(
        second_right,
        screen_for(MapPoint::new(102, 100), MapPoint::new(108, 100)),
        "已知位置且已在寻路中时，识别失败不应随机移动把角色带离目标附近"
    );
    assert!(
        !logs.iter().any(|message| message.contains("随机移动")),
        "已有位置估算时不应触发随机移动：{logs:?}"
    );
}

#[test]
fn recorded_map_target_uses_exact_screen_offset_relative_to_current_player() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((104, 100))]);
    let step = Step {
        id: "step-1".into(),
        name: "点击传送台".into(),
        is_ui_operation: false,
        screen_point: Some(Point { x: 600, y: 302 }),
        coordinate: Some(Point { x: 101, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Transfer, vec![step])],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(ScreenPoint::new(408, 302))],
        "应按录制时精确屏幕点随人物位移换算，而不是经地图格取整后产生偏差"
    );
}

#[test]
fn ui_operation_step_clicks_recorded_fixed_screen_point_without_player_position() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![]);
    let step = Step {
        id: "step-ui".into(),
        name: "弹窗按钮".into(),
        is_ui_operation: true,
        screen_point: Some(Point { x: 800, y: 200 }),
        coordinate: Some(Point { x: 132, y: 152 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage("s1", StageKind::Transfer, vec![step])],
    )]);
    let services = Arc::new(ExecutionServices::new(
        input.clone(),
        snapshot,
        5_000,
    ));
    let mut executor = InstanceExecutor::new(
        InstanceConfig {
            instance_id: InstanceId::from("i-1"),
            plan: Arc::new(plan),
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 120,
                origin_y: 80,
            },
            seed: 42,
        },
        services,
    )
    .expect("编译方案");

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(ScreenPoint::new(920, 280))],
        "UI 操作应直接点击录制时的固定屏幕坐标，不依赖人物位置，也不随机移动"
    );
    let events = executor.take_events();
    assert!(
        !events.iter().any(|event| matches!(
            &event.kind,
            RuntimeEventKind::Log { message, .. } if message.contains("随机移动")
        )),
        "固定屏幕坐标的 UI 操作不应触发随机移动：{events:?}"
    );
}

#[test]
fn next_step_action_waits_for_character_stop_after_previous_click() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![
        Some((100, 100)),
        Some((102, 100)),
        Some((102, 100)),
        Some((102, 100)),
        Some((104, 100)),
        Some((106, 100)),
        Some((106, 100)),
        Some((106, 100)),
        Some((106, 100)),
        Some((106, 100)),
    ]);
    let dialog_step = Step {
        id: "step-ui".into(),
        name: "点击弹窗按钮".into(),
        is_ui_operation: true,
        screen_point: Some(Point { x: 900, y: 300 }),
        coordinate: Some(Point { x: 110, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 106, 100), dialog_step],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Right(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(106, 100)
        ))]
    );
    assert_eq!(
        executor.tick(TRANSFER_MOVE_INTERVAL_MS, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().len(),
        1,
        "移动后未确认停稳前不应执行第一步点击动作"
    );
    let action_at = TRANSFER_MOVE_INTERVAL_MS + TRANSFER_SETTLE_POLL_MS;
    assert_eq!(
        executor.tick(action_at, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Right(screen_for(
                MapPoint::new(100, 100),
                MapPoint::new(106, 100)
            )),
            InputCall::Left(screen_for(
                MapPoint::new(102, 100),
                MapPoint::new(106, 100)
            )),
        ],
        "人物停稳后应立即执行第一步点击动作，完成后等待人物停稳再执行下一步 UI 点击"
    );

    let first_poll = action_at + TRANSFER_MOVE_INTERVAL_MS;
    for now in [first_poll, first_poll + TRANSFER_SETTLE_POLL_MS] {
        assert_eq!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::Running
        );
    }
    let same_since = first_poll + TRANSFER_SETTLE_POLL_MS;
    let confirm_polls = (ACTION_STOP_CONFIRM_MS + TRANSFER_SETTLE_POLL_MS - 1)
        / TRANSFER_SETTLE_POLL_MS;
    for poll in 1..confirm_polls {
        assert_eq!(
            executor.tick(
                same_since + i64::from(poll) * TRANSFER_SETTLE_POLL_MS,
                noexcept()
            ),
            shotspace_lib::runtime::ExecutorTick::Running
        );
        assert_eq!(input.calls().len(), 2, "人物仍在移动时不应点击弹窗按钮");
    }
    let ready_at = same_since + confirm_polls * TRANSFER_SETTLE_POLL_MS;
    assert_eq!(
        executor.tick(ready_at, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls().last(),
        Some(&InputCall::Left(ScreenPoint::new(900, 300))),
        "人物停稳后才执行下一步固定屏幕点击"
    );
}

#[derive(Clone)]
struct RecoverySnapshot {
    players: Arc<Mutex<VecDeque<Option<(u32, u32)>>>>,
    map_name: String,
}

impl SnapshotRecognizer for RecoverySnapshot {
    fn snapshot(
        &self,
        _plan: &Plan,
        _template_id: &TemplateId,
        items: &[RecognitionItemId],
        window_fingerprint: &str,
        _window_handle: &str,
        history: &mut RecognitionHistory,
        now_ms: i64,
    ) -> Snapshot {
        let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
        if items.contains(&RecognitionItemId::CurrentMap) {
            let map = RecognitionResult::Text {
                value: self.map_name.clone(),
            };
            snapshot.insert(RecognitionItemId::CurrentMap, map.clone());
            let _ = history.resolve(RecognitionItemId::CurrentMap, Some(map), Default::default());
        }
        if items.contains(&RecognitionItemId::CharacterPosition) {
            let next = self.players.lock().expect("锁可用").pop_front().flatten();
            if let Some((x, y)) = next {
                let value = RecognitionResult::Text {
                    value: format!("{x}:{y}"),
                };
                snapshot.insert(RecognitionItemId::CharacterPosition, value.clone());
                let _ = history.resolve(
                    RecognitionItemId::CharacterPosition,
                    Some(value),
                    Default::default(),
                );
            }
        }
        let _ = _window_handle;
        snapshot
    }
}

#[test]
fn recovery_retries_character_position_before_random_movement() {
    let input = RecordingInput::new();
    // 第一次完整快照缺少人物坐标；随后单点重试识别到实际位置 (24,30)。
    let snapshot = RecoverySnapshot {
        players: Arc::new(Mutex::new(
            vec![None, Some((24, 30)), Some((24, 30))]
                .into_iter()
                .collect(),
        )),
        map_name: "魔灵大陆".into(),
    };
    let services = Arc::new(ExecutionServices::new(input.clone(), snapshot, 5_000));
    let mut plan = plan_with(vec![route(
        "r1",
        vec![Stage {
            id: "s1".into(),
            name: "新环节".into(),
            kind: StageKind::Transfer,
            map_name: "魔灵大陆".into(),
            template_id: None,
            steps: vec![coordinate_step("step-1", 26, 32)],
        }],
    )]);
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
    let checkpoint = RuntimeCheckpoint {
        plan_id: "p1".into(),
        route_id: "r1".into(),
        stage_id: "s1".into(),
        step_index: 0,
        round: 47,
        saved_at: 100,
    };
    let mut executor = InstanceExecutor::new_with_checkpoint(
        InstanceConfig {
            instance_id: InstanceId::from("i-1"),
            plan: Arc::new(plan),
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            view: WindowView {
                width: 1024,
                height: 768,
                origin_x: 0,
                origin_y: 0,
            },
            seed: 42,
        },
        services,
        Some(checkpoint),
    )
    .expect("编译方案");

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 47,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(24, 30),
            MapPoint::new(26, 32)
        ))],
        "恢复后人物坐标识别缺失时应先重新识别，而不是直接随机移动"
    );
    let events = executor.take_events();
    assert!(
        !events.iter().any(|event| matches!(
            &event.kind,
            RuntimeEventKind::Log { message, .. } if message.contains("随机移动")
        )),
        "识别到人物坐标后不应触发随机移动：{events:?}"
    );
}

#[test]
fn transfer_stage_marks_fixed_target_when_within_four_tiles() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100))]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![coordinate_step("step-1", 104, 100)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(104, 100)
        ))]
    );
    assert_eq!(
        input.targets(),
        vec![screen_for(MapPoint::new(100, 100), MapPoint::new(104, 100))],
        "距离进入 4 格后执行目标点击时也应标出目标位置"
    );
}

#[test]
fn next_step_refreshes_snapshot_after_previous_click_settles() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 16]);
    let fixed_click = |id: &str, x: i32| Step {
        id: id.into(),
        name: id.into(),
        is_ui_operation: true,
        screen_point: Some(Point {
            x: x as u32,
            y: 300,
        }),
        coordinate: Some(Point { x: 100, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![fixed_click("step-1", 900), fixed_click("step-2", 910)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot.clone());

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let full_recognitions = || -> Vec<(i64, Vec<RecognitionItemId>)> {
        snapshot
            .calls()
            .into_iter()
            .filter(|(_, items)| items.len() > 1)
            .collect()
    };
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(ScreenPoint::new(900, 300))],
        "第一步点击已完成"
    );

    for now in [240, 420, 600, 780] {
        assert_eq!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::Running
        );
        assert_eq!(input.calls().len(), 1, "人物未停稳前不应执行下一步点击");
    }

    assert_eq!(
        executor.tick(960, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    let recognitions = full_recognitions();
    assert_eq!(
        recognitions.last().expect("停稳后应有重新识别").0,
        960,
        "人物停稳确认完成后必须重新识别最新画面，再执行下一步"
    );
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Left(ScreenPoint::new(900, 300)),
            InputCall::Left(ScreenPoint::new(910, 300)),
        ]
    );
}

#[test]
fn click_triggered_map_change_resyncs_position_after_teleport() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100)), Some((100, 100))];
    players.extend(vec![Some((10, 10)); 12]);
    let snapshot = ScriptedSnapshot::new(players);
    let ui_click = Step {
        id: "step-teleport".into(),
        name: "点击传送弹窗".into(),
        is_ui_operation: true,
        screen_point: Some(Point { x: 900, y: 300 }),
        coordinate: Some(Point { x: 100, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![ui_click, coordinate_step("step-2", 12, 10)],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    let mut now = 0;
    let mut completed = false;
    while now < 3_000 {
        now += 50;
        match executor.tick(now, noexcept()) {
            shotspace_lib::runtime::ExecutorTick::RoundCompleted { .. } => {
                completed = true;
                break;
            }
            _ => {}
        }
    }
    assert!(
        completed,
        "点击传送后应在新地图位置重新识别并继续执行下一步，而不是沿用旧地图坐标或等待超时"
    );
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Left(ScreenPoint::new(900, 300)),
            InputCall::Left(screen_for(MapPoint::new(10, 10), MapPoint::new(12, 10))),
        ],
        "新地图人物位置 (10,10) 应被接受并用于点击目标 (12,10)"
    );
}

#[test]
fn interaction_step_before_popup_uses_unified_four_tile_approach_distance() {
    let input = RecordingInput::new();
    let mut players = vec![Some((100, 100))];
    players.extend(vec![Some((102, 100)); 8]);
    let snapshot = ScriptedSnapshot::new(players);
    let interaction_step = Step {
        id: "step-portal".into(),
        name: "点击传送阵".into(),
        is_ui_operation: false,
        screen_point: Some(Point { x: 600, y: 302 }),
        coordinate: Some(Point { x: 104, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let popup_step = Step {
        id: "step-popup".into(),
        name: "点击弹窗".into(),
        is_ui_operation: true,
        screen_point: Some(Point { x: 800, y: 200 }),
        coordinate: Some(Point { x: 100, y: 100 }),
        delay_ms: None,
        input: None,
    };
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Transfer,
            vec![interaction_step, popup_step],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot);

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    let calls = input.calls();
    assert_eq!(
        calls.first(),
        Some(&InputCall::Left(ScreenPoint::new(744, 302))),
        "交互步骤与普通步骤统一使用 4 格接近距离，已在 4 格内时直接以录制精确屏幕偏移点击"
    );
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, InputCall::Right(_) | InputCall::Move(_))),
        "统一 4 格接近距离后不应再为交互步骤触发额外靠近移动：{calls:?}"
    );
}

#[test]
fn auto_grind_detection_does_not_block_transfer_to_target_map() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::in_auto_grind(vec![Some((100, 100)); 10]);
    let mut entry = stage(
        "entry",
        StageKind::Transfer,
        vec![coordinate_step("move", 101, 100)],
    );
    entry.map_name = "起点地图".into();
    let mut final_ui_step = coordinate_step("grind", 102, 100);
    final_ui_step.is_ui_operation = true;
    let mut target = stage("target", StageKind::Transfer, vec![final_ui_step]);
    target.map_name = "目标地图".into();
    snapshot.set_map("起点地图");
    let plan = plan_with(vec![route("r1", vec![entry, target])]);
    let mut executor = executor_with(plan, &input, snapshot);

    let _ = executor.tick(0, noexcept());
    assert_eq!(
        input.calls().first(),
        Some(&InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(101, 100)
        ))),
        "起点地图识别到挂机图标时，仍应执行进图路线第一步"
    );
}

#[test]
fn auto_grinding_skips_all_game_operations_until_disabled() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::in_auto_grind(vec![Some((100, 100)); 10]);
    let mut grind_stage = stage(
        "s1",
        StageKind::Grind,
        vec![coordinate_step("step-1", 101, 100)],
    );
    grind_stage.map_name = "测试地图".into();
    let plan = plan_with(vec![route("r1", vec![grind_stage])]);
    let mut executor = executor_with(plan, &input, snapshot.clone());

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert!(
        input.calls().is_empty(),
        "快照确认识别到自动挂机为真后，不应执行寻路或点击等操作"
    );
    assert_eq!(
        executor.tick(100, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert!(input.calls().is_empty());
    let events = executor.take_events();
    assert!(!events.iter().any(|event| matches!(
        event.kind,
        RuntimeEventKind::StepSucceeded { .. } | RuntimeEventKind::RoundSettled { .. }
    )));

    snapshot.set_auto_grind(false);
    executor.refresh_hud_snapshot(200);
    assert_eq!(
        executor.tick(200, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(screen_for(
            MapPoint::new(100, 100),
            MapPoint::new(101, 100)
        ))],
        "自动挂机结束后应恢复按当前步骤执行操作"
    );
}

#[test]
fn auto_grinding_confirmed_mid_round_freezes_steps_until_disabled() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 10]);
    let plan = plan_with(vec![route(
        "r1",
        vec![stage(
            "s1",
            StageKind::Grind,
            vec![
                Step {
                    id: "st1".into(),
                    name: "st1".into(),
                    is_ui_operation: false,
                    screen_point: None,
                    coordinate: None,
                    delay_ms: Some(500),
                    input: Some(vec![
                        InputEvent::Key {
                            key: "F2".into(),
                            pressed: true,
                        },
                        InputEvent::Key {
                            key: "F2".into(),
                            pressed: false,
                        },
                    ]),
                },
                Step {
                    id: "st2".into(),
                    name: "st2".into(),
                    is_ui_operation: false,
                    screen_point: None,
                    coordinate: None,
                    delay_ms: None,
                    input: Some(vec![
                        InputEvent::Key {
                            key: "F3".into(),
                            pressed: true,
                        },
                        InputEvent::Key {
                            key: "F3".into(),
                            pressed: false,
                        },
                    ]),
                },
            ],
        )],
    )]);
    let mut executor = executor_with(plan, &input, snapshot.clone());

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(input.calls().len(), 2, "第一步已执行");
    snapshot.set_auto_grind(true);
    executor.refresh_hud_snapshot(100);
    assert_eq!(
        executor.tick(100, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        executor.tick(600, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls().len(),
        2,
        "自动挂机确认期间不应继续执行后续键鼠操作或推进步骤"
    );

    snapshot.set_auto_grind(false);
    executor.refresh_hud_snapshot(700);
    assert_eq!(
        executor.tick(700, noexcept()),
        shotspace_lib::runtime::ExecutorTick::RoundCompleted {
            route_id: "r1".into(),
            round: 1,
        }
    );
    let calls = input.calls();
    assert_eq!(calls.len(), 4);
    assert!(matches!(&calls[2], InputCall::Key(key, true) if key == "F3"));
}

#[test]
fn stage_waits_for_map_transition_after_click_before_pathfinding() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 40]);
    snapshot.set_map("盟重省");
    let plan = plan_with(vec![route(
        "r1",
        vec![
            stage_on_map_with_steps(
                "s1",
                "盟重省传送",
                "盟重省",
                vec![Step {
                    id: "step-ui".into(),
                    name: "点击弹窗".into(),
                    is_ui_operation: true,
                    screen_point: Some(Point { x: 900, y: 300 }),
                    coordinate: Some(Point { x: 100, y: 100 }),
                    delay_ms: None,
                    input: None,
                }],
            ),
            stage_on_map_with_steps(
                "s2",
                "魔灵大陆",
                "魔灵大陆",
                vec![coordinate_step("step-target", 104, 100)],
            ),
        ],
    )]);
    let mut executor = executor_with(plan, &input, snapshot.clone());

    assert_eq!(
        executor.tick(0, noexcept()),
        shotspace_lib::runtime::ExecutorTick::Running
    );
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(ScreenPoint::new(900, 300))],
        "第一步固定屏幕点击已完成"
    );
    let mut now = 0;
    let mut completed = false;
    while now < 1_000 {
        now += 50;
        if matches!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::RoundCompleted { .. }
        ) {
            completed = true;
            break;
        }
    }
    assert!(!completed);
    assert_eq!(
        input.calls(),
        vec![InputCall::Left(ScreenPoint::new(900, 300))],
        "等待人物停稳后地图仍为盟重省时，不应在旧地图上继续执行魔灵大陆步骤的寻路/点击"
    );

    snapshot.set_map("魔灵大陆");
    while now < 4_000 && !completed {
        now += 50;
        if matches!(
            executor.tick(now, noexcept()),
            shotspace_lib::runtime::ExecutorTick::RoundCompleted { .. }
        ) {
            completed = true;
        }
    }
    assert!(completed, "地图切换为魔灵大陆后应继续执行下一步骤");
    assert_eq!(
        input.calls(),
        vec![
            InputCall::Left(ScreenPoint::new(900, 300)),
            InputCall::Left(screen_for(MapPoint::new(100, 100), MapPoint::new(104, 100))),
        ],
        "应等地图真正切换后在新地图上执行步骤目标点击"
    );
}

#[test]
fn coordinate_step_does_not_pathfind_on_a_different_map() {
    let input = RecordingInput::new();
    let snapshot = ScriptedSnapshot::new(vec![Some((100, 100)); 40]);
    snapshot.set_map("盟重省");
    let mut plan = plan_with(vec![route(
        "r1",
        vec![stage_on_map_with_steps(
            "s1",
            "目标地图",
            "魔灵大陆",
            vec![coordinate_step("step-target", 104, 100)],
        )],
    )]);
    plan.map_templates[0].recognition_items.push(RecognitionItemConfig {
        item: RecognitionItemId::CurrentMap,
        config: RecognitionConfig::Text(TextRecognition {
            roi: Rect { x: 0, y: 0, width: 10, height: 10 },
            parse: TextParseRule::Whole { trim: true, strip_wrapper: None, max_chars: None },
        }),
        fallback: FailureFallback::default(),
    });
    let mut executor = executor_with(plan, &input, snapshot.clone());
    for now in (0..1_500).step_by(50) {
        executor.tick(now, noexcept());
    }
    assert!(input.calls().is_empty(), "地图未确认时不得按坐标寻路或点击");

    snapshot.set_map("魔灵大陆");
    for now in (1_500..4_000).step_by(50) {
        executor.tick(now, noexcept());
        if !input.calls().is_empty() {
            break;
        }
    }
    assert_eq!(input.calls().len(), 1, "切换到目标地图后恢复坐标步骤");
}
