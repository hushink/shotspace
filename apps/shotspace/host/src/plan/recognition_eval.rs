//! 识别结果解析：把 OCR 原始文本按识别项配置转成数值 / 文本 / 布尔。
//!
//! 仅用于模板配置页的「测试识别」，不进入运行时调度。

use regex::{Captures, Regex};

use crate::plan::{
    BooleanParseRule, BooleanRecognitionMethod, NumberParseRule, RecognitionConfig, TextParseRule,
};

/// 解析后的识别值。
#[derive(Debug, Clone, PartialEq)]
pub enum EvaluatedValue {
    /// 数值项。
    Number(f64),
    /// 文本项。
    Text(String),
    /// 布尔项。
    Boolean(bool),
}

impl EvaluatedValue {
    /// 面向 UI 的显示值。
    pub fn display(&self) -> String {
        match self {
            Self::Number(value) if value.fract().abs() < f64::EPSILON => {
                format!("{}", *value as i64)
            }
            Self::Number(value) => format!("{value}"),
            Self::Text(value) => value.clone(),
            Self::Boolean(true) => "真".to_string(),
            Self::Boolean(false) => "假".to_string(),
        }
    }

    /// 布尔识别结果；非布尔项返回 `None`。
    pub const fn boolean(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }
}

/// 解析失败原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RecognitionEvalError {
    /// 模板匹配测试尚未接入。
    #[error("模板匹配测试尚未接入")]
    TemplateMatchUnsupported,
    /// 文本中没有可解析的数字。
    #[error("未解析到数字")]
    MissingNumber,
    /// 正则无效。
    #[error("正则无效：{0}")]
    InvalidRegex(String),
    /// 分段 / 捕获组不存在。
    #[error("未找到匹配内容")]
    MissingSegment,
    /// 正则没有请求的捕获组。
    #[error("正则没有第 {0} 个捕获组，请用括号分组或把捕获组改为 0")]
    NoCaptureGroup(u16),
    /// 捕获组存在但未匹配到内容。
    #[error("捕获组 {0} 未匹配到内容")]
    UnmatchedCapture(u16),
    /// 分隔符为空。
    #[error("分隔符不能为空")]
    EmptyDelimiter,
}

/// 按识别配置解析 OCR 文本。
pub fn evaluate(
    config: &RecognitionConfig,
    text: &str,
) -> Result<EvaluatedValue, RecognitionEvalError> {
    match config {
        RecognitionConfig::Number(recognition) => {
            parse_number(&recognition.parse, text).map(EvaluatedValue::Number)
        }
        RecognitionConfig::Text(recognition) => {
            parse_text(&recognition.parse, text).map(EvaluatedValue::Text)
        }
        RecognitionConfig::Boolean(recognition) => match &recognition.method {
            BooleanRecognitionMethod::Ocr { parse } => {
                parse_boolean(parse, text).map(EvaluatedValue::Boolean)
            }
            BooleanRecognitionMethod::TemplateMatch(_) => {
                Err(RecognitionEvalError::TemplateMatchUnsupported)
            }
        },
    }
}

fn parse_number(rule: &NumberParseRule, text: &str) -> Result<f64, RecognitionEvalError> {
    match rule {
        NumberParseRule::Segment {
            delimiter,
            segment,
            strip_prefix,
        } => {
            if delimiter.is_empty() {
                return Err(RecognitionEvalError::EmptyDelimiter);
            }
            let part = text
                .split(delimiter.as_str())
                .nth(usize::from(*segment).saturating_sub(1))
                .ok_or(RecognitionEvalError::MissingSegment)?;
            let part = strip_prefix
                .as_deref()
                .map_or(part, |prefix| part.trim_start_matches(prefix));
            parse_numeric(part)
        }
        NumberParseRule::Regex {
            pattern,
            capture_group,
            strip_thousands,
        } => {
            let regex = compile(pattern)?;
            let captures = regex
                .captures(text)
                .ok_or(RecognitionEvalError::MissingSegment)?;
            let value = selected_capture(&regex, &captures, *capture_group)?;
            let value = if *strip_thousands {
                value.replace(',', "")
            } else {
                value.to_string()
            };
            parse_numeric(&value)
        }
        NumberParseRule::NthNumber {
            index,
            ignore_decimals,
            ignore_thousands,
        } => {
            let regex = Regex::new(r"\d+(?:[.,]\d+)*").expect("数字正则固定有效");
            let token = regex
                .find_iter(text)
                .map(|found| found.as_str())
                .nth(usize::from(*index).saturating_sub(1))
                .ok_or(RecognitionEvalError::MissingNumber)?;
            let mut value = if *ignore_thousands {
                token.replace(',', "")
            } else {
                token.to_string()
            };
            if *ignore_decimals {
                value = value.split('.').next().unwrap_or_default().to_string();
            }
            parse_numeric(&value)
        }
        NumberParseRule::WholeText {
            digits_only,
            decimals,
            ..
        } => {
            if !*digits_only {
                return parse_numeric(text);
            }
            let mut value = String::new();
            for character in text.chars() {
                if character.is_ascii_digit() {
                    value.push(character);
                } else if character == '.' && *decimals > 0 {
                    value.push(character);
                }
            }
            if value.is_empty() {
                return Err(RecognitionEvalError::MissingNumber);
            }
            value
                .parse::<f64>()
                .map_err(|_| RecognitionEvalError::MissingNumber)
        }
    }
}

fn parse_text(rule: &TextParseRule, text: &str) -> Result<String, RecognitionEvalError> {
    match rule {
        TextParseRule::Whole {
            trim,
            strip_wrapper,
            max_chars,
        } => {
            let mut value = text.to_string();
            if let Some(wrapper) = strip_wrapper
                .as_deref()
                .filter(|wrapper| !wrapper.is_empty())
            {
                value = value
                    .trim_start_matches(wrapper)
                    .trim_end_matches(wrapper)
                    .to_string();
            }
            if *trim {
                value = value.trim().to_string();
            }
            if let Some(max_chars) = max_chars {
                value = value.chars().take(usize::from(*max_chars)).collect();
            }
            Ok(value)
        }
        TextParseRule::Regex {
            pattern,
            capture_group,
            trim,
        } => {
            let regex = compile(pattern)?;
            let captures = regex
                .captures(text)
                .ok_or(RecognitionEvalError::MissingSegment)?;
            let value = selected_capture(&regex, &captures, *capture_group)?;
            Ok(if *trim {
                value.trim().to_string()
            } else {
                value.to_string()
            })
        }
        TextParseRule::Segment {
            delimiter,
            segment,
            trim,
        } => {
            if delimiter.is_empty() {
                return Err(RecognitionEvalError::EmptyDelimiter);
            }
            let value = text
                .split(delimiter.as_str())
                .nth(usize::from(*segment).saturating_sub(1))
                .ok_or(RecognitionEvalError::MissingSegment)?;
            Ok(if *trim {
                value.trim().to_string()
            } else {
                value.to_string()
            })
        }
        TextParseRule::Keyword {
            keyword,
            keep_whole_on_hit,
            empty_on_miss,
        } => {
            let hit = !keyword.is_empty() && text.contains(keyword.as_str());
            if hit {
                Ok(if *keep_whole_on_hit {
                    text.to_string()
                } else {
                    keyword.clone()
                })
            } else if *empty_on_miss {
                Ok(String::new())
            } else {
                Ok(text.to_string())
            }
        }
    }
}

fn parse_boolean(rule: &BooleanParseRule, text: &str) -> Result<bool, RecognitionEvalError> {
    Ok(match rule {
        BooleanParseRule::Contains { value } => text.contains(value.as_str()),
        BooleanParseRule::Equals { value } => text.trim() == value.trim(),
        BooleanParseRule::Regex { pattern } => compile(pattern)?.is_match(text),
        BooleanParseRule::NotEmpty => !text.trim().is_empty(),
    })
}

fn compile(pattern: &str) -> Result<Regex, RecognitionEvalError> {
    Regex::new(pattern).map_err(|error| RecognitionEvalError::InvalidRegex(error.to_string()))
}

fn selected_capture<'text>(
    regex: &Regex,
    captures: &Captures<'text>,
    group: u16,
) -> Result<&'text str, RecognitionEvalError> {
    let index = usize::from(group);
    if index >= regex.captures_len() {
        return Err(RecognitionEvalError::NoCaptureGroup(group));
    }
    captures
        .get(index)
        .map(|value| value.as_str())
        .ok_or(RecognitionEvalError::UnmatchedCapture(group))
}

fn parse_numeric(text: &str) -> Result<f64, RecognitionEvalError> {
    let cleaned: String = text
        .chars()
        .filter(|character| character.is_ascii_digit() || matches!(character, '.' | '-'))
        .collect();
    if cleaned.is_empty() || cleaned == "-" || cleaned == "." {
        return Err(RecognitionEvalError::MissingNumber);
    }
    cleaned
        .parse::<f64>()
        .map_err(|_| RecognitionEvalError::MissingNumber)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(delimiter: &str, segment: u16, strip_prefix: Option<&str>) -> NumberParseRule {
        NumberParseRule::Segment {
            delimiter: delimiter.into(),
            segment,
            strip_prefix: strip_prefix.map(str::to_string),
        }
    }

    #[test]
    fn number_segment_takes_the_requested_part() {
        assert_eq!(
            parse_number(&segment("/", 2, None), "21139406/21139999"),
            Ok(21139999.0)
        );
        assert_eq!(
            parse_number(&segment("/", 1, Some("HP: ")), "HP: 21139406/1"),
            Ok(21139406.0)
        );
    }

    #[test]
    fn number_regex_can_strip_thousands() {
        let rule = NumberParseRule::Regex {
            pattern: r"([\d,]+)".into(),
            capture_group: 1,
            strip_thousands: true,
        };
        assert_eq!(parse_number(&rule, "HP: 21,139,406/1"), Ok(21139406.0));
    }

    #[test]
    fn number_nth_number_skips_decimals_and_thousands() {
        let rule = NumberParseRule::NthNumber {
            index: 2,
            ignore_decimals: false,
            ignore_thousands: true,
        };
        assert_eq!(parse_number(&rule, "1,234.5 / 678"), Ok(678.0));
        let first = NumberParseRule::NthNumber {
            index: 1,
            ignore_decimals: true,
            ignore_thousands: true,
        };
        assert_eq!(parse_number(&first, "1,234.5 / 678"), Ok(1234.0));
    }

    #[test]
    fn number_whole_text_keeps_digits_and_optional_decimals() {
        let digits = NumberParseRule::WholeText {
            digits_only: true,
            decimals: 0,
            keep_last_on_empty: false,
        };
        assert_eq!(parse_number(&digits, "HP 12.5"), Ok(125.0));
        let decimal = NumberParseRule::WholeText {
            digits_only: true,
            decimals: 1,
            keep_last_on_empty: false,
        };
        assert_eq!(parse_number(&decimal, "HP 12.5"), Ok(12.5));
    }

    #[test]
    fn text_whole_strips_wrapper_and_limits_chars() {
        let rule = TextParseRule::Whole {
            trim: true,
            strip_wrapper: Some("★".into()),
            max_chars: Some(2),
        };
        assert_eq!(parse_text(&rule, "★元素王座★"), Ok("元素".to_string()));
    }

    #[test]
    fn regex_requires_the_configured_capture_group() {
        let ungrouped = TextParseRule::Regex {
            pattern: r"[一-龥]+".into(),
            capture_group: 1,
            trim: true,
        };
        assert_eq!(
            parse_text(&ungrouped, "盟重省 133:172"),
            Err(RecognitionEvalError::NoCaptureGroup(1))
        );

        let grouped = TextParseRule::Regex {
            pattern: r"([一-龥]+)".into(),
            capture_group: 1,
            trim: true,
        };
        assert_eq!(parse_text(&grouped, "盟重省 133:172"), Ok("盟重省".into()));

        let optional = TextParseRule::Regex {
            pattern: r"([一-龥]+)?x".into(),
            capture_group: 1,
            trim: true,
        };
        assert_eq!(
            parse_text(&optional, "x"),
            Err(RecognitionEvalError::UnmatchedCapture(1))
        );
    }

    #[test]
    fn text_regex_and_segment_extract_content() {
        let regex = TextParseRule::Regex {
            pattern: "★(.+?)★".into(),
            capture_group: 1,
            trim: true,
        };
        assert_eq!(parse_text(&regex, "★元素王座★"), Ok("元素王座".into()));

        let segment = TextParseRule::Segment {
            delimiter: "★".into(),
            segment: 2,
            trim: true,
        };
        assert_eq!(
            parse_text(&segment, "★元素王座★ / 盟重"),
            Ok("元素王座".into())
        );
    }

    #[test]
    fn text_keyword_returns_whole_text_only_on_hit() {
        let rule = TextParseRule::Keyword {
            keyword: "王座".into(),
            keep_whole_on_hit: true,
            empty_on_miss: true,
        };
        assert_eq!(
            parse_text(&rule, "元素王座 · BICHON"),
            Ok("元素王座 · BICHON".into())
        );
        assert_eq!(parse_text(&rule, "比奇省"), Ok(String::new()));
    }

    #[test]
    fn boolean_rules_cover_all_conditions() {
        assert_eq!(
            parse_boolean(
                &BooleanParseRule::Contains {
                    value: "复活中".into()
                },
                "人物复活中 03s"
            ),
            Ok(true)
        );
        assert_eq!(
            parse_boolean(
                &BooleanParseRule::Equals {
                    value: "开启".into()
                },
                " 开启 "
            ),
            Ok(true)
        );
        assert_eq!(
            parse_boolean(
                &BooleanParseRule::Regex {
                    pattern: r"复活中\s*\d+s".into()
                },
                "复活中 03s"
            ),
            Ok(true)
        );
        assert_eq!(parse_boolean(&BooleanParseRule::NotEmpty, " "), Ok(false));
    }

    #[test]
    fn invalid_regex_is_reported() {
        assert!(matches!(
            parse_boolean(
                &BooleanParseRule::Regex {
                    pattern: "(".into()
                },
                "x"
            ),
            Err(RecognitionEvalError::InvalidRegex(_))
        ));
    }

    #[test]
    fn template_match_testing_is_not_supported_yet() {
        let config = RecognitionConfig::Boolean(crate::plan::BooleanRecognition {
            roi: crate::plan::Rect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            method: BooleanRecognitionMethod::TemplateMatch(crate::plan::TemplateMatch {
                template_image: "auto_on.png".into(),
                similarity_threshold: 0.85,
                color_fallback: None,
            }),
        });
        assert_eq!(
            evaluate(&config, "anything"),
            Err(RecognitionEvalError::TemplateMatchUnsupported)
        );
    }
}
