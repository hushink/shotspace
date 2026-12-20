//! Version 2 offline licenses. Only the issuer reads the private seed.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{NaiveDate, NaiveDateTime};
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::{LicenseError, PlanKind};

pub const PREFIX: &str = "SS2";
pub const UNBOUND_DEVICE: &str = "UNBOUND";
pub const PUBLIC_KEY_HEX: &str = "0eed30f3984642007015bfc98d9737f7897893f0766b51c95e9608e93eed3f68";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claims {
    pub version: u8,
    pub plan: PlanKind,
    pub windows: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_on: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts_at: Option<NaiveDateTime>,
    pub expires_on: NaiveDate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<NaiveDateTime>,
    pub nonce: u64,
    pub device: String,
}

pub fn public_key() -> [u8; 32] {
    hex::decode(PUBLIC_KEY_HEX)
        .expect("valid embedded public key")
        .try_into()
        .expect("32 byte public key")
}

pub fn public_key_from_seed(seed: &[u8]) -> Result<Vec<u8>, LicenseError> {
    let pair =
        Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| LicenseError::InvalidSignature)?;
    Ok(pair.public_key().as_ref().to_vec())
}

pub fn issue(seed: &[u8], claims: &Claims) -> Result<String, LicenseError> {
    if claims.version != 2 {
        return Err(LicenseError::UnsupportedVersion);
    }
    if claims.windows == 0 || claims.windows > 5 {
        return Err(LicenseError::InvalidQuota);
    }
    if claims.device.trim().is_empty() || claims.device.len() > 64 {
        return Err(LicenseError::MachineMismatch);
    }
    if claims.device == UNBOUND_DEVICE {
        return Err(LicenseError::MachineMismatch);
    }
    if !valid_interval(claims) {
        return Err(LicenseError::InvalidExpiry);
    }
    let pair =
        Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| LicenseError::InvalidSignature)?;
    let payload = serde_json::to_vec(claims).map_err(|_| LicenseError::InvalidFormat)?;
    let signature = pair.sign(&payload);
    Ok(format!(
        "{PREFIX}.{}.{}",
        URL_SAFE_NO_PAD.encode(payload),
        URL_SAFE_NO_PAD.encode(signature.as_ref())
    ))
}

pub fn effective_start(claims: &Claims) -> Option<NaiveDateTime> {
    claims.starts_at.or_else(|| claims.starts_on.and_then(|date| date.and_hms_opt(0, 0, 0)))
}

pub fn effective_end(claims: &Claims) -> NaiveDateTime {
    claims.expires_at.unwrap_or_else(|| claims.expires_on.and_hms_opt(23, 59, 59).unwrap())
}

fn valid_interval(claims: &Claims) -> bool {
    if claims.starts_at.is_some_and(|value| Some(value.date()) != claims.starts_on)
        || claims.expires_at.is_some_and(|value| value.date() != claims.expires_on)
    {
        return false;
    }
    effective_start(claims).is_none_or(|start| start <= effective_end(claims))
}

pub fn verify_with_key_at(serial: &str, key: &[u8], now: NaiveDateTime) -> Result<Claims, LicenseError> {
    if serial.len() > 1024 {
        return Err(LicenseError::InvalidFormat);
    }
    let parts: Vec<&str> = serial.trim().split('.').collect();
    if parts.len() != 3 || parts[0] != PREFIX {
        return Err(LicenseError::InvalidFormat);
    }
    let payload = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| LicenseError::InvalidFormat)?;
    let signature = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| LicenseError::InvalidFormat)?;
    UnparsedPublicKey::new(&ED25519, key)
        .verify(&payload, &signature)
        .map_err(|_| LicenseError::InvalidSignature)?;
    let claims: Claims =
        serde_json::from_slice(&payload).map_err(|_| LicenseError::InvalidFormat)?;
    if claims.version != 2 {
        return Err(LicenseError::UnsupportedVersion);
    }
    if claims.windows == 0 || claims.windows > 5 {
        return Err(LicenseError::InvalidQuota);
    }
    if claims.device.trim().is_empty() || claims.device.len() > 64 {
        return Err(LicenseError::MachineMismatch);
    }
    if claims.device == UNBOUND_DEVICE {
        return Err(LicenseError::MachineMismatch);
    }
    if !valid_interval(&claims) {
        return Err(LicenseError::InvalidExpiry);
    }
    if now != NaiveDateTime::MIN && effective_start(&claims).is_some_and(|start| now < start) {
        return Err(LicenseError::NotYetValid);
    }
    if now != NaiveDateTime::MIN && effective_end(&claims) < now {
        return Err(LicenseError::Expired);
    }
    Ok(claims)
}

pub fn verify_with_key(serial: &str, key: &[u8], today: NaiveDate) -> Result<Claims, LicenseError> {
    verify_with_key_at(serial, key, today.and_hms_opt(0, 0, 0).unwrap())
}

pub fn verify(serial: &str, today: NaiveDate) -> Result<Claims, LicenseError> {
    verify_with_key(serial, &public_key(), today)
}

pub fn inspect(serial: &str) -> Result<Claims, LicenseError> {
    verify_with_key_at(serial, &public_key(), NaiveDateTime::MIN)
}

pub fn verify_at(serial: &str, now: NaiveDateTime) -> Result<Claims, LicenseError> {
    verify_with_key_at(serial, &public_key(), now)
}

pub fn verify_for_device(
    serial: &str,
    device: &str,
    today: NaiveDate,
) -> Result<Claims, LicenseError> {
    let claims = verify(serial, today)?;
    if license_matches_device(&claims, device) {
        Ok(claims)
    } else {
        Err(LicenseError::MachineMismatch)
    }
}

pub fn verify_for_device_at(
    serial: &str,
    device: &str,
    now: NaiveDateTime,
) -> Result<Claims, LicenseError> {
    let claims = verify_at(serial, now)?;
    if license_matches_device(&claims, device) {
        Ok(claims)
    } else {
        Err(LicenseError::MachineMismatch)
    }
}

pub fn license_matches_device(claims: &Claims, device: &str) -> bool {
    claims.device != UNBOUND_DEVICE && device_matches(&claims.device, device)
}

pub fn device_matches(expected: &str, actual: &str) -> bool {
    let normalize = |value: &str| {
        value
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|ch| ch.to_ascii_uppercase())
            .collect::<String>()
    };
    normalize(expected) == normalize(actual)
}

pub fn valid_device_code(value: &str) -> bool {
    let parts: Vec<&str> = value.trim().split('-').collect();
    parts.len() == 9
        && parts[0].eq_ignore_ascii_case("SS")
        && parts[1..]
            .iter()
            .all(|part| part.len() == 4 && part.chars().all(|ch| ch.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_license_is_portable_and_tamper_proof() {
        let seed = [7u8; 32];
        let key = public_key_from_seed(&seed).unwrap();
        let expiry = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        let claims = Claims {
            version: 2,
            plan: PlanKind::Pro,
            windows: 5,
            starts_on: None,
            starts_at: None,
            expires_on: expiry,
            expires_at: None,
            nonce: 42,
            device: "SS-0123".into(),
        };
        let serial = issue(&seed, &claims).unwrap();
        assert_eq!(verify_with_key(&serial, &key, expiry).unwrap(), claims);
        assert_eq!(
            verify_with_key(&serial, &key, expiry.succ_opt().unwrap()),
            Err(LicenseError::Expired)
        );
        let mut parts: Vec<String> = serial.split('.').map(str::to_string).collect();
        parts[1].push('A');
        assert!(verify_with_key(&parts.join("."), &key, expiry).is_err());
        assert_eq!(
            verify_with_key(&serial, &[0u8; 32], expiry),
            Err(LicenseError::InvalidSignature)
        );
        assert!(device_matches("SS-A1B2-C3D4", "ss a1b2 c3d4"));
        assert!(!device_matches("SS-A1B2-C3D4", "SS-A1B2-C3D5"));
    }

    #[test]
    fn unbound_super_admin_is_rejected() {
        let seed = [7u8; 32];
        let today = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let claims = Claims {
            version: 2,
            plan: PlanKind::SuperAdmin,
            windows: 5,
            starts_on: None,
            starts_at: None,
            expires_on: today + chrono::Duration::days(29),
            expires_at: None,
            nonce: 1,
            device: UNBOUND_DEVICE.into(),
        };
        assert_eq!(issue(&seed, &claims), Err(LicenseError::MachineMismatch));
        let pair = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let payload = serde_json::to_vec(&claims).unwrap();
        let legacy_unbound = format!(
            "{PREFIX}.{}.{}",
            URL_SAFE_NO_PAD.encode(&payload),
            URL_SAFE_NO_PAD.encode(pair.sign(&payload).as_ref())
        );
        assert_eq!(
            verify_with_key(&legacy_unbound, pair.public_key().as_ref(), today),
            Err(LicenseError::MachineMismatch)
        );
        assert!(!license_matches_device(
            &claims,
            "SS-AAAAAAAA-BBBB-CCCC-DDDD-EEEE-FFFF-0000-1111"
        ));
    }

    #[test]
    fn future_start_is_enforced_without_breaking_old_tokens() {
        let seed = [7u8; 32];
        let key = public_key_from_seed(&seed).unwrap();
        let start = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        let mut claims = Claims {
            version: 2,
            plan: PlanKind::Pro,
            windows: 1,
            starts_on: Some(start),
            starts_at: None,
            expires_on: start + chrono::Duration::days(2),
            expires_at: None,
            nonce: 2,
            device: "SS-0123".into(),
        };
        let serial = issue(&seed, &claims).unwrap();
        assert_eq!(
            verify_with_key(&serial, &key, start.pred_opt().unwrap()),
            Err(LicenseError::NotYetValid)
        );
        assert!(verify_with_key(&serial, &key, start).is_ok());
        claims.starts_on = None;
        let old_serial = issue(&seed, &claims).unwrap();
        assert!(verify_with_key(&old_serial, &key, start.pred_opt().unwrap()).is_ok());
        claims.starts_on = Some(claims.expires_on.succ_opt().unwrap());
        assert_eq!(issue(&seed, &claims), Err(LicenseError::InvalidExpiry));
    }

    #[test]
    fn exact_start_and_end_seconds_are_enforced() {
        let seed = [7u8; 32];
        let key = public_key_from_seed(&seed).unwrap();
        let date = NaiveDate::from_ymd_opt(2027, 1, 10).unwrap();
        let start = date.and_hms_opt(8, 30, 15).unwrap();
        let end = date.and_hms_opt(23, 59, 59).unwrap();
        let claims = Claims {
            version: 2,
            plan: PlanKind::Pro,
            windows: 1,
            starts_on: Some(date),
            starts_at: Some(start),
            expires_on: date,
            expires_at: Some(end),
            nonce: 3,
            device: "SS-0123".into(),
        };
        let serial = issue(&seed, &claims).unwrap();
        assert_eq!(verify_with_key_at(&serial, &key, start - chrono::Duration::seconds(1)), Err(LicenseError::NotYetValid));
        assert!(verify_with_key_at(&serial, &key, start).is_ok());
        assert!(verify_with_key_at(&serial, &key, end).is_ok());
        assert_eq!(verify_with_key_at(&serial, &key, end + chrono::Duration::seconds(1)), Err(LicenseError::Expired));
    }
}
