//! 运行态模型：服务 / 实例状态机、检查点与状态快照。
//!
//! 本模块只定义数据与状态迁移规则；窗口扫描、前台租约、识别与执行由后续运行时模块实现。

mod adapters;
mod behavior;
mod checkpoint;
mod clock;
mod command;
mod debug_overlay;
mod driver;
mod elevation;
mod error;
mod event;
mod executor;
mod executor_actor;
mod guard;
mod instance;
mod lease;
mod logging;
mod map_name;
mod manager;
mod recognition;
mod recognition_jobs;
mod recognizer;
mod scanner;
mod scheduler;
mod service;
mod state;
mod world;
#[cfg(target_os = "windows")]
mod windows_input;

pub use adapters::*;
pub use behavior::*;
pub use checkpoint::*;
pub use clock::*;
pub use command::*;
pub use debug_overlay::*;
pub use driver::*;
pub use elevation::*;
pub use error::RuntimeError;
pub use event::*;
pub use executor::*;
pub use guard::*;
pub use instance::*;
pub use lease::*;
pub use manager::*;
pub use recognition::*;
pub use recognition_jobs::*;
pub use recognizer::*;
pub use scanner::*;
pub use scheduler::*;
pub use service::{RUNTIME_STATUS_EVENT, SharedRuntime, start_runtime};
pub use state::*;
pub use world::*;

/// 运行时管理器：总开关、生命周期与实例集合。
///
/// 本阶段只管理状态与实例集合；窗口扫描、前台租约、识别与执行由后续模块接入。
#[derive(Debug, Clone, PartialEq)]
pub struct AppRuntime {
    master_switch: bool,
    state: RuntimeState,
    instances: Vec<Instance>,
}

impl AppRuntime {
    /// 构造运行时；总开关由持久化配置传入。
    pub fn new(master_switch: bool) -> Self {
        Self {
            master_switch,
            state: RuntimeState::Stopped,
            instances: Vec::new(),
        }
    }

    /// 总开关。
    pub fn master_switch(&self) -> bool {
        self.master_switch
    }

    /// 当前运行时状态。
    pub fn state(&self) -> RuntimeState {
        self.state
    }

    /// 当前实例列表。
    pub fn instances(&self) -> &[Instance] {
        &self.instances
    }

    /// 给 UI 的状态快照。
    pub fn status(&self) -> RuntimeStatus {
        RuntimeStatus::new(self.master_switch, self.state, &self.instances)
    }

    /// 设置总开关；开 = 启动，关 = 停止。
    pub fn set_master_switch(&mut self, on: bool) -> Result<(), RuntimeError> {
        self.master_switch = on;
        if on { self.start() } else { self.stop() }
    }

    /// 启动服务。
    pub fn start(&mut self) -> Result<(), RuntimeError> {
        if !self.master_switch {
            return Err(RuntimeError::MasterSwitchOff);
        }

        match self.state {
            RuntimeState::Running | RuntimeState::Starting => Ok(()),
            RuntimeState::Stopped | RuntimeState::Error => {
                self.state.transition_to(RuntimeState::Starting)?;
                self.state.transition_to(RuntimeState::Running)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Running,
            }),
        }
    }

    /// 暂停服务。
    pub fn pause(&mut self) -> Result<(), RuntimeError> {
        match self.state {
            RuntimeState::Paused | RuntimeState::Pausing => Ok(()),
            RuntimeState::Running => {
                self.state.transition_to(RuntimeState::Pausing)?;
                self.state.transition_to(RuntimeState::Paused)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Paused,
            }),
        }
    }

    /// 恢复服务。
    pub fn resume(&mut self) -> Result<(), RuntimeError> {
        match self.state {
            RuntimeState::Paused => {
                self.state.transition_to(RuntimeState::Running)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Running,
            }),
        }
    }

    /// 停止服务。
    pub fn stop(&mut self) -> Result<(), RuntimeError> {
        match self.state {
            RuntimeState::Stopped => Ok(()),
            RuntimeState::Running | RuntimeState::Paused => {
                self.state.transition_to(RuntimeState::Stopping)?;
                self.state.transition_to(RuntimeState::Stopped)?;
                Ok(())
            }
            RuntimeState::Error => {
                self.state.transition_to(RuntimeState::Stopped)?;
                Ok(())
            }
            from => Err(RuntimeError::InvalidRuntimeTransition {
                from,
                to: RuntimeState::Stopped,
            }),
        }
    }

    /// 加入一个实例。
    pub fn add_instance(&mut self, instance: Instance) {
        self.instances.push(instance);
    }

    /// 按 ID 移除实例。
    pub fn remove_instance(&mut self, id: &InstanceId) -> Option<Instance> {
        let index = self
            .instances
            .iter()
            .position(|instance| &instance.id == id)?;
        Some(self.instances.remove(index))
    }

    /// 按 ID 查找实例。
    pub fn instance(&self, id: &InstanceId) -> Option<&Instance> {
        self.instances.iter().find(|instance| &instance.id == id)
    }

    /// 按 ID 查找可变实例。
    pub fn instance_mut(&mut self, id: &InstanceId) -> Option<&mut Instance> {
        self.instances
            .iter_mut()
            .find(|instance| &instance.id == id)
    }

    /// 冻结指定实例。
    pub fn freeze_instance(&mut self, id: &InstanceId) -> Result<(), RuntimeError> {
        self.instance_mut(id)
            .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?
            .freeze()
    }

    /// 解冻指定实例。
    pub fn unfreeze_instance(&mut self, id: &InstanceId) -> Result<(), RuntimeError> {
        self.instance_mut(id)
            .ok_or_else(|| RuntimeError::InstanceNotFound(id.clone()))?
            .unfreeze()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{ExhaustedFallback, FailureFallback, RecognitionItemId};

    #[test]
    fn runtime_state_allows_the_lifecycle() {
        use RuntimeState::*;
        assert!(Stopped.can_transition_to(Starting));
        assert!(Starting.can_transition_to(Running));
        assert!(Running.can_transition_to(Pausing));
        assert!(Pausing.can_transition_to(Paused));
        assert!(Paused.can_transition_to(Running));
        assert!(Running.can_transition_to(Stopping));
        assert!(Stopping.can_transition_to(Stopped));
        assert!(Running.can_transition_to(Error));
        assert!(Error.can_transition_to(Stopped));
    }

    #[test]
    fn runtime_state_rejects_invalid_transitions() {
        use RuntimeState::*;
        assert!(!Stopped.can_transition_to(Running));
        assert!(!Running.can_transition_to(Starting));
        assert!(!Paused.can_transition_to(Pausing));

        let mut state = Stopped;
        assert!(matches!(
            state.transition_to(Running),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));
        assert_eq!(state, Stopped);

        state.transition_to(Starting).expect("合法迁移");
        assert_eq!(state, Starting);
    }

    #[test]
    fn instance_state_allows_freeze_and_resume() {
        use InstanceState::*;
        assert!(Idle.can_transition_to(Starting));
        assert!(Starting.can_transition_to(Running));
        assert!(Running.can_transition_to(Frozen));
        assert!(Frozen.can_transition_to(Running));
        assert!(Running.can_transition_to(Stopping));
        assert!(Stopping.can_transition_to(Idle));
        assert!(Running.can_transition_to(Abnormal));
        assert!(Abnormal.can_transition_to(Starting));
    }

    #[test]
    fn instance_state_rejects_invalid_transitions() {
        use InstanceState::*;
        assert!(!Idle.can_transition_to(Running));
        assert!(!Frozen.can_transition_to(Abnormal));

        let mut state = Idle;
        assert!(matches!(
            state.transition_to(Running),
            Err(RuntimeError::InvalidInstanceState { .. })
        ));
        assert_eq!(state, Idle);
    }

    #[test]
    fn instance_freeze_and_unfreeze_keep_state_in_sync() {
        let mut instance = Instance::new("i-1", "game.exe|Mir2|0729", "plan-1");
        instance.state = InstanceState::Running;

        instance.freeze().expect("运行中可冻结");
        assert!(instance.frozen);
        assert_eq!(instance.state, InstanceState::Frozen);

        instance.unfreeze().expect("冻结可解冻");
        assert!(!instance.frozen);
        assert_eq!(instance.state, InstanceState::Running);
    }

    #[test]
    fn freezing_an_idle_instance_is_rejected() {
        let mut instance = Instance::new("i-1", "fp", "plan-1");
        assert!(matches!(
            instance.freeze(),
            Err(RuntimeError::InvalidInstanceState { .. })
        ));
        assert!(!instance.frozen);
    }

    #[test]
    fn checkpoint_roundtrips_through_camel_case_json() {
        let checkpoint = RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: "s1".into(),
            step_index: 3,
            round: 2,
            saved_at: 1_700_000_000_000,
        };
        let json = serde_json::to_value(&checkpoint).expect("序列化");
        assert_eq!(json["planId"], "p1");
        assert_eq!(json["stepIndex"], 3);

        let decoded: RuntimeCheckpoint = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, checkpoint);
    }

    #[test]
    fn checkpoint_key_is_hashable_and_serializable() {
        use std::collections::HashSet;

        let key = CheckpointKey {
            fingerprint: "fp".into(),
            plan_id: "p1".into(),
        };
        let mut keys = HashSet::new();
        keys.insert(key.clone());
        assert!(keys.contains(&key));

        let json = serde_json::to_value(&key).expect("序列化");
        assert_eq!(json["planId"], "p1");
    }

    #[test]
    fn runtime_status_serializes_camel_case() {
        let mut instance = Instance::new("i-1", "fp", "p1");
        instance.state = InstanceState::Running;
        let status = RuntimeStatus::new(true, RuntimeState::Running, &[instance]);

        let json = serde_json::to_value(&status).expect("序列化");
        assert_eq!(json["masterSwitch"], true);
        assert_eq!(json["state"], "running");
        assert_eq!(json["instances"][0]["planId"], "p1");
    }

    #[test]
    fn boolean_outcome_has_three_values() {
        assert_ne!(BooleanOutcome::True, BooleanOutcome::False);
        assert_ne!(BooleanOutcome::False, BooleanOutcome::Unknown);

        let json = serde_json::to_value(BooleanOutcome::Unknown).expect("序列化");
        assert_eq!(json, "unknown");
    }

    #[test]
    fn runtime_requires_master_switch_to_start() {
        let mut runtime = AppRuntime::new(false);
        assert!(matches!(
            runtime.start(),
            Err(RuntimeError::MasterSwitchOff)
        ));
        assert_eq!(runtime.state(), RuntimeState::Stopped);

        runtime.set_master_switch(true).expect("开启总开关");
        assert!(runtime.master_switch());
        assert_eq!(runtime.state(), RuntimeState::Running);
    }

    #[test]
    fn master_switch_stops_and_restarts() {
        let mut runtime = AppRuntime::new(false);
        runtime.set_master_switch(true).expect("启动");
        assert_eq!(runtime.state(), RuntimeState::Running);

        runtime.set_master_switch(false).expect("停止");
        assert!(!runtime.master_switch());
        assert_eq!(runtime.state(), RuntimeState::Stopped);

        runtime.set_master_switch(true).expect("重新启动");
        assert_eq!(runtime.state(), RuntimeState::Running);
    }

    #[test]
    fn runtime_pause_resume_and_stop() {
        let mut runtime = AppRuntime::new(true);
        runtime.start().expect("启动");
        runtime.pause().expect("暂停");
        assert_eq!(runtime.state(), RuntimeState::Paused);

        runtime.resume().expect("恢复");
        assert_eq!(runtime.state(), RuntimeState::Running);

        runtime.stop().expect("停止");
        assert_eq!(runtime.state(), RuntimeState::Stopped);
    }

    #[test]
    fn runtime_rejects_invalid_lifecycle_calls() {
        let mut runtime = AppRuntime::new(true);
        assert!(matches!(
            runtime.pause(),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));

        runtime.start().expect("启动");
        assert!(matches!(
            runtime.resume(),
            Err(RuntimeError::InvalidRuntimeTransition { .. })
        ));
    }

    #[test]
    fn instance_freeze_is_isolated() {
        let mut runtime = AppRuntime::new(true);
        let mut first = Instance::new("i-1", "fp1", "p1");
        first.state = InstanceState::Running;
        let mut second = Instance::new("i-2", "fp2", "p1");
        second.state = InstanceState::Running;
        runtime.add_instance(first);
        runtime.add_instance(second);

        runtime
            .freeze_instance(&InstanceId::from("i-1"))
            .expect("冻结第一个实例");

        let first = runtime.instance(&InstanceId::from("i-1")).expect("实例 1");
        assert!(first.frozen);
        assert_eq!(first.state, InstanceState::Frozen);

        let second = runtime.instance(&InstanceId::from("i-2")).expect("实例 2");
        assert!(!second.frozen);
        assert_eq!(second.state, InstanceState::Running);
    }

    #[test]
    fn freezing_unknown_instance_reports_not_found() {
        let mut runtime = AppRuntime::new(false);
        assert!(matches!(
            runtime.freeze_instance(&InstanceId::from("missing")),
            Err(RuntimeError::InstanceNotFound(_))
        ));
    }

    #[test]
    fn runtime_status_reflects_master_switch_and_instances() {
        let mut runtime = AppRuntime::new(true);
        runtime.start().expect("启动");
        let mut instance = Instance::new("i-1", "fp", "p1");
        instance.state = InstanceState::Running;
        runtime.add_instance(instance);

        let status = runtime.status();
        assert!(status.master_switch);
        assert_eq!(status.state, RuntimeState::Running);
        assert_eq!(status.instances.len(), 1);
        assert_eq!(status.instances[0].id.as_str(), "i-1");
    }

    #[test]
    fn lease_expires_at_the_deadline() {
        let lease = ForegroundLease::new("i-1", 1_000, 500).expect("合法租约");
        assert!(!lease.is_expired(1_499));
        assert_eq!(lease.remaining_ms(1_499), 1);
        assert!(lease.is_expired(1_500));
        assert_eq!(lease.remaining_ms(1_500), 0);
    }

    #[test]
    fn lease_rejects_non_positive_duration() {
        assert!(matches!(
            ForegroundLease::new("i-1", 0, 0),
            Err(RuntimeError::InvalidLeaseDuration)
        ));
        assert!(matches!(
            ForegroundLease::new("i-1", 0, -1),
            Err(RuntimeError::InvalidLeaseDuration)
        ));
    }

    #[test]
    fn watchdog_grants_one_lease_at_a_time() {
        let mut watchdog = LeaseWatchdog::new();
        let lease = ForegroundLease::new("i-1", 0, 100).expect("合法租约");
        watchdog.grant(lease.clone()).expect("授予");
        assert_eq!(watchdog.active(), Some(&lease));

        assert!(matches!(
            watchdog.grant(ForegroundLease::new("i-2", 0, 100).expect("合法租约")),
            Err(RuntimeError::LeaseAlreadyHeld)
        ));

        assert_eq!(watchdog.release(), Some(lease));
        assert!(watchdog.active().is_none());
    }

    #[test]
    fn watchdog_expires_stale_lease() {
        let mut watchdog = LeaseWatchdog::new();
        let lease = ForegroundLease::new("i-1", 1_000, 500).expect("合法租约");
        watchdog.grant(lease.clone()).expect("授予");

        assert!(watchdog.expire(1_499).is_none());
        assert_eq!(watchdog.expire(1_500), Some(lease));
        assert!(watchdog.active().is_none());
    }

    #[test]
    fn lease_roundtrips_through_camel_case_json() {
        let lease = ForegroundLease::new("i-1", 1_000, 500).expect("合法租约");
        let json = serde_json::to_value(&lease).expect("序列化");
        assert_eq!(json["instanceId"], "i-1");
        assert_eq!(json["expiresAtMs"], 1_500);

        let decoded: ForegroundLease = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, lease);
    }

    #[test]
    fn snapshot_stores_and_retrieves_recognition_results() {
        let mut snapshot = Snapshot::new("fp", 1_000);
        snapshot.insert(
            RecognitionItemId::CurrentMap,
            RecognitionResult::Text {
                value: "元素王座".into(),
            },
        );
        snapshot.insert(
            RecognitionItemId::Hp,
            RecognitionResult::Number { value: 123.0 },
        );
        snapshot.insert(
            RecognitionItemId::IsDead,
            RecognitionResult::Boolean {
                value: BooleanOutcome::Unknown,
            },
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "元素王座".into()
            })
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 123.0 })
        );
    }

    #[test]
    fn snapshot_reports_missing_required_items() {
        let mut snapshot = Snapshot::new("fp", 0);
        assert_eq!(snapshot.missing_required().len(), 4);
        assert!(!snapshot.is_complete());

        for item in [
            RecognitionItemId::CurrentMap,
            RecognitionItemId::CharacterPosition,
            RecognitionItemId::AutoGrind,
            RecognitionItemId::AutoLoot,
        ] {
            snapshot.insert(item, RecognitionResult::Unknown);
        }

        assert!(snapshot.missing_required().is_empty());
        assert!(snapshot.is_complete());
    }

    #[test]
    fn snapshot_roundtrips_through_camel_case_json() {
        let mut snapshot = Snapshot::new("fp", 1_000);
        snapshot.insert(
            RecognitionItemId::CurrentMap,
            RecognitionResult::Text {
                value: "元素王座".into(),
            },
        );
        snapshot.insert(
            RecognitionItemId::Hp,
            RecognitionResult::Number { value: 123.0 },
        );

        let json = serde_json::to_value(&snapshot).expect("序列化");
        assert_eq!(json["windowFingerprint"], "fp");
        assert_eq!(json["capturedAtMs"], 1_000);
        assert_eq!(json["values"]["currentMap"]["kind"], "text");

        let decoded: Snapshot = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, snapshot);
    }

    #[test]
    fn recognition_result_variants_serialize() {
        let number = serde_json::to_value(RecognitionResult::Number { value: 1.5 }).expect("数值");
        assert_eq!(number["kind"], "number");
        assert_eq!(number["value"], 1.5);

        let text =
            serde_json::to_value(RecognitionResult::Text { value: "a".into() }).expect("文本");
        assert_eq!(text["kind"], "text");

        let boolean = serde_json::to_value(RecognitionResult::Boolean {
            value: BooleanOutcome::Unknown,
        })
        .expect("布尔");
        assert_eq!(boolean["kind"], "boolean");
        assert_eq!(boolean["value"], "unknown");

        let unknown = serde_json::to_value(RecognitionResult::Unknown).expect("未知");
        assert_eq!(unknown["kind"], "unknown");
    }

    #[test]
    fn runtime_event_serializes_with_optional_instance() {
        let event = RuntimeEvent::new(
            1_000,
            Some(InstanceId::from("i-1")),
            RuntimeEventKind::StepSucceeded {
                stage_id: "s1".into(),
                step_index: 2,
            },
        );
        let json = serde_json::to_value(&event).expect("序列化");
        assert_eq!(json["atMs"], 1_000);
        assert_eq!(json["instanceId"], "i-1");
        assert_eq!(json["kind"]["type"], "stepSucceeded");
        assert_eq!(json["kind"]["stepIndex"], 2);

        let decoded: RuntimeEvent = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, event);
    }

    #[test]
    fn service_event_omits_instance_id() {
        let event = RuntimeEvent::new(
            0,
            None,
            RuntimeEventKind::ServiceStateChanged {
                from: RuntimeState::Stopped,
                to: RuntimeState::Starting,
            },
        );
        let json = serde_json::to_value(&event).expect("序列化");
        assert!(json.get("instanceId").is_none());
        assert_eq!(json["kind"]["type"], "serviceStateChanged");
        assert_eq!(json["kind"]["from"], "stopped");
        assert_eq!(json["kind"]["to"], "starting");
    }

    #[test]
    fn event_buffer_keeps_only_latest_events() {
        let mut buffer = EventBuffer::new(2);
        assert!(
            buffer
                .push(RuntimeEvent::new(
                    1,
                    None,
                    RuntimeEventKind::Notification {
                        level: EventLevel::Info,
                        message: "a".into(),
                    },
                ))
                .is_none()
        );
        assert!(
            buffer
                .push(RuntimeEvent::new(
                    2,
                    None,
                    RuntimeEventKind::Notification {
                        level: EventLevel::Info,
                        message: "b".into(),
                    },
                ))
                .is_none()
        );
        assert_eq!(buffer.len(), 2);

        let dropped = buffer.push(RuntimeEvent::new(
            3,
            None,
            RuntimeEventKind::Notification {
                level: EventLevel::Info,
                message: "c".into(),
            },
        ));
        assert!(dropped.is_some());
        assert_eq!(buffer.len(), 2);

        let messages: Vec<&str> = buffer
            .recent()
            .map(|event| match &event.kind {
                RuntimeEventKind::Notification { message, .. } => message.as_str(),
                _ => "",
            })
            .collect();
        assert_eq!(messages, vec!["b", "c"]);
    }

    #[test]
    fn event_buffer_default_capacity_is_fifty() {
        assert_eq!(EventBuffer::default().capacity(), 50);
        assert!(EventBuffer::default().is_empty());
    }

    #[test]
    fn zero_capacity_is_clamped_to_one() {
        assert_eq!(EventBuffer::new(0).capacity(), 1);
    }

    #[test]
    fn recognition_history_records_valid_values() {
        let mut history = RecognitionHistory::default();
        let value = RecognitionResult::Number { value: 123.0 };

        assert_eq!(
            history.resolve(
                RecognitionItemId::Hp,
                Some(value.clone()),
                FailureFallback::default()
            ),
            value
        );
        assert_eq!(history.last_valid(RecognitionItemId::Hp), Some(&value));
    }

    #[test]
    fn failed_recognition_defaults_to_unknown() {
        let mut history = RecognitionHistory::default();

        assert_eq!(
            history.resolve(RecognitionItemId::Hp, None, FailureFallback::default()),
            RecognitionResult::Unknown
        );
        assert_eq!(history.last_valid(RecognitionItemId::Hp), None);
    }

    #[test]
    fn failed_recognition_reuses_the_last_valid_value_when_configured() {
        let mut history = RecognitionHistory::default();
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        history.resolve(
            RecognitionItemId::Hp,
            Some(RecognitionResult::Number { value: 100.0 }),
            fallback,
        );

        assert_eq!(
            history.resolve(RecognitionItemId::Hp, None, fallback),
            RecognitionResult::Number { value: 100.0 }
        );
    }

    #[test]
    fn use_last_valid_without_history_is_unknown() {
        let mut history = RecognitionHistory::default();
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };

        assert_eq!(
            history.resolve(RecognitionItemId::Hp, None, fallback),
            RecognitionResult::Unknown
        );
    }

    #[test]
    fn boolean_unknown_does_not_replace_the_last_valid_value() {
        let mut history = RecognitionHistory::default();
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        let enabled = RecognitionResult::Boolean {
            value: BooleanOutcome::True,
        };
        history.resolve(
            RecognitionItemId::AutoGrind,
            Some(enabled.clone()),
            fallback,
        );

        assert_eq!(
            history.resolve(
                RecognitionItemId::AutoGrind,
                Some(RecognitionResult::Boolean {
                    value: BooleanOutcome::Unknown,
                }),
                fallback,
            ),
            enabled
        );
        assert_eq!(
            history.last_valid(RecognitionItemId::AutoGrind),
            Some(&enabled)
        );
    }

    #[test]
    fn runtime_removes_an_instance_by_id() {
        let mut runtime = AppRuntime::new(true);
        runtime.add_instance(Instance::new("i-1", "fp1", "p1"));
        runtime.add_instance(Instance::new("i-2", "fp2", "p1"));

        let removed = runtime
            .remove_instance(&InstanceId::from("i-1"))
            .expect("应移除 i-1");
        assert_eq!(removed.fingerprint, "fp1");
        assert_eq!(runtime.instances().len(), 1);
        assert!(runtime.instance(&InstanceId::from("i-1")).is_none());
        assert!(runtime.remove_instance(&InstanceId::from("i-1")).is_none());
    }

    #[test]
    fn instances_keep_independent_recognition_history() {
        let mut runtime = AppRuntime::new(true);
        runtime.add_instance(Instance::new("i-1", "fp1", "p1"));
        runtime.add_instance(Instance::new("i-2", "fp2", "p1"));
        let fallback = FailureFallback {
            retries: 2,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        let first = InstanceId::from("i-1");
        let second = InstanceId::from("i-2");

        runtime
            .instance_mut(&first)
            .expect("实例 1")
            .recognition
            .resolve(
                RecognitionItemId::Hp,
                Some(RecognitionResult::Number { value: 99.0 }),
                fallback,
            );

        assert_eq!(
            runtime
                .instance_mut(&second)
                .expect("实例 2")
                .recognition
                .resolve(RecognitionItemId::Hp, None, fallback),
            RecognitionResult::Unknown
        );
        assert_eq!(
            runtime
                .instance(&first)
                .expect("实例 1")
                .recognition
                .last_valid(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 99.0 })
        );
    }
}
