//! OCR 引擎池：只负责模型初始化、引擎分配与释放。
//!
//! 不包含窗口截图、ROI 裁剪或识别项解析；这些由 `recognition` 模块的处理器完成。

use std::collections::VecDeque;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, Once};

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use rusto::{
    DetectTextResult, ImageSource, InitializeConfig, OcrRunOptions, RustO, ensure_rten_registered,
};

static REGISTER_RTEN: Once = Once::new();

/// 默认 OCR 池容量。
pub const DEFAULT_POOL_SIZE: usize = 12;

/// 从模型目录解析 det / rec / dict 路径：优先 tiny 模型，缺失时回退 small。
pub fn select_model_paths(dir: &std::path::Path) -> (PathBuf, PathBuf, PathBuf) {
    let tiny = (
        dir.join("ppocrv6_tiny_det.rten"),
        dir.join("ppocrv6_tiny_rec.rten"),
        dir.join("ppocrv6_dict.txt"),
    );
    if tiny.0.exists() && tiny.1.exists() && tiny.2.exists() {
        return tiny;
    }
    (
        dir.join("ppocrv6_small_det.rten"),
        dir.join("ppocrv6_small_rec.rten"),
        dir.join("ppocrv6_small_dict.txt"),
    )
}

/// 模型目录是否至少包含一套可用模型。
pub fn has_ocr_models(dir: &std::path::Path) -> bool {
    dir.join("ppocrv6_small_det.rten").exists()
        || dir.join("ppocrv6_tiny_det.rten").exists()
}

/// 池化的 OCR 服务；克隆只会共享同一个池。
#[derive(Clone)]
pub struct OcrPool {
    inner: Arc<OcrPoolInner>,
}

struct OcrPoolInner {
    det: PathBuf,
    rec: PathBuf,
    dict: PathBuf,
    capacity: usize,
    state: Mutex<PoolState>,
    available: Condvar,
}

#[derive(Default)]
struct PoolState {
    engines: VecDeque<RustO>,
    created: usize,
}

impl OcrPool {
    /// 创建 OCR 池；容量至少为 1，引擎按需初始化。
    pub fn new(det: PathBuf, rec: PathBuf, dict: PathBuf, capacity: usize) -> Self {
        Self {
            inner: Arc::new(OcrPoolInner {
                det,
                rec,
                dict,
                capacity: capacity.max(1),
                state: Mutex::new(PoolState::default()),
                available: Condvar::new(),
            }),
        }
    }

    /// 池容量。
    pub fn capacity(&self) -> usize {
        self.inner.capacity
    }

    /// 在服务开始识别前，初始化并实际运行指定数量的 OCR 引擎。
    /// 同时持有租约，避免重复预热同一个引擎。
    pub fn warm_up(&self, count: usize) -> Result<(), String> {
        let count = count.min(self.inner.capacity);
        if count == 0 {
            return Ok(());
        }
        let image = RgbaImage::from_pixel(120, 48, Rgba([255, 255, 255, 255]));
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut encoded, ImageFormat::Png)
            .map_err(|error| format!("生成 OCR 预热画面失败：{error}"))?;
        let png = encoded.into_inner();
        let mut leases = Vec::with_capacity(count);
        for _ in 0..count {
            let mut lease = self.acquire()?;
            lease.recognize(png.clone())?;
            leases.push(lease);
        }
        Ok(())
    }

    /// 从池中取一个引擎完成一次 OCR；结束后自动归还。
    pub fn recognize_png(&self, png: Vec<u8>) -> Result<String, String> {
        let mut lease = self.acquire()?;
        lease.recognize(png)
    }

    fn acquire(&self) -> Result<OcrLease, String> {
        let mut state = self
            .inner
            .state
            .lock()
            .map_err(|_| "OCR 池锁不可用".to_string())?;
        loop {
            if let Some(engine) = state.engines.pop_front() {
                return Ok(OcrLease {
                    pool: self.clone(),
                    engine: Some(engine),
                });
            }
            if state.created < self.inner.capacity {
                state.created += 1;
                drop(state);
                return match self.create_engine() {
                    Ok(engine) => Ok(OcrLease {
                        pool: self.clone(),
                        engine: Some(engine),
                    }),
                    Err(error) => {
                        if let Ok(mut state) = self.inner.state.lock() {
                            state.created = state.created.saturating_sub(1);
                            self.inner.available.notify_one();
                        }
                        Err(error)
                    }
                };
            }
            state = self
                .inner
                .available
                .wait(state)
                .map_err(|_| "OCR 池锁不可用".to_string())?;
        }
    }

    fn create_engine(&self) -> Result<RustO, String> {
        for path in [&self.inner.det, &self.inner.rec, &self.inner.dict] {
            if !path.exists() {
                return Err(format!("OCR 模型缺失：{}", path.display()));
            }
        }
        REGISTER_RTEN.call_once(ensure_rten_registered);
        RustO::initialize(engine_config(
            self.inner.det.clone(),
            self.inner.rec.clone(),
            self.inner.dict.clone(),
        ))
        .map_err(|error| format!("OCR 初始化失败：{error}"))
    }
}

/// OCR 引擎配置：小 ROI 不放大，避免检测阶段把短边撑到 960 造成成倍耗时。
fn engine_config(det: PathBuf, rec: PathBuf, dict: PathBuf) -> InitializeConfig {
    let mut config = InitializeConfig::ppv6(det, rec, dict);
    config.det.limit_side_len = 960;
    config.det.limit_type = "max".to_string();
    config
}

/// 一次 OCR 占用的引擎；离开作用域时归还池。
pub struct OcrLease {
    pool: OcrPool,
    engine: Option<RustO>,
}

impl OcrLease {
    /// 对 PNG 图像执行 OCR 并返回合并后的文本。
    pub fn recognize(&mut self, png: Vec<u8>) -> Result<String, String> {
        let engine = self
            .engine
            .as_mut()
            .ok_or_else(|| "OCR 引擎已归还".to_string())?;
        let result = engine
            .detect_text(
                &ImageSource::Bytes(png),
                &OcrRunOptions {
                    ..Default::default()
                },
            )
            .map_err(|error| format!("OCR 识别失败：{error}"))?;
        Ok(match result {
            DetectTextResult::Structured(lines) => lines
                .into_iter()
                .map(|line| line.text)
                .collect::<Vec<_>>()
                .join(" "),
            DetectTextResult::Spatial(text) => text,
        })
    }
}

impl Drop for OcrLease {
    fn drop(&mut self) {
        if let Some(engine) = self.engine.take()
            && let Ok(mut state) = self.pool.inner.state.lock()
        {
            state.engines.push_back(engine);
            self.pool.inner.available.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat};

    use super::*;

    fn models() -> (PathBuf, PathBuf, PathBuf) {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("ocr");
        (
            root.join("ppocrv6_tiny_det.rten"),
            root.join("ppocrv6_tiny_rec.rten"),
            root.join("ppocrv6_dict.txt"),
        )
    }

    fn blank_png() -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(120, 48, image::Rgba([255, 255, 255, 255]));
        let mut encoded = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut encoded, ImageFormat::Png)
            .unwrap();
        encoded.into_inner()
    }

    #[test]
    fn default_pool_capacity_matches_the_measured_tradeoff() {
        assert_eq!(
            DEFAULT_POOL_SIZE, 12,
            "默认池容量按 8/12/16 实测取 12（吞吐与内存平衡）"
        );
    }

    #[test]
    fn engine_config_caps_large_images_without_upscaling_small_rois() {
        let (det, rec, dict) = models();
        let config = engine_config(det, rec, dict);

        assert_eq!(config.det.limit_side_len, 960);
        assert_eq!(config.det.limit_type, "max");
    }

    #[test]
    fn select_model_paths_prefers_tiny_then_falls_back_to_small() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("ocr");
        let (det, rec, dict) = select_model_paths(&root);
        assert_eq!(det.file_name().unwrap(), "ppocrv6_tiny_det.rten");
        assert_eq!(rec.file_name().unwrap(), "ppocrv6_tiny_rec.rten");
        assert_eq!(dict.file_name().unwrap(), "ppocrv6_dict.txt");

        let fallback = std::env::temp_dir().join(format!(
            "shotspace-ocr-models-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&fallback);
        std::fs::create_dir_all(&fallback).unwrap();
        std::fs::write(fallback.join("ppocrv6_small_det.rten"), b"det").unwrap();
        std::fs::write(fallback.join("ppocrv6_small_rec.rten"), b"rec").unwrap();
        std::fs::write(fallback.join("ppocrv6_small_dict.txt"), b"dict").unwrap();
        let (det, rec, dict) = select_model_paths(&fallback);
        assert_eq!(det.file_name().unwrap(), "ppocrv6_small_det.rten");
        assert_eq!(rec.file_name().unwrap(), "ppocrv6_small_rec.rten");
        assert_eq!(dict.file_name().unwrap(), "ppocrv6_small_dict.txt");
        let _ = std::fs::remove_dir_all(&fallback);
    }

    #[test]
    fn capacity_is_clamped_to_at_least_one() {
        let (det, rec, dict) = models();
        assert_eq!(OcrPool::new(det, rec, dict, 0).capacity(), 1);
    }

    #[test]
    fn pool_reuses_a_single_engine_for_repeated_ocr() {
        let (det, rec, dict) = models();
        let pool = OcrPool::new(det, rec, dict, 1);
        let first = pool.recognize_png(blank_png());
        let second = pool.recognize_png(blank_png());
        assert!(first.is_ok());
        assert!(second.is_ok());
    }

    #[test]
    fn warm_up_initializes_each_requested_engine_once() {
        let (det, rec, dict) = models();
        let pool = OcrPool::new(det, rec, dict, 2);
        pool.warm_up(2).expect("两个 OCR 引擎应完成预热");
        let state = pool.inner.state.lock().unwrap();
        assert_eq!(state.created, 2);
        assert_eq!(state.engines.len(), 2);
        drop(state);
        pool.warm_up(2).expect("再次预热应复用已有引擎");
        assert_eq!(pool.inner.state.lock().unwrap().created, 2);
    }

    #[test]
    fn pool_serializes_callers_beyond_capacity() {
        let (det, rec, dict) = models();
        let pool = OcrPool::new(det, rec, dict, 1);
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let pool = pool.clone();
                std::thread::spawn(move || pool.recognize_png(blank_png()))
            })
            .collect();
        for worker in workers {
            assert!(worker.join().expect("OCR 线程不应崩溃").is_ok());
        }
    }
}
