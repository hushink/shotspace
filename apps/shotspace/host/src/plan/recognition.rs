use serde::{Deserialize, Serialize};

use super::error::PlanError;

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
    /// 稳定键名（camelCase，与序列化名一致）；用于识别结果 Map 的键。
    pub const fn key(self) -> &'static str {
        match self {
            Self::CurrentMap => "currentMap",
            Self::CharacterPosition => "characterPosition",
            Self::AutoGrind => "autoGrind",
            Self::AutoLoot => "autoLoot",
            Self::Hp => "hp",
            Self::MaxHp => "maxHp",
            Self::Mp => "mp",
            Self::MaxMp => "maxMp",
            Self::Level => "level",
            Self::Lifesteal => "lifesteal",
            Self::MonsterDamage => "monsterDamage",
            Self::DropRate => "dropRate",
            Self::SpiritMultiplier => "spiritMultiplier",
            Self::ReviveAvailable => "reviveAvailable",
            Self::IsDead => "isDead",
            Self::NetworkSpeed => "networkSpeed",
        }
    }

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

    /// 该配置的识别区域。
    pub fn roi(&self) -> Rect {
        match self {
            Self::Number(recognition) => recognition.roi,
            Self::Text(recognition) => recognition.roi,
            Self::Boolean(recognition) => recognition.roi,
        }
    }

    /// 校验 ROI、阈值与颜色等约束。
    pub fn validate(&self) -> Result<(), PlanError> {
        let roi = self.roi();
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
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum NumberParseRule {
    /// 分段取值：按分隔符切段后取第 N 段。
    Segment {
        /// 分隔符。
        delimiter: String,
        /// 段序（从 1 开始）。
        segment: u16,
        /// 去前缀（如 `HP:`）。
        #[serde(alias = "strip_prefix")]
        strip_prefix: Option<String>,
    },
    /// 正则提取：用捕获组抠出目标。
    Regex {
        /// 正则表达式。
        pattern: String,
        /// 捕获组序号。
        #[serde(alias = "capture_group")]
        capture_group: u16,
        /// 去千分位。
        #[serde(alias = "strip_thousands")]
        strip_thousands: bool,
    },
    /// 第几个数字：从左到右取第 N 个数字。
    NthNumber {
        /// 序位（从 1 开始）。
        index: u16,
        /// 忽略小数。
        #[serde(alias = "ignore_decimals")]
        ignore_decimals: bool,
        /// 忽略千分位。
        #[serde(alias = "ignore_thousands")]
        ignore_thousands: bool,
    },
    /// 整段文本：只保留数字再转数值。
    WholeText {
        /// 仅保留数字。
        #[serde(alias = "digits_only")]
        digits_only: bool,
        /// 小数位。
        decimals: u8,
        /// 空值时沿用上次。
        #[serde(alias = "keep_last_on_empty")]
        keep_last_on_empty: bool,
    },
}

/// 文本解析方式（OCR）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TextParseRule {
    /// 整段文本：保留整段，仅做去空白与前后缀。
    Whole {
        /// 去空白。
        trim: bool,
        /// 去前后缀（如 `★`）。
        #[serde(alias = "strip_wrapper")]
        strip_wrapper: Option<String>,
        /// 输出长度上限（字）。
        #[serde(alias = "max_chars")]
        max_chars: Option<u16>,
    },
    /// 正则提取：用捕获组抠出目标。
    Regex {
        /// 正则表达式。
        pattern: String,
        /// 捕获组序号。
        #[serde(alias = "capture_group")]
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
        #[serde(alias = "keep_whole_on_hit")]
        keep_whole_on_hit: bool,
        /// 未命中时置空。
        #[serde(alias = "empty_on_miss")]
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
    /// 旧版命中像素占比下限（0–1）；当前规则为任意命中像素即判真，仅保留兼容。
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_parse_rules_use_camel_case_and_accept_legacy_snake_case() {
        let camel: NumberParseRule = serde_json::from_str(
            r#"{"method":"regex","pattern":"(\\d+)","captureGroup":1,"stripThousands":true}"#,
        )
        .unwrap();
        let legacy: NumberParseRule = serde_json::from_str(
            r#"{"method":"regex","pattern":"(\\d+)","capture_group":1,"strip_thousands":true}"#,
        )
        .unwrap();

        assert_eq!(camel, legacy);
        let json = serde_json::to_value(&camel).unwrap();
        assert_eq!(json["captureGroup"], 1);
        assert!(json.get("capture_group").is_none());
    }

    #[test]
    fn text_parse_rules_use_camel_case_and_accept_legacy_snake_case() {
        let camel: TextParseRule = serde_json::from_str(
            r#"{"method":"whole","trim":true,"stripWrapper":"★","maxChars":24}"#,
        )
        .unwrap();
        let legacy: TextParseRule = serde_json::from_str(
            r#"{"method":"whole","trim":true,"strip_wrapper":"★","max_chars":24}"#,
        )
        .unwrap();

        assert_eq!(camel, legacy);
        let json = serde_json::to_value(&camel).unwrap();
        assert_eq!(json["stripWrapper"], "★");
        assert_eq!(json["maxChars"], 24);
        assert!(json.get("strip_wrapper").is_none());
    }

    #[test]
    fn recognition_item_keys_match_the_serialized_names() {
        for item in RECOGNITION_ITEMS {
            let serialized = serde_json::to_value(item).unwrap();
            assert_eq!(item.key(), serialized.as_str().unwrap());
        }
    }
}
