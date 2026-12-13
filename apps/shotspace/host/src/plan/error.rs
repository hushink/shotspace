use super::recognition::RecognitionItemId;

/// 方案模型校验与操作错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error("方案名称需为 2–12 个字符")]
    PlanNameLength,
    #[error("方案名称「{0}」已存在")]
    DuplicatePlanName(String),
    #[error("方案数量已达上限 {0} 个")]
    PlanLimit(usize),
    #[error("未找到方案：{0}")]
    PlanNotFound(String),
    #[error("{field}名称超过 {max} 个字符")]
    NameTooLong { field: &'static str, max: usize },
    #[error("{0} ID 不能为空")]
    EmptyId(&'static str),
    #[error("地图模板名称「{0}」重复")]
    DuplicateTemplateName(String),
    #[error("地图模板 ID「{0}」重复")]
    DuplicateTemplateId(String),
    #[error("路线 ID「{0}」重复")]
    DuplicateRouteId(String),
    #[error("步骤 ID「{0}」重复")]
    DuplicateStepId(String),
    #[error("必录项 {0:?} 不可禁用")]
    CannotDisableRequiredItem(RecognitionItemId),
    #[error("识别项 {0:?} 同时被覆盖和禁用")]
    ItemBothOverriddenAndDisabled(RecognitionItemId),
    #[error("识别项 {0:?} 重复禁用")]
    DuplicateDisabledItem(RecognitionItemId),
    #[error("默认模板不能禁用识别项")]
    DefaultTemplateCannotDisable,
    #[error("默认地图模板不存在")]
    DefaultTemplateMissing,
    #[error("只能有一个默认地图模板")]
    MultipleDefaultTemplates,
    #[error("未找到地图模板：{0}")]
    TemplateNotFound(String),
    #[error("默认地图模板不可删除")]
    CannotDeleteDefaultTemplate,
    #[error("识别项 {item:?} 的数据类型与识别方式不匹配")]
    RecognitionTypeMismatch { item: RecognitionItemId },
    #[error("识别区域必须大于 0")]
    EmptyRoi,
    #[error("识别项 {item:?} 重复")]
    DuplicateRecognitionItem { item: RecognitionItemId },
    #[error("环节 {0} 没有任何步骤")]
    EmptyStage(String),
    #[error("步骤 {0} 缺少坐标或键鼠动作")]
    StepWithoutAction(String),
    #[error("路线 {route} 中环节 ID {stage} 重复")]
    DuplicateStageId { route: String, stage: String },
    #[error("环节 {stage} 引用了不存在的模板 {template}")]
    UnknownStageTemplate { stage: String, template: String },
    #[error("补货清单最多 5 项")]
    PurchaseItemLimit,
    #[error("补货目标必须大于触发阈值：{0}")]
    InvalidPurchaseTarget(String),
    #[error("匹配规则组「{0}」为空")]
    EmptyRuleGroup(String),
    #[error("时段无效")]
    InvalidTime,
    #[error("数值范围无效：{0}")]
    InvalidRange(&'static str),
    #[error("颜色格式无效：{0}")]
    InvalidColor(String),
    #[error("模板相似度阈值必须在 0–1 之间")]
    InvalidThreshold,
    #[error("地图模板 {0} 缺少必录项：{1:?}")]
    TemplateNotReady(String, Vec<RecognitionItemId>),
}
