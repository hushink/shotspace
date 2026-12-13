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
/// 补货清单最多条目数。
pub const MAX_PURCHASE_ITEMS: usize = 5;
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

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

string_id!(
    /// 方案唯一标识。
    PlanId
);
string_id!(
    /// 路线唯一标识。
    RouteId
);
string_id!(
    /// 环节唯一标识。
    StageId
);
string_id!(
    /// 步骤唯一标识。
    StepId
);
string_id!(
    /// 地图模板唯一标识。
    TemplateId
);
string_id!(
    /// 匹配规则组唯一标识。
    RuleGroupId
);
string_id!(
    /// 补货条目唯一标识。
    PurchaseItemId
);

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
    #[error("地图模板名称「{0}」重复")]
    DuplicateTemplateName(String),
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

/// 一天中的时刻（时:分）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeOfDay {
    /// 小时（0–23）。
    pub hour: u8,
    /// 分钟（0–59）。
    pub minute: u8,
}

impl TimeOfDay {
    /// 构造时刻，并校验小时与分钟范围。
    pub fn new(hour: u8, minute: u8) -> Result<Self, PlanError> {
        if hour < 24 && minute < 60 {
            Ok(Self { hour, minute })
        } else {
            Err(PlanError::InvalidTime)
        }
    }

    /// 转换为自零点起的分钟数。
    pub fn minutes(self) -> u16 {
        u16::from(self.hour) * 60 + u16::from(self.minute)
    }
}

/// 路线生效时段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeWindow {
    /// 开始时刻。
    pub start: TimeOfDay,
    /// 结束时刻；早于开始表示跨零点（如 22:00–02:00）。
    pub end: TimeOfDay,
}

impl TimeWindow {
    /// 起点等于终点视为全天；起点晚于终点视为跨零点（如 22:00–02:00）。
    pub fn contains(&self, at: TimeOfDay) -> bool {
        let start = self.start.minutes();
        let end = self.end.minutes();
        let at = at.minutes();

        if start == end {
            true
        } else if start < end {
            at >= start && at < end
        } else {
            at >= start || at < end
        }
    }
}

/// 窗口坐标系中的矩形区域（用于识别项 ROI）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    /// 左上角 X（窗口坐标）。
    pub x: u32,
    /// 左上角 Y（窗口坐标）。
    pub y: u32,
    /// 宽度（像素）。
    pub width: u32,
    /// 高度（像素）。
    pub height: u32,
}

impl Rect {
    /// 右边界 X（x + width）。
    pub fn right(self) -> u32 {
        self.x.saturating_add(self.width)
    }

    /// 下边界 Y（y + height）。
    pub fn bottom(self) -> u32 {
        self.y.saturating_add(self.height)
    }
}

/// 固定的 16 个识别项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecognitionItemId {
    /// 当前地图（必录，文本）。
    CurrentMap,
    /// 人物坐标（必录，文本）。
    CharacterPosition,
    /// 自动挂机开关（必录，布尔）。
    AutoGrind,
    /// 自动捡物开关（必录，布尔）。
    AutoLoot,
    /// 当前 HP（数值）。
    Hp,
    /// 总 HP（数值）。
    MaxHp,
    /// 当前 MP（数值）。
    Mp,
    /// 总 MP（数值）。
    MaxMp,
    /// 等级（数值）。
    Level,
    /// 人物吸血（数值）。
    Lifesteal,
    /// 怪物伤害（数值）。
    MonsterDamage,
    /// 人物爆率（数值）。
    DropRate,
    /// 精神倍力（数值）。
    SpiritMultiplier,
    /// 复活可用状态（布尔）。
    ReviveAvailable,
    /// 是否死亡（布尔）。
    IsDead,
    /// 当前网速（数值）。
    NetworkSpeed,
}

/// 全部识别项；必录 4 项排在最前。
pub const RECOGNITION_ITEMS: [RecognitionItemId; 16] = [
    RecognitionItemId::CurrentMap,
    RecognitionItemId::CharacterPosition,
    RecognitionItemId::AutoGrind,
    RecognitionItemId::AutoLoot,
    RecognitionItemId::Hp,
    RecognitionItemId::MaxHp,
    RecognitionItemId::Mp,
    RecognitionItemId::MaxMp,
    RecognitionItemId::Level,
    RecognitionItemId::Lifesteal,
    RecognitionItemId::MonsterDamage,
    RecognitionItemId::DropRate,
    RecognitionItemId::SpiritMultiplier,
    RecognitionItemId::ReviveAvailable,
    RecognitionItemId::IsDead,
    RecognitionItemId::NetworkSpeed,
];

/// 识别项的数据类型；由数据项固定，不可修改。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataType {
    /// 数值。
    Number,
    /// 文本。
    Text,
    /// 布尔。
    Boolean,
}

impl RecognitionItemId {
    /// 中文显示名。
    pub fn display_name(self) -> &'static str {
        match self {
            Self::CurrentMap => "当前地图",
            Self::CharacterPosition => "人物坐标",
            Self::AutoGrind => "自动挂机",
            Self::AutoLoot => "自动捡物",
            Self::Hp => "HP",
            Self::MaxHp => "总HP",
            Self::Mp => "MP",
            Self::MaxMp => "总MP",
            Self::Level => "等级",
            Self::Lifesteal => "人物吸血",
            Self::MonsterDamage => "怪物伤害",
            Self::DropRate => "人物爆率",
            Self::SpiritMultiplier => "精神倍力",
            Self::ReviveAvailable => "复活可用状态",
            Self::IsDead => "是否死亡",
            Self::NetworkSpeed => "当前网速",
        }
    }

    /// 该项固定的数据类型。
    pub fn data_type(self) -> DataType {
        match self {
            Self::CurrentMap | Self::CharacterPosition => DataType::Text,
            Self::AutoGrind | Self::AutoLoot | Self::ReviveAvailable | Self::IsDead => {
                DataType::Boolean
            }
            Self::Hp
            | Self::MaxHp
            | Self::Mp
            | Self::MaxMp
            | Self::Level
            | Self::Lifesteal
            | Self::MonsterDamage
            | Self::DropRate
            | Self::SpiritMultiplier
            | Self::NetworkSpeed => DataType::Number,
        }
    }

    /// 是否为必录项（当前地图、人物坐标、自动挂机、自动捡物）。
    pub fn required(self) -> bool {
        matches!(
            self,
            Self::CurrentMap | Self::CharacterPosition | Self::AutoGrind | Self::AutoLoot
        )
    }
}

/// 数据类型决定识别方式：数值 / 文本只有 OCR；布尔可选 OCR 或模板匹配。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "dataType", rename_all = "camelCase")]
pub enum RecognitionConfig {
    /// 数值项：仅 OCR。
    Number(NumberRecognition),
    /// 文本项：仅 OCR。
    Text(TextRecognition),
    /// 布尔项：OCR 或模板匹配。
    Boolean(BooleanRecognition),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 数值识别项：ROI + OCR 数值解析。
pub struct NumberRecognition {
    /// 识别区域。
    pub roi: Rect,
    /// OCR 下的数值解析方式。
    pub parse: NumberParseRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 文本识别项：ROI + OCR 文本解析。
pub struct TextRecognition {
    /// 识别区域。
    pub roi: Rect,
    /// OCR 下的文本解析方式。
    pub parse: TextParseRule,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 布尔识别项：ROI + 识别方式。
pub struct BooleanRecognition {
    /// 识别区域。
    pub roi: Rect,
    /// OCR 或模板匹配。
    pub method: BooleanRecognitionMethod,
}

/// 布尔项先选识别方式；OCR 再选判为真的条件，模板匹配则配置模板图与阈值。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BooleanRecognitionMethod {
    /// OCR：按“判为真”的条件解析。
    Ocr {
        /// 判为真的条件。
        parse: BooleanParseRule,
    },
    /// 模板匹配：按模板相似度判定，可带颜色兜底。
    TemplateMatch(TemplateMatch),
}

impl RecognitionConfig {
    /// 该配置对应的数据类型。
    pub fn data_type(&self) -> DataType {
        match self {
            Self::Number(_) => DataType::Number,
            Self::Text(_) => DataType::Text,
            Self::Boolean(_) => DataType::Boolean,
        }
    }

    fn validate(&self) -> Result<(), PlanError> {
        let roi = match self {
            Self::Number(recognition) => recognition.roi,
            Self::Text(recognition) => recognition.roi,
            Self::Boolean(recognition) => recognition.roi,
        };
        if roi.width == 0 || roi.height == 0 {
            return Err(PlanError::EmptyRoi);
        }

        if let Self::Boolean(BooleanRecognition {
            method: BooleanRecognitionMethod::TemplateMatch(spec),
            ..
        }) = self
        {
            if !(0.0..=1.0).contains(&spec.similarity_threshold) {
                return Err(PlanError::InvalidThreshold);
            }
            if let Some(fallback) = &spec.color_fallback
                && !is_hex_color(&fallback.target_color)
            {
                return Err(PlanError::InvalidColor(fallback.target_color.clone()));
            }
        }

        Ok(())
    }
}

/// 数值解析方式（OCR）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum NumberParseRule {
    /// 分段取值：按分隔符切段后取第 N 段。
    Segment {
        /// 分隔符。
        delimiter: String,
        /// 段序（从 1 开始）。
        segment: u16,
        /// 去前缀（如 `HP:`）。
        strip_prefix: Option<String>,
    },
    /// 正则提取：用捕获组抠出目标。
    Regex {
        /// 正则表达式。
        pattern: String,
        /// 捕获组序号。
        capture_group: u16,
        /// 去千分位。
        strip_thousands: bool,
    },
    /// 第几个数字：从左到右取第 N 个数字。
    NthNumber {
        /// 序位（从 1 开始）。
        index: u16,
        /// 忽略小数。
        ignore_decimals: bool,
        /// 忽略千分位。
        ignore_thousands: bool,
    },
    /// 整段文本：只保留数字再转数值。
    WholeText {
        /// 仅保留数字。
        digits_only: bool,
        /// 小数位。
        decimals: u8,
        /// 空值时沿用上次。
        keep_last_on_empty: bool,
    },
}

/// 文本解析方式（OCR）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum TextParseRule {
    /// 整段文本：保留整段，仅做去空白与前后缀。
    Whole {
        /// 去空白。
        trim: bool,
        /// 去前后缀（如 `★`）。
        strip_wrapper: Option<String>,
        /// 输出长度上限（字）。
        max_chars: Option<u16>,
    },
    /// 正则提取：用捕获组抠出目标。
    Regex {
        /// 正则表达式。
        pattern: String,
        /// 捕获组序号。
        capture_group: u16,
        /// 去空白。
        trim: bool,
    },
    /// 分段取值：按分隔符切段后取一段。
    Segment {
        /// 分隔符。
        delimiter: String,
        /// 段序（从 1 开始）。
        segment: u16,
        /// 去空白。
        trim: bool,
    },
    /// 关键词匹配：命中关键词才取整段。
    Keyword {
        /// 关键词。
        keyword: String,
        /// 命中时取整段。
        keep_whole_on_hit: bool,
        /// 未命中时置空。
        empty_on_miss: bool,
    },
}

/// 布尔 OCR 的“判为真”条件；命中为真，未命中即为假。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "condition", rename_all = "camelCase")]
pub enum BooleanParseRule {
    /// 文本包含该词即为真。
    Contains {
        /// 要包含的词。
        value: String,
    },
    /// 整段文本相等才为真。
    Equals {
        /// 要相等的值。
        value: String,
    },
    /// 命中正则即为真。
    Regex {
        /// 正则表达式。
        pattern: String,
    },
    /// 区域里有字即为真。
    NotEmpty,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 模板匹配配置：模板图 + 相似度阈值 + 可选颜色兜底。
pub struct TemplateMatch {
    /// 模板图文件名（如 `auto_on.png`）。
    pub template_image: String,
    /// 相似度阈值（0–1）。
    pub similarity_threshold: f32,
    /// 模板相似度不足时启用的颜色兜底。
    pub color_fallback: Option<ColorFallback>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 颜色兜底：模板不达标时在整个 ROI 内扫描目标色。
pub struct ColorFallback {
    /// 目标颜色（`#RRGGBB`）。
    pub target_color: String,
    /// 颜色容差。
    pub tolerance: u8,
    /// 命中像素占比下限（0–1，如 0.03 表示 3%）。
    pub min_pixel_ratio: f32,
}

/// 识别失败重试耗尽后的兜底方式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExhaustedFallback {
    /// 置为 `Unknown`（默认）。
    #[default]
    Unknown,
    /// 沿用上次有效值。
    UseLastValid,
}

/// 单个识别项的失败兜底策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureFallback {
    /// 识别失败后的重试次数。
    pub retries: u8,
    /// 重试耗尽后的处理方式。
    pub on_exhausted: ExhaustedFallback,
}

impl Default for FailureFallback {
    fn default() -> Self {
        Self {
            retries: 2,
            on_exhausted: ExhaustedFallback::Unknown,
        }
    }
}

impl FailureFallback {
    /// 包含首次尝试在内的最大尝试次数。
    pub const fn max_attempts(self) -> u8 {
        self.retries.saturating_add(1)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 一个识别项的完整配置。
pub struct RecognitionItemConfig {
    /// 识别项；数据类型由数据项固定。
    pub item: RecognitionItemId,
    /// 识别配置；变体必须与数据项的数据类型一致。
    pub config: RecognitionConfig,
    /// 识别失败后的兜底策略。
    #[serde(default)]
    pub fallback: FailureFallback,
}

impl RecognitionItemConfig {
    /// 该识别项配置的数据类型。
    pub fn data_type(&self) -> DataType {
        self.config.data_type()
    }

    /// 该识别项配置的 ROI。
    pub fn roi(&self) -> Rect {
        match &self.config {
            RecognitionConfig::Number(recognition) => recognition.roi,
            RecognitionConfig::Text(recognition) => recognition.roi,
            RecognitionConfig::Boolean(recognition) => recognition.roi,
        }
    }

    /// 校验配置与识别项的数据类型是否一致，以及 ROI / 阈值等约束。
    pub fn validate(&self) -> Result<(), PlanError> {
        if self.data_type() != self.item.data_type() {
            return Err(PlanError::RecognitionTypeMismatch { item: self.item });
        }
        self.config.validate()
    }
}

fn is_hex_color(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7 && bytes[0] == b'#' && bytes[1..].iter().all(|byte| byte.is_ascii_hexdigit())
}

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
    /// 本模板覆盖的识别项。
    pub recognition_items: Vec<RecognitionItemConfig>,
    /// 本模板显式禁用的识别项；仅非默认模板可设置。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub disabled_items: Vec<RecognitionItemId>,
}

impl MapTemplate {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 匹配规则组；组内条件全部满足（AND），组间任一满足（OR）。
pub struct RuleGroup {
    /// 规则组唯一标识。
    pub id: RuleGroupId,
    /// 规则组名称（如「主窗口」「兼容备用」）。
    pub name: String,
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

/// 匹配规则。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchRules {
    /// 规则组：组间 OR，组内条件全部 AND。
    pub groups: Vec<RuleGroup>,
    /// 命中后的二次确认。
    pub secondary_check: SecondaryCheck,
}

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
    /// 生效时段；留空表示不限时段。
    pub time_window: Option<TimeWindow>,
    /// 环节从属于路线，`Vec` 顺序即线内执行顺序。
    pub stages: Vec<Stage>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 步骤：坐标与键鼠录制可同时存在，但至少一项。
pub struct Step {
    /// 步骤唯一标识。
    pub id: StepId,
    /// 步骤说明（如「点击传送员」）。
    pub name: String,
    /// 叠层圈选得到的窗口坐标。
    pub coordinate: Option<Point>,
    /// 键盘 / 鼠标录制序列。
    pub input: Option<Vec<InputEvent>>,
}

impl Step {
    /// 坐标与键鼠可同时存在；至少一项且键鼠序列不能为空。
    pub fn has_recording(&self) -> bool {
        self.coordinate.is_some() || self.input.as_ref().is_some_and(|events| !events.is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 窗口坐标点（左上角为原点）。
pub struct Point {
    /// X 坐标。
    pub x: u32,
    /// Y 坐标。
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
    /// 事件间延迟。
    Delay {
        /// 毫秒数。
        milliseconds: u64,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 补货规则。
pub enum PurchaseRule {
    /// 系统联动：由环节自动补充。
    SystemLinked,
    /// 手动补货。
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 补货清单中的一项。
pub struct PurchaseItem {
    /// 条目唯一标识。
    pub id: PurchaseItemId,
    /// 物品名称，必须与背包中文字完全一致。
    pub name: String,
    /// 补货规则。
    pub rule: PurchaseRule,
    /// 库存低于该值时触发补货。
    pub trigger_below: u32,
    /// 补货目标数量。
    pub target: u32,
    /// 是否启用。
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 购买物品：自动购买设置与补货清单。
pub struct PurchaseItems {
    /// 是否自动购买。
    pub auto_purchase: bool,
    /// 刷新周期（秒）。
    pub refresh_interval_seconds: u32,
    /// 默认补货阈值（库存低于该值）。
    pub restock_threshold: u32,
    /// 补货清单；最多 5 项，按顺序执行。
    pub items: Vec<PurchaseItem>,
}

impl Default for PurchaseItems {
    fn default() -> Self {
        Self {
            auto_purchase: true,
            refresh_interval_seconds: 30,
            restock_threshold: 2,
            items: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 闭区间取值范围。
pub struct ValueRange {
    /// 最小值。
    pub min: u32,
    /// 最大值。
    pub max: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 回城与物品中的物品名称。
pub struct ReturnItemNames {
    /// 回城物品。
    pub return_stone: String,
    /// 随机传送物品。
    pub random_teleport_stone: String,
    /// 红名清洗物品。
    pub red_name_cleaner: String,
}

impl Default for ReturnItemNames {
    fn default() -> Self {
        Self {
            return_stone: "回城石".into(),
            random_teleport_stone: "随机传送石".into(),
            red_name_cleaner: "红名清洗卡".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 回城触发条件。
pub struct ReturnTrigger {
    /// 连续无怪多少秒后回城。
    pub no_monster_seconds: u32,
    /// 单点停留上限（分钟）。
    pub stay_limit_minutes: u32,
    /// 环节失败后自动回城。
    pub auto_return_on_stage_failure: bool,
}

impl Default for ReturnTrigger {
    fn default() -> Self {
        Self {
            no_monster_seconds: 60,
            stay_limit_minutes: 10,
            auto_return_on_stage_failure: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 红名处理。
pub struct RedNameHandling {
    /// 检测红名并使用清洗卡。
    pub detect_and_clean: bool,
    /// 使用清洗卡后等待秒数。
    pub wait_after_use_seconds: u32,
}

impl Default for RedNameHandling {
    fn default() -> Self {
        Self {
            detect_and_clean: true,
            wait_after_use_seconds: 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 运行周期。
pub struct RunCycle {
    /// 连续运行分钟数。
    pub run_minutes: u32,
    /// 休息分钟数。
    pub rest_minutes: u32,
}

impl Default for RunCycle {
    fn default() -> Self {
        Self {
            run_minutes: 90,
            rest_minutes: 10,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 距离与等待。
pub struct DistanceAndWait {
    /// NPC 接近范围（格）。
    pub npc_approach: ValueRange,
    /// 回城等待（秒）。
    pub return_wait: ValueRange,
    /// 中转地图等待（秒）。
    pub transfer_wait: ValueRange,
}

impl Default for DistanceAndWait {
    fn default() -> Self {
        Self {
            npc_approach: ValueRange { min: 6, max: 8 },
            return_wait: ValueRange { min: 30, max: 60 },
            transfer_wait: ValueRange { min: 3, max: 8 },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
/// 日志与提醒。
pub struct LoggingAndAlerts {
    /// 异常时记录详细日志。
    pub detailed_on_error: bool,
    /// 断线重连后继续原环节。
    pub resume_after_reconnect: bool,
    /// 补货失败时推送通知。
    pub notify_on_restock_failure: bool,
    /// 日志保留天数。
    pub retention_days: u32,
}

impl Default for LoggingAndAlerts {
    fn default() -> Self {
        Self {
            detailed_on_error: false,
            resume_after_reconnect: true,
            notify_on_restock_failure: true,
            retention_days: 7,
        }
    }
}

/// 其他设置（设计稿「拾贰 · 方案 / 其他设置」）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherSettings {
    /// 回城与物品
    pub return_and_items: ReturnAndItems,
    /// 红名处理
    pub red_name: RedNameHandling,
    /// 运行周期
    pub run_cycle: RunCycle,
    /// 距离与等待
    pub distance_and_wait: DistanceAndWait,
    /// 日志与提醒
    pub logging_and_alerts: LoggingAndAlerts,
}

/// 回城与物品。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReturnAndItems {
    /// 物品名称
    pub item_names: ReturnItemNames,
    /// 回城触发
    pub trigger: ReturnTrigger,
}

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
    /// 购买物品
    pub purchase_items: PurchaseItems,
    /// 其他设置
    pub other_settings: OtherSettings,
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
                recognition_items: Vec::new(),
                disabled_items: Vec::new(),
            }],
            route_plan: RoutePlan {
                rotation: RotationStrategy::default(),
                routes: vec![Route {
                    id: RouteId::from("route-1"),
                    name: "路线 01".into(),
                    enabled: true,
                    time_window: None,
                    stages: Vec::new(),
                }],
            },
            purchase_items: PurchaseItems::default(),
            other_settings: OtherSettings::default(),
        }
    }

    /// 校验方案结构、命名与引用关系；不检查必录项是否已配置。
    pub fn validate(&self) -> Result<(), PlanError> {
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

        let mut template_names = HashSet::new();
        for template in &self.map_templates {
            if template.name.chars().count() > TEMPLATE_NAME_MAX_CHARS {
                return Err(PlanError::NameTooLong {
                    field: "地图模板",
                    max: TEMPLATE_NAME_MAX_CHARS,
                });
            }
            if !template_names.insert(template.name.as_str()) {
                return Err(PlanError::DuplicateTemplateName(template.name.clone()));
            }

            let mut items = HashSet::new();
            for config in &template.recognition_items {
                if !items.insert(config.item) {
                    return Err(PlanError::DuplicateRecognitionItem { item: config.item });
                }
                config.validate()?;
            }

            let mut disabled_items = HashSet::new();
            for item in &template.disabled_items {
                if !disabled_items.insert(*item) {
                    return Err(PlanError::DuplicateDisabledItem(*item));
                }
                if item.required() {
                    return Err(PlanError::CannotDisableRequiredItem(*item));
                }
                if template.is_default {
                    return Err(PlanError::DefaultTemplateCannotDisable);
                }
                if template.config(*item).is_some() {
                    return Err(PlanError::ItemBothOverriddenAndDisabled(*item));
                }
            }
        }

        for route in &self.route_plan.routes {
            if route.name.chars().count() > ROUTE_NAME_MAX_CHARS {
                return Err(PlanError::NameTooLong {
                    field: "路线",
                    max: ROUTE_NAME_MAX_CHARS,
                });
            }

            let mut stage_ids = HashSet::new();
            for stage in &route.stages {
                if !stage_ids.insert(&stage.id) {
                    return Err(PlanError::DuplicateStageId {
                        route: route.id.0.clone(),
                        stage: stage.id.0.clone(),
                    });
                }
                if stage.name.chars().count() > STAGE_NAME_MAX_CHARS {
                    return Err(PlanError::NameTooLong {
                        field: "环节",
                        max: STAGE_NAME_MAX_CHARS,
                    });
                }
                if stage.steps.is_empty() {
                    return Err(PlanError::EmptyStage(stage.id.0.clone()));
                }
                for step in &stage.steps {
                    if !step.has_recording() {
                        return Err(PlanError::StepWithoutAction(step.id.0.clone()));
                    }
                }
                if let Some(template_id) = &stage.template_id
                    && !self
                        .map_templates
                        .iter()
                        .any(|template| &template.id == template_id)
                {
                    return Err(PlanError::UnknownStageTemplate {
                        stage: stage.id.0.clone(),
                        template: template_id.0.clone(),
                    });
                }
            }
        }

        if self.purchase_items.items.len() > MAX_PURCHASE_ITEMS {
            return Err(PlanError::PurchaseItemLimit);
        }
        for item in &self.purchase_items.items {
            if item.trigger_below >= item.target {
                return Err(PlanError::InvalidPurchaseTarget(item.name.clone()));
            }
        }

        for group in &self.window_binding.match_rules.groups {
            if group.conditions.is_empty() {
                return Err(PlanError::EmptyRuleGroup(group.name.clone()));
            }
        }

        for (label, range) in [
            (
                "NPC 接近范围",
                self.other_settings.distance_and_wait.npc_approach,
            ),
            (
                "回城等待",
                self.other_settings.distance_and_wait.return_wait,
            ),
            (
                "中转地图等待",
                self.other_settings.distance_and_wait.transfer_wait,
            ),
        ] {
            if range.min > range.max {
                return Err(PlanError::InvalidRange(label));
            }
        }

        Ok(())
    }

    /// 启动前置校验：方案结构合法，且所有被引用的模板必录项已就绪。
    pub fn can_start(&self) -> Result<(), PlanError> {
        self.validate()?;

        let default_template = self.default_template();
        let mut template_ids: Vec<TemplateId> = Vec::new();
        for stage in self
            .route_plan
            .routes
            .iter()
            .flat_map(|route| &route.stages)
        {
            let template_id = match &stage.template_id {
                Some(template_id) => template_id.clone(),
                None => default_template
                    .ok_or(PlanError::DefaultTemplateMissing)?
                    .id
                    .clone(),
            };
            if !template_ids.contains(&template_id) {
                template_ids.push(template_id);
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

        if template.is_default {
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
            Some(template) if !template.is_default && self.default_template().is_some() => {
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

fn validate_plan_name(name: &str) -> Result<(), PlanError> {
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

    fn purchase_item(index: u32) -> PurchaseItem {
        PurchaseItem {
            id: PurchaseItemId::from(format!("item-{index}")),
            name: format!("物品{index}"),
            rule: PurchaseRule::Manual,
            trigger_below: 2,
            target: 5,
            enabled: true,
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
                                coordinate: Some(Point { x: 311, y: 340 }),
                                input: None,
                            },
                            Step {
                                id: StepId::from("step-2"),
                                name: "按 F2 打开背包".into(),
                                coordinate: None,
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
            purchase_items: PurchaseItems::default(),
            other_settings: OtherSettings::default(),
            map_templates: vec![
                MapTemplate {
                    id: default_id,
                    name: "复古通用".into(),
                    is_default: true,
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
            coordinate: Some(Point { x: 128, y: 96 }),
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
    fn step_requires_at_least_one_recording() {
        let mut plan = sample_plan();
        plan.route_plan.routes[0].stages[0].steps.push(Step {
            id: StepId::from("step-empty"),
            name: "空步骤".into(),
            coordinate: None,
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
            coordinate: None,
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
        assert_eq!(RECOGNITION_ITEMS.len(), 16);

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
        assert_eq!(plan.inherited_count(&gom), 15);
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
    fn purchase_list_is_capped_and_targets_stay_above_threshold() {
        let mut plan = sample_plan();
        for index in 0..5 {
            plan.purchase_items.items.push(purchase_item(index));
        }
        assert!(plan.validate().is_ok());

        plan.purchase_items.items.push(purchase_item(5));
        assert!(matches!(plan.validate(), Err(PlanError::PurchaseItemLimit)));

        plan.purchase_items.items.pop();
        plan.purchase_items.items[0].target = 2;
        assert!(matches!(
            plan.validate(),
            Err(PlanError::InvalidPurchaseTarget(_))
        ));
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
    fn plan_settings_follow_the_design_defaults() {
        let settings = OtherSettings::default();
        assert_eq!(settings.return_and_items.trigger.no_monster_seconds, 60);
        assert_eq!(settings.return_and_items.trigger.stay_limit_minutes, 10);
        assert!(
            settings
                .return_and_items
                .trigger
                .auto_return_on_stage_failure
        );
        assert_eq!(settings.red_name.wait_after_use_seconds, 1);
        assert_eq!(settings.run_cycle.run_minutes, 90);
        assert_eq!(settings.run_cycle.rest_minutes, 10);
        assert_eq!(
            settings.distance_and_wait.npc_approach,
            ValueRange { min: 6, max: 8 }
        );
        assert_eq!(
            settings.distance_and_wait.return_wait,
            ValueRange { min: 30, max: 60 }
        );
        assert_eq!(
            settings.distance_and_wait.transfer_wait,
            ValueRange { min: 3, max: 8 }
        );
        assert_eq!(settings.logging_and_alerts.retention_days, 7);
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
        assert_eq!(plan.inherited_count(&gom), 14);
        assert_eq!(disabled_count, 1);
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
}
