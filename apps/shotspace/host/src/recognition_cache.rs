//! ROI 识别结果缓存：像素未变时跳过重复 OCR。
//!
//! 键由调用方组合（方案 / 模板 / 窗口 / 识别项 / ROI），值保存图像指纹与文本。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use image::RgbaImage;

/// 最多保留的缓存项；超过后整体清空，避免无界增长。
const MAX_ENTRIES: usize = 512;

struct CacheEntry {
    fingerprint: u64,
    text: String,
}

/// 可克隆的线程安全识别缓存；克隆共享同一份数据。
#[derive(Clone, Default)]
pub struct RecognitionCache {
    entries: Arc<Mutex<HashMap<String, CacheEntry>>>,
}

impl RecognitionCache {
    /// 取缓存文本；键与图像指纹都匹配才算命中。
    pub fn get(&self, key: &str, fingerprint: u64) -> Option<String> {
        let entries = self.entries.lock().ok()?;
        entries
            .get(key)
            .filter(|entry| entry.fingerprint == fingerprint)
            .map(|entry| entry.text.clone())
    }

    /// 写入缓存；容量满时先清空。
    pub fn put(&self, key: impl Into<String>, fingerprint: u64, text: String) {
        let key = key.into();
        let Ok(mut entries) = self.entries.lock() else {
            return;
        };
        if entries.len() >= MAX_ENTRIES && !entries.contains_key(&key) {
            entries.clear();
        }
        entries.insert(key, CacheEntry { fingerprint, text });
    }

    /// 清空全部缓存。
    pub fn clear(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.clear();
        }
    }

    /// 当前缓存项数量。
    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |entries| entries.len())
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 图像指纹：FNV-1a 覆盖尺寸与 RGBA 像素。
pub fn image_fingerprint(image: &RgbaImage) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in image
        .width()
        .to_le_bytes()
        .into_iter()
        .chain(image.height().to_le_bytes())
        .chain(image.as_raw().iter().copied())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;

    fn solid(color: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(4, 4, Rgba(color))
    }

    #[test]
    fn hits_only_when_key_and_fingerprint_match() {
        let cache = RecognitionCache::default();
        let first = image_fingerprint(&solid([1, 2, 3, 255]));
        cache.put("roi", first, "138".into());

        assert_eq!(cache.get("roi", first), Some("138".into()));
        assert_eq!(
            cache.get("roi", image_fingerprint(&solid([1, 2, 4, 255]))),
            None
        );
        assert_eq!(cache.get("other", first), None);
    }

    #[test]
    fn fingerprint_changes_with_pixels_and_dimensions() {
        let base = solid([10, 20, 30, 255]);
        let mut changed = base.clone();
        changed.put_pixel(0, 0, Rgba([10, 20, 31, 255]));

        assert_ne!(image_fingerprint(&base), image_fingerprint(&changed));
        assert_ne!(
            image_fingerprint(&base),
            image_fingerprint(&RgbaImage::from_pixel(5, 4, Rgba([10, 20, 30, 255])))
        );
    }

    #[test]
    fn clear_removes_entries() {
        let cache = RecognitionCache::default();
        cache.put("roi", 1, "text".into());
        assert_eq!(cache.len(), 1);

        cache.clear();

        assert!(cache.is_empty());
    }
}
