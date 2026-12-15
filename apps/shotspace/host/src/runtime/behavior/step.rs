//! 步骤决策节点：只读执行世界并输出命令，不做任何 IO / 租约操作。
//!
//! 一次步骤的生命周期：
//! 1. `Idle` → 发出 `Recognize` 命令并等待快照；
//! 2. 快照就绪 → 需要输入时发出 `InjectInput` 命令并等待执行反馈；
//! 3. 输入成功 → 有延迟则等待虚拟时间到达，否则完成；
//! 4. 任一步失败 → 发出 `StepFailed` 事件并返回 `Failure`，由环节级 `Retry` 重试。

use legend_coords::MapPoint;
use playact::{Context, Kind, Node, Status};

use crate::plan::{RECOGNITION_ITEMS, StageId, Step, TemplateId};

use super::super::command::{ExecutionFeedback, RuntimeCommand};
use super::super::event::RuntimeEventKind;
use super::super::instance::RuntimeCheckpoint;
use super::super::logging;
use super::super::world::ExecutionWorld;

/// 步骤动作节点。
pub(crate) struct StepNode {
    name: String,
    stage_id: StageId,
    stage_map_name: String,
    stage_template_id: Option<TemplateId>,
    step_index: u32,
    step: Step,
    max_attempts: u32,
    approach_interaction: bool,
    phase: StepPhase,
    failures: u32,
}

enum StepPhase {
    Idle,
    WaitingSnapshot,
    WaitingInput,
    WaitingDelay { until_ms: i64 },
}

impl StepNode {
    /// 构造步骤节点。
    pub(crate) fn new(
        stage_id: StageId,
        stage_map_name: String,
        stage_template_id: Option<TemplateId>,
        step_index: u32,
        step: Step,
        max_attempts: u32,
        approach_interaction: bool,
    ) -> Self {
        Self {
            name: format!("step:{}", step.id.0),
            stage_id,
            stage_map_name,
            stage_template_id,
            step_index,
            step,
            max_attempts,
            approach_interaction,
            phase: StepPhase::Idle,
            failures: 0,
        }
    }

    /// 本步骤是否需要键鼠输入（坐标点击或录入事件）。
    fn needs_input(&self) -> bool {
        self.step.coordinate.is_some()
            || self
                .step
                .input
                .as_ref()
                .is_some_and(|events| !events.is_empty())
    }

    /// 解析本步骤使用的模板：环节绑定优先，否则回落到方案默认模板。
    fn resolve_template(&self, world: &ExecutionWorld) -> Result<TemplateId, String> {
        if let Some(template_id) = &self.stage_template_id {
            return Ok(template_id.clone());
        }
        world
            .plan
            .default_template()
            .map(|template| template.id.clone())
            .ok_or_else(|| "缺少默认模板".to_string())
    }

    fn start(&mut self, ctx: &mut Context<'_, ExecutionWorld>, now_ms: i64) -> Status {
        let template_id = match self.resolve_template(ctx.world_ref()) {
            Ok(template_id) => template_id,
            Err(reason) => return self.fail(ctx, reason, now_ms),
        };
        let world = ctx.world();
        world.feedback = None;
        world.progress = Some(RuntimeCheckpoint {
            plan_id: world.plan.id.clone(),
            route_id: world.route.id.clone(),
            stage_id: self.stage_id.clone(),
            step_index: self.step_index,
            round: world.round,
            saved_at: now_ms,
        });
        logging::info(
            Some(&world.instance_id),
            format!(
                "开始步骤：路线={} 环节={} 步骤 {:02}「{}」 模板={template_id:?} now={now_ms}",
                world.route.id.0,
                self.stage_id.0,
                self.step_index + 1,
                self.step.name
            ),
        );
        world.commands.push(RuntimeCommand::Recognize {
            template_id,
            items: RECOGNITION_ITEMS.to_vec(),
        });
        self.phase = StepPhase::WaitingSnapshot;
        Status::Running
    }

    /// 续跑时位于起点环节之前的环节、以及起点环节中位于起点步骤之前的步骤直接跳过
    /// （不识别、不输入、不发事件）。
    fn skipped(&self, world: &ExecutionWorld) -> bool {
        let Some(resume_stage) = &world.resume_stage else {
            return false;
        };
        let Some(resume_index) = world
            .route
            .stages
            .iter()
            .position(|stage| &stage.id == resume_stage)
        else {
            return false;
        };
        let Some(stage_index) = world
            .route
            .stages
            .iter()
            .position(|stage| stage.id == self.stage_id)
        else {
            return false;
        };
        stage_index < resume_index
            || (stage_index == resume_index && self.step_index < world.resume_step_index)
    }

    fn after_snapshot(&mut self, ctx: &mut Context<'_, ExecutionWorld>, now_ms: i64) -> Status {
        match ctx.world().take_feedback() {
            Some(ExecutionFeedback::SnapshotReady) => {}
            Some(ExecutionFeedback::RecognizeFailed(reason)) => {
                return self.fail(ctx, reason, now_ms);
            }
            Some(other) => {
                ctx.world().set_feedback(other);
                return Status::Running;
            }
            None => return Status::Running,
        }

        if !self.needs_input() {
            return self.after_input(ctx, now_ms);
        }
        let click = self
            .step
            .coordinate
            .map(|point| MapPoint::new(point.x, point.y));
        let events = self.step.input.clone().unwrap_or_default();
        logging::debug(
            Some(&ctx.world_ref().instance_id),
            format!(
                "步骤决策快照就绪，提交输入：环节={} 步骤 {:02}「{}」 click={:?} 事件数={}",
                self.stage_id.0,
                self.step_index + 1,
                self.step.name,
                click.map(|point| (point.x, point.y)),
                events.len()
            ),
        );
        ctx.world().commands.push(RuntimeCommand::InjectInput {
            click,
            events,
            is_ui_operation: self.step.is_ui_operation,
            screen_point: self.step.screen_point,
            stage_map_name: self.stage_map_name.clone(),
            approach_interaction: self.approach_interaction,
        });
        self.phase = StepPhase::WaitingInput;
        Status::Running
    }

    fn after_input_command(
        &mut self,
        ctx: &mut Context<'_, ExecutionWorld>,
        now_ms: i64,
    ) -> Status {
        match ctx.world().take_feedback() {
            Some(ExecutionFeedback::InputDone(Ok(()))) => self.after_input(ctx, now_ms),
            Some(ExecutionFeedback::InputDone(Err(reason))) => self.fail(ctx, reason, now_ms),
            Some(other) => {
                ctx.world().set_feedback(other);
                Status::Running
            }
            None => Status::Running,
        }
    }

    fn after_input(&mut self, ctx: &mut Context<'_, ExecutionWorld>, now_ms: i64) -> Status {
        if let Some(delay_ms) = self.step.delay_ms.filter(|delay| *delay > 0) {
            logging::debug(
                Some(&ctx.world_ref().instance_id),
                format!(
                    "步骤延迟等待：环节={} 步骤 {:02}「{}」 延迟={delay_ms}ms now={now_ms}",
                    self.stage_id.0,
                    self.step_index + 1,
                    self.step.name
                ),
            );
            self.phase = StepPhase::WaitingDelay {
                until_ms: now_ms.saturating_add(delay_ms as i64),
            };
            Status::Running
        } else {
            self.complete(ctx, now_ms)
        }
    }

    fn complete(&mut self, ctx: &mut Context<'_, ExecutionWorld>, now_ms: i64) -> Status {
        let stage_id = self.stage_id.clone();
        let step_index = self.step_index;
        let world = ctx.world();

        let mut completed = 0u32;
        for stage in &world.route.stages {
            if stage.id == self.stage_id {
                completed = completed.saturating_add(self.step_index + 1);
                break;
            }
            completed = completed.saturating_add(stage.steps.len() as u32);
        }
        world.steps_completed = completed;
        world.progress = Some(RuntimeCheckpoint {
            plan_id: world.plan.id.clone(),
            route_id: world.route.id.clone(),
            stage_id: stage_id.clone(),
            step_index: self.step_index + 1,
            round: world.round,
            saved_at: now_ms,
        });
        world.emit(
            now_ms,
            RuntimeEventKind::StepSucceeded {
                stage_id: stage_id.clone(),
                step_index,
            },
        );
        logging::info(
            Some(&world.instance_id),
            format!(
                "步骤完成：环节={} 步骤 {:02} now={now_ms}",
                stage_id.0,
                step_index + 1
            ),
        );
        self.failures = 0;
        self.phase = StepPhase::Idle;
        Status::Success
    }

    fn fail(
        &mut self,
        ctx: &mut Context<'_, ExecutionWorld>,
        reason: String,
        now_ms: i64,
    ) -> Status {
        self.failures = self.failures.saturating_add(1);
        let stage_id = self.stage_id.clone();
        let step_index = self.step_index;
        let attempt = self.failures;
        let max_attempts = self.max_attempts;
        let reason = {
            let world = ctx.world_ref();
            let stage_name = world
                .route
                .stages
                .iter()
                .find(|stage| stage.id == self.stage_id)
                .map_or_else(|| self.stage_id.0.clone(), |stage| stage.name.clone());
            format!(
                "路线 {}「{}」环节 {}「{}」步骤 {:02}「{}」失败：{reason}",
                world.route.id.0,
                world.route.name,
                self.stage_id.0,
                stage_name,
                self.step_index + 1,
                self.step.name
            )
        };
        logging::warn(
            Some(&ctx.world_ref().instance_id),
            format!(
                "步骤失败：环节={} 步骤 {:02} 尝试={}/{} 原因={reason}",
                stage_id.0,
                step_index + 1,
                attempt,
                max_attempts
            ),
        );
        ctx.world().emit(
            now_ms,
            RuntimeEventKind::StepFailed {
                stage_id,
                step_index,
                attempt,
                max_attempts,
                reason,
            },
        );
        self.phase = StepPhase::Idle;
        Status::Failure
    }
}

impl Node<ExecutionWorld> for StepNode {
    fn tick(&mut self, ctx: &mut Context<'_, ExecutionWorld>) -> Status {
        let now_ms = ctx.time().now.as_millis() as i64;
        match self.phase {
            StepPhase::Idle => {
                if self.skipped(ctx.world_ref()) {
                    logging::debug(
                        Some(&ctx.world_ref().instance_id),
                        format!(
                            "跳过恢复检查点之前的步骤：环节={} 步骤 {:02}「{}」",
                            self.stage_id.0,
                            self.step_index + 1,
                            self.step.name
                        ),
                    );
                    Status::Success
                } else {
                    self.start(ctx, now_ms)
                }
            }
            StepPhase::WaitingSnapshot => self.after_snapshot(ctx, now_ms),
            StepPhase::WaitingInput => self.after_input_command(ctx, now_ms),
            StepPhase::WaitingDelay { until_ms } => {
                if now_ms < until_ms {
                    Status::Running
                } else {
                    self.complete(ctx, now_ms)
                }
            }
        }
    }

    fn reset(&mut self) {
        self.phase = StepPhase::Idle;
        self.failures = 0;
    }

    fn abort(&mut self, _ctx: &mut Context<'_, ExecutionWorld>) {
        self.phase = StepPhase::Idle;
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn kind(&self) -> Kind {
        Kind::Action
    }
}
