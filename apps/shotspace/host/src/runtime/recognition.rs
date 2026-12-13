use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::plan::{ExhaustedFallback, FailureFallback, RECOGNITION_ITEMS, RecognitionItemId};

/// 布尔识别结果：真 / 假 / 无法判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BooleanOutcome {
    /// 真。
    True,
    /// 假。
    False,
    /// 无法判定。
    Unknown,
}

/// 单个识别项的结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum RecognitionResult {
    /// 数值。
    Number {
        /// 数值。
        value: f64,
    },
    /// 文本。
    Text {
        /// 文本。
        value: String,
    },
    /// 布尔三态。
    Boolean {
        /// 布尔结果。
        value: BooleanOutcome,
    },
    /// 无法判定。
    Unknown,
}

impl RecognitionResult {
    /// 是否为有效识别值；`Unknown` 与布尔「无法判定」都不算。
    pub fn is_valid(&self) -> bool {
        !matches!(
            self,
            Self::Unknown
                | Self::Boolean {
                    value: BooleanOutcome::Unknown
                }
        )
    }
}

/// 每实例的识别历史：记录上次有效值，失败时按策略回落。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecognitionHistory {
    last_valid: BTreeMap<RecognitionItemId, RecognitionResult>,
}

impl RecognitionHistory {
    /// 上次有效值。
    pub fn last_valid(&self, item: RecognitionItemId) -> Option<&RecognitionResult> {
        self.last_valid.get(&item)
    }

    /// 处理一次识别尝试；成功时记录并返回，失败或无法判定时按策略回落。
    pub fn resolve(
        &mut self,
        item: RecognitionItemId,
        attempt: Option<RecognitionResult>,
        fallback: FailureFallback,
    ) -> RecognitionResult {
        match attempt {
            Some(result) if result.is_valid() => {
                self.last_valid.insert(item, result.clone());
                result
            }
            _ => self.fallback(item, fallback),
        }
    }

    /// 按兜底策略回落。
    pub fn fallback(
        &self,
        item: RecognitionItemId,
        fallback: FailureFallback,
    ) -> RecognitionResult {
        match fallback.on_exhausted {
            ExhaustedFallback::UseLastValid => self
                .last_valid
                .get(&item)
                .cloned()
                .unwrap_or(RecognitionResult::Unknown),
            ExhaustedFallback::Unknown => RecognitionResult::Unknown,
        }
    }
}

/// 一次识别批次的合并结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 窗口指纹。
    pub window_fingerprint: String,
    /// 抓帧时间（Unix 毫秒）。
    pub captured_at_ms: i64,
    /// 识别项结果。
    pub values: BTreeMap<RecognitionItemId, RecognitionResult>,
}

impl Snapshot {
    /// 构造空快照。
    pub fn new(window_fingerprint: impl Into<String>, captured_at_ms: i64) -> Self {
        Self {
            window_fingerprint: window_fingerprint.into(),
            captured_at_ms,
            values: BTreeMap::new(),
        }
    }

    /// 读取某个识别项的结果。
    pub fn get(&self, item: RecognitionItemId) -> Option<&RecognitionResult> {
        self.values.get(&item)
    }

    /// 写入某个识别项的结果。
    pub fn insert(
        &mut self,
        item: RecognitionItemId,
        result: RecognitionResult,
    ) -> Option<RecognitionResult> {
        self.values.insert(item, result)
    }

    /// 仍然缺失的必录项。
    pub fn missing_required(&self) -> Vec<RecognitionItemId> {
        RECOGNITION_ITEMS
            .iter()
            .copied()
            .filter(|item| item.required() && !self.values.contains_key(item))
            .collect()
    }

    /// 必录项是否全部到齐。
    pub fn is_complete(&self) -> bool {
        self.missing_required().is_empty()
    }
}
