//! 运行时识别：模板有效配置 → ROI 任务 → 解析 / 转换 → 重试 / 兜底 → 快照。
//!
//! 截图、OCR 与模板图加载都通过可 mock 的 trait 注入；解析与类型转换复用
//! `plan::evaluate`，失败兜底复用 `RecognitionHistory`。管线只产出快照，
//! 不负责调度前台、输入或持久化。

use std::collections::BTreeSet;

use image::RgbaImage;
use legend_coords::BaseRect;

use crate::plan::{
    BooleanRecognitionMethod, EvaluatedValue, Plan, RecognitionConfig, RecognitionItemConfig,
    RecognitionItemId, TemplateId, evaluate,
};
use crate::recognition_cache::RecognitionCache;
use crate::roi_pipeline::{
    self, OcrRecognizer, OcrText, RawRecognition, RoiTask, TemplateMatchRecognizer,
};

use super::logging;
use super::recognition::{BooleanOutcome, RecognitionHistory, RecognitionResult, Snapshot};

/// 窗口帧来源：运行时识别的截图入口。
pub trait FrameSource: Send + Sync {
    /// 截取指定窗口句柄的一帧原始彩色图像。
    fn capture_frame(&self, handle: &str) -> Result<RgbaImage, String>;

    /// 识别超时后重建窗口采集状态；默认测试来源无需恢复。
    fn recover_capture(&self, _handle: &str) -> bool {
        false
    }
}

/// 模板图来源：按配置中的模板图文件名读取模板匹配所需图片。
pub trait TemplateSource: Send + Sync {
    /// 读取模板图；不存在或损坏时返回错误。
    fn load_template(&self, name: &str) -> Result<RgbaImage, String>;
}

/// 决策点识别来源：执行器按模板批量识别并产出快照。
pub trait SnapshotRecognizer: Send + Sync {
    /// 识别一批识别项并返回带窗口指纹与时间的快照。
    #[allow(clippy::too_many_arguments)]
    fn snapshot(
        &self,
        plan: &Plan,
        template_id: &TemplateId,
        items: &[RecognitionItemId],
        window_handle: &str,
        window_fingerprint: &str,
        history: &mut RecognitionHistory,
        now_ms: i64,
    ) -> Snapshot;

    /// 采集窗口低分辨率画面签名（用于等待弹窗出现）；不支持或采集失败返回 `None`。
    fn frame_signature(&self, _window_handle: &str) -> Option<FrameSignature> {
        None
    }

    /// 识别超时后清理该窗口的捕获会话；不支持时返回 false。
    fn recover_capture(&self, _window_handle: &str) -> bool {
        false
    }
}

/// 画面签名网格宽度（低分辨率采样列数）。
pub const FRAME_SIGNATURE_WIDTH: u32 = 64;
/// 画面签名网格高度（低分辨率采样行数）。
pub const FRAME_SIGNATURE_HEIGHT: u32 = 48;
/// 单个采样格判为明显变化的亮度差阈值（0..=255）。
pub const POPUP_LUMA_DELTA: u8 = 24;
/// 判定弹窗等大范围界面出现所需的变化采样格比例阈值。
pub const POPUP_CHANGE_RATIO: f32 = 0.015;
/// 弹窗目标点击点附近采样窗口的半宽（采样格）。
pub const POPUP_FOCUS_HALF_WIDTH: u32 = 10;
/// 弹窗目标点击点附近采样窗口的半高（采样格）。
pub const POPUP_FOCUS_HALF_HEIGHT: u32 = 8;
/// 弹窗目标点击点附近区域所需的明显变化比例阈值，用于过滤整屏镜头/动画变化。
pub const POPUP_FOCUS_CHANGE_RATIO: f32 = 0.15;

/// 窗口画面低分辨率灰度签名，用于判断弹窗等大范围界面变化是否出现。
#[derive(Debug, Clone, PartialEq)]
pub struct FrameSignature {
    width: u32,
    height: u32,
    cells: Vec<u8>,
}

impl FrameSignature {
    /// 从一帧 RGBA 图像采样生成画面签名。
    pub fn from_image(image: &RgbaImage) -> Self {
        let width = FRAME_SIGNATURE_WIDTH;
        let height = FRAME_SIGNATURE_HEIGHT;
        let image_width = image.width().max(1);
        let image_height = image.height().max(1);
        let mut cells = Vec::with_capacity((width * height) as usize);
        for gy in 0..height {
            let cell_top = gy * image_height / height;
            let cell_bottom = ((gy + 1) * image_height / height).max(cell_top + 1);
            let center_y = ((cell_top + cell_bottom) / 2).min(image_height - 1);
            let offset_y = ((cell_bottom - cell_top) / 4).max(1) as i64;
            for gx in 0..width {
                let cell_left = gx * image_width / width;
                let cell_right = ((gx + 1) * image_width / width).max(cell_left + 1);
                let center_x = ((cell_left + cell_right) / 2).min(image_width - 1);
                let offset_x = ((cell_right - cell_left) / 4).max(1) as i64;
                let mut sum = 0u32;
                let mut count = 0u32;
                for dy in [-offset_y, 0, offset_y] {
                    let y = (i64::from(center_y) + dy).clamp(0, i64::from(image_height - 1)) as u32;
                    for dx in [-offset_x, 0, offset_x] {
                        let x =
                            (i64::from(center_x) + dx).clamp(0, i64::from(image_width - 1)) as u32;
                        let pixel = image.get_pixel(x, y);
                        let luma = (u32::from(pixel[0]) * 299
                            + u32::from(pixel[1]) * 587
                            + u32::from(pixel[2]) * 114)
                            / 1000;
                        sum += luma;
                        count += 1;
                    }
                }
                cells.push((sum / count.max(1)) as u8);
            }
        }
        Self {
            width,
            height,
            cells,
        }
    }

    /// 与基线相比发生明显亮度变化的采样格数量。
    pub fn changed_cells(&self, baseline: &Self, luma_delta: u8) -> usize {
        if self.cells.len() != baseline.cells.len() {
            return self.cells.len().max(baseline.cells.len());
        }
        self.cells
            .iter()
            .zip(&baseline.cells)
            .filter(|(current, reference)| current.abs_diff(**reference) >= luma_delta)
            .count()
    }

    /// 变化采样格占全部采样格的比例。
    pub fn changed_ratio(&self, baseline: &Self, luma_delta: u8) -> f32 {
        let total = self.cells.len().max(baseline.cells.len());
        if total == 0 {
            return 0.0;
        }
        self.changed_cells(baseline, luma_delta) as f32 / total as f32
    }

    /// 与基线相比，在归一化焦点 `(focus_x, focus_y)` 附近窗口内的变化采样格比例。
    pub fn changed_ratio_near(
        &self,
        baseline: &Self,
        luma_delta: u8,
        focus_x: f64,
        focus_y: f64,
    ) -> f32 {
        if self.width != baseline.width
            || self.height != baseline.height
            || self.cells.len() != baseline.cells.len()
        {
            return 1.0;
        }
        if self.width == 0 || self.height == 0 {
            return 0.0;
        }
        let center_x =
            (focus_x.clamp(0.0, 1.0) * f64::from(self.width)) as i64;
        let center_y =
            (focus_y.clamp(0.0, 1.0) * f64::from(self.height)) as i64;
        let x_start = (center_x - i64::from(POPUP_FOCUS_HALF_WIDTH)).max(0) as usize;
        let x_end = (center_x + i64::from(POPUP_FOCUS_HALF_WIDTH))
            .min(i64::from(self.width) - 1) as usize;
        let y_start = (center_y - i64::from(POPUP_FOCUS_HALF_HEIGHT)).max(0) as usize;
        let y_end = (center_y + i64::from(POPUP_FOCUS_HALF_HEIGHT))
            .min(i64::from(self.height) - 1) as usize;
        let width = self.width as usize;
        let mut changed = 0usize;
        let mut total = 0usize;
        for y in y_start..=y_end {
            for x in x_start..=x_end {
                let index = y * width + x;
                total += 1;
                if self.cells[index].abs_diff(baseline.cells[index]) >= luma_delta {
                    changed += 1;
                }
            }
        }
        if total == 0 {
            0.0
        } else {
            changed as f32 / total as f32
        }
    }

    /// 画面是否发生足以判定弹窗出现的显著变化。
    pub fn is_significantly_changed_from(&self, baseline: &Self) -> bool {
        self.changed_ratio(baseline, POPUP_LUMA_DELTA) >= POPUP_CHANGE_RATIO
    }

    /// 判定弹窗出现：既要有整屏显著变化，也要在指定点击点附近有足够密集的变化，
    /// 避免人物移动/镜头滚动/地图动画等整屏轻微变化被误判为弹窗。
    pub fn is_popup_visible_from(&self, baseline: &Self, focus: Option<(f64, f64)>) -> bool {
        if !self.is_significantly_changed_from(baseline) {
            return false;
        }
        match focus {
            Some((focus_x, focus_y)) => {
                self.changed_ratio_near(baseline, POPUP_LUMA_DELTA, focus_x, focus_y)
                    >= POPUP_FOCUS_CHANGE_RATIO
            }
            None => {
                self.changed_ratio(baseline, POPUP_LUMA_DELTA) >= POPUP_FOCUS_CHANGE_RATIO
            }
        }
    }

    /// 将采样网格转成灰度图（仅用于调试弹窗画面判定时落盘检查）。
    pub fn to_gray_image(&self) -> image::GrayImage {
        let mut image = image::GrayImage::new(self.width, self.height);
        for (index, value) in self.cells.iter().enumerate() {
            let x = (index % self.width as usize) as u32;
            let y = (index / self.width as usize) as u32;
            image.put_pixel(x, y, image::Luma([*value]));
        }
        image
    }
}

/// 运行时识别器：按方案模板配置批量识别识别项并产出快照。
pub struct RuntimeRecognizer<F, O, T> {
    frames: F,
    ocr: O,
    templates: T,
    cache: RecognitionCache,
}

impl<F, O, T> RuntimeRecognizer<F, O, T> {
    /// 用帧来源、OCR、模板图来源和共享识别缓存构造识别器。
    pub fn new(frames: F, ocr: O, templates: T, cache: RecognitionCache) -> Self {
        Self {
            frames,
            ocr,
            templates,
            cache,
        }
    }
}

impl<F, O, T> RuntimeRecognizer<F, O, T>
where
    F: FrameSource,
    O: OcrText + Clone + 'static,
    T: TemplateSource,
{
    /// 按模板有效配置识别一批识别项，返回决策点快照。
    ///
    /// - 只识别 `items` 中在所选模板下有效配置的项（去重、忽略未配置与禁用项）。
    /// - 每轮最多截取一帧；失败项按各自 `FailureFallback` 重试，耗尽后经
    ///   [`RecognitionHistory`] 回落为上次有效值或 `Unknown`。
    /// - 成功值与最终兜底值都写入 `history` 并返回在快照中。
    #[allow(clippy::too_many_arguments)]
    pub fn recognize_snapshot(
        &self,
        plan: &Plan,
        template_id: &TemplateId,
        items: &[RecognitionItemId],
        window_handle: &str,
        window_fingerprint: &str,
        history: &mut RecognitionHistory,
        now_ms: i64,
    ) -> Snapshot {
        let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
        let mut pending = Vec::new();
        let mut capture_recovered = false;
        let mut seen = BTreeSet::new();
        for item in items {
            if !seen.insert(*item) {
                continue;
            }
            let Some(effective) = plan.effective_config(template_id, *item) else {
                continue;
            };
            pending.push(PendingItem {
                item: *item,
                config: effective.config.clone(),
                attempts: 0,
            });
        }

        while !pending.is_empty() {
            let mut outcomes: Vec<Option<RecognitionResult>> = vec![None; pending.len()];
            match self.frames.capture_frame(window_handle) {
                Ok(frame) => {
                    let mut tasks = Vec::new();
                    let mut task_indices = Vec::new();
                    for (index, pending_item) in pending.iter().enumerate() {
                        if let Ok(task) = self.build_task(
                            plan,
                            template_id,
                            window_handle,
                            &pending_item.config,
                            pending_item.attempts == 0,
                        ) {
                            tasks.push(task);
                            task_indices.push(index);
                        }
                    }

                    if !tasks.is_empty() {
                        match roi_pipeline::recognize_tasks_tolerant(&frame, &tasks) {
                            Ok((recognitions, failures)) => {
                                for item_index in task_indices {
                                    let item_config = &pending[item_index].config;
                                    let outcome = recognitions
                                        .get(item_config.item.key())
                                        .and_then(|raw| self.evaluate_item(plan, item_config, raw).ok());
                                    outcomes[item_index] = outcome;
                                }
                                logging::debug(
                                    None,
                                    format!(
                                        "ROI 批量识别完成：handle={window_handle} 模板={template_id:?} 任务数={} 成功项={} 失败项={}",
                                        pending.len(),
                                        recognitions.len(),
                                        failures.len()
                                    ),
                                );
                            }
                            Err(error) => {
                                logging::warn(
                                    None,
                                    format!(
                                        "ROI 批量识别失败：handle={window_handle} 模板={template_id:?} error={error}"
                                    ),
                                );
                            }
                        }
                    } else {
                        logging::debug(
                            None,
                            format!(
                                "识别批次没有可执行任务：handle={window_handle} 模板={template_id:?} 待识别项={}",
                                pending.len()
                            ),
                        );
                    }
                }
                Err(error) => {
                    logging::warn(
                        None,
                        format!(
                            "窗口截图失败：handle={window_handle} 指纹={window_fingerprint} error={error} now={now_ms}"
                        ),
                    );
                    if !capture_recovered && self.frames.recover_capture(window_handle) {
                        capture_recovered = true;
                        logging::warn(
                            None,
                            format!("窗口截图失败后重建采集会话并重试一次：handle={window_handle}"),
                        );
                        continue;
                    }
                }
            }

            let mut next_pending = Vec::new();
            for (mut pending_item, outcome) in pending.into_iter().zip(outcomes) {
                match outcome {
                    Some(result) => {
                        let resolved = history.resolve(
                            pending_item.item,
                            Some(result),
                            pending_item.config.fallback,
                        );
                        snapshot.insert(pending_item.item, resolved);
                    }
                    None => {
                        pending_item.attempts = pending_item.attempts.saturating_add(1);
                        if pending_item.attempts >= pending_item.config.fallback.max_attempts() {
                            logging::debug(
                                None,
                                format!(
                                    "识别项重试耗尽，使用兜底：item={:?} handle={window_handle} 尝试次数={}",
                                    pending_item.item, pending_item.attempts
                                ),
                            );
                            let resolved = history.resolve(
                                pending_item.item,
                                None,
                                pending_item.config.fallback,
                            );
                            snapshot.insert(pending_item.item, resolved);
                        } else {
                            next_pending.push(pending_item);
                        }
                    }
                }
            }
            pending = next_pending;
        }

        snapshot
    }

    fn build_task(
        &self,
        plan: &Plan,
        template_id: &TemplateId,
        window_handle: &str,
        config: &RecognitionItemConfig,
        use_cache: bool,
    ) -> Result<RoiTask, String> {
        config
            .config
            .validate()
            .map_err(|error| error.to_string())?;
        let item = config.item;
        let roi = config.roi();
        let rect = BaseRect::new(
            roi.x as f32,
            roi.y as f32,
            roi.width as f32,
            roi.height as f32,
        );
        match &config.config {
            RecognitionConfig::Number(_) | RecognitionConfig::Text(_) => Ok(self.ocr_task(
                plan, template_id, window_handle, item, roi, rect, use_cache, false,
            )),
            RecognitionConfig::Boolean(recognition) => match &recognition.method {
                BooleanRecognitionMethod::Ocr { .. } => Ok(self.ocr_task(
                    plan, template_id, window_handle, item, roi, rect, use_cache, true,
                )),
                BooleanRecognitionMethod::TemplateMatch(spec) => {
                    let template = self.templates.load_template(&spec.template_image)?;
                    let recognizer = TemplateMatchRecognizer::from_config(template, spec)?;
                    Ok(RoiTask::new(item.key(), rect, recognizer))
                }
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ocr_task(
        &self,
        plan: &Plan,
        template_id: &TemplateId,
        window_handle: &str,
        item: RecognitionItemId,
        roi: crate::plan::Rect,
        rect: BaseRect,
        use_cache: bool,
        contrast_enhanced: bool,
    ) -> RoiTask {
        let recognizer = if use_cache {
            let cache_key = format!(
                "{}:{}:{}:{}:{}:{}:{}:{}",
                plan.id.0,
                template_id.0,
                window_handle,
                item.key(),
                roi.x,
                roi.y,
                roi.width,
                roi.height
            );
            OcrRecognizer::with_cache(self.ocr.clone(), self.cache.clone(), cache_key)
        } else {
            OcrRecognizer::new(self.ocr.clone())
        };
        let recognizer = if contrast_enhanced {
            recognizer.with_contrast_enhancement()
        } else {
            recognizer
        };
        RoiTask::new(item.key(), rect, recognizer)
    }

    fn evaluate_item(
        &self,
        plan: &Plan,
        config: &RecognitionItemConfig,
        raw: &RawRecognition,
    ) -> Result<RecognitionResult, String> {
        match &config.config {
            RecognitionConfig::Boolean(recognition)
                if matches!(
                    recognition.method,
                    BooleanRecognitionMethod::TemplateMatch(_)
                ) =>
            {
                let matched = raw
                    .matched()
                    .ok_or_else(|| "识别结果不是布尔值".to_string())?;
                Ok(RecognitionResult::Boolean {
                    value: if matched {
                        BooleanOutcome::True
                    } else {
                        BooleanOutcome::False
                    },
                })
            }
            _ => {
                let text = raw.text().ok_or_else(|| "识别结果不是文本".to_string())?;
                let normalized = normalize_ocr_text(text);
                let value =
                    evaluate(&config.config, &normalized).map_err(|error| error.to_string())?;
                Ok(match (config.item, evaluated_result(value)) {
                    (RecognitionItemId::CurrentMap, RecognitionResult::Text { value }) => {
                        RecognitionResult::Text {
                            value: super::map_name::resolve_ocr_map_name(&value, plan),
                        }
                    }
                    (_, result) => result,
                })
            }
        }
    }
}

impl<F, O, T> SnapshotRecognizer for RuntimeRecognizer<F, O, T>
where
    F: FrameSource,
    O: OcrText + Clone + 'static,
    T: TemplateSource,
{
    fn snapshot(
        &self,
        plan: &Plan,
        template_id: &TemplateId,
        items: &[RecognitionItemId],
        window_handle: &str,
        window_fingerprint: &str,
        history: &mut RecognitionHistory,
        now_ms: i64,
    ) -> Snapshot {
        self.recognize_snapshot(
            plan,
            template_id,
            items,
            window_handle,
            window_fingerprint,
            history,
            now_ms,
        )
    }

    fn frame_signature(&self, window_handle: &str) -> Option<FrameSignature> {
        let frame = self.frames.capture_frame(window_handle).ok()?;
        Some(FrameSignature::from_image(&frame))
    }

    fn recover_capture(&self, window_handle: &str) -> bool {
        self.frames.recover_capture(window_handle)
    }
}

/// 一轮中尚未完成识别（或仍在重试）的识别项。
struct PendingItem {
    item: RecognitionItemId,
    config: RecognitionItemConfig,
    attempts: u8,
}

/// OCR 偶尔会把数字/标点识别为全角字符；统一成模板解析规则使用的半角形式。
fn normalize_ocr_text(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '０'..='９' => char::from_u32(ch as u32 - '０' as u32 + '0' as u32).unwrap_or(ch),
            '：' => ':',
            '，' => ',',
            '．' => '.',
            '／' => '/',
            '－' => '-',
            _ => ch,
        })
        .collect()
}

fn evaluated_result(value: EvaluatedValue) -> RecognitionResult {
    match value {
        EvaluatedValue::Number(value) => RecognitionResult::Number { value },
        EvaluatedValue::Text(value) => RecognitionResult::Text { value },
        EvaluatedValue::Boolean(value) => RecognitionResult::Boolean {
            value: if value {
                BooleanOutcome::True
            } else {
                BooleanOutcome::False
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use image::{Rgba, RgbaImage};

    use crate::plan::{
        BooleanParseRule, BooleanRecognition, BooleanRecognitionMethod, ExhaustedFallback,
        FailureFallback, MapTemplate, NumberParseRule, NumberRecognition, Plan, RECOGNITION_ITEMS,
        RecognitionConfig, RecognitionItemConfig, RecognitionItemId, Rect, TemplateId,
        TemplateMatch, TextParseRule, TextRecognition,
    };
    use crate::roi_pipeline::RawRecognition;

    use super::*;
    use crate::runtime::{BooleanOutcome, RecognitionResult};

    fn rect(x: u32, y: u32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn fill(image: &mut RgbaImage, x: u32, y: u32, width: u32, height: u32, color: [u8; 4]) {
        for py in y..y + height {
            for px in x..x + width {
                image.put_pixel(px, py, Rgba(color));
            }
        }
    }

    fn base_image() -> RgbaImage {
        let mut image = RgbaImage::from_pixel(1024, 768, Rgba([255, 255, 255, 255]));
        fill(&mut image, 0, 0, 100, 50, [0, 0, 0, 255]);
        fill(&mut image, 0, 100, 100, 50, [90, 90, 90, 255]);
        fill(&mut image, 0, 200, 100, 50, [160, 160, 160, 255]);
        fill(&mut image, 200, 0, 20, 20, [0, 0, 255, 255]);
        image
    }

    fn text_config(item: RecognitionItemId, roi: Rect) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Text(TextRecognition {
                roi,
                parse: TextParseRule::Whole {
                    trim: true,
                    strip_wrapper: None,
                    max_chars: None,
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn number_config(
        item: RecognitionItemId,
        roi: Rect,
        segment: u16,
        strip_prefix: Option<&str>,
    ) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Number(NumberRecognition {
                roi,
                parse: NumberParseRule::Segment {
                    delimiter: "/".into(),
                    segment,
                    strip_prefix: strip_prefix.map(str::to_string),
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn boolean_ocr_config(item: RecognitionItemId, roi: Rect) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Boolean(BooleanRecognition {
                roi,
                method: BooleanRecognitionMethod::Ocr {
                    parse: BooleanParseRule::Contains {
                        value: "开启".into(),
                    },
                },
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn template_match_config(
        item: RecognitionItemId,
        roi: Rect,
        image_name: &str,
    ) -> RecognitionItemConfig {
        RecognitionItemConfig {
            item,
            config: RecognitionConfig::Boolean(BooleanRecognition {
                roi,
                method: BooleanRecognitionMethod::TemplateMatch(TemplateMatch {
                    template_image: image_name.into(),
                    similarity_threshold: 0.95,
                    color_fallback: None,
                }),
            }),
            fallback: FailureFallback::default(),
        }
    }

    fn plan_with(items: Vec<RecognitionItemConfig>) -> Plan {
        let mut plan = Plan::new("p1", "测试方案");
        plan.map_templates[0].recognition_items = items;
        plan
    }

    #[derive(Clone)]
    struct TestFrames {
        frames: Arc<Mutex<Vec<Result<RgbaImage, String>>>>,
        calls: Arc<AtomicUsize>,
        handles: Arc<Mutex<Vec<String>>>,
    }

    impl TestFrames {
        fn with_image(image: RgbaImage) -> Self {
            Self::sequence(vec![Ok(image)])
        }

        fn sequence(frames: Vec<Result<RgbaImage, String>>) -> Self {
            Self {
                frames: Arc::new(Mutex::new(frames)),
                calls: Arc::new(AtomicUsize::new(0)),
                handles: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn failing(error: &str) -> Self {
            Self::sequence(vec![Err(error.to_string())])
        }

        fn capture_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn captured_handles(&self) -> Vec<String> {
            self.handles.lock().expect("锁可用").clone()
        }
    }

    impl FrameSource for TestFrames {
        fn capture_frame(&self, handle: &str) -> Result<RgbaImage, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.handles
                .lock()
                .expect("锁可用")
                .push(handle.to_string());
            let mut frames = self.frames.lock().expect("锁可用");
            if frames.len() > 1 {
                frames.remove(0)
            } else {
                frames
                    .first()
                    .cloned()
                    .unwrap_or_else(|| Err("无帧".into()))
            }
        }
    }

    #[derive(Clone)]
    struct RecoveringFrames {
        inner: TestFrames,
        recoveries: Arc<AtomicUsize>,
    }

    impl FrameSource for RecoveringFrames {
        fn capture_frame(&self, handle: &str) -> Result<RgbaImage, String> {
            self.inner.capture_frame(handle)
        }

        fn recover_capture(&self, _handle: &str) -> bool {
            self.recoveries.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    #[derive(Clone, Default)]
    struct GrayOcr {
        calls: Arc<AtomicUsize>,
    }

    impl GrayOcr {
        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl OcrText for GrayOcr {
        fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let image = image::load_from_memory(&png)
                .map_err(|error| error.to_string())?
                .to_luma8();
            let (width, height) = image.dimensions();
            let gray = image.get_pixel(width / 2, height / 2)[0];
            let text = match gray {
                0..=40 => "盟重省",
                41..=120 => "HP:100/500",
                121..=200 => "开启中",
                _ => "未知",
            };
            Ok(text.to_string())
        }
    }

    #[derive(Clone)]
    struct ScriptedOcr {
        responses: Arc<Mutex<Vec<Result<String, String>>>>,
        calls: Arc<AtomicUsize>,
    }

    impl ScriptedOcr {
        fn new(responses: Vec<Result<String, String>>) -> Self {
            Self {
                responses: Arc::new(Mutex::new(responses)),
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    impl OcrText for ScriptedOcr {
        fn recognize_png(&self, _png: Vec<u8>) -> Result<String, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mut responses = self.responses.lock().expect("锁可用");
            if responses.len() > 1 {
                responses.remove(0)
            } else {
                responses
                    .first()
                    .cloned()
                    .unwrap_or_else(|| Ok(String::new()))
            }
        }
    }

    #[derive(Clone)]
    struct TestTemplates {
        image: RgbaImage,
        fail_times: usize,
        attempts: Arc<AtomicUsize>,
    }

    impl TestTemplates {
        fn new(image: RgbaImage) -> Self {
            Self {
                image,
                fail_times: 0,
                attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn failing(times: usize, image: RgbaImage) -> Self {
            Self {
                image,
                fail_times: times,
                attempts: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn calls(&self) -> usize {
            self.attempts.load(Ordering::SeqCst)
        }
    }

    impl TemplateSource for TestTemplates {
        fn load_template(&self, _name: &str) -> Result<RgbaImage, String> {
            let attempt = self.attempts.fetch_add(1, Ordering::SeqCst);
            if attempt < self.fail_times {
                Err("模板图不存在".to_string())
            } else {
                Ok(self.image.clone())
            }
        }
    }

    fn loot_template() -> RgbaImage {
        RgbaImage::from_pixel(20, 20, Rgba([0, 0, 255, 255]))
    }

    #[test]
    fn recognizer_builds_a_snapshot_from_ocr_and_template_items() {
        let plan = plan_with(vec![
            text_config(RecognitionItemId::CurrentMap, rect(0, 0, 100, 50)),
            number_config(RecognitionItemId::Hp, rect(0, 100, 100, 50), 2, None),
            boolean_ocr_config(RecognitionItemId::AutoGrind, rect(0, 200, 100, 50)),
            template_match_config(
                RecognitionItemId::AutoLoot,
                rect(200, 0, 20, 20),
                "loot.png",
            ),
        ]);
        let frames = TestFrames::with_image(base_image());
        let ocr = GrayOcr::default();
        let templates = TestTemplates::new(loot_template());
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            templates.clone(),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &RECOGNITION_ITEMS,
            "0x1234",
            "fp-1",
            &mut history,
            5_000,
        );

        assert_eq!(snapshot.window_fingerprint, "fp-1");
        assert_eq!(snapshot.captured_at_ms, 5_000);
        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "盟重省".into()
            })
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 500.0 })
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::AutoGrind),
            Some(&RecognitionResult::Boolean {
                value: BooleanOutcome::True
            })
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::AutoLoot),
            Some(&RecognitionResult::Boolean {
                value: BooleanOutcome::True
            })
        );
        assert_eq!(snapshot.values.len(), 4);
        assert_eq!(frames.capture_count(), 1);
        assert_eq!(frames.captured_handles(), vec!["0x1234".to_string()]);
        assert_eq!(templates.calls(), 1);
        assert_eq!(ocr.calls(), 3);
        assert_eq!(
            history.last_valid(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 500.0 })
        );
    }

    #[derive(Clone)]
    struct PixelOcr;

    impl OcrText for PixelOcr {
        fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
            let image = image::load_from_memory(&png)
                .map_err(|error| error.to_string())?
                .to_rgba8();
            let pixel = image.get_pixel(image.width() / 2, image.height() / 2);
            Ok(format!("{},{}", pixel[0], pixel[1]))
        }
    }

    #[test]
    fn boolean_ocr_enhances_contrast_before_recognition_while_text_keeps_color() {
        let mut image = RgbaImage::from_pixel(1024, 768, Rgba([255, 255, 255, 255]));
        fill(&mut image, 0, 0, 10, 10, [90, 230, 165, 255]);
        let mut boolean = boolean_ocr_config(RecognitionItemId::AutoGrind, rect(0, 0, 10, 10));
        boolean.config = RecognitionConfig::Boolean(BooleanRecognition {
            roi: rect(0, 0, 10, 10),
            method: BooleanRecognitionMethod::Ocr {
                parse: BooleanParseRule::Contains {
                    value: "0,255".into(),
                },
            },
        });
        let plan = plan_with(vec![
            text_config(RecognitionItemId::CurrentMap, rect(0, 0, 10, 10)),
            boolean,
        ]);
        let recognizer = RuntimeRecognizer::new(
            TestFrames::with_image(image),
            PixelOcr,
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::CurrentMap, RecognitionItemId::AutoGrind],
            "0x1",
            "fp",
            &mut history,
            0,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "90,230".into()
            }),
            "文本识别应保留原始彩色通道"
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::AutoGrind),
            Some(&RecognitionResult::Boolean {
                value: BooleanOutcome::True
            }),
            "布尔 OCR 应先拉伸对比度，避免浅色字被误读"
        );
    }

    #[test]
    fn recognizer_reports_a_false_boolean_and_understands_ocr_errors() {
        let plan = plan_with(vec![
            boolean_ocr_config(RecognitionItemId::AutoGrind, rect(0, 200, 100, 50)),
            template_match_config(
                RecognitionItemId::AutoLoot,
                rect(200, 0, 20, 20),
                "loot.png",
            ),
        ]);
        let frames = TestFrames::with_image(base_image());
        let ocr = ScriptedOcr::new(vec![Ok("关闭".into())]);
        let templates = TestTemplates::new(RgbaImage::from_pixel(20, 20, Rgba([1, 2, 3, 255])));
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            templates.clone(),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::AutoGrind, RecognitionItemId::AutoLoot],
            "0x1",
            "fp",
            &mut history,
            0,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::AutoGrind),
            Some(&RecognitionResult::Boolean {
                value: BooleanOutcome::False
            })
        );
        // 不相似的模板图判为假。
        assert_eq!(
            snapshot.get(RecognitionItemId::AutoLoot),
            Some(&RecognitionResult::Boolean {
                value: BooleanOutcome::False
            })
        );
    }

    fn changed_hp_frame() -> RgbaImage {
        let mut image = base_image();
        fill(&mut image, 90, 140, 5, 5, [10, 10, 10, 255]);
        image
    }

    #[test]
    fn recognizer_retries_failed_items_until_success() {
        let plan = plan_with(vec![number_config(
            RecognitionItemId::Hp,
            rect(0, 100, 100, 50),
            2,
            None,
        )]);
        let frames = TestFrames::sequence(vec![Ok(base_image()), Ok(changed_hp_frame())]);
        let ocr = ScriptedOcr::new(vec![Ok("HP:n/a".into()), Ok("HP:10/20".into())]);
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 20.0 })
        );
        assert_eq!(frames.capture_count(), 2);
        assert_eq!(ocr.calls(), 2);
        assert_eq!(
            history.last_valid(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 20.0 })
        );
    }

    #[test]
    fn recognizer_retries_uncached_when_cached_text_is_invalid() {
        let plan = plan_with(vec![number_config(
            RecognitionItemId::Hp,
            rect(0, 100, 100, 50),
            2,
            None,
        )]);
        let frames = TestFrames::with_image(base_image());
        let ocr = ScriptedOcr::new(vec![Ok("HP:n/a".into()), Ok("HP:10/20".into())]);
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 20.0 })
        );
        assert_eq!(frames.capture_count(), 2);
        assert_eq!(ocr.calls(), 2);
    }

    #[test]
    fn recognizer_retries_ocr_errors_until_success() {
        let plan = plan_with(vec![number_config(
            RecognitionItemId::Hp,
            rect(0, 100, 100, 50),
            2,
            None,
        )]);
        let frames = TestFrames::with_image(base_image());
        let ocr = ScriptedOcr::new(vec![Err("OCR 忙".to_string()), Ok("HP:10/20".into())]);
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 20.0 })
        );
        assert_eq!(frames.capture_count(), 2);
        assert_eq!(ocr.calls(), 2);
    }

    #[test]
    fn recognizer_falls_back_to_unknown_after_retries_are_exhausted() {
        let mut config = number_config(RecognitionItemId::Hp, rect(0, 100, 100, 50), 2, None);
        config.fallback = FailureFallback {
            retries: 1,
            on_exhausted: ExhaustedFallback::Unknown,
        };
        let plan = plan_with(vec![config]);
        let frames = TestFrames::sequence(vec![Ok(base_image()), Ok(changed_hp_frame())]);
        let ocr = ScriptedOcr::new(vec![Ok("HP:n/a".into())]);
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Unknown)
        );
        assert_eq!(frames.capture_count(), 2);
        assert_eq!(ocr.calls(), 2);
    }

    #[test]
    fn recognizer_reuses_the_last_valid_value_when_configured() {
        let mut config = number_config(RecognitionItemId::Hp, rect(0, 100, 100, 50), 2, None);
        config.fallback = FailureFallback {
            retries: 0,
            on_exhausted: ExhaustedFallback::UseLastValid,
        };
        let plan = plan_with(vec![config]);
        let frames = TestFrames::with_image(base_image());
        let ocr = ScriptedOcr::new(vec![Err("OCR 失败".into())]);
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();
        history.resolve(
            RecognitionItemId::Hp,
            Some(RecognitionResult::Number { value: 77.0 }),
            FailureFallback::default(),
        );

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 77.0 })
        );
        assert_eq!(frames.capture_count(), 1);
    }

    #[test]
    fn recognizer_falls_back_when_frame_capture_fails() {
        let plan = plan_with(vec![
            number_config(RecognitionItemId::Hp, rect(0, 100, 100, 50), 2, None),
            boolean_ocr_config(RecognitionItemId::AutoGrind, rect(0, 200, 100, 50)),
        ]);
        let frames = TestFrames::failing("窗口已关闭");
        let ocr = GrayOcr::default();
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp, RecognitionItemId::AutoGrind],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        // 默认重试 2 次 = 最多 3 次尝试。
        assert_eq!(frames.capture_count(), 3);
        assert_eq!(ocr.calls(), 0);
        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Unknown)
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::AutoGrind),
            Some(&RecognitionResult::Unknown)
        );
    }

    #[test]
    fn recognizer_rebuilds_capture_once_before_falling_back() {
        let plan = plan_with(vec![text_config(RecognitionItemId::CurrentMap, rect(0, 0, 100, 50))]);
        let frames = TestFrames::sequence(vec![Err("旧捕获会话失效".into()), Ok(base_image())]);
        let recovering = RecoveringFrames {
            inner: frames.clone(),
            recoveries: Arc::new(AtomicUsize::new(0)),
        };
        let recognizer = RuntimeRecognizer::new(
            recovering.clone(),
            GrayOcr::default(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();
        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::CurrentMap],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(recovering.recoveries.load(Ordering::SeqCst), 1);
        assert_eq!(frames.capture_count(), 2);
        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text { value: "盟重省".into() })
        );
    }

    #[test]
    fn recognizer_retries_template_load_failures() {
        let plan = plan_with(vec![template_match_config(
            RecognitionItemId::AutoLoot,
            rect(200, 0, 20, 20),
            "loot.png",
        )]);
        let frames = TestFrames::with_image(base_image());
        let ocr = GrayOcr::default();
        let templates = TestTemplates::failing(1, loot_template());
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            templates.clone(),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::AutoLoot],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::AutoLoot),
            Some(&RecognitionResult::Boolean {
                value: BooleanOutcome::True
            })
        );
        assert_eq!(templates.calls(), 2);
        assert_eq!(frames.capture_count(), 2);
        assert_eq!(ocr.calls(), 0);
    }

    #[test]
    fn recognizer_skips_unconfigured_and_disabled_items() {
        let mut plan = plan_with(vec![
            text_config(RecognitionItemId::CurrentMap, rect(0, 0, 100, 50)),
            template_match_config(
                RecognitionItemId::AutoLoot,
                rect(200, 0, 20, 20),
                "loot.png",
            ),
        ]);
        plan.map_templates.push(MapTemplate {
            id: TemplateId::from("tpl-gom"),
            name: "蜈蚣洞".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: Vec::new(),
            disabled_items: vec![RecognitionItemId::AutoLoot],
        });
        let frames = TestFrames::with_image(base_image());
        let ocr = GrayOcr::default();
        let templates = TestTemplates::new(loot_template());
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            templates.clone(),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("tpl-gom"),
            &[
                RecognitionItemId::CurrentMap,
                RecognitionItemId::AutoLoot,
                RecognitionItemId::Hp,
            ],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "盟重省".into()
            })
        );
        assert!(snapshot.get(RecognitionItemId::AutoLoot).is_none());
        assert!(snapshot.get(RecognitionItemId::Hp).is_none());
        assert_eq!(templates.calls(), 0);
        assert_eq!(frames.capture_count(), 1);
    }

    #[test]
    fn recognizer_normalizes_fullwidth_ocr_punctuation_and_digits() {
        let config = RecognitionItemConfig {
            item: RecognitionItemId::CharacterPosition,
            config: RecognitionConfig::Text(TextRecognition {
                roi: rect(0, 0, 100, 50),
                parse: TextParseRule::Regex {
                    pattern: r"((\d+):(\d+))".into(),
                    capture_group: 1,
                    trim: true,
                },
            }),
            fallback: FailureFallback::default(),
        };
        let plan = plan_with(vec![config]);
        let ocr = ScriptedOcr::new(vec![Ok("魔灵大陆 ２４：３０".into())]);
        let recognizer = RuntimeRecognizer::new(
            TestFrames::with_image(base_image()),
            ocr,
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::CharacterPosition],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CharacterPosition),
            Some(&RecognitionResult::Text {
                value: "24:30".into()
            })
        );
    }

    #[derive(Clone)]
    struct FailingOneOcr;

    impl OcrText for FailingOneOcr {
        fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
            let image = image::load_from_memory(&png)
                .map_err(|error| error.to_string())?
                .to_luma8();
            let (width, height) = image.dimensions();
            let gray = image.get_pixel(width / 2, height / 2)[0];
            if gray <= 40 {
                Err("模拟单项 OCR 失败".into())
            } else {
                Ok("500".into())
            }
        }
    }

    #[test]
    fn recognizer_keeps_successful_items_when_another_item_fails() {
        let plan = plan_with(vec![
            text_config(RecognitionItemId::Hp, rect(0, 0, 100, 50)),
            text_config(RecognitionItemId::CurrentMap, rect(0, 200, 100, 50)),
        ]);
        let recognizer = RuntimeRecognizer::new(
            TestFrames::with_image(base_image()),
            FailingOneOcr,
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp, RecognitionItemId::CurrentMap],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "500".into()
            }),
            "单项 OCR 失败不应丢弃同批次其他识别项结果"
        );
        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Unknown)
        );
    }

    #[test]
    fn recognizer_uses_the_effective_config_for_the_selected_template() {
        let mut plan = plan_with(vec![number_config(
            RecognitionItemId::Hp,
            rect(0, 100, 100, 50),
            1,
            Some("HP:"),
        )]);
        plan.map_templates.push(MapTemplate {
            id: TemplateId::from("tpl-gom"),
            name: "蜈蚣洞".into(),
            is_default: false,
            inherit_default: true,
            recognition_items: vec![number_config(
                RecognitionItemId::Hp,
                rect(0, 100, 100, 50),
                2,
                None,
            )],
            disabled_items: Vec::new(),
        });
        let frames = TestFrames::with_image(base_image());
        let ocr = GrayOcr::default();
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("tpl-gom"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 500.0 })
        );
    }

    #[test]
    fn recognizer_does_nothing_when_no_items_are_requested() {
        let plan = plan_with(vec![text_config(
            RecognitionItemId::CurrentMap,
            rect(0, 0, 100, 50),
        )]);
        let frames = TestFrames::with_image(base_image());
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            GrayOcr::default(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert!(snapshot.values.is_empty());
        assert_eq!(frames.capture_count(), 0);
    }

    #[test]
    fn recognizer_skips_unknown_templates_without_capturing() {
        let plan = plan_with(vec![text_config(
            RecognitionItemId::CurrentMap,
            rect(0, 0, 100, 50),
        )]);
        let frames = TestFrames::with_image(base_image());
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            GrayOcr::default(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("missing"),
            &[RecognitionItemId::CurrentMap],
            "0x1",
            "fp",
            &mut history,
            100,
        );

        assert!(snapshot.values.is_empty());
        assert_eq!(frames.capture_count(), 0);
    }

    #[test]
    fn recognizer_reuses_cached_text_for_identical_frames() {
        let plan = plan_with(vec![number_config(
            RecognitionItemId::Hp,
            rect(0, 100, 100, 50),
            2,
            None,
        )]);
        let frames = TestFrames::with_image(base_image());
        let ocr = ScriptedOcr::new(vec![Ok("HP:10/20".into())]);
        let recognizer = RuntimeRecognizer::new(
            frames.clone(),
            ocr.clone(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let first = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            100,
        );
        let second = recognizer.recognize_snapshot(
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::Hp],
            "0x1",
            "fp",
            &mut history,
            200,
        );

        assert_eq!(
            first.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 20.0 })
        );
        assert_eq!(
            second.get(RecognitionItemId::Hp),
            Some(&RecognitionResult::Number { value: 20.0 })
        );
        assert_eq!(ocr.calls(), 1);
        assert_eq!(frames.capture_count(), 2);
    }

    #[test]
    fn raw_recognition_kinds_are_checked_against_the_config() {
        let plan = Plan::new("test", "test plan");
        // 模板匹配任务只接受布尔原始结果，OCR 任务只接受文本原始结果。
        let templates = TestTemplates::new(loot_template());
        let ocr = GrayOcr::default();
        let recognizer = RuntimeRecognizer::new(
            TestFrames::with_image(base_image()),
            ocr,
            templates,
            RecognitionCache::default(),
        );
        let config = template_match_config(
            RecognitionItemId::AutoLoot,
            rect(200, 0, 20, 20),
            "loot.png",
        );
        assert!(
            recognizer
                .evaluate_item(&plan, &config, &RawRecognition::Text { text: "x".into() })
                .is_err()
        );
        let ocr_config = text_config(RecognitionItemId::CurrentMap, rect(0, 0, 100, 50));
        assert!(
            recognizer
                .evaluate_item(&plan, &ocr_config, &RawRecognition::Boolean { matched: true })
                .is_err()
        );
    }

    #[test]
    fn snapshot_recognizer_delegates_to_the_runtime_recognizer() {
        let plan = plan_with(vec![text_config(
            RecognitionItemId::CurrentMap,
            rect(0, 0, 100, 50),
        )]);
        let recognizer = RuntimeRecognizer::new(
            TestFrames::with_image(base_image()),
            GrayOcr::default(),
            TestTemplates::new(loot_template()),
            RecognitionCache::default(),
        );
        let mut history = RecognitionHistory::default();

        let snapshot = SnapshotRecognizer::snapshot(
            &recognizer,
            &plan,
            &TemplateId::from("default"),
            &[RecognitionItemId::CurrentMap],
            "0x1",
            "fp",
            &mut history,
            42,
        );

        assert_eq!(
            snapshot.get(RecognitionItemId::CurrentMap),
            Some(&RecognitionResult::Text {
                value: "盟重省".into()
            })
        );
        assert_eq!(snapshot.captured_at_ms, 42);
    }
}

#[cfg(test)]
mod frame_signature_tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    struct StaticFrames(RgbaImage);

    impl FrameSource for StaticFrames {
        fn capture_frame(&self, _handle: &str) -> Result<RgbaImage, String> {
            Ok(self.0.clone())
        }
    }

    #[derive(Clone)]
    struct NoOcr;

    impl OcrText for NoOcr {
        fn recognize_png(&self, _png: Vec<u8>) -> Result<String, String> {
            Ok(String::new())
        }
    }

    struct NoTemplates;

    impl TemplateSource for NoTemplates {
        fn load_template(&self, _name: &str) -> Result<RgbaImage, String> {
            Err("未使用模板图".to_string())
        }
    }

    fn solid_frame(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 255]))
    }

    fn with_white_rect(
        mut image: RgbaImage,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    ) -> RgbaImage {
        for py in y..y + height {
            for px in x..x + width {
                image.put_pixel(px, py, Rgba([255, 255, 255, 255]));
            }
        }
        image
    }

    #[test]
    fn frame_signature_ignores_small_animation_patch() {
        let baseline = FrameSignature::from_image(&solid_frame(128, 96));
        let small_change = FrameSignature::from_image(&with_white_rect(
            solid_frame(128, 96),
            10,
            10,
            4,
            4,
        ));
        assert!(
            !small_change.is_significantly_changed_from(&baseline),
            "小范围画面变化不应判定为弹窗出现"
        );
    }

    #[test]
    fn frame_signature_detects_large_popup_region_change() {
        let baseline = FrameSignature::from_image(&solid_frame(128, 96));
        let popup = FrameSignature::from_image(&with_white_rect(
            solid_frame(128, 96),
            20,
            16,
            80,
            60,
        ));
        let cells = popup.changed_cells(&baseline, POPUP_LUMA_DELTA);
        let ratio = popup.changed_ratio(&baseline, POPUP_LUMA_DELTA);
        assert!(cells > 0);
        assert!(ratio >= POPUP_CHANGE_RATIO, "ratio={ratio}");
        assert!(popup.is_significantly_changed_from(&baseline));
        assert!(!baseline.is_significantly_changed_from(&baseline));
        assert!(
            popup.is_popup_visible_from(&baseline, Some((0.6016, 0.3021))),
            "点击点位于大范围弹出区域内应判定弹窗出现"
        );
    }

    #[test]
    fn frame_signature_detects_small_popup_at_recorded_click_point() {
        let baseline = FrameSignature::from_image(&solid_frame(1024, 768));
        let popup = FrameSignature::from_image(&with_white_rect(
            solid_frame(1024, 768),
            150,
            120,
            200,
            100,
        ));
        assert!(
            popup.is_popup_visible_from(&baseline, Some((228.0 / 1024.0, 182.0 / 768.0))),
            "录制点击点附近的小弹窗应允许后续 UI 点击"
        );
    }

    #[test]
    fn frame_signature_rejects_broad_camera_shift_as_popup() {
        let baseline = FrameSignature {
            width: FRAME_SIGNATURE_WIDTH,
            height: FRAME_SIGNATURE_HEIGHT,
            cells: vec![0; (FRAME_SIGNATURE_WIDTH * FRAME_SIGNATURE_HEIGHT) as usize],
        };
        // 约 9% 采样格在整屏分散变化，模拟镜头/地图动画，而非集中弹窗。
        let mut cells = baseline.cells.clone();
        let width = FRAME_SIGNATURE_WIDTH as usize;
        let mut changed = 0usize;
        for y in (0..FRAME_SIGNATURE_HEIGHT as usize).step_by(3) {
            for x in (0..width).step_by(4) {
                cells[y * width + x] = 200;
                changed += 1;
            }
        }
        let broad = FrameSignature {
            width: baseline.width,
            height: baseline.height,
            cells,
        };
        let overall = broad.changed_ratio(&baseline, POPUP_LUMA_DELTA);
        let near = broad.changed_ratio_near(&baseline, POPUP_LUMA_DELTA, 0.6016, 0.3021);
        assert!(
            broad.is_significantly_changed_from(&baseline),
            "整体变化应超过基础阈值: {overall}"
        );
        assert!(
            !broad.is_popup_visible_from(&baseline, Some((0.6016, 0.3021))),
            "整屏分散变化不应被判定为弹窗: overall={overall}, near={near}, changed={changed}"
        );
    }

    #[test]
    fn runtime_recognizer_frame_signature_captures_window_frame() {
        let recognizer = RuntimeRecognizer::new(
            StaticFrames(with_white_rect(solid_frame(128, 96), 20, 16, 80, 60)),
            NoOcr,
            NoTemplates,
            RecognitionCache::default(),
        );
        let signature = SnapshotRecognizer::frame_signature(&recognizer, "0x1")
            .expect("应能从帧来源采集画面签名");
        let baseline = FrameSignature::from_image(&solid_frame(128, 96));
        assert!(signature.is_significantly_changed_from(&baseline));
    }
}
