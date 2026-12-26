//! Connect the executor's mutable world and virtual time to playact2 nodes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use playact2::{Node, NodeContext, NodeError, NodeKind, NodeState, Status, TickOutcome, Tree};

use super::super::world::ExecutionWorld;
use super::compiler::build_tree;
use super::step::StepNode;
use crate::plan::Plan;

#[derive(Clone, Copy)]
pub struct Time {
    pub now: Duration,
}

impl Time {
    pub fn from_millis(now_ms: u64, _dt: u64) -> Self {
        Self {
            now: Duration::from_millis(now_ms),
        }
    }
}

pub struct Context<'a> {
    world: &'a mut ExecutionWorld,
    now_ms: i64,
}

impl<'a> Context<'a> {
    pub fn world(&mut self) -> &mut ExecutionWorld {
        self.world
    }
    pub fn world_ref(&self) -> &ExecutionWorld {
        self.world
    }
    pub fn time(&self) -> Time {
        Time::from_millis(self.now_ms.max(0) as u64, 0)
    }
}

#[derive(Clone)]
pub struct WorldBridge {
    world: Arc<Mutex<Option<ExecutionWorld>>>,
    now_ms: Arc<AtomicI64>,
}

impl WorldBridge {
    pub fn new() -> Self {
        Self {
            world: Arc::new(Mutex::new(None)),
            now_ms: Arc::new(AtomicI64::new(0)),
        }
    }

    pub fn selected_route(&self, route_id: &crate::plan::RouteId) -> bool {
        self.world
            .lock()
            .expect("world bridge lock")
            .as_ref()
            .is_some_and(|world| world.selected_route.as_ref() == Some(route_id))
    }
}

pub struct StepAdapter {
    step: StepNode,
    bridge: WorldBridge,
}

impl StepAdapter {
    pub fn new(step: StepNode, bridge: WorldBridge) -> Self {
        Self { step, bridge }
    }
}

impl Node for StepAdapter {
    fn tick(&mut self, _ctx: &mut dyn NodeContext) -> Result<Status, NodeError> {
        let mut shared = self.bridge.world.lock().expect("world bridge lock");
        let world = shared
            .as_mut()
            .ok_or_else(|| NodeError::new("execution world missing"))?;
        let now_ms = self.bridge.now_ms.load(Ordering::Relaxed);
        Ok(self.step.tick(&mut Context { world, now_ms }))
    }

    fn halt(&mut self, _ctx: &mut dyn NodeContext) -> Result<(), NodeError> {
        let mut shared = self.bridge.world.lock().expect("world bridge lock");
        if let Some(world) = shared.as_mut() {
            self.step.abort(&mut Context {
                world,
                now_ms: self.bridge.now_ms.load(Ordering::Relaxed),
            });
        }
        Ok(())
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Action
    }
}

/// Delay a failed stage's retry until the next executor tick. The built-in
/// RetryUntilSuccessful loops in the same tick, before callers can observe
/// StepFailed and stop issuing input for a failed navigation attempt.
pub struct RetryNextTick {
    max_attempts: u32,
    attempts: u32,
}

impl RetryNextTick {
    pub fn new(max_attempts: u32) -> Self {
        Self {
            max_attempts,
            attempts: 0,
        }
    }
}

impl Node for RetryNextTick {
    fn tick(&mut self, ctx: &mut dyn NodeContext) -> Result<Status, NodeError> {
        match ctx.tick_child(0)? {
            TickOutcome::Success => {
                self.attempts = 0;
                ctx.halt_child(0)?;
                Ok(Status::Success)
            }
            TickOutcome::Failure => {
                self.attempts = self.attempts.saturating_add(1);
                ctx.halt_child(0)?;
                if self.attempts >= self.max_attempts {
                    self.attempts = 0;
                    Ok(Status::Failure)
                } else {
                    Ok(Status::Running)
                }
            }
            TickOutcome::Running => Ok(Status::Running),
            TickOutcome::Skipped => {
                ctx.halt_child(0)?;
                Ok(Status::Skipped)
            }
        }
    }

    fn halt(&mut self, ctx: &mut dyn NodeContext) -> Result<(), NodeError> {
        self.attempts = 0;
        ctx.halt_child(0)
    }

    fn kind(&self) -> NodeKind {
        NodeKind::Decorator
    }
}

static NEXT_TREE_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static TREES: RefCell<HashMap<u64, Tree>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
enum TreeKind {
    Plan,
    #[cfg(test)]
    Skipped,
}

pub struct ExecutionTree {
    id: u64,
    bridge: WorldBridge,
    plan: Arc<Plan>,
    kind: TreeKind,
}

impl ExecutionTree {
    pub fn new(bridge: WorldBridge, plan: Arc<Plan>) -> Self {
        Self {
            id: NEXT_TREE_ID.fetch_add(1, Ordering::Relaxed),
            bridge,
            plan,
            kind: TreeKind::Plan,
        }
    }

    fn with_tree<T>(&self, f: impl FnOnce(&mut Tree) -> T) -> T {
        TREES.with(|cell| {
            let mut trees = cell.borrow_mut();
            let tree = trees.entry(self.id).or_insert_with(|| match self.kind {
                TreeKind::Plan => {
                    build_tree(&self.plan, &self.bridge).expect("previously validated plan")
                }
                #[cfg(test)]
                TreeKind::Skipped => playact2::TreeBuilder::new()
                    .build(playact2::action_fn("skip", |_| Ok(Status::Skipped)))
                    .expect("build skipped tree"),
            });
            f(tree)
        })
    }

    fn with_world<T>(
        &self,
        world: &mut ExecutionWorld,
        now_ms: i64,
        f: impl FnOnce(&mut Tree) -> T,
    ) -> T {
        self.bridge.now_ms.store(now_ms, Ordering::Relaxed);
        *self.bridge.world.lock().expect("world bridge lock") = Some(world.clone());
        let result = self.with_tree(f);
        *world = self
            .bridge
            .world
            .lock()
            .expect("world bridge lock")
            .take()
            .expect("execution world restored");
        result
    }

    pub fn tick(&mut self, world: &mut ExecutionWorld, time: Time) -> Status {
        let now_ms = time.now.as_millis().min(i64::MAX as u128) as i64;
        match self.with_world(world, now_ms, Tree::tick_once) {
            Ok(NodeState::Success) => Status::Success,
            Ok(NodeState::Failure) => Status::Failure,
            Ok(NodeState::Skipped) => Status::Skipped,
            Ok(NodeState::Idle | NodeState::Running) => Status::Running,
            Err(error) => {
                super::super::logging::warn(
                    Some(&world.instance_id),
                    format!("playact2 tick failed: {error}"),
                );
                Status::Failure
            }
        }
    }

    pub fn abort(&mut self, world: &mut ExecutionWorld, time: Time) {
        let now_ms = time.now.as_millis().min(i64::MAX as u128) as i64;
        if let Err(error) = self.with_world(world, now_ms, Tree::halt) {
            super::super::logging::warn(
                Some(&world.instance_id),
                format!("playact2 halt failed: {error}"),
            );
        }
    }

    pub fn reset(&mut self) {
        TREES.with(|cell| {
            cell.borrow_mut().remove(&self.id);
        });
    }

    #[cfg(test)]
    pub fn snapshot(&self) -> playact2::TreeSnapshot {
        self.with_tree(|tree| tree.tree_snapshot())
    }

    #[cfg(test)]
    pub fn skipped(plan: Arc<Plan>) -> Self {
        let bridge = WorldBridge::new();
        let mut tree = Self::new(bridge, plan);
        tree.kind = TreeKind::Skipped;
        tree
    }
}

impl Drop for ExecutionTree {
    fn drop(&mut self) {
        TREES.with(|cell| {
            cell.borrow_mut().remove(&self.id);
        });
    }
}
