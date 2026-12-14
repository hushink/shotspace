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
}
