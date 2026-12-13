//! 临时测量：整窗截图 → 预处理 → 人物坐标 ROI 切分 → OCR 的耗时。
//!
//! 仅用于本机性能测量，不参与应用构建与运行。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use legend_coords::{BaseRect, CaptureGeometry, UiRoi};
use shotspace_lib::capture;
use shotspace_lib::db::Database;
use shotspace_lib::ocr::{DEFAULT_POOL_SIZE, OcrPool};
use shotspace_lib::ocr_pipeline::{self, RoiSpec};
use shotspace_lib::plan::{Plan, RECOGNITION_ITEMS, RecognitionItemId, Rect};
use shotspace_lib::window_scan;

fn main() -> Result<(), String> {
    let db_path = PathBuf::from(std::env::var("APPDATA").map_err(|error| error.to_string())?)
        .join("com.hushink.shotspace")
        .join("shotspace.sqlite3");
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

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("ocr");
    let pool = OcrPool::new(
        root.join("ppocrv6_tiny_det.rten"),
        root.join("ppocrv6_tiny_rec.rten"),
        root.join("ppocrv6_dict.txt"),
        DEFAULT_POOL_SIZE,
    );

    let spec = RoiSpec::new("characterPosition", target.roi);

    let started = Instant::now();
    let cold =
        ocr_pipeline::capture_and_recognize(&target.handle, std::slice::from_ref(&spec), &pool);
    let cold_elapsed = started.elapsed();
    println!(
        "\n首次调用（含 OCR 引擎初始化）：{:.1} ms → {:?}",
        millis(cold_elapsed),
        cold
    );

    let runs = 10;
    let mut captures = Vec::with_capacity(runs);
    let mut preprocesses = Vec::with_capacity(runs);
    let mut splits = Vec::with_capacity(runs);
    let mut ocr_times = Vec::with_capacity(runs);
    let mut totals = Vec::with_capacity(runs);

    println!("\n热态 {runs} 次：");
    for index in 0..runs {
        let total_start = Instant::now();

        let capture_start = Instant::now();
        let image = capture::capture_window(&target.handle)?;
        captures.push(capture_start.elapsed());

        let preprocess_start = Instant::now();
        let processed = ocr_pipeline::preprocess(&image);
        preprocesses.push(preprocess_start.elapsed());

        let geometry = CaptureGeometry::detect(image.width(), image.height());
        let split_start = Instant::now();
        let prepared = ocr_pipeline::split_rois(&processed, geometry, std::slice::from_ref(&spec))?;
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
        ocr_pipeline::capture_and_recognize(&target.handle, std::slice::from_ref(&spec), &pool)?;
    let pipeline_elapsed = pipeline_start.elapsed();

    println!(
        "\n中位数：截图 {:.1} ms │ 预处理 {:.1} ms │ 切分 {:.1} ms │ OCR {:.1} ms │ 合计 {:.1} ms",
        median(&mut captures),
        median(&mut preprocesses),
        median(&mut splits),
        median(&mut ocr_times),
        median(&mut totals)
    );
    println!(
        "管线端到端（capture_and_recognize）：{:.1} ms → {:?}",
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
            let specs = RECOGNITION_ITEMS
                .iter()
                .filter_map(|item| {
                    let effective = plan.effective_config(&template_id, *item)?;
                    let roi = effective.config.roi();
                    Some(RoiSpec::new(item.key(), to_base(roi)))
                })
                .collect::<Vec<_>>();
            let started = Instant::now();
            let all = ocr_pipeline::capture_and_recognize(&target.handle, &specs, &pool)?;
            println!(
                "\n全识别项批量（{} 个 ROI，并行）：{:.1} ms",
                specs.len(),
                millis(started.elapsed())
            );
            for (id, text) in all {
                println!("  {id}: {text}");
            }
        }
    }

    Ok(())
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

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1_000.0
}

fn median(values: &mut [Duration]) -> f64 {
    values.sort_unstable();
    millis(values[values.len() / 2])
}
