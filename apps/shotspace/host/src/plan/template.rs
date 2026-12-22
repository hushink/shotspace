use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::error::PlanError;
use super::ids::TemplateId;
use super::recognition::{RecognitionItemConfig, RecognitionItemId};

/// 模板对某个识别项的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TemplateItemState {
    /// 继承默认模板。
    Inherited,
    /// 本模板覆盖。
    Overridden,
    /// 本模板显式禁用（该项在此模板下不可用）。
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 地图模板；非默认模板只保存覆盖项，其余继承默认模板。
pub struct MapTemplate {
    /// 模板唯一标识。
    pub id: TemplateId,
    /// 显示名称（≤24 字）。
    pub name: String,
    /// 是否为方案默认模板；一个方案至多一个。
    pub is_default: bool,
    /// 非默认模板是否继承默认模板；旧数据保持原有继承行为。
    #[serde(default = "inherit_default_by_default")]
    pub inherit_default: bool,
    /// 本模板覆盖的识别项。
    pub recognition_items: Vec<RecognitionItemConfig>,
    /// 本模板显式禁用的识别项；仅非默认模板可设置。
    #[serde(default)]
    pub disabled_items: Vec<RecognitionItemId>,
}

fn inherit_default_by_default() -> bool {
    true
}

impl MapTemplate {
    /// 校验模板名称、识别项与禁用项。
    pub fn validate(&self) -> Result<(), PlanError> {
        if self.id.0.trim().is_empty() {
            return Err(PlanError::EmptyId("地图模板"));
        }
        if self.name.chars().count() > super::TEMPLATE_NAME_MAX_CHARS {
            return Err(PlanError::NameTooLong {
                field: "地图模板",
                max: super::TEMPLATE_NAME_MAX_CHARS,
            });
        }

        let mut items = HashSet::new();
        for config in &self.recognition_items {
            if !items.insert(config.item) {
                return Err(PlanError::DuplicateRecognitionItem { item: config.item });
            }
            config.validate()?;
        }

        let mut disabled_items = HashSet::new();
        for item in &self.disabled_items {
            if !disabled_items.insert(*item) {
                return Err(PlanError::DuplicateDisabledItem(*item));
            }
            if item.required() {
                return Err(PlanError::CannotDisableRequiredItem(*item));
            }
            if self.is_default {
                return Err(PlanError::DefaultTemplateCannotDisable);
            }
            if self.config(*item).is_some() {
                return Err(PlanError::ItemBothOverriddenAndDisabled(*item));
            }
        }

        Ok(())
    }

    /// 查找本模板覆盖的指定识别项。
    pub fn config(&self, item: RecognitionItemId) -> Option<&RecognitionItemConfig> {
        self.recognition_items
            .iter()
            .find(|config| config.item == item)
    }

    /// 本模板对指定识别项的状态。
    pub fn item_state(&self, item: RecognitionItemId) -> TemplateItemState {
        if self.is_disabled(item) {
            TemplateItemState::Disabled
        } else if self.config(item).is_some() {
            TemplateItemState::Overridden
        } else {
            TemplateItemState::Inherited
        }
    }

    /// 是否显式禁用该项。
    pub fn is_disabled(&self, item: RecognitionItemId) -> bool {
        self.disabled_items.contains(&item)
    }

    /// 显式禁用项数量。
    pub fn disabled_count(&self) -> usize {
        self.disabled_items.len()
    }

    /// 显式禁用某个可选项。
    pub fn disable(&mut self, item: RecognitionItemId) -> Result<(), PlanError> {
        if item.required() {
            return Err(PlanError::CannotDisableRequiredItem(item));
        }
        if self.is_default {
            return Err(PlanError::DefaultTemplateCannotDisable);
        }
        if self.config(item).is_some() {
            return Err(PlanError::ItemBothOverriddenAndDisabled(item));
        }
        if self.is_disabled(item) {
            return Err(PlanError::DuplicateDisabledItem(item));
        }
        self.disabled_items.push(item);
        Ok(())
    }

    /// 解除禁用；返回是否真的移除了。
    pub fn enable(&mut self, item: RecognitionItemId) -> bool {
        let before = self.disabled_items.len();
        self.disabled_items.retain(|disabled| *disabled != item);
        self.disabled_items.len() != before
    }
}

/// 识别项配置的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigSource {
    /// 本模板自身覆盖。
    Own,
    /// 继承默认模板。
    Inherited,
}

/// 合并继承后的有效识别配置。
#[derive(Debug)]
pub struct EffectiveConfig<'a> {
    /// 实际生效的配置。
    pub config: &'a RecognitionItemConfig,
    /// 配置来源。
    pub source: ConfigSource,
}

/// 模板必录项的就绪状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateReadiness {
    /// 尚未就绪的必录项。
    pub missing: Vec<RecognitionItemId>,
}

impl TemplateReadiness {
    /// 必录项是否全部就绪。
    pub fn is_ready(&self) -> bool {
        self.missing.is_empty()
    }
}
