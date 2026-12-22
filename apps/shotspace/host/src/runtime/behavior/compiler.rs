//! playact 行为树编译器：方案模型 → 可执行行为树。
//!
//! 映射：
//! - 方案根 = `Selector`，每个启用的可执行路线一个分支；
//! - 路线分支 = `Sequence(路线守卫条件, 路线环节序列)`；
//! - 路线环节 = 按声明顺序排列的环节；
//! - 每个环节 = `Retry(max_attempts)` 包裹 `Sequence(步骤动作)`；
//! - 步骤 = 自定义决策节点 [`super::step::StepNode`]。
//!
//! 路线轮转（顺序 / 随机 / 生效时段 / 轮次）由执行器驱动，
//! 守卫条件根据执行器选中的路线决定本次激活哪个分支。

use std::num::NonZeroUsize;

use playact::{BehaviorTree, BehaviorTreeBuilder, BoxedNode, Condition, Retry, Selector, Sequence};

use crate::plan::{Plan, RecognitionItemId, Route, StageId};

use super::super::world::ExecutionWorld;
use super::StepNode;

/// 行为树编译错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompileError {
    /// 环节没有步骤，无法执行。
    #[error("环节没有步骤：{0}")]
    EmptyStage(StageId),
    /// 方案没有可执行的启用路线。
    #[error("没有可执行的启用路线")]
    NoRunnableRoutes,
    /// playact 构建失败。
    #[error("行为树构建失败：{0}")]
    Build(String),
}

impl From<playact::BuildError> for CompileError {
    fn from(error: playact::BuildError) -> Self {
        Self::Build(error.to_string())
    }
}

/// 把方案编译为行为树；启用的空路线（草稿）跳过，空环节视为错误。
pub fn compile_plan(plan: &Plan) -> Result<BehaviorTree<ExecutionWorld>, CompileError> {
    let max_attempts =
        NonZeroUsize::new(usize::from(plan.route_plan.rotation.retries) + 1).expect("至少尝试一次");
    let map_aware = plan_has_map_recognition(plan);
    let mut branches = Vec::new();
    for route in &plan.route_plan.routes {
        if !route.enabled || route.stages.is_empty() {
            continue;
        }
        branches.push(compile_route_branch(route, max_attempts, map_aware)?);
    }
    if branches.is_empty() {
        return Err(CompileError::NoRunnableRoutes);
    }

    let root = Selector::new(branches).with_name("routes");
    let tree = BehaviorTreeBuilder::<ExecutionWorld>::new(format!("plan:{}", plan.id.0))
        .raw(Box::new(root))
        .build()?;
    Ok(tree)
}

/// 方案是否启用当前地图识别（用于区分地图感知方案与纯测试方案）。
fn plan_has_map_recognition(plan: &Plan) -> bool {
    let default_has = plan.default_template().is_some_and(|template| {
        template
            .recognition_items
            .iter()
            .any(|item| item.item == RecognitionItemId::CurrentMap)
    });
    default_has
        || plan.route_plan.routes.iter().any(|route| {
            if route.template_id.as_ref().is_some_and(|id|
                plan.effective_config(id, RecognitionItemId::CurrentMap).is_some()
            ) {
                return true;
            }
            route.stages.iter().any(|stage| {
                let Some(template_id) = &stage.template_id else {
                    return false;
                };
                plan.template(template_id).is_some_and(|template| {
                    template
                        .recognition_items
                        .iter()
                        .any(|item| item.item == RecognitionItemId::CurrentMap)
                })
            })
        })
}

fn compile_route_branch(
    route: &Route,
    max_attempts: NonZeroUsize,
    map_aware: bool,
) -> Result<BoxedNode<ExecutionWorld>, CompileError> {
    let max_attempts_u32 = u32::try_from(max_attempts.get()).unwrap_or(u32::MAX);
    let mut stage_nodes: Vec<BoxedNode<ExecutionWorld>> = Vec::with_capacity(route.stages.len());
    for stage in &route.stages {
        if stage.steps.is_empty() {
            return Err(CompileError::EmptyStage(stage.id.clone()));
        }
        let step_nodes: Vec<BoxedNode<ExecutionWorld>> = stage
            .steps
            .iter()
            .enumerate()
            .map(|(index, step)| {
                let next_is_ui = stage
                    .steps
                    .get(index + 1)
                    .is_some_and(|next| next.is_ui_operation);
                let approach_interaction = next_is_ui
                    && !step.is_ui_operation
                    && step.coordinate.is_some()
                    && (step.screen_point.is_some() || map_aware);
                let node = StepNode::new(
                    stage.id.clone(),
                    stage.map_name.clone(),
                    stage.template_id.clone().or_else(|| route.template_id.clone()),
                    u32::try_from(index).unwrap_or(u32::MAX),
                    step.clone(),
                    max_attempts_u32,
                    approach_interaction,
                );
                Box::new(node) as BoxedNode<ExecutionWorld>
            })
            .collect();
        let stage_sequence = Sequence::new(step_nodes).with_name(format!("stage:{}", stage.id.0));
        let retry = Retry::new(max_attempts, Box::new(stage_sequence))
            .with_name(format!("retry:{}", stage.id.0));
        stage_nodes.push(Box::new(retry));
    }

    let route_sequence = Sequence::new(stage_nodes).with_name(format!("route:{}", route.id.0));
    let route_id = route.id.clone();
    let guard = Condition::new(
        format!("route_selected:{}", route.id.0),
        move |ctx: &playact::Context<'_, ExecutionWorld>| {
            ctx.world_ref().selected_route.as_ref() == Some(&route_id)
        },
    );
    let branch = Sequence::new(vec![Box::new(guard), Box::new(route_sequence)])
        .with_name(format!("branch:{}", route.id.0));
    Ok(Box::new(branch))
}

#[cfg(test)]
mod tests {
    use playact::{Kind, TreeDescription};

    use crate::plan::{Plan, Route, Stage, StageKind, Step};

    use super::*;

    fn delay_step(id: &str, delay_ms: u64) -> Step {
        Step {
            id: id.into(),
            name: id.into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: Some(delay_ms),
            input: None,
        }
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

    fn find<'a>(node: &'a TreeDescription, name: &str) -> Option<&'a TreeDescription> {
        if node.name == name {
            return Some(node);
        }
        node.children.iter().find_map(|child| find(child, name))
    }

    #[test]
    fn plan_compiles_routes_to_a_selector_of_stage_sequences() {
        let plan = plan_with(vec![
            route(
                "r1",
                vec![
                    stage("s1", vec![delay_step("st1", 10), delay_step("st2", 20)]),
                    stage("s2", vec![delay_step("st3", 30)]),
                ],
            ),
            Route {
                enabled: false,
                ..route("r2", vec![stage("s3", vec![delay_step("st4", 10)])])
            },
            route("r3", vec![stage("s4", vec![delay_step("st5", 40)])]),
        ]);

        let tree = compile_plan(&plan).expect("编译应成功");
        let root = tree.describe();

        assert_eq!(root.name, "routes");
        assert_eq!(root.kind, Kind::Selector);
        assert_eq!(root.children.len(), 2, "禁用的路线不参与编译");

        let branch = &root.children[0];
        assert_eq!(branch.name, "branch:r1");
        assert_eq!(branch.kind, Kind::Sequence);
        assert_eq!(branch.children.len(), 2);
        assert_eq!(branch.children[0].kind, Kind::Condition);
        assert_eq!(branch.children[0].name, "route_selected:r1");

        let stages = &branch.children[1];
        assert_eq!(stages.name, "route:r1");
        assert_eq!(stages.kind, Kind::Sequence);
        assert_eq!(stages.children.len(), 2);

        let retry = &stages.children[0];
        assert_eq!(retry.name, "retry:s1");
        assert_eq!(retry.kind, Kind::Retry);
        assert_eq!(retry.children.len(), 1);

        let stage_sequence = &retry.children[0];
        assert_eq!(stage_sequence.name, "stage:s1");
        assert_eq!(stage_sequence.kind, Kind::Sequence);
        assert_eq!(stage_sequence.children.len(), 2);
        assert_eq!(stage_sequence.children[0].name, "step:st1");
        assert_eq!(stage_sequence.children[0].kind, Kind::Action);
        assert_eq!(stage_sequence.children[1].name, "step:st2");

        let second_stage = &stages.children[1];
        assert_eq!(second_stage.name, "retry:s2");
        assert_eq!(second_stage.children[0].children[0].name, "step:st3");

        assert_eq!(root.children[1].name, "branch:r3");
        assert!(find(&root, "route_selected:r2").is_none());
    }

    #[test]
    fn compile_skips_empty_draft_routes() {
        let plan = plan_with(vec![
            route("empty", vec![]),
            route("r1", vec![stage("s1", vec![delay_step("st1", 10)])]),
        ]);

        let tree = compile_plan(&plan).expect("空路线应跳过");
        let root = tree.describe();

        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].name, "branch:r1");
    }

    #[test]
    fn compile_rejects_stages_without_steps() {
        let plan = plan_with(vec![route("r1", vec![stage("s1", vec![])])]);

        assert!(matches!(
            compile_plan(&plan),
            Err(CompileError::EmptyStage(stage)) if stage == StageId::from("s1")
        ));
    }

    #[test]
    fn compile_rejects_plans_without_runnable_routes() {
        let plan = plan_with(vec![
            route("draft", vec![]),
            Route {
                enabled: false,
                ..route("r2", vec![stage("s1", vec![delay_step("st", 1)])])
            },
        ]);

        assert!(matches!(
            compile_plan(&plan),
            Err(CompileError::NoRunnableRoutes)
        ));
    }
}
