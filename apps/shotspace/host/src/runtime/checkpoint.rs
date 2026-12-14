//! 检查点存储抽象与内存实现。
//!
//! 检查点按 `(窗口指纹, 方案 ID)` 保存「方案 / 路线 / 环节 / 步骤 / 轮次」；
//! 持久化实现可替换为 SQLite 适配器。

use std::collections::HashMap;
use std::sync::Mutex;

use super::instance::{CheckpointKey, RuntimeCheckpoint};

/// 检查点存储：按 `(窗口指纹, 方案 ID)` 读取 / 保存 / 删除。
pub trait CheckpointStore: Send + Sync {
    /// 读取检查点。
    fn load(&self, key: &CheckpointKey) -> Option<RuntimeCheckpoint>;
    /// 保存（覆盖）检查点。
    fn save(&self, key: &CheckpointKey, checkpoint: &RuntimeCheckpoint);
    /// 删除检查点；返回是否真的删除了。
    fn remove(&self, key: &CheckpointKey) -> bool;
}

/// 内存检查点存储（测试或无持久化环境）。
#[derive(Default)]
pub struct MemoryCheckpointStore {
    entries: Mutex<HashMap<CheckpointKey, RuntimeCheckpoint>>,
}

impl MemoryCheckpointStore {
    /// 构造空存储。
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前检查点数量。
    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |entries| entries.len())
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl CheckpointStore for MemoryCheckpointStore {
    fn load(&self, key: &CheckpointKey) -> Option<RuntimeCheckpoint> {
        self.entries.lock().ok()?.get(key).cloned()
    }

    fn save(&self, key: &CheckpointKey, checkpoint: &RuntimeCheckpoint) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(key.clone(), checkpoint.clone());
        }
    }

    fn remove(&self, key: &CheckpointKey) -> bool {
        self.entries
            .lock()
            .is_ok_and(|mut entries| entries.remove(key).is_some())
    }
}

/// 待落库的检查点写操作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckpointOp {
    /// 保存（覆盖）检查点。
    Save {
        /// 检查点键。
        key: CheckpointKey,
        /// 检查点。
        checkpoint: RuntimeCheckpoint,
    },
    /// 删除检查点。
    Remove {
        /// 检查点键。
        key: CheckpointKey,
    },
}

/// 内存镜像 + 待落库队列：同步读写，由后台任务按序落库。
#[derive(Default)]
pub struct SyncedCheckpointStore {
    memory: MemoryCheckpointStore,
    ops: Mutex<Vec<CheckpointOp>>,
}

impl SyncedCheckpointStore {
    /// 用启动时装载的检查点构造。
    pub fn new(initial: Vec<(CheckpointKey, RuntimeCheckpoint)>) -> Self {
        let store = Self::default();
        for (key, checkpoint) in initial {
            store.memory.save(&key, &checkpoint);
        }
        store
    }

    /// 取走待落库操作。
    pub fn drain_ops(&self) -> Vec<CheckpointOp> {
        self.ops
            .lock()
            .map(|mut ops| std::mem::take(&mut *ops))
            .unwrap_or_default()
    }
}

impl CheckpointStore for SyncedCheckpointStore {
    fn load(&self, key: &CheckpointKey) -> Option<RuntimeCheckpoint> {
        self.memory.load(key)
    }

    fn save(&self, key: &CheckpointKey, checkpoint: &RuntimeCheckpoint) {
        self.memory.save(key, checkpoint);
        if let Ok(mut ops) = self.ops.lock() {
            ops.push(CheckpointOp::Save {
                key: key.clone(),
                checkpoint: checkpoint.clone(),
            });
        }
    }

    fn remove(&self, key: &CheckpointKey) -> bool {
        let removed = self.memory.remove(key);
        if removed
            && let Ok(mut ops) = self.ops.lock()
        {
            ops.push(CheckpointOp::Remove { key: key.clone() });
        }
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checkpoint_key(fingerprint: &str, plan_id: &str) -> CheckpointKey {
        CheckpointKey {
            fingerprint: fingerprint.into(),
            plan_id: plan_id.into(),
        }
    }

    fn checkpoint(stage: &str, round: u32) -> RuntimeCheckpoint {
        RuntimeCheckpoint {
            plan_id: "p1".into(),
            route_id: "r1".into(),
            stage_id: stage.into(),
            step_index: 0,
            round,
            saved_at: 1_000,
        }
    }

    #[test]
    fn memory_store_saves_loads_overwrites_and_removes_by_key() {
        let store = MemoryCheckpointStore::new();
        assert!(store.is_empty());
        let key = checkpoint_key("fp-1", "p1");
        let first = checkpoint("s1", 1);

        store.save(&key, &first);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(&key), Some(first.clone()));

        let updated = checkpoint("s2", 2);
        store.save(&key, &updated);
        assert_eq!(store.len(), 1);
        assert_eq!(store.load(&key), Some(updated));

        let other = checkpoint_key("fp-2", "p1");
        store.save(&other, &first);
        assert_eq!(store.len(), 2);

        assert!(store.remove(&key));
        assert!(!store.remove(&key));
        assert_eq!(store.load(&key), None);
        assert_eq!(store.load(&other), Some(first));
    }

    #[test]
    fn synced_store_loads_initial_checkpoints_and_queues_operations() {
        let key = checkpoint_key("fp-1", "p1");
        let other = checkpoint_key("fp-2", "p1");
        let initial = checkpoint("s1", 1);
        let store = SyncedCheckpointStore::new(vec![(key.clone(), initial.clone())]);

        assert_eq!(store.load(&key), Some(initial.clone()));
        assert!(store.drain_ops().is_empty());

        let updated = checkpoint("s2", 2);
        store.save(&key, &updated);
        assert_eq!(store.load(&key), Some(updated.clone()));
        assert_eq!(
            store.drain_ops(),
            vec![CheckpointOp::Save {
                key: key.clone(),
                checkpoint: updated,
            }]
        );
        assert!(store.drain_ops().is_empty());

        assert!(store.remove(&key));
        assert_eq!(store.load(&key), None);
        assert_eq!(
            store.drain_ops(),
            vec![CheckpointOp::Remove { key: key.clone() }]
        );
        assert!(!store.remove(&key));
        assert!(store.drain_ops().is_empty());

        store.save(&other, &initial);
        assert!(store.load(&other).is_some());
        assert_eq!(store.drain_ops().len(), 1);
    }
}
