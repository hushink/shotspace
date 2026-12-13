//! 配置期识别：窗口截图、ROI 裁剪与按识别项 / 方式处理的处理器。
//!
//! OCR 引擎池在 [`crate::ocr`]；本模块不负责引擎资源管理。

mod capture;
mod processors;

pub use processors::*;
