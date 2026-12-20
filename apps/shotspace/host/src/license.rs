//! Offline authorization state. Every privileged call rechecks the signed file.
use std::path::{Path, PathBuf};

use chrono::{Duration, Local, NaiveDate, NaiveDateTime};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tauri::State;

#[derive(Clone)]
pub struct LicenseStore {
    path: PathBuf,
    shared_path: Option<PathBuf>,
    device_code: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatus {
    pub mode: &'static str,
    pub plan: Option<license_core::PlanKind>,
    pub windows: u8,
    pub expires_on: Option<NaiveDate>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<NaiveDateTime>,
    pub days_left: i64,
    pub machine_code: Option<String>,
}

impl LicenseStore {
    pub fn new(install_dir: &std::path::Path) -> Self {
        Self {
            path: crate::storage::resources_dir(install_dir)
                .join("data")
                .join("license.lic"),
            shared_path: None,
            device_code: device_code().ok(),
        }
    }

    pub fn with_shared(install_dir: &Path, shared_dir: &Path) -> Self {
        let mut store = Self::new(install_dir);
        store.shared_path = Some(shared_dir.join("license.lic"));
        store.migrate_valid_license(install_dir);
        store
    }

    fn valid_bound_serial(&self, path: &Path, now: NaiveDateTime) -> Option<(String, NaiveDateTime)> {
        let serial = std::fs::read_to_string(path).ok()?;
        if serial.len() > 1024 {
            return None;
        }
        let claims = license_core::signed::inspect(serial.trim()).ok()?;
        if claims.device.is_empty()
            || license_core::signed::effective_end(&claims) < now
            || !license_core::signed::license_matches_device(
                &claims,
                self.device_code.as_deref().unwrap_or_default(),
            )
        {
            return None;
        }
        Some((serial.trim().to_owned(), license_core::signed::effective_end(&claims)))
    }

    fn migrate_valid_license(&self, install_dir: &Path) {
        let now = Local::now().naive_local();
        let mut candidates = vec![self.path.clone()];
        if let Some(shared) = &self.shared_path {
            candidates.push(shared.clone());
        }
        if let Some(parent) = install_dir.parent() {
            if let Ok(entries) = std::fs::read_dir(parent) {
                for entry in entries.flatten().take(128) {
                    if entry.file_name().to_string_lossy().starts_with("shotspace")
                        && entry.path().is_dir()
                        && entry.path() != install_dir
                    {
                        candidates.push(crate::storage::resources_dir(&entry.path())
                            .join("data")
                            .join("license.lic"));
                    }
                }
            }
        }
        let best = candidates
            .iter()
            .filter_map(|path| self.valid_bound_serial(path, now))
            .max_by_key(|(_, expiry)| *expiry);
        if let Some((serial, expiry)) = best {
            if self
                .valid_bound_serial(&self.path, now)
                .is_none_or(|(_, current_expiry)| current_expiry < expiry)
            {
                let _ = Self::write_serial(&self.path, &serial);
            }
            if let Some(shared) = &self.shared_path {
                if self
                    .valid_bound_serial(shared, now)
                    .is_none_or(|(_, current_expiry)| current_expiry < expiry)
                {
                    let _ = Self::write_serial(shared, &serial);
                }
            }
        }
    }

    fn write_serial(path: &Path, serial: &str) -> Result<(), String> {
        let parent = path.parent().ok_or("授权路径无效")?;
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        std::fs::write(path, serial).map_err(|error| error.to_string())
    }

    fn at(&self, now: NaiveDateTime) -> LicenseStatus {
        let serial = match std::fs::read_to_string(&self.path) {
            Ok(value) if value.len() <= 1024 => value,
            _ => return LicenseStatus::locked(self.device_code.clone()),
        };
        let claims = match license_core::signed::inspect(&serial) {
            Ok(value) => value,
            Err(_) => return LicenseStatus::locked(self.device_code.clone()),
        };
        if !license_core::signed::license_matches_device(
            &claims,
            self.device_code.as_deref().unwrap_or_default(),
        ) {
            return LicenseStatus::locked(self.device_code.clone());
        }
        self.classify(&claims, now)
    }

    fn classify(&self, claims: &license_core::signed::Claims, now: NaiveDateTime) -> LicenseStatus {
        let days_left = claims.expires_on.signed_duration_since(now.date()).num_days();
        let end = license_core::signed::effective_end(claims);
        let mode = if license_core::signed::effective_start(claims).is_some_and(|start| now < start) {
            "locked"
        } else if now <= end {
            "active"
        } else if now <= end + Duration::days(7) {
            "grace"
        } else {
            "locked"
        };
        LicenseStatus {
            mode,
            plan: Some(claims.plan),
            windows: claims.windows,
            expires_on: Some(claims.expires_on),
            expires_at: claims.expires_at,
            days_left,
            machine_code: self.device_code.clone(),
        }
    }

    pub fn status(&self) -> LicenseStatus {
        self.at(Local::now().naive_local())
    }

    pub fn require_active(&self) -> Result<LicenseStatus, String> {
        let status = self.status();
        if status.mode == "active" {
            Ok(status)
        } else {
            Err("授权未激活或已到期，请输入有效授权码".into())
        }
    }

    pub fn activate(&self, serial: &str) -> Result<LicenseStatus, String> {
        let serial = serial.trim();
        let device = self.device_code.as_deref().unwrap_or_default();
        license_core::signed::verify_for_device_at(serial, device, Local::now().naive_local())
            .map_err(|error| error.to_string())?;
        Self::write_serial(&self.path, serial)?;
        if let Some(shared) = &self.shared_path {
            let _ = Self::write_serial(shared, serial);
        }
        Ok(self.status())
    }
}

impl LicenseStatus {
    fn locked(machine_code: Option<String>) -> Self {
        Self {
            mode: "locked",
            plan: None,
            windows: 0,
            expires_on: None,
            expires_at: None,
            days_left: 0,
            machine_code,
        }
    }
}

#[cfg(windows)]
fn device_code() -> Result<String, String> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;
    let mut data = [0u16; 128];
    let mut bytes = std::mem::size_of_val(&data) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Cryptography"),
            w!("MachineGuid"),
            RRF_RT_REG_SZ,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if result != ERROR_SUCCESS {
        return Err(format!("读取 Windows 设备标识失败：{result:?}"));
    }
    let length = data
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(data.len());
    let guid = String::from_utf16(&data[..length]).map_err(|error| error.to_string())?;
    if guid.trim().is_empty() {
        return Err("Windows 设备标识为空".into());
    }
    let digest =
        Sha256::digest(format!("shotspace:{}", guid.trim().to_ascii_lowercase()).as_bytes());
    let hex = hex::encode_upper(&digest[..16]);
    Ok(format!(
        "SS-{}",
        hex.as_bytes()
            .chunks(4)
            .map(|group| std::str::from_utf8(group).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("-")
    ))
}

#[cfg(not(windows))]
fn device_code() -> Result<String, String> {
    Err("仅支持 Windows 设备授权".into())
}

#[tauri::command]
pub fn license_status(store: State<'_, LicenseStore>) -> LicenseStatus {
    store.status()
}

#[tauri::command]
pub fn license_activate(
    store: State<'_, LicenseStore>,
    serial: String,
) -> Result<LicenseStatus, String> {
    store.activate(&serial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_device_bound_activation_persists_when_code_is_supplied() {
        let Ok(serial) = std::env::var("SHOTSPACE_ACTUAL_BOUND_LICENSE_TEST_CODE") else {
            return;
        };
        let wrong_device = std::env::var("SHOTSPACE_ACTUAL_WRONG_DEVICE_TEST_CODE")
            .expect("wrong-device test code must be supplied");
        let install_dir = std::env::temp_dir().join(format!(
            "shotspace-bound-license-test-{}",
            std::process::id()
        ));
        let store = LicenseStore::new(&install_dir);
        assert_eq!(store.status().mode, "locked");
        assert!(store.activate(&wrong_device).is_err());
        assert_eq!(store.status().mode, "locked");
        let active = store.activate(&serial).expect("bound code must activate on this device");
        assert_eq!(active.mode, "active");
        assert_eq!(active.plan, Some(license_core::PlanKind::Pro));
        assert_eq!(std::fs::read_to_string(&store.path).unwrap(), serial.trim());
        let restarted = LicenseStore::new(&install_dir);
        assert_eq!(restarted.status().mode, "active");
        assert_eq!(restarted.status().machine_code, store.status().machine_code);
        assert!(restarted.require_active().is_ok());
        std::fs::remove_file(&store.path).unwrap();
        std::fs::remove_dir(install_dir.join("resources/data")).unwrap();
        std::fs::remove_dir(install_dir.join("resources")).unwrap();
        std::fs::remove_dir(&install_dir).unwrap();
    }

    #[test]
    fn actual_device_bound_license_survives_portable_upgrade() {
        let Ok(serial) = std::env::var("SHOTSPACE_ACTUAL_BOUND_LICENSE_TEST_CODE") else {
            return;
        };
        let wrong_device = std::env::var("SHOTSPACE_ACTUAL_WRONG_DEVICE_TEST_CODE")
            .expect("wrong-device test code must be supplied");
        let root = std::env::temp_dir().join(format!(
            "shotspace-license-upgrade-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let old_install = root.join("shotspace-old");
        let new_install = root.join("shotspace-new");
        let later_install = root.join("another-location");
        let shared = root.join("appdata");
        let old = LicenseStore::new(&old_install);
        assert_eq!(old.activate(&serial).unwrap().mode, "active");

        let upgraded = LicenseStore::with_shared(&new_install, &shared);
        assert_eq!(upgraded.status().mode, "active");
        assert_eq!(std::fs::read_to_string(&upgraded.path).unwrap(), serial.trim());
        assert_eq!(
            std::fs::read_to_string(shared.join("license.lic")).unwrap(),
            serial.trim()
        );

        let moved = LicenseStore::with_shared(&later_install, &shared);
        assert_eq!(moved.status().mode, "active");
        assert_eq!(std::fs::read_to_string(&moved.path).unwrap(), serial.trim());

        let foreign_install = root.join("foreign").join("shotspace-copied");
        let foreign_path = crate::storage::resources_dir(&foreign_install)
            .join("data")
            .join("license.lic");
        LicenseStore::write_serial(&foreign_path, &wrong_device).unwrap();
        let copied_to_this_device =
            LicenseStore::with_shared(&foreign_install, &root.join("foreign-appdata"));
        assert_eq!(copied_to_this_device.status().mode, "locked");
        assert!(!root.join("foreign-appdata/license.lic").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn expiry_has_seven_read_only_days() {
        let store = LicenseStore {
            path: PathBuf::new(),
            shared_path: None,
            device_code: Some("SS-TEST".into()),
        };
        let expiry = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let mut claims = license_core::signed::Claims {
            version: 2,
            plan: license_core::PlanKind::Pro,
            windows: 5,
            starts_on: None,
            starts_at: None,
            expires_on: expiry,
            expires_at: None,
            nonce: 1,
            device: "SS-TEST".into(),
        };
        assert_eq!(store.classify(&claims, expiry.and_hms_opt(23, 59, 59).unwrap()).mode, "active");
        assert_eq!(
            store.classify(&claims, (expiry + Duration::days(7)).and_hms_opt(23, 59, 59).unwrap()).mode,
            "grace"
        );
        assert_eq!(
            store.classify(&claims, (expiry + Duration::days(8)).and_hms_opt(0, 0, 0).unwrap()).mode,
            "locked"
        );
        claims.starts_on = Some(expiry - Duration::days(2));
        assert_eq!(
            store.classify(&claims, (expiry - Duration::days(3)).and_hms_opt(0, 0, 0).unwrap()).mode,
            "locked"
        );
        assert_eq!(
            store.classify(&claims, (expiry - Duration::days(2)).and_hms_opt(0, 0, 0).unwrap()).mode,
            "active"
        );
        claims.starts_on = Some(expiry);
        claims.starts_at = Some(expiry.and_hms_opt(8, 30, 15).unwrap());
        claims.expires_at = Some(expiry.and_hms_opt(23, 59, 59).unwrap());
        assert_eq!(store.classify(&claims, expiry.and_hms_opt(8, 30, 14).unwrap()).mode, "locked");
        assert_eq!(store.classify(&claims, expiry.and_hms_opt(8, 30, 15).unwrap()).mode, "active");
        assert_eq!(store.classify(&claims, (expiry + Duration::days(1)).and_hms_opt(0, 0, 0).unwrap()).mode, "grace");
    }
}
