//! 安装目录 `resources/` 下的持久化路径约定。
//!
//! 方案库、模板图以及后续许可证文件都统一放在安装目录的 `resources/` 下，
//! 便于便携拷贝与整目录备份。

use std::path::{Path, PathBuf};

use tauri::Manager;

const RESOURCES_DIR: &str = "resources";
const TEMPLATE_IMAGES_DIR: &str = "template-images";
const DATABASE_FILE: &str = "shotspace.sqlite3";

/// 软件安装目录（Windows 下为可执行文件所在目录）。
pub fn install_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .resource_dir()
        .map_err(|error| error.to_string())
}

/// 安装目录下的 `resources/` 持久化根目录。
pub fn resources_dir(install_dir: &Path) -> PathBuf {
    install_dir.join(RESOURCES_DIR)
}

/// 模板图目录：`resources/template-images/`。
pub fn template_images_dir(install_dir: &Path) -> PathBuf {
    resources_dir(install_dir).join(TEMPLATE_IMAGES_DIR)
}

/// 方案库文件：`resources/shotspace.sqlite3`。
pub fn database_path(install_dir: &Path) -> PathBuf {
    resources_dir(install_dir).join(DATABASE_FILE)
}

/// 首次切换到安装目录存储时，把旧版 AppData 中的方案库、模板图和许可证复制过来。
pub fn migrate_legacy_data(legacy_dir: &Path, install_dir: &Path) -> Result<(), String> {
    let resources = resources_dir(install_dir);
    let templates = template_images_dir(install_dir);
    std::fs::create_dir_all(&templates).map_err(|error| error.to_string())?;
    if !legacy_dir.is_dir() || legacy_dir == resources {
        return Ok(());
    }

    let legacy_db = legacy_dir.join(DATABASE_FILE);
    let target_db = database_path(install_dir);
    if should_replace(&legacy_db, &target_db) {
        for suffix in ["-wal", "-shm"] {
            let sidecar = resources.join(format!("{DATABASE_FILE}{suffix}"));
            if sidecar.is_file() {
                std::fs::remove_file(&sidecar).map_err(|error| error.to_string())?;
            }
        }
        std::fs::copy(&legacy_db, &target_db).map_err(|error| error.to_string())?;
    }
    for suffix in ["-wal", "-shm"] {
        let source = legacy_dir.join(format!("{DATABASE_FILE}{suffix}"));
        let target = resources.join(format!("{DATABASE_FILE}{suffix}"));
        copy_if_missing(&source, &target)?;
    }

    let legacy_templates = legacy_dir.join(TEMPLATE_IMAGES_DIR);
    if legacy_templates.is_dir() {
        let entries = std::fs::read_dir(&legacy_templates).map_err(|error| error.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let source = entry.path();
            if source.is_file() {
                copy_if_missing(&source, &templates.join(entry.file_name()))?;
            }
        }
    }

    let entries = std::fs::read_dir(legacy_dir).map_err(|error| error.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name();
        let is_license = name
            .to_str()
            .is_some_and(|name| name.starts_with("license."));
        if is_license && entry.path().is_file() {
            copy_if_missing(&entry.path(), &resources.join(name))?;
        }
    }
    Ok(())
}

fn should_replace(source: &Path, target: &Path) -> bool {
    if !source.is_file() {
        return false;
    }
    if !target.exists() {
        return true;
    }
    match (
        std::fs::metadata(source).and_then(|metadata| metadata.modified()),
        std::fs::metadata(target).and_then(|metadata| metadata.modified()),
    ) {
        (Ok(source_time), Ok(target_time)) => source_time > target_time,
        _ => false,
    }
}

fn copy_if_missing(source: &Path, target: &Path) -> Result<(), String> {
    if source.is_file() && !target.exists() {
        std::fs::copy(source, target).map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "shotspace-storage-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("临时目录可创建");
        dir
    }

    #[test]
    fn places_storage_under_install_resources() {
        let install = Path::new("shotspace-install");

        assert_eq!(resources_dir(install), install.join("resources"));
        assert_eq!(
            database_path(install),
            install.join("resources").join("shotspace.sqlite3")
        );
        assert_eq!(
            template_images_dir(install),
            install.join("resources").join("template-images")
        );
    }

    #[test]
    fn migrates_legacy_database_template_images_and_license() {
        let root = temp_dir("migrate");
        let legacy = root.join("legacy");
        let install = root.join("install");
        fs::create_dir_all(legacy.join("template-images")).unwrap();
        fs::write(legacy.join("shotspace.sqlite3"), "legacy-db").unwrap();
        fs::write(legacy.join("template-images").join("auto.png"), "img").unwrap();
        fs::write(legacy.join("license.json"), "{}").unwrap();
        fs::write(legacy.join("unrelated.txt"), "keep").unwrap();

        migrate_legacy_data(&legacy, &install).expect("迁移应成功");

        assert_eq!(
            fs::read_to_string(database_path(&install)).unwrap(),
            "legacy-db"
        );
        assert_eq!(
            fs::read_to_string(template_images_dir(&install).join("auto.png")).unwrap(),
            "img"
        );
        assert_eq!(
            fs::read_to_string(resources_dir(&install).join("license.json")).unwrap(),
            "{}"
        );
        assert!(!resources_dir(&install).join("unrelated.txt").exists());

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migration_replaces_older_target_database_with_newer_legacy_database() {
        let root = temp_dir("newer-legacy");
        let legacy = root.join("legacy");
        let install = root.join("install");
        fs::create_dir_all(&legacy).unwrap();
        fs::create_dir_all(resources_dir(&install)).unwrap();
        fs::write(database_path(&install), "seed-db").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(legacy.join("shotspace.sqlite3"), "latest-db").unwrap();

        migrate_legacy_data(&legacy, &install).expect("迁移应成功");

        assert_eq!(
            fs::read_to_string(database_path(&install)).unwrap(),
            "latest-db"
        );

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migration_keeps_existing_target_files() {
        let root = temp_dir("keep");
        let legacy = root.join("legacy");
        let install = root.join("install");
        fs::create_dir_all(legacy.join("template-images")).unwrap();
        fs::write(legacy.join("shotspace.sqlite3"), "old-db").unwrap();
        fs::write(legacy.join("template-images").join("auto.png"), "old-img").unwrap();
        fs::write(legacy.join("license.json"), "old-lic").unwrap();
        let resources = resources_dir(&install);
        fs::create_dir_all(resources.join("template-images")).unwrap();
        fs::write(resources.join("shotspace.sqlite3"), "new-db").unwrap();
        fs::write(resources.join("template-images").join("auto.png"), "new-img").unwrap();
        fs::write(resources.join("license.json"), "new-lic").unwrap();

        migrate_legacy_data(&legacy, &install).expect("迁移应成功");

        assert_eq!(
            fs::read_to_string(database_path(&install)).unwrap(),
            "new-db"
        );
        assert_eq!(
            fs::read_to_string(template_images_dir(&install).join("auto.png")).unwrap(),
            "new-img"
        );
        assert_eq!(
            fs::read_to_string(resources.join("license.json")).unwrap(),
            "new-lic"
        );

        fs::remove_dir_all(root).unwrap();
    }
}
