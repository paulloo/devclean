//! Offline Ed25519 License Key verification for DevClean Open-Core (Pro / Team).
//!
//! Privacy contract:
//! - 100% offline cryptographic verification; zero license server phone-home.
//! - Key format: `DEVCLEAN-<HEX_PAYLOAD>.<HEX_ED25519_SIG>`
//!   where `<HEX_PAYLOAD>` is UTF-8 JSON of `LicensePayload`.

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Default embedded verifying key (can be overridden by `DEVCLEAN_LICENSE_PUBKEY`
/// for Team/Enterprise self-signed deployments or local testing).
const DEFAULT_LICENSE_PUBKEY_HEX: &str =
    "d66215b365d75accef75c768a05f7c7880569a629fe13642c9e033d189bef652";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenseTier {
    Community,
    Pro,
    Team,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicensePayload {
    pub tier: LicenseTier,
    pub holder: String,
    pub max_devices: u32,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LicenseStatus {
    pub tier: LicenseTier,
    pub active: bool,
    pub holder: Option<String>,
    pub max_devices: u32,
    pub expires_at: Option<DateTime<Utc>>,
    /// True when the 1-year update window has elapsed, but this binary was built
    /// within the covered window so perpetual fallback rights keep Pro active.
    #[serde(default)]
    pub perpetual_fallback: bool,
    pub note: String,
}

impl Default for LicenseStatus {
    fn default() -> Self {
        Self {
            tier: LicenseTier::Community,
            active: false,
            holder: None,
            max_devices: 1,
            expires_at: None,
            perpetual_fallback: false,
            note: "开源社区版 · 核心安全引擎永久免费".into(),
        }
    }
}

/// Compile-time build timestamp used for perpetual fallback license checks.
pub fn app_build_time() -> DateTime<Utc> {
    option_env!("DEVCLEAN_BUILD_UNIX")
        .and_then(|s| s.parse::<i64>().ok())
        .and_then(|ts| DateTime::from_timestamp(ts, 0))
        .unwrap_or_else(Utc::now)
}

pub fn license_file_path(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("license.key")
}

/// Generate a fresh Ed25519 keypair `(secret_hex, pubkey_hex)` using OS CSPRNG
/// entropy (via UUID v4). Store `secret_hex` offline to issue keys, and embed
/// `pubkey_hex` in `DEFAULT_LICENSE_PUBKEY_HEX` before shipping.
pub fn generate_keypair() -> (String, String) {
    let u1 = uuid::Uuid::new_v4();
    let u2 = uuid::Uuid::new_v4();
    let mut seed = [0u8; 32];
    seed[..16].copy_from_slice(u1.as_bytes());
    seed[16..].copy_from_slice(u2.as_bytes());
    let signing = SigningKey::from_bytes(&seed);
    let pub_hex = hex::encode(signing.verifying_key().to_bytes());
    let sec_hex = hex::encode(signing.to_bytes());
    (sec_hex, pub_hex)
}

/// Issue one or many offline-verifiable license keys (e.g. for batch import
/// into Afdian, Mianbaoduo, or Lemon Squeezy).
pub fn issue_batch(
    tier: LicenseTier,
    holder_prefix: &str,
    max_devices: u32,
    valid_days: Option<i64>,
    count: usize,
    secret_hex: &str,
) -> Result<Vec<String>> {
    let expires_at = valid_days.map(|days| Utc::now() + chrono::Duration::days(days));
    let n = count.clamp(1, 5000);
    let mut keys = Vec::with_capacity(n);
    for i in 1..=n {
        let holder = if n == 1 {
            holder_prefix.to_string()
        } else {
            format!("{holder_prefix}-{i:04}")
        };
        let payload = LicensePayload {
            tier,
            holder,
            max_devices,
            expires_at,
        };
        keys.push(sign_license(&payload, secret_hex)?);
    }
    Ok(keys)
}

/// Sign a license payload offline with a 32-byte hex Ed25519 secret key.
pub fn sign_license(payload: &LicensePayload, secret_hex: &str) -> Result<String> {
    let secret_bytes = hex::decode(secret_hex.trim())
        .map_err(|_| DevcleanError::Config("invalid Ed25519 secret key hex".into()))?;
    let secret_arr: [u8; 32] = secret_bytes
        .try_into()
        .map_err(|_| DevcleanError::Config("Ed25519 secret key must be 32 bytes".into()))?;
    let signing = SigningKey::from_bytes(&secret_arr);
    let json = serde_json::to_vec(payload)?;
    let sig = signing.sign(&json);
    Ok(format!(
        "DEVCLEAN-{}.{}",
        hex::encode(json),
        hex::encode(sig.to_bytes())
    ))
}

/// Verify an offline license key string against an Ed25519 public key (32-byte hex).
///
/// Perpetual fallback contract:
/// - If `expires_at` is set, the license unlocks every DevClean binary built on
///   or before `expires_at` **forever** (even after `Utc::now() > expires_at`).
/// - Only newer binaries built *after* `expires_at` require renewing the update window.
pub fn verify_license_key(key: &str, pubkey_hex: &str) -> Result<LicenseStatus> {
    verify_license_key_at(key, pubkey_hex, app_build_time(), Utc::now())
}

pub fn verify_license_key_at(
    key: &str,
    pubkey_hex: &str,
    build_time: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<LicenseStatus> {
    let trimmed = key.trim();
    let body = trimmed
        .strip_prefix("DEVCLEAN-")
        .ok_or_else(|| DevcleanError::Config("无效的授权码格式（需以 DEVCLEAN- 开头）".into()))?;
    let (payload_hex, sig_hex) = body
        .split_once('.')
        .ok_or_else(|| DevcleanError::Config("授权码缺少签名段".into()))?;

    let payload_bytes =
        hex::decode(payload_hex).map_err(|_| DevcleanError::Config("授权码载荷解码失败".into()))?;
    let sig_bytes =
        hex::decode(sig_hex).map_err(|_| DevcleanError::Config("授权码签名解码失败".into()))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| DevcleanError::Config("Ed25519 签名长度无效".into()))?;

    let pub_bytes = hex::decode(pubkey_hex.trim())
        .map_err(|_| DevcleanError::Config("无效的公钥 hex".into()))?;
    let pub_arr: [u8; 32] = pub_bytes
        .try_into()
        .map_err(|_| DevcleanError::Config("Ed25519 公钥必须为 32 字节".into()))?;

    let verifying = VerifyingKey::from_bytes(&pub_arr)
        .map_err(|_| DevcleanError::Config("Ed25519 公钥无效".into()))?;
    let sig = Signature::from_bytes(&sig_arr);
    verifying
        .verify(&payload_bytes, &sig)
        .map_err(|_| DevcleanError::UnsafeOperation("授权码 Ed25519 签名校验失败".into()))?;

    let payload: LicensePayload = serde_json::from_slice(&payload_bytes)?;
    let mut perpetual_fallback = false;
    if let Some(exp) = payload.expires_at {
        if build_time > exp {
            return Ok(LicenseStatus {
                tier: LicenseTier::Community,
                active: false,
                holder: Some(payload.holder),
                max_devices: payload.max_devices,
                expires_at: Some(exp),
                perpetual_fallback: false,
                note: "此版本构建于授权更新期之后；更新期内的历史版本仍可永久使用".into(),
            });
        }
        if now > exp {
            perpetual_fallback = true;
        }
    }

    let note = match (payload.tier, perpetual_fallback) {
        (LicenseTier::Pro, true) => {
            format!(
                "Pro 专业版已激活（永久回退授权） · 授权给 {}",
                payload.holder
            )
        }
        (LicenseTier::Pro, false) => format!("Pro 专业版已激活 · 授权给 {}", payload.holder),
        (LicenseTier::Team, true) => {
            format!(
                "Team 团队版已激活（永久回退授权） · 授权给 {}",
                payload.holder
            )
        }
        (LicenseTier::Team, false) => format!("Team 团队版已激活 · 授权给 {}", payload.holder),
        (LicenseTier::Community, _) => "开源社区版".into(),
    };
    Ok(LicenseStatus {
        tier: payload.tier,
        active: payload.tier != LicenseTier::Community,
        holder: Some(payload.holder),
        max_devices: payload.max_devices,
        expires_at: payload.expires_at,
        perpetual_fallback,
        note,
    })
}

pub fn active_pubkey_hex() -> String {
    std::env::var("DEVCLEAN_LICENSE_PUBKEY")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_LICENSE_PUBKEY_HEX.to_string())
}

pub fn load_license_status(cfg: &Config) -> LicenseStatus {
    let path = license_file_path(cfg);
    let Ok(raw) = fs::read_to_string(path) else {
        return LicenseStatus::default();
    };
    verify_license_key(&raw, &active_pubkey_hex()).unwrap_or_default()
}

pub fn activate_license_key(cfg: &Config, key: &str) -> Result<LicenseStatus> {
    let status = verify_license_key(key, &active_pubkey_hex())?;
    fs::create_dir_all(&cfg.data_dir)?;
    fs::write(license_file_path(cfg), key.trim())?;
    Ok(status)
}

pub fn deactivate_license_key(cfg: &Config) -> Result<LicenseStatus> {
    let path = license_file_path(cfg);
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(LicenseStatus::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ed25519_license_sign_verify_and_tamper_rejection() {
        let secret = SigningKey::from_bytes(&[7u8; 32]);
        let pub_hex = hex::encode(secret.verifying_key().to_bytes());
        let sec_hex = hex::encode(secret.to_bytes());

        let payload = LicensePayload {
            tier: LicenseTier::Pro,
            holder: "dev@example.com".into(),
            max_devices: 3,
            expires_at: None,
        };
        let key = sign_license(&payload, &sec_hex).unwrap();
        let status = verify_license_key(&key, &pub_hex).unwrap();
        assert!(status.active);
        assert_eq!(status.tier, LicenseTier::Pro);
        assert_eq!(status.max_devices, 3);

        // Tamper 1 byte in payload -> must fail verification
        let tampered = key.replacen("DEVCLEAN-7b", "DEVCLEAN-7c", 1);
        assert!(verify_license_key(&tampered, &pub_hex).is_err());
    }

    #[test]
    fn keygen_and_batch_issue_produce_verifiable_keys() {
        let (sec, pubk) = generate_keypair();
        let keys = issue_batch(LicenseTier::Pro, "earlybird", 3, Some(365), 3, &sec).unwrap();
        assert_eq!(keys.len(), 3);
        for k in &keys {
            let st = verify_license_key(k, &pubk).unwrap();
            assert!(st.active);
            assert_eq!(st.tier, LicenseTier::Pro);
            assert_eq!(st.max_devices, 3);
        }
    }

    #[test]
    fn perpetual_fallback_keeps_covered_builds_active_forever() {
        let (sec, pubk) = generate_keypair();
        let exp = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let payload = LicensePayload {
            tier: LicenseTier::Pro,
            holder: "perpetual@example.com".into(),
            max_devices: 3,
            expires_at: Some(exp),
        };
        let key = sign_license(&payload, &sec).unwrap();

        // Built 10 days before expiry, run 2 years after expiry -> perpetual fallback ACTIVE!
        let old_build = exp - chrono::Duration::days(10);
        let far_future = exp + chrono::Duration::days(730);
        let fallback = verify_license_key_at(&key, &pubk, old_build, far_future).unwrap();
        assert!(fallback.active);
        assert_eq!(fallback.tier, LicenseTier::Pro);
        assert!(fallback.perpetual_fallback);

        // Built 1 day after expiry -> requires renewal (not active for new release).
        let newer_build = exp + chrono::Duration::days(1);
        let newer = verify_license_key_at(&key, &pubk, newer_build, far_future).unwrap();
        assert!(!newer.active);
        assert_eq!(newer.tier, LicenseTier::Community);
        assert!(!newer.perpetual_fallback);
    }
}
