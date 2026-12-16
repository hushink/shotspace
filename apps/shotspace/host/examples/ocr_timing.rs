//! 临时测量：整窗截图 → 预处理 → 人物坐标 ROI 切分 → OCR 的耗时。
//!
//! 仅用于本机性能测量，不参与应用构建与运行。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use imageproc::contrast::{ThresholdType, otsu_level, threshold};
use legend_coords::{BaseRect, CaptureGeometry, Region, UiRoi};
use shotspace_lib::capture;
use shotspace_lib::db::Database;
use shotspace_lib::ocr::{DEFAULT_POOL_SIZE, OcrPool};
use shotspace_lib::plan::{
    BooleanRecognitionMethod, Plan, RECOGNITION_ITEMS, RecognitionConfig, RecognitionItemId, Rect,
};
use shotspace_lib::recognition_cache::RecognitionCache;
use shotspace_lib::roi_pipeline::{self, OcrRecognizer, RoiSpec, RoiTask};
use shotspace_lib::window_scan;

fn main() -> Result<(), String> {
    let exe_dir = std::env::current_exe()
        .map_err(|error| error.to_string())?
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| "无法定位可执行文件目录".to_string())?;
    let install_dir = if exe_dir.ends_with("examples") {
        exe_dir
            .parent()
            .map(PathBuf::from)
            .ok_or_else(|| "无法定位安装目录".to_string())?
    } else {
        exe_dir
    };
    let db_path = shotspace_lib::storage::database_path(&install_dir);
    let library = tauri::async_runtime::block_on(async {
        let database = Database::open(&db_path)
            .await
            .map_err(|error| error.to_string())?;
        database
            .load_library()
            .await
            .map_err(|error| error.to_string())
    })?;

    let mut selected: Option<Target> = None;
    let mut fallback_config: Option<(String, String, Rect)> = None;
    for plan in &library.plans {
        let configured = configured_character_position(plan);
        if let Some((template_name, roi)) = &configured
            && fallback_config.is_none()
        {
            fallback_config = Some((plan.name.clone(), template_name.clone(), *roi));
        }
        let Some(window) = window_scan::first_matched_window(&plan.window_binding) else {
            continue;
        };
        if let Some((template_name, roi)) = configured {
            selected = Some(Target {
                label: format!(
                    "方案「{}」· 模板「{}」· 窗口「{}」({})",
                    plan.name, template_name, window.title, window.handle
                ),
                handle: window.handle,
                roi: to_base(roi),
            });
            break;
        }
    }

    let target = if let Some(target) = selected {
        target
    } else {
        let (handle, title) = find_game_window()?;
        let (plan_name, template_name, roi) = fallback_config.unwrap_or_else(|| {
            (
                "(无方案配置)".to_string(),
                "(内置坐标区域)".to_string(),
                rect_from_base(UiRoi::Coordinate.base_rect()),
            )
        });
        Target {
            label: format!(
                "方案「{plan_name}」· 模板「{template_name}」· 窗口「{title}」({handle})"
            ),
            handle,
            roi: to_base(roi),
        }
    };

    println!("测量目标：{}", target.label);
    println!(
        "人物坐标 ROI：X {:.0} · Y {:.0} · W {:.0} · H {:.0}",
        target.roi.x, target.roi.y, target.roi.width, target.roi.height
    );
    report_memory("启动基线");

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("ocr");
    let pool_size = std::env::var("OCR_POOL_SIZE")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(DEFAULT_POOL_SIZE);
    println!("OCR 池容量：{pool_size}");
    let pool = OcrPool::new(
        root.join("ppocrv6_tiny_det.rten"),
        root.join("ppocrv6_tiny_rec.rten"),
        root.join("ppocrv6_dict.txt"),
        pool_size,
    );

    let spec = RoiSpec::new("characterPosition", target.roi);

    let capture_started = Instant::now();
    let capture_image = capture::capture_window(&target.handle)?;
    let (capture_width, capture_height) = (capture_image.width(), capture_image.height());
    drop(capture_image);
    println!(
        "\n捕获会话预热：{:.1} ms · {capture_width} × {capture_height}",
        millis(capture_started.elapsed())
    );
    report_memory("捕获会话启动后");

    let started = Instant::now();
    let cold =
        roi_pipeline::capture_and_recognize(&target.handle, std::slice::from_ref(&spec), &pool);
    let cold_elapsed = started.elapsed();
    println!(
        "\n首次识别调用（含 OCR 引擎初始化）：{:.1} ms → {:?}",
        millis(cold_elapsed),
        cold
    );
    report_memory("首次识别调用后");

    let runs = 10;
    let mut captures = Vec::with_capacity(runs);
    let mut preprocesses = Vec::with_capacity(runs);
    let mut splits = Vec::with_capacity(runs);
    let mut ocr_times = Vec::with_capacity(runs);
    let mut totals = Vec::with_capacity(runs);

    println!("\n旧方案（整图灰度）热态 {runs} 次：");
    for index in 0..runs {
        let total_start = Instant::now();

        let capture_start = Instant::now();
        let image = capture::capture_window(&target.handle)?;
        captures.push(capture_start.elapsed());

        let preprocess_start = Instant::now();
        let processed = roi_pipeline::preprocess(&image);
        preprocesses.push(preprocess_start.elapsed());

        let geometry = CaptureGeometry::detect(image.width(), image.height());
        let split_start = Instant::now();
        let prepared = roi_pipeline::split_rois(&processed, geometry, std::slice::from_ref(&spec))?;
        splits.push(split_start.elapsed());

        if index == 0 {
            std::fs::write("target/ocr_measure_roi.png", &prepared[0].png)
                .map_err(|error| error.to_string())?;
        }

        let ocr_start = Instant::now();
        let text = pool.recognize_png(
            prepared
                .into_iter()
                .next()
                .ok_or_else(|| "缺少 ROI 小图".to_string())?
                .png,
        )?;
        ocr_times.push(ocr_start.elapsed());

        totals.push(total_start.elapsed());
        println!(
            "#{:02} 截图 {:>6.1} ms │ 预处理 {:>5.1} ms │ 切分 {:>5.1} ms │ OCR {:>6.1} ms │ 合计 {:>6.1} ms │ 文本：{}",
            index + 1,
            millis(captures[index]),
            millis(preprocesses[index]),
            millis(splits[index]),
            millis(ocr_times[index]),
            millis(totals[index]),
            if text.trim().is_empty() {
                "（空）"
            } else {
                text.as_str()
            }
        );
    }

    let pipeline_start = Instant::now();
    let texts =
        roi_pipeline::capture_and_recognize(&target.handle, std::slice::from_ref(&spec), &pool)?;
    let pipeline_elapsed = pipeline_start.elapsed();

    report_memory("热态截图 10 次后");
    println!(
        "\n旧方案中位数：截图 {:.1} ms │ 预处理 {:.1} ms │ 切分 {:.1} ms │ OCR {:.1} ms │ 合计 {:.1} ms",
        median(&mut captures),
        median(&mut preprocesses),
        median(&mut splits),
        median(&mut ocr_times),
        median(&mut totals)
    );
    println!(
        "生产管线端到端（capture_and_recognize）：{:.1} ms → {:?}",
        millis(pipeline_elapsed),
        texts
    );

    if let Some(plan) = library
        .plans
        .iter()
        .find(|plan| configured_character_position(plan).is_some())
    {
        let template_id = plan
            .default_template()
            .or_else(|| plan.map_templates.first())
            .map(|template| template.id.clone());
        if let Some(template_id) = template_id {
            let mut kinds = BTreeMap::new();
            let mut specs = RECOGNITION_ITEMS
                .iter()
                .filter_map(|item| {
                    let effective = plan.effective_config(&template_id, *item)?;
                    let roi = effective.config.roi();
                    let kind = match &effective.config.config {
                        RecognitionConfig::Text(_) => "text",
                        RecognitionConfig::Number(_) => "number",
                        RecognitionConfig::Boolean(recognition) => match &recognition.method {
                            BooleanRecognitionMethod::Ocr { .. } => "bool-ocr",
                            BooleanRecognitionMethod::TemplateMatch(_) => "bool-template",
                        },
                    };
                    kinds.insert(item.key(), kind);
                    Some(RoiSpec::new(item.key(), to_base(roi)))
                })
                .collect::<Vec<_>>();
            if std::env::var("OCR_PRINT_ROIS").is_ok() {
                for spec in &specs {
                    println!(
                        "ROI {:<20} x {:>4.0} y {:>4.0} w {:>4.0} h {:>3.0} method {}",
                        spec.id,
                        spec.rect.x,
                        spec.rect.y,
                        spec.rect.width,
                        spec.rect.height,
                        kinds.get(spec.id.as_str()).copied().unwrap_or("?")
                    );
                }
            }
            if std::env::var("OCR_SKIP_TEMPLATE").is_ok() {
                specs.retain(|spec| kinds.get(spec.id.as_str()).copied() != Some("bool-template"));
            }
            if let Some(limit) = std::env::var("OCR_ROI_LIMIT")
                .ok()
                .and_then(|value| value.parse::<usize>().ok())
            {
                specs.truncate(limit);
            }
            println!("\n参与批量识别的 ROI 数量：{}", specs.len());
            let comparison_image = capture::capture_window(&target.handle)?;
            println!(
                "\n截图尺寸：{} × {}",
                comparison_image.width(),
                comparison_image.height()
            );
            compare_strategies("单 ROI", &comparison_image, &[spec.clone()], &pool, runs)?;
            compare_strategies(
                &format!("{} 个 ROI", specs.len()),
                &comparison_image,
                &specs,
                &pool,
                3,
            )?;

            let cache = RecognitionCache::default();
            let tasks = specs
                .iter()
                .map(|roi| {
                    RoiTask::new(
                        roi.id.clone(),
                        roi.rect,
                        OcrRecognizer::with_cache(
                            pool.clone(),
                            cache.clone(),
                            format!("bench:{}", roi.id),
                        ),
                    )
                })
                .collect::<Vec<_>>();
            let started = Instant::now();
            let _ = roi_pipeline::recognize_tasks(&comparison_image, &tasks)?;
            let first = started.elapsed();
            let started = Instant::now();
            let _ = roi_pipeline::recognize_tasks(&comparison_image, &tasks)?;
            let second = started.elapsed();
            println!(
                "\n识别缓存（{} 个 ROI，同帧）：首次 {:.1} ms │ 二次 {:.1} ms",
                specs.len(),
                millis(first),
                millis(second)
            );
            report_memory("全部测量后");
        }
    }

    Ok(())
}

#[cfg(windows)]
fn memory_mb() -> Option<(f64, f64)> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;

    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    unsafe {
        GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).ok()?;
    }
    Some((
        counters.WorkingSetSize as f64 / 1_048_576.0,
        counters.PeakWorkingSetSize as f64 / 1_048_576.0,
    ))
}

#[cfg(not(windows))]
fn memory_mb() -> Option<(f64, f64)> {
    None
}

fn report_memory(label: &str) {
    match memory_mb() {
        Some((working, peak)) => {
            println!("{label} 内存：工作集 {working:.1} MB · 峰值 {peak:.1} MB");
        }
        None => println!("{label} 内存：不可用"),
    }
}

struct Target {
    label: String,
    handle: String,
    roi: BaseRect,
}

fn configured_character_position(plan: &Plan) -> Option<(String, Rect)> {
    let mut template_ids = Vec::new();
    if let Some(default) = plan.default_template() {
        template_ids.push(default.id.clone());
    }
    for template in &plan.map_templates {
        if !template_ids.contains(&template.id) {
            template_ids.push(template.id.clone());
        }
    }
    for template_id in template_ids {
        if let Some(effective) =
            plan.effective_config(&template_id, RecognitionItemId::CharacterPosition)
        {
            let name = plan
                .template(&template_id)
                .map(|template| template.name.clone())
                .unwrap_or_else(|| template_id.0.clone());
            return Some((name, effective.config.roi()));
        }
    }
    None
}

fn find_game_window() -> Result<(String, String), String> {
    let windows = xcap::Window::all().map_err(|error| error.to_string())?;
    for window in windows {
        let title = window.title().unwrap_or_default();
        let app = window.app_name().unwrap_or_default();
        if title.contains("Legend of Mir2") || app.contains("RunGame") || title.contains("传奇") {
            let id = window.id().map_err(|error| error.to_string())?;
            return Ok((format!("0x{id:X}"), title));
        }
    }
    Err("未找到游戏窗口（Legend of Mir2 / RunGame）".to_string())
}

fn to_base(rect: Rect) -> BaseRect {
    BaseRect::new(
        rect.x as f32,
        rect.y as f32,
        rect.width as f32,
        rect.height as f32,
    )
}

fn rect_from_base(rect: BaseRect) -> Rect {
    Rect {
        x: rect.x.round() as u32,
        y: rect.y.round() as u32,
        width: rect.width.round() as u32,
        height: rect.height.round() as u32,
    }
}

#[derive(Default)]
struct StageTimes {
    split: Duration,
    preprocess: Duration,
    encode: Duration,
    ocr: Duration,
}

/// 在同一帧上对比三种策略，避免截图耗时抖动影响结论。
fn compare_strategies(
    label: &str,
    image: &image::RgbaImage,
    rois: &[RoiSpec],
    pool: &OcrPool,
    runs: usize,
) -> Result<(), String> {
    let mut old_totals = Vec::with_capacity(runs);
    let mut production_totals = Vec::with_capacity(runs);
    let mut otsu_totals = Vec::with_capacity(runs);
    let mut otsu_splits = Vec::with_capacity(runs);
    let mut otsu_preprocesses = Vec::with_capacity(runs);
    let mut otsu_encodes = Vec::with_capacity(runs);
    let mut otsu_ocrs = Vec::with_capacity(runs);
    let mut mosaic_totals = Vec::with_capacity(runs);
    let mut mosaic_splits = Vec::with_capacity(runs);
    let mut mosaic_preprocesses = Vec::with_capacity(runs);
    let mut mosaic_encodes = Vec::with_capacity(runs);
    let mut mosaic_ocrs = Vec::with_capacity(runs);
    let mut old_texts = BTreeMap::new();
    let mut production_texts = BTreeMap::new();
    let mut otsu_texts = BTreeMap::new();
    let mut mosaic_text = String::new();

    for _ in 0..runs {
        let started = Instant::now();
        old_texts = whole_image_recognize(image, rois, pool)?;
        old_totals.push(started.elapsed());

        let started = Instant::now();
        production_texts = roi_pipeline::recognize_image(pool, image, rois)?;
        production_totals.push(started.elapsed());

        let started = Instant::now();
        let (texts, stages) = roi_first_recognize_image(image, rois, pool, true)?;
        otsu_totals.push(started.elapsed());
        otsu_splits.push(stages.split);
        otsu_preprocesses.push(stages.preprocess);
        otsu_encodes.push(stages.encode);
        otsu_ocrs.push(stages.ocr);
        otsu_texts = texts;

        let started = Instant::now();
        let (text, stages) = mosaic_recognize_image(image, rois, pool)?;
        mosaic_totals.push(started.elapsed());
        mosaic_splits.push(stages.split);
        mosaic_preprocesses.push(stages.preprocess);
        mosaic_encodes.push(stages.encode);
        mosaic_ocrs.push(stages.ocr);
        mosaic_text = text;
    }

    println!("\n{label}（同一帧，不含截图；{runs} 次中位数）：");
    println!(
        "  旧方案 整图灰度 → 切分 → 并行 OCR：{:.1} ms",
        median(&mut old_totals)
    );
    println!(
        "  生产 切分 → 逐 ROI 灰度 → 并行 OCR：{:.1} ms",
        median(&mut production_totals)
    );
    println!(
        "  逐 ROI 灰度 + Otsu → 并行 OCR：{:.1} ms（切分 {:.1} / 灰度+Otsu {:.1} / 编码 {:.1} / OCR {:.1}）",
        median(&mut otsu_totals),
        median(&mut otsu_splits),
        median(&mut otsu_preprocesses),
        median(&mut otsu_encodes),
        median(&mut otsu_ocrs)
    );
    let production_joined = production_texts
        .values()
        .cloned()
        .collect::<Vec<_>>()
        .join(" ");
    println!(
        "  ROI 拼图 → 单次 OCR：{:.1} ms（切分 {:.1} / 灰度 {:.1} / 编码 {:.1} / OCR {:.1}）· 文本与逐 ROI 一致：{}",
        median(&mut mosaic_totals),
        median(&mut mosaic_splits),
        median(&mut mosaic_preprocesses),
        median(&mut mosaic_encodes),
        median(&mut mosaic_ocrs),
        normalized(&mosaic_text) == normalized(&production_joined)
    );
    println!(
        "  characterPosition：旧={} │ 生产={} │ Otsu={}",
        old_texts
            .get("characterPosition")
            .cloned()
            .unwrap_or_default(),
        production_texts
            .get("characterPosition")
            .cloned()
            .unwrap_or_default(),
        otsu_texts
            .get("characterPosition")
            .cloned()
            .unwrap_or_default()
    );
    println!(
        "  生产与旧方案文本不一致：{:?}",
        differing_ids(&old_texts, &production_texts)
    );
    println!(
        "  Otsu 与生产文本不一致：{:?}",
        differing_ids(&production_texts, &otsu_texts)
    );

    Ok(())
}

fn whole_image_recognize(
    image: &image::RgbaImage,
    rois: &[RoiSpec],
    pool: &OcrPool,
) -> Result<BTreeMap<String, String>, String> {
    let processed = roi_pipeline::preprocess(image);
    let geometry = CaptureGeometry::detect(image.width(), image.height());
    let prepared = roi_pipeline::split_rois(&processed, geometry, rois)?;
    parallel_ocr(
        pool,
        prepared
            .into_iter()
            .map(|item| (item.id, item.png))
            .collect(),
    )
}

fn differing_ids(
    baseline: &BTreeMap<String, String>,
    candidate: &BTreeMap<String, String>,
) -> Vec<String> {
    baseline
        .iter()
        .filter(|(id, text)| candidate.get(*id) != Some(*text))
        .map(|(id, _)| (*id).clone())
        .collect()
}

/// 策略 B/C：先切分 ROI，再对每个小图做预处理，最后并行 OCR。
fn roi_first_recognize_image(
    image: &image::RgbaImage,
    rois: &[RoiSpec],
    pool: &OcrPool,
    binarize: bool,
) -> Result<(BTreeMap<String, String>, StageTimes), String> {
    let mut stages = StageTimes::default();
    let geometry = CaptureGeometry::detect(image.width(), image.height());

    let split_start = Instant::now();
    let mut crops = Vec::with_capacity(rois.len());
    for roi in rois {
        let region = geometry.roi_to_region(roi.rect);
        let x = region.x.min(image.width().saturating_sub(1));
        let y = region.y.min(image.height().saturating_sub(1));
        let width = region.width.min(image.width().saturating_sub(x)).max(1);
        let height = region.height.min(image.height().saturating_sub(y)).max(1);
        let crop = image::imageops::crop_imm(image, x, y, width, height).to_image();
        crops.push((roi.id.clone(), crop));
    }
    stages.split = split_start.elapsed();

    let preprocess_start = Instant::now();
    let mut preprocessed = Vec::with_capacity(crops.len());
    for (id, crop) in crops {
        let processed = if binarize {
            grayscale_otsu(&crop)
        } else {
            grayscale_only(&crop)
        };
        preprocessed.push((id, processed));
    }
    stages.preprocess = preprocess_start.elapsed();

    let encode_start = Instant::now();
    let mut prepared = Vec::with_capacity(preprocessed.len());
    for (id, crop) in preprocessed {
        let region = Region::new(0, 0, crop.width(), crop.height());
        prepared.push((id, capture::encode_region(&crop, region)?));
    }
    stages.encode = encode_start.elapsed();

    let ocr_start = Instant::now();
    let texts = parallel_ocr(pool, prepared)?;
    stages.ocr = ocr_start.elapsed();

    Ok((texts, stages))
}

/// 策略 D：把所有 ROI 灰度图纵向拼成一张图，只调用一次 OCR。
fn mosaic_recognize_image(
    image: &image::RgbaImage,
    rois: &[RoiSpec],
    pool: &OcrPool,
) -> Result<(String, StageTimes), String> {
    let mut stages = StageTimes::default();
    if rois.is_empty() {
        return Ok((String::new(), stages));
    }
    let geometry = CaptureGeometry::detect(image.width(), image.height());

    let split_start = Instant::now();
    let mut crops = Vec::with_capacity(rois.len());
    for roi in rois {
        let region = geometry.roi_to_region(roi.rect);
        let x = region.x.min(image.width().saturating_sub(1));
        let y = region.y.min(image.height().saturating_sub(1));
        let width = region.width.min(image.width().saturating_sub(x)).max(1);
        let height = region.height.min(image.height().saturating_sub(y)).max(1);
        crops.push(image::imageops::crop_imm(image, x, y, width, height).to_image());
    }
    stages.split = split_start.elapsed();

    let preprocess_start = Instant::now();
    let processed = crops.iter().map(grayscale_only).collect::<Vec<_>>();
    stages.preprocess = preprocess_start.elapsed();

    let gap = 8u32;
    let width = processed
        .iter()
        .map(image::RgbaImage::width)
        .max()
        .unwrap_or(1);
    let height = processed.iter().map(image::RgbaImage::height).sum::<u32>()
        + gap * (processed.len().saturating_sub(1) as u32);
    let mut mosaic =
        image::RgbaImage::from_pixel(width, height.max(1), image::Rgba([255, 255, 255, 255]));
    let mut offset = 0u32;
    for crop in &processed {
        image::imageops::replace(&mut mosaic, crop, 0, i64::from(offset));
        offset += crop.height() + gap;
    }

    let encode_start = Instant::now();
    let png = capture::encode_region(&mosaic, Region::new(0, 0, width, height))?;
    stages.encode = encode_start.elapsed();

    let ocr_start = Instant::now();
    let text = pool.recognize_png(png)?;
    stages.ocr = ocr_start.elapsed();

    Ok((text, stages))
}

fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn grayscale_otsu(image: &image::RgbaImage) -> image::RgbaImage {
    let gray = image::DynamicImage::ImageRgba8(image.clone()).to_luma8();
    let level = otsu_level(&gray);
    let binary = threshold(&gray, level, ThresholdType::Binary);
    image::DynamicImage::ImageLuma8(binary).to_rgba8()
}

fn grayscale_only(image: &image::RgbaImage) -> image::RgbaImage {
    let gray = image::DynamicImage::ImageRgba8(image.clone()).to_luma8();
    image::DynamicImage::ImageLuma8(gray).to_rgba8()
}

fn parallel_ocr(
    pool: &OcrPool,
    prepared: Vec<(String, Vec<u8>)>,
) -> Result<BTreeMap<String, String>, String> {
    std::thread::scope(|scope| {
        let handles = prepared
            .into_iter()
            .map(|(id, png)| scope.spawn(move || (id, pool.recognize_png(png))))
            .collect::<Vec<_>>();
        let mut texts = BTreeMap::new();
        for handle in handles {
            let (id, result) = handle.join().map_err(|_| "OCR 线程异常".to_string())?;
            let text = result.map_err(|error| format!("{id} 识别失败：{error}"))?;
            texts.insert(id, text);
        }
        Ok(texts)
    })
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn median(values: &mut [Duration]) -> f64 {
    values.sort_unstable();
    millis(values[values.len() / 2])
}
