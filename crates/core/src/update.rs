//! Ruleset updates with real Ed25519 signature verification. A ruleset decides
//! what gets deleted, so an unverified package is never loaded (PRD 11.2).

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::model::{RuleChange, RulePackage};
use crate::rules::{diff, RuleRegistry};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct UpdateStatus {
    pub current_version: String,
    pub incoming_version: Option<String>,
    pub update_available: bool,
    pub offline: bool,
    pub changes: Vec<RuleChange>,
    pub message: String,
}

/// Canonical bytes covered by the signature: the package with its signature
/// field cleared. Both signer and verifier use this exact function.
pub fn signing_bytes(package: &RulePackage) -> Result<Vec<u8>> {
    let mut canonical = package.clone();
    canonical.signature = None;
    Ok(serde_json::to_vec(&canonical)?)
}

pub fn sign_package(package: &RulePackage, secret_hex: &str) -> Result<String> {
    let bytes = decode_hex::<32>(secret_hex, "signing key")?;
    let key = SigningKey::from_bytes(&bytes);
    let signature: Signature = key.sign(&signing_bytes(package)?);
    Ok(hex::encode(signature.to_bytes()))
}

pub fn verify_package(package: &RulePackage, pubkey_hex: &str) -> Result<()> {
    let signature_hex = package
        .signature
        .as_ref()
        .ok_or_else(|| DevcleanError::Ruleset("ruleset is not signed".into()))?;
    let key_bytes = decode_hex::<32>(pubkey_hex, "verification key")?;
    let verifying = VerifyingKey::from_bytes(&key_bytes)
        .map_err(|e| DevcleanError::Ruleset(format!("invalid public key: {e}")))?;
    let sig_bytes = decode_hex::<64>(signature_hex, "signature")?;
    let signature = Signature::from_bytes(&sig_bytes);
    verifying
        .verify(&signing_bytes(package)?, &signature)
        .map_err(|_| DevcleanError::Ruleset("ruleset signature verification failed".into()))
}

fn decode_hex<const N: usize>(value: &str, label: &str) -> Result<[u8; N]> {
    let bytes = hex::decode(value)
        .map_err(|_| DevcleanError::Ruleset(format!("{label} is not valid hex")))?;
    bytes
        .try_into()
        .map_err(|_| DevcleanError::Ruleset(format!("{label} has the wrong length")))
}

fn curl() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("curl.exe");
        c.creation_flags(0x0800_0000);
        c
    }
    #[cfg(not(windows))]
    {
        Command::new("curl")
    }
}

/// Download, parse and verify an incoming ruleset. Network failure is a normal
/// offline condition, not an application error: the local verified ruleset
/// stays active.
pub fn check_update(cfg: &Config, registry: &RuleRegistry) -> Result<UpdateStatus> {
    let current = registry.version().to_string();
    let Some(url) = cfg.update_url.clone() else {
        return Ok(UpdateStatus {
            current_version: current,
            incoming_version: None,
            update_available: false,
            offline: true,
            changes: Vec::new(),
            message: "未配置更新源，当前使用本地已验签规则库".into(),
        });
    };
    let Some(pubkey) = cfg.update_pubkey.clone() else {
        return Err(DevcleanError::Ruleset(
            "an update URL requires DEVCLEAN_UPDATE_PUBKEY".into(),
        ));
    };

    let dest = cfg.rules_dir().join("incoming.json");
    let status = curl()
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--max-time",
            "8",
        ])
        .arg("--output")
        .arg(&dest)
        .arg(&url)
        .status();
    match status {
        Ok(s) if s.success() => {}
        _ => {
            return Ok(UpdateStatus {
                current_version: current,
                incoming_version: None,
                update_available: false,
                offline: true,
                changes: Vec::new(),
                message: "更新源不可达，已回退到本地规则库，全部本地功能可用".into(),
            });
        }
    }

    let incoming = read_package(&dest)?;
    verify_package(&incoming, &pubkey)?;
    let changes = diff(&registry.package, &incoming);
    let update_available = incoming.version != registry.version() || !changes.is_empty();
    Ok(UpdateStatus {
        current_version: current,
        incoming_version: Some(incoming.version.clone()),
        update_available,
        offline: false,
        changes,
        message: if update_available {
            "发现新规则包，请查看变更后再决定是否应用".into()
        } else {
            "规则库已是最新".into()
        },
    })
}

/// Apply the previously downloaded package. Escalations require an explicit
/// id list from the UI; protected rules can never be weakened.
pub fn apply_update(
    cfg: &Config,
    registry: &mut RuleRegistry,
    confirmed_ids: &[String],
) -> Result<Vec<RuleChange>> {
    let dest = cfg.rules_dir().join("incoming.json");
    let incoming = read_package(&dest)?;
    let pubkey = cfg.update_pubkey.as_deref().ok_or_else(|| {
        DevcleanError::Ruleset("an update public key is required to apply updates".into())
    })?;
    verify_package(&incoming, pubkey)?;
    let changes = registry.apply_update(incoming, confirmed_ids)?;
    registry.save(cfg)?;
    let _ = fs::remove_file(&dest);
    Ok(changes)
}

fn read_package(path: &Path) -> Result<RulePackage> {
    let text = fs::read_to_string(path)?;
    let package: RulePackage = serde_json::from_str(&text)?;
    if package.rules.is_empty() {
        return Err(DevcleanError::Ruleset("incoming ruleset is empty".into()));
    }
    Ok(package)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::builtin_rules;

    #[test]
    fn signature_roundtrip_and_tamper_detection() {
        let mut package = RulePackage {
            version: "1.0.0".into(),
            rules: builtin_rules(),
            signature: None,
        };
        // Deterministic test key: never used outside this test.
        let secret = [7u8; 32];
        let signing = SigningKey::from_bytes(&secret);
        let pubkey = hex::encode(signing.verifying_key().to_bytes());
        package.signature = Some(sign_package(&package, &hex::encode(secret)).unwrap());
        assert!(verify_package(&package, &pubkey).is_ok());

        package.rules[0].level = crate::model::Level::L3;
        assert!(verify_package(&package, &pubkey).is_err());
    }

    #[test]
    fn unsigned_package_is_rejected() {
        let package = RulePackage {
            version: "1.0.0".into(),
            rules: builtin_rules(),
            signature: None,
        };
        assert!(verify_package(&package, &hex::encode([1u8; 32])).is_err());
    }
}
