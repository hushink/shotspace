//! 密钥生成工具与 Shotspace 客户端共用的序列号格式。
//!
//! 序列号是 8 组、32 个十六进制字符的令牌，包含一组紧凑的声明和截断的
//! HMAC-SHA256 签名。同一个 crate 在 keygen 中签发序列号，并在 Shotspace 中
//! 离线验证。

use chrono::NaiveDate;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub mod signed;

pub const SERIAL_VERSION: u8 = 1;
pub const SERIAL_GROUPS: usize = 8;
pub const SERIAL_HEX_LEN: usize = 32;

/// 共用的开发签名密钥。两个桌面应用都回退到这个值，使 keygen 签发的序列号
/// 可以被 Shotspace 离线验证。部署时可以用 `LEGEND_LICENSE_SECRET` 覆盖。
pub const DEFAULT_SIGNING_SECRET: &[u8] = b"legend-assist-offline-license-v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlanKind {
    Trial,
    Basic,
    Pro,
    SuperAdmin,
}

impl PlanKind {
    pub fn code(self) -> u8 {
        match self {
            Self::Trial => 1,
            Self::Basic => 2,
            Self::Pro => 3,
            Self::SuperAdmin => 4,
        }
    }

    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Trial),
            2 => Some(Self::Basic),
            3 => Some(Self::Pro),
            4 => Some(Self::SuperAdmin),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicenseClaims {
    pub version: u8,
    pub plan: PlanKind,
    pub windows: u8,
    pub expires_on: NaiveDate,
    pub machine_tag: [u8; 2],
    pub nonce: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LicenseError {
    #[error("序列号格式无效")]
    InvalidFormat,
    #[error("序列号签名无效")]
    InvalidSignature,
    #[error("序列号版本不受支持")]
    UnsupportedVersion,
    #[error("序列号套餐信息无效")]
    InvalidPlan,
    #[error("序列号额度无效")]
    InvalidQuota,
    #[error("序列号与当前机器码不匹配")]
    MachineMismatch,
    #[error("序列号已过期")]
    Expired,
    #[error("序列号尚未生效")]
    NotYetValid,
    #[error("序列号有效期超出范围")]
    InvalidExpiry,
}

const CLAIM_LEN: usize = 9;
const MAC_LEN: usize = 7;
const SERIAL_BYTES: usize = CLAIM_LEN + MAC_LEN;

fn epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(2020, 1, 1).expect("valid epoch")
}

pub fn plan_for_days(days: u16) -> PlanKind {
    match days {
        0..=7 => PlanKind::Trial,
        8..=30 => PlanKind::Basic,
        _ => PlanKind::Pro,
    }
}

pub fn machine_tag(machine_id: &str) -> [u8; 2] {
    let normalized: String = machine_id
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_uppercase())
        .collect();
    let digest = Sha256::digest(normalized.as_bytes());
    [digest[0], digest[1]]
}

fn encode_claims(claims: &LicenseClaims) -> Result<[u8; CLAIM_LEN], LicenseError> {
    if claims.version != SERIAL_VERSION {
        return Err(LicenseError::UnsupportedVersion);
    }
    if claims.windows == 0 {
        return Err(LicenseError::InvalidQuota);
    }

    let days = claims.expires_on.signed_duration_since(epoch()).num_days();
    let days = u16::try_from(days).map_err(|_| LicenseError::InvalidExpiry)?;

    let mut bytes = [0u8; CLAIM_LEN];
    bytes[0] = claims.version;
    bytes[1] = claims.plan.code();
    bytes[2] = claims.windows;
    bytes[3..5].copy_from_slice(&days.to_le_bytes());
    bytes[5..7].copy_from_slice(&claims.machine_tag);
    bytes[7..9].copy_from_slice(&claims.nonce.to_le_bytes());
    Ok(bytes)
}

fn decode_claims(bytes: &[u8]) -> Result<LicenseClaims, LicenseError> {
    if bytes.len() != CLAIM_LEN {
        return Err(LicenseError::InvalidFormat);
    }
    if bytes[0] != SERIAL_VERSION {
        return Err(LicenseError::UnsupportedVersion);
    }
    let plan = PlanKind::from_code(bytes[1]).ok_or(LicenseError::InvalidPlan)?;
    let windows = bytes[2];
    if windows == 0 {
        return Err(LicenseError::InvalidQuota);
    }
    let days = u16::from_le_bytes([bytes[3], bytes[4]]);
    let expires_on = epoch() + chrono::Duration::days(i64::from(days));
    let machine_tag = [bytes[5], bytes[6]];
    let nonce = u16::from_le_bytes([bytes[7], bytes[8]]);
    Ok(LicenseClaims {
        version: SERIAL_VERSION,
        plan,
        windows,
        expires_on,
        machine_tag,
        nonce,
    })
}

fn sign(secret: &[u8], claims: &[u8]) -> Result<Vec<u8>, LicenseError> {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret).map_err(|_| LicenseError::InvalidSignature)?;
    mac.update(claims);
    Ok(mac.finalize().into_bytes().to_vec())
}

fn format_serial(bytes: &[u8]) -> String {
    let hex = hex::encode_upper(bytes);
    hex.as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

fn parse_serial(serial: &str) -> Result<[u8; SERIAL_BYTES], LicenseError> {
    let compact: String = serial
        .chars()
        .filter(|ch| !matches!(ch, '-' | ' ' | '\t' | '\r' | '\n'))
        .collect();
    if compact.len() != SERIAL_HEX_LEN || !compact.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err(LicenseError::InvalidFormat);
    }
    let bytes = hex::decode(compact).map_err(|_| LicenseError::InvalidFormat)?;
    bytes.try_into().map_err(|_| LicenseError::InvalidFormat)
}

pub fn issue(
    secret: &[u8],
    plan: PlanKind,
    windows: u8,
    expires_on: NaiveDate,
    machine_id: &str,
    nonce: u16,
) -> Result<String, LicenseError> {
    if windows == 0 {
        return Err(LicenseError::InvalidQuota);
    }
    let claims = LicenseClaims {
        version: SERIAL_VERSION,
        plan,
        windows,
        expires_on,
        machine_tag: machine_tag(machine_id),
        nonce,
    };
    let claim_bytes = encode_claims(&claims)?;
    let mac = sign(secret, &claim_bytes)?;

    let mut serial = [0u8; SERIAL_BYTES];
    serial[..CLAIM_LEN].copy_from_slice(&claim_bytes);
    serial[CLAIM_LEN..].copy_from_slice(&mac[..MAC_LEN]);
    Ok(format_serial(&serial))
}

pub fn verify_claims(
    secret: &[u8],
    serial: &str,
    machine_id: &str,
) -> Result<LicenseClaims, LicenseError> {
    let serial = parse_serial(serial)?;
    let (claim_bytes, supplied_mac) = serial.split_at(CLAIM_LEN);
    let expected_mac = sign(secret, claim_bytes)?;

    let diff = supplied_mac
        .iter()
        .zip(expected_mac.iter())
        .fold(0u8, |acc, (left, right)| acc | (left ^ right));
    if diff != 0 {
        return Err(LicenseError::InvalidSignature);
    }

    let claims = decode_claims(claim_bytes)?;
    if claims.machine_tag != machine_tag(machine_id) {
        return Err(LicenseError::MachineMismatch);
    }
    Ok(claims)
}

pub fn verify(
    secret: &[u8],
    serial: &str,
    machine_id: &str,
    today: NaiveDate,
) -> Result<LicenseClaims, LicenseError> {
    let claims = verify_claims(secret, serial, machine_id)?;
    if claims.expires_on < today {
        return Err(LicenseError::Expired);
    }
    Ok(claims)
}

pub fn verify_now(
    secret: &[u8],
    serial: &str,
    machine_id: &str,
) -> Result<LicenseClaims, LicenseError> {
    verify(
        secret,
        serial,
        machine_id,
        chrono::Local::now().date_naive(),
    )
}

pub fn signing_secret() -> Vec<u8> {
    std::env::var("LEGEND_LICENSE_SECRET")
        .ok()
        .filter(|value| !value.is_empty())
        .map(String::into_bytes)
        .unwrap_or_else(|| DEFAULT_SIGNING_SECRET.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn issued() -> String {
        issue(
            b"unit-test-secret",
            PlanKind::Pro,
            5,
            date(2027, 2, 28),
            "4F2A-91C7-BD30-8E55",
            0x2A7C,
        )
        .unwrap()
    }

    #[test]
    fn issues_a_grouped_serial_that_verifies() {
        let serial = issued();
        let groups: Vec<&str> = serial.split('-').collect();
        assert_eq!(groups.len(), SERIAL_GROUPS);
        assert!(groups.iter().all(|group| group.len() == 4));
        assert_eq!(serial.replace('-', "").len(), SERIAL_HEX_LEN);

        let claims = verify(
            b"unit-test-secret",
            &serial,
            "4F2A91C7BD308E55",
            date(2026, 12, 7),
        )
        .unwrap();
        assert_eq!(claims.version, SERIAL_VERSION);
        assert_eq!(claims.plan, PlanKind::Pro);
        assert_eq!(claims.windows, 5);
        assert_eq!(claims.expires_on, date(2027, 2, 28));
        assert_eq!(claims.nonce, 0x2A7C);
    }

    #[test]
    fn accepts_lowercase_and_serial_without_hyphens() {
        let serial = issued().to_lowercase().replace('-', "");
        let claims = verify(
            b"unit-test-secret",
            &serial,
            "4F2A-91C7-BD30-8E55",
            date(2026, 12, 7),
        )
        .unwrap();
        assert_eq!(claims.plan, PlanKind::Pro);
    }

    #[test]
    fn rejects_tampered_serials() {
        let mut serial = issued();
        let last = serial.pop().unwrap();
        serial.push(if last == '0' { '1' } else { '0' });
        assert_eq!(
            verify(
                b"unit-test-secret",
                &serial,
                "4F2A-91C7-BD30-8E55",
                date(2026, 12, 7)
            ),
            Err(LicenseError::InvalidSignature)
        );
    }

    #[test]
    fn rejects_a_different_machine() {
        assert_eq!(
            verify(
                b"unit-test-secret",
                &issued(),
                "0000-0000-0000-0000",
                date(2026, 12, 7)
            ),
            Err(LicenseError::MachineMismatch)
        );
    }

    #[test]
    fn inspects_expired_serials_for_grace_periods() {
        let serial = issue(
            b"unit-test-secret",
            PlanKind::Basic,
            1,
            date(2025, 11, 18),
            "8B31-2D6C-88B1-04FA",
            7,
        )
        .unwrap();
        let claims = verify_claims(b"unit-test-secret", &serial, "8B31-2D6C-88B1-04FA").unwrap();
        assert_eq!(claims.expires_on, date(2025, 11, 18));
        assert_eq!(claims.plan, PlanKind::Basic);
        assert_eq!(
            verify_claims(b"wrong", &serial, "8B31-2D6C-88B1-04FA"),
            Err(LicenseError::InvalidSignature)
        );
    }

    #[test]
    fn rejects_expired_serials() {
        let serial = issue(
            b"unit-test-secret",
            PlanKind::Basic,
            1,
            date(2025, 11, 18),
            "8B31-2D6C-88B1-04FA",
            7,
        )
        .unwrap();
        assert_eq!(
            verify(
                b"unit-test-secret",
                &serial,
                "8B31-2D6C-88B1-04FA",
                date(2026, 12, 7)
            ),
            Err(LicenseError::Expired)
        );
    }

    #[test]
    fn rejects_a_different_secret() {
        assert_eq!(
            verify(
                b"wrong-secret",
                &issued(),
                "4F2A-91C7-BD30-8E55",
                date(2026, 12, 7)
            ),
            Err(LicenseError::InvalidSignature)
        );
    }

    #[test]
    fn rejects_malformed_serials() {
        assert_eq!(
            verify(
                b"unit-test-secret",
                "not-a-serial",
                "4F2A-91C7-BD30-8E55",
                date(2026, 12, 7)
            ),
            Err(LicenseError::InvalidFormat)
        );
    }

    #[test]
    fn maps_plan_kinds_by_duration() {
        assert_eq!(plan_for_days(1), PlanKind::Trial);
        assert_eq!(plan_for_days(7), PlanKind::Trial);
        assert_eq!(plan_for_days(8), PlanKind::Basic);
        assert_eq!(plan_for_days(30), PlanKind::Basic);
        assert_eq!(plan_for_days(31), PlanKind::Pro);
        assert_eq!(plan_for_days(365), PlanKind::Pro);
    }

    #[test]
    fn signing_secret_is_stable() {
        assert!(!signing_secret().is_empty());
    }
}
