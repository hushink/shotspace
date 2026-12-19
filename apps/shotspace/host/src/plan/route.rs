use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::error::PlanError;
use super::ids::{RouteId, StageId, StepId, TemplateId};
use super::time::TimeWindow;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 路线间轮转模式。
pub enum RouteRotationMode {
    /// 按路线顺序轮转。
    Sequential,
    /// 在启用的路线间随机抽取。
    Random,
    /// 按收益 / 时段 / 失败率由 AI 择优。
    Ai,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 路线间轮转策略。
pub struct RotationStrategy {
    /// 轮转模式。
    pub mode: RouteRotationMode,
    /// 是否无限循环。
    pub loop_forever: bool,
    /// 失败重试次数。
    pub retries: u8,
    /// 是否允许路线覆盖窗口槽位分配（设计稿「Slot 覆盖 · 允许」）。
    pub allow_slot_override: bool,
}

impl Default for RotationStrategy {
    fn default() -> Self {
        Self {
            mode: RouteRotationMode::Sequential,
            loop_forever: true,
            retries: 2,
            allow_slot_override: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 一条进图路线。
pub struct Route {
    /// 路线唯一标识。
    pub id: RouteId,
    /// 路线名称（≤16 字）。
    pub name: String,
    /// 是否启用；关闭后不参与轮转。
    pub enabled: bool,
    /// 本路线所有环节共用的地图模板。
    #[serde(default)]
    pub template_id: Option<TemplateId>,
    /// 生效时段；留空表示不限时段。
    pub time_window: Option<TimeWindow>,
    /// 环节从属于路线，`Vec` 顺序即线内执行顺序。
    pub stages: Vec<Stage>,
}

impl Route {
    /// 校验路线名称、环节 ID 唯一性与模板引用；环节必须带步骤。
    pub fn validate(&self, known_templates: &HashSet<TemplateId>) -> Result<(), PlanError> {
        self.validate_with(known_templates, false)
    }

    /// 增量创建时的校验；允许环节尚未录制步骤。
    pub fn validate_draft(&self, known_templates: &HashSet<TemplateId>) -> Result<(), PlanError> {
        self.validate_with(known_templates, true)
    }

    fn validate_with(
        &self,
        known_templates: &HashSet<TemplateId>,
        allow_empty_steps: bool,
    ) -> Result<(), PlanError> {
        if self.id.0.trim().is_empty() {
            return Err(PlanError::EmptyId("路线"));
        }
        if self.name.chars().count() > super::ROUTE_NAME_MAX_CHARS {
            return Err(PlanError::NameTooLong {
                field: "路线",
                max: super::ROUTE_NAME_MAX_CHARS,
            });
        }
        if let Some(template_id) = &self.template_id
            && !known_templates.contains(template_id)
        {
            return Err(PlanError::TemplateNotFound(template_id.0.clone()));
        }

        let mut stage_ids = HashSet::new();
        for stage in &self.stages {
            if !stage_ids.insert(&stage.id) {
                return Err(PlanError::DuplicateStageId {
                    route: self.id.0.clone(),
                    stage: stage.id.0.clone(),
                });
            }
            if allow_empty_steps {
                stage.validate_draft(known_templates)?;
            } else {
                stage.validate(known_templates)?;
            }
        }

        Ok(())
    }
}

/// 进图路线：路线间轮转策略 + 路线列表。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutePlan {
    /// 路线间轮转策略。
    pub rotation: RotationStrategy,
    /// 路线列表；顺序即轮转顺序。
    pub routes: Vec<Route>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 环节类型（设计稿：传送 / 挂机 / 购物 / 拾物 / 回城 / 其他）。
pub enum StageKind {
    /// 传送。
    Transfer,
    /// 挂机。
    Grind,
    /// 购物。
    Purchase,
    /// 拾物。
    Loot,
    /// 回城。
    Return,
    /// 其他。
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 环节：属于某条路线，线内按步骤顺序执行。
pub struct Stage {
    /// 环节唯一标识。
    pub id: StageId,
    /// 环节名称（≤24 字）。
    pub name: String,
    /// 环节类型。
    pub kind: StageKind,
    /// 当前地图名（如「★元素王座★」）。
    pub map_name: String,
    /// 绑定的地图模板；留空表示使用方案默认模板。
    pub template_id: Option<TemplateId>,
    /// 步骤列表；至少 1 条，顺序即执行顺序。
    pub steps: Vec<Step>,
}

impl Stage {
    /// 校验环节名称、步骤与模板引用；要求步骤非空。
    pub fn validate(&self, known_templates: &HashSet<TemplateId>) -> Result<(), PlanError> {
        self.validate_with(known_templates, false)
    }

    /// 增量创建时的校验；允许步骤尚未录制。
    pub fn validate_draft(&self, known_templates: &HashSet<TemplateId>) -> Result<(), PlanError> {
        self.validate_with(known_templates, true)
    }

    fn validate_with(
        &self,
        known_templates: &HashSet<TemplateId>,
        allow_empty_steps: bool,
    ) -> Result<(), PlanError> {
        if self.id.0.trim().is_empty() {
            return Err(PlanError::EmptyId("环节"));
        }
        if self.name.chars().count() > super::STAGE_NAME_MAX_CHARS {
            return Err(PlanError::NameTooLong {
                field: "环节",
                max: super::STAGE_NAME_MAX_CHARS,
            });
        }
        if !allow_empty_steps && self.steps.is_empty() {
            return Err(PlanError::EmptyStage(self.id.0.clone()));
        }

        let mut step_ids = HashSet::new();
        for step in &self.steps {
            if step.id.0.trim().is_empty() {
                return Err(PlanError::EmptyId("步骤"));
            }
            if !step_ids.insert(&step.id) {
                return Err(PlanError::DuplicateStepId(step.id.0.clone()));
            }
            step.validate_action()?;
        }

        if let Some(template_id) = &self.template_id
            && !known_templates.contains(template_id)
        {
            return Err(PlanError::UnknownStageTemplate {
                stage: self.id.0.clone(),
                template: template_id.0.clone(),
            });
        }

        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 步骤：坐标、键鼠录制与延迟可同时存在，但至少一项。
pub struct Step {
    /// 步骤唯一标识。
    pub id: StepId,
    /// 步骤说明（如「点击传送员」）。
    pub name: String,
    /// 是否为 UI 操作：直接换算屏幕坐标后执行键鼠，不寻路靠近。
    #[serde(default)]
    pub is_ui_operation: bool,
    /// 叠层圈选经人物坐标锚点换算后的地图格坐标。
    pub coordinate: Option<Point>,
    /// 叠层圈选录制时的固定屏幕内部坐标（1024×768），UI 操作直接点击该点。
    #[serde(default)]
    pub screen_point: Option<Point>,
    /// 执行后等待的毫秒数；与坐标、键鼠平级。
    #[serde(default)]
    pub delay_ms: Option<u64>,
    /// 键盘 / 鼠标录制序列。
    pub input: Option<Vec<InputEvent>>,
}

impl Step {
    /// 是否配置了大于 0 的步骤延迟。
    pub fn has_delay(&self) -> bool {
        self.delay_ms.is_some_and(|milliseconds| milliseconds > 0)
    }

    /// 坐标、键鼠与延迟可同时存在；至少一项且键鼠序列不能为空。
    pub fn has_recording(&self) -> bool {
        self.coordinate.is_some()
            || self.has_delay()
            || self.input.as_ref().is_some_and(|events| !events.is_empty())
    }

    /// 校验步骤动作：至少一项录制；UI 操作必须已录制坐标。
    pub fn validate_action(&self) -> Result<(), PlanError> {
        if !self.has_recording() {
            return Err(PlanError::StepWithoutAction(self.id.0.clone()));
        }
        if self.is_ui_operation && self.coordinate.is_none() {
            return Err(PlanError::UiOperationRequiresCoordinate(
                self.id.0.clone(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 窗口坐标点（左上角为原点）。
pub struct Point {
    /// 地图格 X。
    pub x: u32,
    /// 地图格 Y。
    pub y: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
/// 键鼠录制事件。
pub enum InputEvent {
    /// 键盘按键。
    Key {
        /// 键名（如 `F2`）。
        key: String,
        /// true = 按下，false = 抬起。
        pressed: bool,
    },
    /// 鼠标按钮。
    MouseButton {
        /// 按钮。
        button: MouseButton,
        /// true = 按下，false = 抬起。
        pressed: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 鼠标按钮。
pub enum MouseButton {
    /// 左键。
    Left,
    /// 右键（录制时保留为取消键）。
    Right,
    /// 中键。
    Middle,
}
