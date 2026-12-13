use serde::{Deserialize, Serialize};

use super::error::PlanError;
use super::ids::RuleGroupId;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 组内条件的组合方式。
pub enum RuleLogic {
    /// 组内条件全部满足。
    #[default]
    And,
    /// 组内任一条件满足。
    Or,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 匹配规则组；组内按 `logic` 组合，组间任一满足（OR）。
pub struct RuleGroup {
    /// 规则组唯一标识。
    pub id: RuleGroupId,
    /// 规则组名称（如「主窗口」「兼容备用」）。
    pub name: String,
    /// 组内逻辑；旧数据缺省为 AND。
    #[serde(default)]
    pub logic: RuleLogic,
    /// 组内条件。
    pub conditions: Vec<MatchCondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 单条窗口匹配条件。
pub struct MatchCondition {
    /// 匹配字段。
    pub field: MatchField,
    /// 匹配运算符。
    pub operator: MatchOperator,
    /// 匹配值。
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 可参与窗口匹配的字段。
pub enum MatchField {
    /// 进程名。
    ProcessName,
    /// 窗口标题。
    WindowTitle,
    /// 进程路径。
    ProcessPath,
    /// 应用名。
    AppName,
    /// 窗口类名。
    WindowClass,
    /// 窗口句柄。
    WindowHandle,
    /// 窗口尺寸。
    WindowSize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 匹配运算符。
pub enum MatchOperator {
    /// 前缀匹配。
    Prefix,
    /// 包含。
    Contains,
    /// 正则匹配。
    Regex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 命中后的二次确认条件。
pub struct SecondaryCheck {
    /// 最小窗口宽度（像素）。
    pub min_width: u32,
    /// 最小窗口高度（像素）。
    pub min_height: u32,
    /// 要求窗口可见。
    pub require_visible: bool,
    /// 要求窗口未最小化。
    pub require_not_minimized: bool,
    /// 要求进程未挂起。
    pub require_process_responsive: bool,
    /// 标题不能包含的词（如「更新」）。
    pub title_excludes: Vec<String>,
}

impl Default for SecondaryCheck {
    fn default() -> Self {
        Self {
            min_width: 1024,
            min_height: 768,
            require_visible: true,
            require_not_minimized: true,
            require_process_responsive: true,
            title_excludes: vec!["更新".into()],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 窗口绑定：匹配规则、排除名单、扫描周期与游戏目录。
pub struct WindowBinding {
    /// 匹配规则：规则组 + 二次确认。
    pub match_rules: MatchRules,
    /// 加入排除名单的窗口指纹。
    pub excluded_window_fingerprints: Vec<String>,
    /// 自动扫描周期（秒）；设计稿默认 60 秒。
    pub scan_interval_seconds: u32,
    /// 游戏根目录。
    pub game_root: Option<String>,
}

impl Default for WindowBinding {
    fn default() -> Self {
        Self {
            match_rules: MatchRules::default(),
            excluded_window_fingerprints: Vec::new(),
            scan_interval_seconds: 60,
            game_root: None,
        }
    }
}

impl WindowBinding {
    /// 校验规则组与扫描周期。
    pub fn validate(&self) -> Result<(), PlanError> {
        for group in &self.match_rules.groups {
            if group.conditions.is_empty() {
                return Err(PlanError::EmptyRuleGroup(group.name.clone()));
            }
        }
        Ok(())
    }
}

/// 匹配规则。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchRules {
    /// 规则组：组间 OR，组内条件全部 AND。
    pub groups: Vec<RuleGroup>,
    /// 命中后的二次确认。
    pub secondary_check: SecondaryCheck,
}
