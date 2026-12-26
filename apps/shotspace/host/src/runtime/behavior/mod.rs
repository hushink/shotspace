//! 决策层：把方案模型编译成 playact2 行为树，由步骤节点输出执行命令。

mod compat;
mod compiler;
mod step;

pub use compat::{ExecutionTree, Time};
pub use compiler::*;
pub(crate) use step::StepNode;
