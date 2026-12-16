//! 模板图存储：把用户选择的图片复制到安装目录的 `resources/template-images/`，供模板匹配识别读取。

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ImageFormat, RgbaImage};
use serde::Serialize;

/// 已导入的模板图：配置中保存 `name`，预览使用 `bytes`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateImageInfo {
    /// 模板图文件名（不含目录）。
    pub name: String,
    /// PNG 字节，供前端预览。
    pub bytes: Vec<u8>,
}

/// 安装目录 `resources/template-images/` 下的模板图目录。
pub fn store_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let install_dir = crate::storage::install_dir(app)?;
    let dir = crate::storage::template_images_dir(&install_dir);
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

/// 导入图片到模板图目录。
pub fn import(app: &tauri::AppHandle, source: &Path) -> Result<TemplateImageInfo, String> {
    import_into(&store_dir(app)?, source)
}

/// 读取模板图 PNG 字节。
pub fn read(app: &tauri::AppHandle, name: &str) -> Result<Vec<u8>, String> {
    read_from(&store_dir(app)?, name)
}

/// 读取模板图为 RGBA 图像。
pub fn load(app: &tauri::AppHandle, name: &str) -> Result<RgbaImage, String> {
    load_from(&store_dir(app)?, name)
}

/// 导入图片到指定目录；测试可直接使用临时目录。
pub fn import_into(dir: &Path, source: &Path) -> Result<TemplateImageInfo, String> {
    if !source.is_file() {
        return Err(format!("模板图不存在：{}", source.display()));
    }
    let image = image::open(source)
        .map_err(|error| format!("读取模板图失败：{error}"))?
        .to_rgba8();
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;

    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("template");
    let base = sanitize_stem(stem);
    let stamp = now_millis();
    let mut name = format!("{base}-{stamp}.png");
    let mut suffix = 1u32;
    while dir.join(&name).exists() {
        name = format!("{base}-{stamp}-{suffix}.png");
        suffix += 1;
    }

    let path = dir.join(&name);
    image
        .save_with_format(&path, ImageFormat::Png)
        .map_err(|error| format!("保存模板图失败：{error}"))?;
    let bytes = std::fs::read(&path).map_err(|error| format!("读取模板图失败：{error}"))?;
    Ok(TemplateImageInfo { name, bytes })
}

/// 从指定目录读取模板图 PNG 字节。
pub fn read_from(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let path = safe_path(dir, name)?;
    std::fs::read(&path).map_err(|error| format!("读取模板图失败：{error}"))
}

/// 从指定目录读取模板图为 RGBA 图像。
pub fn load_from(dir: &Path, name: &str) -> Result<RgbaImage, String> {
    let path = safe_path(dir, name)?;
    image::open(&path)
        .map_err(|error| format!("读取模板图失败：{error}"))
        .map(|image| image.to_rgba8())
}

fn safe_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
    {
        return Err("模板图标识无效".to_string());
    }
    let path = dir.join(name);
    if !path.is_file() {
        return Err(format!("模板图不存在：{name}"));
    }
    Ok(path)
}

fn sanitize_stem(stem: &str) -> String {
    let sanitized: String = stem
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
        })
        .take(40)
        .collect();
    if sanitized.is_empty() {
        "template".to_string()
    } else {
        sanitized
    }
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use image::{Rgba, RgbaImage};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "shotspace-{label}-{}-{}",
            std::process::id(),
            now_millis()
        ));
        fs::create_dir_all(&dir).expect("临时目录可创建");
        dir
    }

    #[test]
    fn imports_and_reads_a_template_image() {
        let dir = temp_dir("template-import");
        let source = dir.join("auto on.png");
        RgbaImage::from_pixel(4, 4, Rgba([10, 20, 30, 255]))
            .save_with_format(&source, ImageFormat::Png)
            .expect("源图可保存");

        let info = import_into(&dir, &source).expect("导入应成功");

        assert!(info.name.starts_with("autoon-"));
        assert!(info.name.ends_with(".png"));
        assert_eq!(read_from(&dir, &info.name).expect("读取应成功"), info.bytes);
        let loaded = load_from(&dir, &info.name).expect("加载应成功");
        assert_eq!(loaded.dimensions(), (4, 4));
        assert_eq!(loaded.get_pixel(0, 0).0, [10, 20, 30, 255]);

        fs::remove_dir_all(dir).expect("临时目录可删除");
    }

    #[test]
    fn rejects_names_outside_the_store_directory() {
        let dir = temp_dir("template-path");
        let error = read_from(&dir, "../escape.png").expect_err("路径穿越应被拒绝");
        assert_eq!(error, "模板图标识无效");

        fs::remove_dir_all(dir).expect("临时目录可删除");
    }

    #[test]
    fn reports_missing_template_images() {
        let dir = temp_dir("template-missing");
        let error = read_from(&dir, "missing.png").expect_err("缺失文件应报错");
        assert_eq!(error, "模板图不存在：missing.png");

        fs::remove_dir_all(dir).expect("临时目录可删除");
    }
}
