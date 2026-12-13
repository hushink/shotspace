//! 配置期识别处理器：只处理 OCR 原始文本，不做截图或 OCR。
//!
//! 截图在 [`crate::capture`]，OCR 引擎池在 [`crate::ocr`]。

mod processors;

pub use processors::*;
