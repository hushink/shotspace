//! 方案域数据模型。
//!
//! 命名分级：方案 `Plan` → 路线 `Route` → 环节 `Stage` → 步骤 `Step`；
//! 运行中的游戏窗口称「实例」，实例与方案的绑定关系不属于本模块。
//!
//! 配置以 JSON 持久化（camelCase），字段名与前端 Tauri 命令直接对齐。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// 方案库最多容纳的方案数。
pub const MAX_PLANS: usize = 20;
/// 方案名称最少字符数。
pub const PLAN_NAME_MIN_CHARS: usize = 2;
/// 方案名称最多字符数。
pub const PLAN_NAME_MAX_CHARS: usize = 12;
/// 路线名称最多字符数。
pub const ROUTE_NAME_MAX_CHARS: usize = 16;
/// 环节名称最多字符数。
pub const STAGE_NAME_MAX_CHARS: usize = 24;
/// 地图模板名称最多字符数。
pub const TEMPLATE_NAME_MAX_CHARS: usize = 24;

mod error;
mod ids;
mod recognition;
mod recognition_eval;
mod route;
mod template;
mod time;
mod window;

pub use error::*;
pub use ids::*;
pub use recognition::*;
pub use recognition_eval::*;
pub use route::*;
pub use template::*;
pub use time::*;
pub use window::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 方案；对应设计稿「方案库」中的一项。
pub struct Plan {
    /// 方案唯一标识。
    pub id: PlanId,
    /// 方案名称（2–12 字，库内唯一）。
    pub name: String,
    /// 是否启用；关闭后不参与运行。
    pub enabled: bool,
    /// 创建时间（Unix 毫秒）。
    pub created_at: i64,
    /// 最近修改时间（Unix 毫秒）。
    pub updated_at: i64,
    /// 窗口绑定
    pub window_binding: WindowBinding,
    /// 地图模板
    pub map_templates: Vec<MapTemplate>,
    /// 进图路线
    pub route_plan: RoutePlan,
}

impl Plan {
    /// 新建方案默认开启，并带 1 条空路线与 1 个空默认模板。
    pub fn new(id: impl Into<PlanId>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            enabled: true,
            created_at: 0,
            updated_at: 0,
            window_binding: WindowBinding::default(),
            map_templates: vec![MapTemplate {
                id: TemplateId::from("default"),
                name: "默认模板".into(),
                is_default: true,
                inherit_default: true,
                recognition_items: Vec::new(),
                disabled_items: Vec::new(),
            }],
            route_plan: RoutePlan {
                rotation: RotationStrategy::default(),
                routes: vec![Route {
                    template_id: None,
                    id: RouteId::from("route-1"),
                    name: "路线 01".into(),
                    enabled: true,
                    time_window: None,
                    stages: Vec::new(),
                }],
            },
        }
    }

    /// 校验方案结构、命名与引用关系；不检查必录项是否已配置。
    pub fn validate(&self) -> Result<(), PlanError> {
        if self.id.0.trim().is_empty() {
            return Err(PlanError::EmptyId("方案"));
        }

        let name_chars = self.name.chars().count();
        if !(PLAN_NAME_MIN_CHARS..=PLAN_NAME_MAX_CHARS).contains(&name_chars) {
            return Err(PlanError::PlanNameLength);
        }

        if self
            .map_templates
            .iter()
            .filter(|template| template.is_default)
            .count()
            > 1
        {
            return Err(PlanError::MultipleDefaultTemplates);
        }

        let mut template_ids = HashSet::new();
        let mut template_names = HashSet::new();
        for template in &self.map_templates {
            template.validate()?;
            if !template_ids.insert(&template.id) {
                return Err(PlanError::DuplicateTemplateId(template.id.0.clone()));
            }
            if !template_names.insert(template.name.as_str()) {
                return Err(PlanError::DuplicateTemplateName(template.name.clone()));
            }
        }

        let known_templates: HashSet<TemplateId> = self
            .map_templates
            .iter()
            .map(|template| template.id.clone())
            .collect();
        let mut route_ids = HashSet::new();
        for route in &self.route_plan.routes {
            if !route_ids.insert(&route.id) {
                return Err(PlanError::DuplicateRouteId(route.id.0.clone()));
            }
            route.validate(&known_templates)?;
        }

        self.window_binding.validate()?;

        Ok(())
    }

    /// 启动前置校验：方案结构合法，且所有被引用的模板必录项已就绪。
    pub fn can_start(&self) -> Result<(), PlanError> {
        self.validate()?;

        let default_template = self.default_template();
        let mut template_ids: Vec<TemplateId> = Vec::new();
        for route in &self.route_plan.routes {
            for stage in &route.stages {
                let template_id = stage.template_id.as_ref()
                    .or(route.template_id.as_ref())
                    .or_else(|| default_template.map(|template| &template.id))
                    .ok_or(PlanError::DefaultTemplateMissing)?;
                if !template_ids.contains(template_id) {
                    template_ids.push(template_id.clone());
                }
            }
        }
        if template_ids.is_empty()
            && let Some(default_template) = default_template
        {
            template_ids.push(default_template.id.clone());
        }

        for template_id in template_ids {
            let readiness = self.template_readiness(&template_id);
            if !readiness.is_ready() {
                return Err(PlanError::TemplateNotReady(
                    template_id.0.clone(),
                    readiness.missing,
                ));
            }
        }

        Ok(())
    }

    /// 按 ID 查找地图模板。
    pub fn template(&self, id: &TemplateId) -> Option<&MapTemplate> {
        self.map_templates
            .iter()
            .find(|template| &template.id == id)
    }

    /// 查找默认地图模板；设计稿允许「取消默认」，因此可能为空。
    pub fn default_template(&self) -> Option<&MapTemplate> {
        self.map_templates
            .iter()
            .find(|template| template.is_default)
    }

    /// 非默认模板优先取自身覆盖项，其余回落到默认模板。
    pub fn effective_config(
        &self,
        template_id: &TemplateId,
        item: RecognitionItemId,
    ) -> Option<EffectiveConfig<'_>> {
        let template = self.template(template_id)?;

        if template.is_disabled(item) {
            return None;
        }

        if let Some(config) = template.config(item) {
            return Some(EffectiveConfig {
                config,
                source: ConfigSource::Own,
            });
        }

        if template.is_default || !template.inherit_default {
            return None;
        }

        self.default_template().and_then(|default| {
            default.config(item).map(|config| EffectiveConfig {
                config,
                source: ConfigSource::Inherited,
            })
        })
    }

    /// 模板自身覆盖的识别项数量。
    pub fn override_count(&self, template_id: &TemplateId) -> usize {
        self.template(template_id)
            .map_or(0, |template| template.recognition_items.len())
    }

    /// 模板从默认模板继承的识别项数量。
    pub fn inherited_count(&self, template_id: &TemplateId) -> usize {
        match self.template(template_id) {
            Some(template)
                if !template.is_default
                    && template.inherit_default
                    && self.default_template().is_some() =>
            {
                RECOGNITION_ITEMS
                    .len()
                    .saturating_sub(template.recognition_items.len())
                    .saturating_sub(template.disabled_items.len())
            }
            _ => 0,
        }
    }

    /// 计算模板必录项的就绪状态。
    pub fn template_readiness(&self, template_id: &TemplateId) -> TemplateReadiness {
        let missing = RECOGNITION_ITEMS
            .iter()
            .copied()
            .filter(|item| item.required() && self.effective_config(template_id, *item).is_none())
            .collect();

        TemplateReadiness { missing }
    }

    /// 重命名模板；环节通过 ID 引用，不受影响。
    pub fn rename_template(
        &mut self,
        id: &TemplateId,
        name: impl Into<String>,
    ) -> Result<(), PlanError> {
        let name = name.into();
        if name.chars().count() > TEMPLATE_NAME_MAX_CHARS {
            return Err(PlanError::NameTooLong {
                field: "地图模板",
                max: TEMPLATE_NAME_MAX_CHARS,
            });
        }
        if self
            .map_templates
            .iter()
            .any(|template| &template.id != id && template.name == name)
        {
            return Err(PlanError::DuplicateTemplateName(name));
        }

        let template = self
            .map_templates
            .iter_mut()
            .find(|template| &template.id == id)
            .ok_or_else(|| PlanError::TemplateNotFound(id.0.clone()))?;
        template.name = name;
        Ok(())
    }

    /// 设置默认模板；其余模板的默认标记会被清除。
    pub fn set_default_template(&mut self, id: &TemplateId) -> Result<(), PlanError> {
        if self.template(id).is_none() {
            return Err(PlanError::TemplateNotFound(id.0.clone()));
        }
        for template in &mut self.map_templates {
            template.is_default = &template.id == id;
        }
        Ok(())
    }

    /// 复制模板为独立副本；副本不是默认模板。
    pub fn duplicate_template(
        &mut self,
        id: &TemplateId,
        new_id: impl Into<TemplateId>,
        name: impl Into<String>,
    ) -> Result<TemplateId, PlanError> {
        let source = self
            .template(id)
            .cloned()
            .ok_or_else(|| PlanError::TemplateNotFound(id.0.clone()))?;
        let new_id = new_id.into();
        let name = name.into();

        if name.chars().count() > TEMPLATE_NAME_MAX_CHARS {
            return Err(PlanError::NameTooLong {
                field: "地图模板",
                max: TEMPLATE_NAME_MAX_CHARS,
            });
        }
        if self
            .map_templates
            .iter()
            .any(|template| template.name == name)
        {
            return Err(PlanError::DuplicateTemplateName(name));
        }

        self.map_templates.push(MapTemplate {
            id: new_id.clone(),
            name,
            is_default: false,
            inherit_default: source.inherit_default,
            recognition_items: source.recognition_items,
            disabled_items: source.disabled_items,
        });

        Ok(new_id)
    }

    /// 删除模板；默认模板不可删除。
    pub fn remove_template(&mut self, id: &TemplateId) -> Result<MapTemplate, PlanError> {
        let index = self
            .map_templates
            .iter()
            .position(|template| &template.id == id)
            .ok_or_else(|| PlanError::TemplateNotFound(id.0.clone()))?;
        if self.map_templates[index].is_default {
            return Err(PlanError::CannotDeleteDefaultTemplate);
        }

        Ok(self.map_templates.remove(index))
    }
}

/// 方案库，最多 20 个方案。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanLibrary {
    /// 方案列表。
    pub plans: Vec<Plan>,
}

impl PlanLibrary {
    /// 按 ID 查找方案。
    pub fn get(&self, id: &PlanId) -> Option<&Plan> {
        self.plans.iter().find(|plan| &plan.id == id)
    }

    /// 新增方案；校验名称、数量上限与方案结构。
    pub fn add(&mut self, plan: Plan) -> Result<(), PlanError> {
        validate_plan_name(&plan.name)?;
        if self.plans.len() >= MAX_PLANS {
            return Err(PlanError::PlanLimit(MAX_PLANS));
        }
        if self.plans.iter().any(|existing| existing.name == plan.name) {
            return Err(PlanError::DuplicatePlanName(plan.name.clone()));
        }
        plan.validate()?;
        self.plans.push(plan);
        Ok(())
    }

    /// 重命名方案；名称需符合长度要求且库内唯一。
    pub fn rename(&mut self, id: &PlanId, name: impl Into<String>) -> Result<(), PlanError> {
        let name = name.into();
        validate_plan_name(&name)?;
        if self
            .plans
            .iter()
            .any(|plan| &plan.id != id && plan.name == name)
        {
            return Err(PlanError::DuplicatePlanName(name));
        }

        let plan = self
            .plans
            .iter_mut()
            .find(|plan| &plan.id == id)
            .ok_or_else(|| PlanError::PlanNotFound(id.0.clone()))?;
        plan.name = name;
        Ok(())
    }

    /// 深拷贝方案；副本与原件参数互不影响。
    pub fn duplicate(
        &mut self,
        id: &PlanId,
        new_id: impl Into<PlanId>,
        new_name: impl Into<String>,
    ) -> Result<PlanId, PlanError> {
        let mut copy = self
            .get(id)
            .cloned()
            .ok_or_else(|| PlanError::PlanNotFound(id.0.clone()))?;
        let new_id = new_id.into();
        copy.id = new_id.clone();
        copy.name = new_name.into();
        self.add(copy)?;
        Ok(new_id)
    }

    /// 删除方案；是否仍被实例占用由调用方检查。
    pub fn remove(&mut self, id: &PlanId) -> Result<Plan, PlanError> {
        let index = self
            .plans
            .iter()
            .position(|plan| &plan.id == id)
            .ok_or_else(|| PlanError::PlanNotFound(id.0.clone()))?;
        Ok(self.plans.remove(index))
    }
}

pub(crate) fn validate_plan_name(name: &str) -> Result<(), PlanError> {
    let length = name.chars().count();
    if (PLAN_NAME_MIN_CHARS..=PLAN_NAME_MAX_CHARS).contains(&length) {
        Ok(())
    } else {
        Err(PlanError::PlanNameLength)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(hour: u8, minute: u8) -> TimeOfDay {
        TimeOfDay { hour, minute }
    }

    fn roi() -> Rect {
        Rect {
            x: 18,
            y: 812,
            width: 100,
            height: 28,
        }
    }

    fn number_config(item: RecognitionItemId) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Number(NumberRecognition {
                roi: roi(),
                parse: NumberParseRule::Segment {
                    delimiter: "/".into(),
                    segment: 2,
                    strip_prefix: Some("HP:".into()),
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn text_config(item: RecognitionItemId) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Text(TextRecognition {
                roi: roi(),
                parse: TextParseRule::Whole {
                    trim: true,
                    strip_wrapper: Some("★".into()),
                    max_chars: Some(24),
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn boolean_config(item: RecognitionItemId) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Boolean(BooleanRecognition {
                roi: roi(),
                method: BooleanRecognitionMethod::Ocr {
                    parse: BooleanParseRule::Contains {
                        value: "复活中".into(),
                    },
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn template_match_config(item: RecognitionItemId) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Boolean(BooleanRecognition {
                roi: roi(),
                method: BooleanRecognitionMethod::TemplateMatch(TemplateMatch {
                    template_image: "auto_on.png".into(),
                    similarity_threshold: 0.85,
                    color_fallback: Some(ColorFallback {
                        target_color: "#78B492".into(),
                        tolerance: 12,
                        min_pixel_ratio: 0.03,
                    }),
                }),
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn sample_plan() -> Plan {
        let default_id = TemplateId::from("tpl-default");
        let gom_id = TemplateId::from("tpl-gom");

        Plan {
            id: PlanId::from("plan-1"),
            name: "主号日常".into(),
            enabled: true,
            created_at: 1_760_000_000_000,
            updated_at: 1_760_000_000_000,
            window_binding: WindowBinding {
                match_rules: MatchRules {
                    groups: vec![RuleGroup {
                        id: RuleGroupId::from("rule-1"),
                        name: "主窗口".into(),
                        logic: RuleLogic::And,
                        conditions: vec![MatchCondition {
                            field: MatchField::ProcessName,
                            operator: MatchOperator::Prefix,
                            value: "Mir2".into(),
                        }],
                    }],
                    ..Default::default()
                },
                ..Default::default()
            },
            route_plan: RoutePlan {
                rotation: RotationStrategy::default(),
                routes: vec![Route {
                    template_id: None,
                    id: RouteId::from("route-1"),
                    name: "白天刷图".into(),
                    enabled: true,
                    time_window: Some(TimeWindow {
                        start: time(8, 0),
                        end: time(22, 0),
                    }),
                    stages: vec![Stage {
                        id: StageId::from("stage-1"),
                        name: "地图循环打怪".into(),
                        kind: StageKind::Grind,
                        map_name: "★元素王座★".into(),
                        template_id: Some(gom_id.clone()),
                        steps: vec![
                            Step {
                                id: StepId::from("step-1"),
                                name: "点击「传送员」".into(),
                                is_ui_operation: true,
                                screen_point: None,
                                coordinate: Some(Point { x: 311, y: 340 }),
                                delay_ms: Some(500),
                                input: None,
                            },
                            Step {
                                id: StepId::from("step-2"),
                                name: "按 F2 打开背包".into(),
                                is_ui_operation: false,
                                screen_point: None,
                                coordinate: None,
                                delay_ms: None,
                                input: Some(vec![
                                    InputEvent::Key {
                                        key: "F2".into(),
                                        pressed: true,
                                    },
                                    InputEvent::Key {
                                        key: "F2".into(),
                                        pressed: false,
                                    },
                                ]),
                            },
                        ],
                    }],
                }],
            },
            map_templates: vec![
                MapTemplate {
                    id: default_id,
                    name: "复古通用".into(),
                    is_default: true,
                    inherit_default: true,
                    recognition_items: vec![
                        text_config(RecognitionItemId::CurrentMap),
                        text_config(RecognitionItemId::CharacterPosition),
                        boolean_config(RecognitionItemId::AutoGrind),
                        template_match_config(RecognitionItemId::AutoLoot),
                        number_config(RecognitionItemId::Hp),
                    ],
                    disabled_items: Vec::new(),
                },
                MapTemplate {
                    id: gom_id,
                    name: "比奇省 · GOM".into(),
                    is_default: false,
                    inherit_default: true,
                    recognition_items: vec![text_config(RecognitionItemId::CurrentMap)],
                    disabled_items: Vec::new(),
                },
            ],
        }
    }

    #[test]
    fn plan_round_trips_through_camel_case_json() {
        let plan = sample_plan();
        let json = serde_json::to_value(&plan).expect("方案应能序列化");

        assert!(json.get("defaultTemplateId").is_none());
        assert_eq!(json["mapTemplates"][0]["isDefault"].as_bool(), Some(true));
        assert_eq!(json["mapTemplates"][1]["isDefault"].as_bool(), Some(false));
        assert_eq!(json["windowBinding"]["scanIntervalSeconds"], 60);
        assert_eq!(
            json["windowBinding"]["matchRules"]["secondaryCheck"]["minWidth"],
            1024
        );
        assert!(
            json.get("stages").is_none(),
            "环节归属于路线，不再挂在方案下"
        );
        assert!(
            json["routePlan"]["routes"][0]["stages"][0]["steps"][0]
                .get("action")
                .is_none(),
            "坐标与键鼠直接挂在步骤下"
        );
        assert_eq!(
            json["routePlan"]["routes"][0]["stages"][0]["steps"][0]["coordinate"]["x"],
            311
        );
        assert_eq!(
            json["routePlan"]["routes"][0]["stages"][0]["steps"][0]["delayMs"],
            500
        );
        assert_eq!(
            json["routePlan"]["routes"][0]["stages"][0]["steps"][1]["input"][0]["kind"],
            "key"
        );
        assert_eq!(
            json["mapTemplates"][1]["recognitionItems"][0]["config"]["dataType"],
            "text"
        );
        assert_eq!(
            json["mapTemplates"][1]["recognitionItems"][0]["config"]["parse"]["method"],
            "whole"
        );
        assert_eq!(
            json["mapTemplates"][0]["recognitionItems"][3]["config"]["dataType"],
            "boolean"
        );
        assert_eq!(
            json["mapTemplates"][0]["recognitionItems"][3]["config"]["method"]["kind"],
            "templateMatch"
        );

        let decoded: Plan = serde_json::from_value(json).expect("方案应能反序列化");
        assert_eq!(decoded, plan);
    }

    #[test]
    fn route_owns_its_stages_in_execution_order() {
        let mut plan = sample_plan();
        let mut second = plan.route_plan.routes[0].stages[0].clone();
        second.id = StageId::from("stage-2");
        second.name = "回城补给".into();
        plan.route_plan.routes[0].stages.push(second);

        assert!(plan.validate().is_ok());
        assert_eq!(plan.route_plan.routes[0].stages.len(), 2);
        assert_eq!(
            plan.route_plan.routes[0].stages[0].id,
            StageId::from("stage-1")
        );
        assert_eq!(
            plan.route_plan.routes[0].stages[1].id,
            StageId::from("stage-2")
        );

        let json = serde_json::to_value(&plan).expect("方案应能序列化");
        assert_eq!(json["routePlan"]["routes"][0]["stages"][1]["id"], "stage-2");
    }

    #[test]
    fn step_can_hold_coordinate_and_input_together() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-both"),
            name: "先点坐标再用快捷键".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: Some(Point { x: 128, y: 96 }),
            delay_ms: Some(300),
            input: Some(vec![InputEvent::Key {
                key: "F2".into(),
                pressed: true,
            }]),
        });

        assert!(plan.validate().is_ok());

        let json = serde_json::to_value(&plan).expect("方案应能序列化");
        let step = &json["routePlan"]["routes"][0]["stages"][0]["steps"][2];
        assert_eq!(step["coordinate"]["x"], 128);
        assert_eq!(step["input"][0]["key"], "F2");
    }

    #[test]
    fn delay_alone_satisfies_the_step_requirement() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-delay"),
            name: "等待 1200 ms 后继续".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: Some(1200),
            input: None,
        });

        assert!(plan.validate().is_ok());
        let json = serde_json::to_value(&plan).expect("方案应能序列化");
        let step = &json["routePlan"]["routes"][0]["stages"][0]["steps"][2];
        assert_eq!(step["delayMs"], 1200);
        assert!(step["input"].is_null());
    }

    #[test]
    fn zero_delay_does_not_count_as_a_recording() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-zero-delay"),
            name: "零延迟".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: Some(0),
            input: None,
        });

        assert!(matches!(
            plan.validate(),
            Err(PlanError::StepWithoutAction(id)) if id == "step-zero-delay"
        ));
    }

    #[test]
    fn input_events_no_longer_carry_delay() {
        let json = serde_json::json!({
            "kind": "delay",
            "milliseconds": 500
        });
        assert!(serde_json::from_value::<InputEvent>(json).is_err());
    }

    #[test]
    fn mouse_button_events_do_not_carry_coordinates() {
        let event = InputEvent::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        };

        let json = serde_json::to_value(&event).expect("事件应能序列化");
        assert_eq!(json["kind"], "mouseButton");
        assert_eq!(json["button"], "left");
        assert!(json.get("x").is_none());
        assert!(json.get("y").is_none());

        let decoded: InputEvent = serde_json::from_value(json).expect("事件应能反序列化");
        assert_eq!(decoded, event);
    }

    #[test]
    fn step_ui_operation_serializes_and_defaults_to_false() {
        let legacy: Step = serde_json::from_value(serde_json::json!({
            "id": "step-legacy",
            "name": "旧步骤",
            "coordinate": { "x": 1, "y": 2 },
            "delayMs": null,
            "input": null
        }))
        .expect("缺少 isUiOperation 的旧步骤应可反序列化");
        assert!(!legacy.is_ui_operation);

        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-ui"),
            name: "UI 点击".into(),
            is_ui_operation: true,
            screen_point: None,
            coordinate: Some(Point { x: 10, y: 20 }),
            delay_ms: None,
            input: None,
        });
        let json = serde_json::to_value(&plan).expect("方案应能序列化");
        let steps = &json["routePlan"]["routes"][0]["stages"][0]["steps"];
        assert_eq!(steps[0]["isUiOperation"], true);
        assert_eq!(steps[1]["isUiOperation"], false);
        assert_eq!(steps[2]["isUiOperation"], true);
        let decoded: Plan = serde_json::from_value(json).expect("方案应能反序列化");
        assert_eq!(decoded, plan);
    }

    #[test]
    fn step_screen_point_round_trips_through_camel_case_json() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-screen"),
            name: "UI 按钮".into(),
            is_ui_operation: true,
            screen_point: Some(Point { x: 800, y: 300 }),
            coordinate: Some(Point { x: 132, y: 152 }),
            delay_ms: None,
            input: None,
        });

        let json = serde_json::to_value(&plan).expect("方案应能序列化");
        let step = &json["routePlan"]["routes"][0]["stages"][0]["steps"][2];
        assert_eq!(step["screenPoint"]["x"], 800);
        assert_eq!(step["screenPoint"]["y"], 300);
        let decoded: Plan = serde_json::from_value(json).expect("方案应能反序列化");
        assert_eq!(decoded, plan);
    }

    #[test]
    fn ui_operation_step_requires_coordinate() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-ui-no-coordinate"),
            name: "无坐标 UI".into(),
            is_ui_operation: true,
            screen_point: None,
            coordinate: None,
            delay_ms: Some(300),
            input: None,
        });

        assert!(matches!(
            plan.validate(),
            Err(PlanError::UiOperationRequiresCoordinate(id))
                if id == "step-ui-no-coordinate"
        ));
    }

    #[test]
    fn step_requires_at_least_one_recording() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-empty"),
            name: "空步骤".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: None,
            input: None,
        });

        assert!(matches!(
            plan.validate(),
            Err(PlanError::StepWithoutAction(id)) if id == "step-empty"
        ));
    }

    #[test]
    fn empty_input_events_do_not_satisfy_the_step_requirement() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-empty-input"),
            name: "空键鼠".into(),
            is_ui_operation: false,
            screen_point: None,
            coordinate: None,
            delay_ms: None,
            input: Some(Vec::new()),
        });

        assert!(matches!(
            plan.validate(),
            Err(PlanError::StepWithoutAction(_))
        ));
    }

    #[test]
    fn duplicate_stage_ids_within_a_route_are_rejected() {
        let mut plan = sample_plan();
        let duplicate = plan.route_plan.routes[0].stages[0].clone();
        plan.route_plan.routes[0].stages.push(duplicate);

        assert!(matches!(
            plan.validate(),
            Err(PlanError::DuplicateStageId { .. })
        ));
    }

    #[test]
    fn recognition_catalog_matches_the_design() {
        assert_eq!(RECOGNITION_ITEMS.len(), 11);

        let required: Vec<_> = RECOGNITION_ITEMS
            .iter()
            .copied()
            .filter(|item| item.required())
            .collect();
        assert_eq!(
            required,
            vec![
                RecognitionItemId::CurrentMap,
                RecognitionItemId::CharacterPosition,
                RecognitionItemId::AutoGrind,
                RecognitionItemId::AutoLoot,
            ]
        );

        assert_eq!(RecognitionItemId::CurrentMap.data_type(), DataType::Text);
        assert_eq!(RecognitionItemId::Hp.data_type(), DataType::Number);
        assert_eq!(RecognitionItemId::IsDead.data_type(), DataType::Boolean);
    }

    #[test]
    fn template_overrides_inherit_from_the_default() {
        let plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");

        let own = plan
            .effective_config(&gom, RecognitionItemId::CurrentMap)
            .expect("模板自身覆盖项");
        assert_eq!(own.source, ConfigSource::Own);

        let inherited = plan
            .effective_config(&gom, RecognitionItemId::Hp)
            .expect("默认模板继承项");
        assert_eq!(inherited.source, ConfigSource::Inherited);
        assert_eq!(inherited.config, &number_config(RecognitionItemId::Hp));

        assert_eq!(plan.override_count(&gom), 1);
        assert_eq!(plan.inherited_count(&gom), 10);
    }

    #[test]
    fn blank_template_does_not_inherit_default_recognition() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.id == gom)
            .unwrap();
        template.inherit_default = false;

        assert!(plan
            .effective_config(&gom, RecognitionItemId::Hp)
            .is_none());
        assert!(plan
            .effective_config(&gom, RecognitionItemId::CurrentMap)
            .is_some());
        assert_eq!(plan.inherited_count(&gom), 0);
        assert!(!plan.template_readiness(&gom).is_ready());
    }

    #[test]
    fn readiness_reports_missing_required_items() {
        let plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        assert!(plan.template_readiness(&gom).is_ready());

        let mut incomplete = plan.clone();
        incomplete.map_templates[0]
            .recognition_items
            .retain(|config| config.item != RecognitionItemId::AutoLoot);

        let readiness = incomplete.template_readiness(&gom);
        assert!(!readiness.is_ready());
        assert_eq!(readiness.missing, vec![RecognitionItemId::AutoLoot]);
    }

    #[test]
    fn time_window_handles_cross_midnight() {
        let window = TimeWindow {
            start: time(22, 0),
            end: time(2, 0),
        };
        assert!(window.contains(time(23, 0)));
        assert!(window.contains(time(1, 59)));
        assert!(!window.contains(time(2, 0)));
        assert!(!window.contains(time(12, 0)));

        let all_day = TimeWindow {
            start: time(0, 0),
            end: time(0, 0),
        };
        assert!(all_day.contains(time(13, 30)));

        assert!(TimeOfDay::new(24, 0).is_err());
        assert!(TimeOfDay::new(7, 60).is_err());
    }

    #[test]
    fn plan_library_enforces_names_and_the_twenty_plan_limit() {
        let mut library = PlanLibrary::default();
        library.add(sample_plan()).expect("首个方案");

        let mut duplicate = sample_plan();
        duplicate.id = PlanId::from("plan-duplicate");
        assert!(matches!(
            library.add(duplicate),
            Err(PlanError::DuplicatePlanName(_))
        ));

        library
            .add(Plan::new(PlanId::from("plan-2"), "夜间挂机"))
            .expect("第二个方案");
        for index in 2..20 {
            library
                .add(Plan::new(
                    PlanId::from(format!("plan-{index}")),
                    format!("方案{index}"),
                ))
                .expect("未达上限");
        }
        assert_eq!(library.plans.len(), 20);

        let overflow = Plan::new(PlanId::from("plan-overflow"), "溢出方案");
        assert!(matches!(
            library.add(overflow),
            Err(PlanError::PlanLimit(20))
        ));

        let mut named = PlanLibrary::default();
        assert!(matches!(
            named.add(Plan::new(PlanId::from("plan-short"), "短")),
            Err(PlanError::PlanNameLength)
        ));
    }

    #[test]
    fn validation_rejects_a_parse_rule_that_does_not_match_the_item_type() {
        let mut plan = sample_plan();
        plan.map_templates[0]
            .recognition_items
            .push(RecognitionItemConfig {
                item: RecognitionItemId::MaxHp,
                config: RecognitionConfig::Text(TextRecognition {
                    roi: roi(),
                    parse: TextParseRule::Whole {
                        trim: true,
                        strip_wrapper: None,
                        max_chars: None,
                    },
                }),
                fallback: FailureFallback::default(),
            });

        assert!(matches!(
            plan.validate(),
            Err(PlanError::RecognitionTypeMismatch {
                item: RecognitionItemId::MaxHp
            })
        ));
    }

    #[test]
    fn template_match_validation_checks_threshold_and_color() {
        let mut plan = sample_plan();
        plan.map_templates[0]
            .recognition_items
            .push(template_match_config(RecognitionItemId::ReviveAvailable));
        plan.map_templates[0]
            .recognition_items
            .last_mut()
            .unwrap()
            .config = RecognitionConfig::Boolean(BooleanRecognition {
            roi: roi(),
            method: BooleanRecognitionMethod::TemplateMatch(TemplateMatch {
                template_image: "auto_on.png".into(),
                similarity_threshold: 1.5,
                color_fallback: None,
            }),
        });
        assert!(matches!(plan.validate(), Err(PlanError::InvalidThreshold)));

        plan.map_templates[0]
            .recognition_items
            .last_mut()
            .unwrap()
            .config = RecognitionConfig::Boolean(BooleanRecognition {
            roi: roi(),
            method: BooleanRecognitionMethod::TemplateMatch(TemplateMatch {
                template_image: "auto_on.png".into(),
                similarity_threshold: 0.85,
                color_fallback: Some(ColorFallback {
                    target_color: "78B492".into(),
                    tolerance: 12,
                    min_pixel_ratio: 0.03,
                }),
            }),
        });
        assert!(matches!(plan.validate(), Err(PlanError::InvalidColor(_))));
    }

    #[test]
    fn default_template_cannot_be_deleted_and_duplicates_are_independent() {
        let mut plan = sample_plan();
        let default_id = plan.default_template().expect("默认模板").id.clone();
        assert!(matches!(
            plan.remove_template(&default_id),
            Err(PlanError::CannotDeleteDefaultTemplate)
        ));

        let copy_id = TemplateId::from("tpl-copy");
        plan.duplicate_template(
            &TemplateId::from("tpl-gom"),
            copy_id.clone(),
            "比奇省 · GOM · 副本",
        )
        .expect("复制模板");
        assert!(!plan.template(&copy_id).unwrap().is_default);

        assert_eq!(
            plan.effective_config(&copy_id, RecognitionItemId::CurrentMap)
                .unwrap()
                .source,
            ConfigSource::Own
        );

        match &mut plan
            .map_templates
            .iter_mut()
            .find(|template| template.id == copy_id)
            .unwrap()
            .recognition_items[0]
            .config
        {
            RecognitionConfig::Text(recognition) => recognition.roi.width = 200,
            other => panic!("预期文本识别配置：{other:?}"),
        }
        let original_width = plan
            .map_templates
            .iter()
            .find(|template| template.id == TemplateId::from("tpl-gom"))
            .unwrap()
            .recognition_items[0]
            .roi()
            .width;
        assert_eq!(original_width, roi().width);
    }

    #[test]
    fn can_start_requires_all_required_recognitions() {
        let plan = sample_plan();
        assert!(plan.can_start().is_ok());

        let mut incomplete = plan.clone();
        incomplete.map_templates[0]
            .recognition_items
            .retain(|config| config.item != RecognitionItemId::AutoLoot);

        assert!(matches!(
            incomplete.can_start(),
            Err(PlanError::TemplateNotReady(_, missing))
                if missing == vec![RecognitionItemId::AutoLoot]
        ));
    }

    #[test]
    fn plan_library_renames_duplicates_and_removes_plans() {
        let mut library = PlanLibrary::default();
        library.add(sample_plan()).expect("首个方案");

        library
            .rename(&PlanId::from("plan-1"), "夜班挂机")
            .expect("重命名");
        assert_eq!(
            library.get(&PlanId::from("plan-1")).unwrap().name,
            "夜班挂机"
        );

        let copy_id = library
            .duplicate(
                &PlanId::from("plan-1"),
                PlanId::from("plan-copy"),
                "夜班挂机 2",
            )
            .expect("复制方案");
        assert_eq!(library.plans.len(), 2);
        assert_eq!(library.get(&copy_id).unwrap().name, "夜班挂机 2");
        assert_eq!(
            library.get(&copy_id).unwrap().map_templates[0].recognition_items,
            library.get(&PlanId::from("plan-1")).unwrap().map_templates[0].recognition_items
        );

        let removed = library.remove(&copy_id).expect("删除方案");
        assert_eq!(removed.id, copy_id);
        assert!(library.get(&copy_id).is_none());
    }

    #[test]
    fn template_rename_and_default_switching_keep_identity() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");

        plan.rename_template(&gom, "比奇 · GOM 新版")
            .expect("重命名模板");
        assert_eq!(plan.template(&gom).unwrap().name, "比奇 · GOM 新版");
        assert_eq!(
            plan.route_plan.routes[0].stages[0].template_id.as_ref(),
            Some(&gom)
        );

        let previous_default = plan.default_template().expect("原默认模板").id.clone();
        plan.set_default_template(&gom).expect("切换默认模板");
        assert_eq!(plan.default_template().expect("新默认模板").id, gom);
        assert!(!plan.template(&previous_default).unwrap().is_default);
        assert!(plan.template(&gom).unwrap().is_default);
        assert!(matches!(
            plan.remove_template(&gom),
            Err(PlanError::CannotDeleteDefaultTemplate)
        ));
    }

    #[test]
    fn at_most_one_template_may_be_default() {
        let mut plan = sample_plan();

        for template in &mut plan.map_templates {
            template.is_default = false;
        }
        assert!(plan.validate().is_ok(), "设计允许取消默认");

        plan.map_templates[0].is_default = true;
        plan.map_templates[1].is_default = true;
        assert!(matches!(
            plan.validate(),
            Err(PlanError::MultipleDefaultTemplates)
        ));
    }

    #[test]
    fn stage_without_template_binding_requires_a_default_template() {
        let mut plan = sample_plan();
        for template in &mut plan.map_templates {
            template.is_default = false;
        }
        plan.route_plan.routes[0].stages[0].template_id = None;

        assert!(matches!(
            plan.can_start(),
            Err(PlanError::DefaultTemplateMissing)
        ));
    }

    #[test]
    fn template_item_state_reports_inherited_overridden_and_disabled() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.id == gom)
            .expect("GOM 模板");

        assert_eq!(
            template.item_state(RecognitionItemId::CurrentMap),
            TemplateItemState::Overridden
        );
        assert_eq!(
            template.item_state(RecognitionItemId::Hp),
            TemplateItemState::Inherited
        );

        template
            .disable(RecognitionItemId::Hp)
            .expect("可选项目可禁用");
        assert_eq!(
            template.item_state(RecognitionItemId::Hp),
            TemplateItemState::Disabled
        );
        assert!(plan.effective_config(&gom, RecognitionItemId::Hp).is_none());
    }

    #[test]
    fn disabling_a_required_item_is_rejected() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.id == gom)
            .expect("GOM 模板");

        assert!(matches!(
            template.disable(RecognitionItemId::AutoGrind),
            Err(PlanError::CannotDisableRequiredItem(
                RecognitionItemId::AutoGrind
            ))
        ));
        template
            .recognition_items
            .push(number_config(RecognitionItemId::Hp));
        assert!(matches!(
            template.disable(RecognitionItemId::Hp),
            Err(PlanError::ItemBothOverriddenAndDisabled(
                RecognitionItemId::Hp
            ))
        ));
    }

    #[test]
    fn default_template_cannot_disable_items() {
        let mut plan = sample_plan();
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.is_default)
            .expect("默认模板");

        assert!(matches!(
            template.disable(RecognitionItemId::Hp),
            Err(PlanError::DefaultTemplateCannotDisable)
        ));
    }

    #[test]
    fn disabling_is_idempotently_rejected_and_enable_restores_inheritance() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.id == gom)
            .expect("GOM 模板");

        template.disable(RecognitionItemId::Hp).expect("首次禁用");
        assert!(matches!(
            template.disable(RecognitionItemId::Hp),
            Err(PlanError::DuplicateDisabledItem(RecognitionItemId::Hp))
        ));

        assert!(template.enable(RecognitionItemId::Hp));
        assert_eq!(
            template.item_state(RecognitionItemId::Hp),
            TemplateItemState::Inherited
        );
        assert!(!template.enable(RecognitionItemId::Hp));
    }

    #[test]
    fn disabled_items_are_validated() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let index = plan
            .map_templates
            .iter()
            .position(|template| template.id == gom)
            .expect("GOM 模板");

        plan.map_templates[index].disabled_items =
            vec![RecognitionItemId::Hp, RecognitionItemId::Hp];
        assert!(matches!(
            plan.validate(),
            Err(PlanError::DuplicateDisabledItem(RecognitionItemId::Hp))
        ));

        plan.map_templates[index].disabled_items = vec![RecognitionItemId::AutoGrind];
        assert!(matches!(
            plan.validate(),
            Err(PlanError::CannotDisableRequiredItem(
                RecognitionItemId::AutoGrind
            ))
        ));

        plan.map_templates[index]
            .recognition_items
            .push(number_config(RecognitionItemId::Hp));
        plan.map_templates[index].disabled_items = vec![RecognitionItemId::Hp];
        assert!(matches!(
            plan.validate(),
            Err(PlanError::ItemBothOverriddenAndDisabled(
                RecognitionItemId::Hp
            ))
        ));
    }

    #[test]
    fn inherited_count_excludes_disabled_items() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let disabled_count = {
            let template = plan
                .map_templates
                .iter_mut()
                .find(|template| template.id == gom)
                .expect("GOM 模板");
            template.disable(RecognitionItemId::Hp).expect("禁用 HP");
            template.disabled_count()
        };

        assert_eq!(plan.override_count(&gom), 1);
        assert_eq!(plan.inherited_count(&gom), 9);
        assert_eq!(disabled_count, 1);
    }

    #[test]
    fn empty_disabled_items_are_serialized_for_templates() {
        let plan = sample_plan();
        let json = serde_json::to_value(&plan).expect("序列化");
        assert_eq!(
            json["mapTemplates"][0]["disabledItems"],
            serde_json::json!([])
        );
    }

    #[test]
    fn disabled_items_round_trip_through_json() {
        let mut plan = sample_plan();
        let gom = TemplateId::from("tpl-gom");
        let template = plan
            .map_templates
            .iter_mut()
            .find(|template| template.id == gom)
            .expect("GOM 模板");
        template.disable(RecognitionItemId::Hp).expect("禁用 HP");

        let json = serde_json::to_value(&plan).expect("序列化");
        assert_eq!(json["mapTemplates"][1]["disabledItems"][0], "hp");

        let decoded: Plan = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, plan);
    }

    #[test]
    fn rule_group_logic_defaults_to_and_and_round_trips_or() {
        let mut plan = sample_plan();
        let json = serde_json::to_value(&plan).expect("序列化");
        assert_eq!(
            json["windowBinding"]["matchRules"]["groups"][0]["logic"],
            "and"
        );

        plan.window_binding.match_rules.groups[0].logic = RuleLogic::Or;
        let json = serde_json::to_value(&plan).expect("序列化");
        assert_eq!(
            json["windowBinding"]["matchRules"]["groups"][0]["logic"],
            "or"
        );

        let decoded: Plan = serde_json::from_value(json).expect("反序列化");
        assert_eq!(
            decoded.window_binding.match_rules.groups[0].logic,
            RuleLogic::Or
        );
    }

    #[test]
    fn failure_fallback_defaults_to_unknown_after_two_retries() {
        let fallback = FailureFallback::default();

        assert_eq!(fallback.retries, 2);
        assert_eq!(fallback.on_exhausted, ExhaustedFallback::Unknown);
        assert_eq!(fallback.max_attempts(), 3);
    }

    #[test]
    fn failure_fallback_round_trips_through_camel_case_json() {
        let fallback = FailureFallback {
            retries: 3,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };

        let json = serde_json::to_value(fallback).expect("序列化");
        assert_eq!(json["retries"], 3);
        assert_eq!(json["onExhausted"], "useLastValid");

        let decoded: FailureFallback = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, fallback);
    }

    #[test]
    fn recognition_config_without_fallback_defaults_to_unknown() {
        let config = number_config(RecognitionItemId::Hp);
        let mut json = serde_json::to_value(&config).expect("序列化");
        json.as_object_mut().expect("对象").remove("fallback");

        let decoded: RecognitionItemConfig = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded.fallback, FailureFallback::default());
    }

    #[test]
    fn recognition_config_keeps_an_explicit_last_valid_fallback() {
        let mut config = number_config(RecognitionItemId::Hp);
        config.fallback = FailureFallback {
            retries: 1,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };

        let json = serde_json::to_value(&config).expect("序列化");
        assert_eq!(json["fallback"]["onExhausted"], "useLastValid");

        let decoded: RecognitionItemConfig = serde_json::from_value(json).expect("反序列化");
        assert_eq!(decoded, config);
    }

    #[test]
    fn validate_rejects_an_empty_plan_id() {
        let mut plan = sample_plan();
        plan.id = PlanId::from("");

        assert_eq!(plan.validate(), Err(PlanError::EmptyId("方案")));
    }

    #[test]
    fn validate_rejects_duplicate_template_ids() {
        let mut plan = sample_plan();
        let duplicate = plan.map_templates[0].id.clone();
        plan.map_templates[1].id = duplicate.clone();

        assert_eq!(
            plan.validate(),
            Err(PlanError::DuplicateTemplateId(duplicate.0))
        );
    }

    #[test]
    fn validate_rejects_duplicate_route_ids() {
        let mut plan = sample_plan();
        let duplicate = plan.route_plan.routes[0].clone();
        plan.route_plan.routes.push(duplicate);

        assert_eq!(
            plan.validate(),
            Err(PlanError::DuplicateRouteId("route-1".into()))
        );
    }

    #[test]
    fn validate_rejects_duplicate_step_ids() {
        let mut plan = sample_plan();
        let stage = &mut plan.route_plan.routes[0].stages[0];
        let duplicate = stage.steps[0].id.clone();
        stage.steps[1].id = duplicate.clone();

        assert_eq!(
            plan.validate(),
            Err(PlanError::DuplicateStepId(duplicate.0))
        );
    }
}
