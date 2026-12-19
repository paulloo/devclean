use crate::error::{DevcleanError, Result};
use std::path::PathBuf;
use std::sync::Once;

static DOTENV_ONCE: Once = Once::new();

/// All runtime configuration is loaded and validated once at startup. Invalid
/// configuration fails fast instead of surfacing halfway through a cleanup.
#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub log_level: String,
    pub log_json: bool,
    pub update_url: Option<String>,
    pub update_pubkey: Option<String>,
    pub telemetry_enabled: bool,
    pub telemetry_url: Option<String>,
    pub allow_permanent_delete: bool,
    pub quarantine_retention_days: u32,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        load_dotenv();
        let cfg = Self {
            data_dir: match env_nonempty("DEVCLEAN_DATA_DIR") {
                Some(p) => PathBuf::from(p),
                None => default_data_dir()?,
            },
            log_level: env_or("DEVCLEAN_LOG_LEVEL", "info"),
            log_json: env_bool("DEVCLEAN_LOG_JSON", true)?,
            update_url: env_nonempty("DEVCLEAN_UPDATE_URL"),
            update_pubkey: env_nonempty("DEVCLEAN_UPDATE_PUBKEY"),
            telemetry_enabled: env_bool("DEVCLEAN_TELEMETRY_ENABLED", false)?,
            telemetry_url: env_nonempty("DEVCLEAN_TELEMETRY_URL"),
            allow_permanent_delete: env_bool("DEVCLEAN_ALLOW_PERMANENT_DELETE", false)?,
            quarantine_retention_days: env_u32("DEVCLEAN_QUARANTINE_RETENTION_DAYS", 90)?,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        const LEVELS: [&str; 5] = ["trace", "debug", "info", "warn", "error"];
        if !LEVELS.contains(&self.log_level.to_ascii_lowercase().as_str()) {
            return Err(DevcleanError::Config(format!(
                "DEVCLEAN_LOG_LEVEL must be one of {:?}",
                LEVELS
            )));
        }
        // Permanent deletion is a hard product red line. It can never be enabled
        // through configuration, regardless of what the environment says.
        if self.allow_permanent_delete {
            return Err(DevcleanError::UnsafeOperation(
                "permanent deletion is forbidden by product policy".into(),
            ));
        }
        if self.telemetry_enabled && self.telemetry_url.is_none() {
            return Err(DevcleanError::Config(
                "DEVCLEAN_TELEMETRY_URL is required when telemetry is enabled".into(),
            ));
        }
        if self.telemetry_enabled {
            if let Some(url) = &self.telemetry_url {
                require_https(url, "DEVCLEAN_TELEMETRY_URL")?;
            }
        }
        if let Some(url) = &self.update_url {
            require_https(url, "DEVCLEAN_UPDATE_URL")?;
        }
        if let Some(key) = &self.update_pubkey {
            let bytes = hex::decode(key)
                .map_err(|_| DevcleanError::Config("DEVCLEAN_UPDATE_PUBKEY must be hex".into()))?;
            if bytes.len() != 32 {
                return Err(DevcleanError::Config(
                    "DEVCLEAN_UPDATE_PUBKEY must be 32 bytes (Ed25519 public key)".into(),
                ));
            }
        }
        if self.quarantine_retention_days > 3650 {
            return Err(DevcleanError::Config(
                "DEVCLEAN_QUARANTINE_RETENTION_DAYS must be <= 3650".into(),
            ));
        }
        Ok(())
    }

    /// Directory holding manifests, quarantine, cached rulesets and the telemetry queue.
    pub fn batches_dir(&self) -> PathBuf {
        self.data_dir.join("batches")
    }

    pub fn quarantine_dir(&self) -> PathBuf {
        self.data_dir.join("quarantine")
    }

    pub fn rules_dir(&self) -> PathBuf {
        self.data_dir.join("rules")
    }

    pub fn migrations_dir(&self) -> PathBuf {
        self.data_dir.join("migrations")
    }

    pub fn dedup_manifests_dir(&self) -> PathBuf {
        self.data_dir.join("dedup-manifests")
    }

    pub fn telemetry_queue_path(&self) -> PathBuf {
        self.data_dir.join("telemetry-queue.jsonl")
    }
}

fn require_https(url: &str, key: &str) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(DevcleanError::Config(format!("{key} must use https://")));
    }
    Ok(())
}

fn default_data_dir() -> Result<PathBuf> {
    let base = directories::BaseDirs::new().ok_or_else(|| {
        DevcleanError::Config("cannot resolve the current user's local data directory".into())
    })?;
    Ok(base.data_local_dir().join("DevClean"))
}

fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

fn env_or(key: &str, default: &str) -> String {
    env_nonempty(key).unwrap_or_else(|| default.to_string())
}

fn env_bool(key: &str, default: bool) -> Result<bool> {
    match env_nonempty(key) {
        None => Ok(default),
        Some(v) => match v.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            _ => Err(DevcleanError::Config(format!(
                "{key} must be true or false"
            ))),
        },
    }
}

fn env_u32(key: &str, default: u32) -> Result<u32> {
    match env_nonempty(key) {
        None => Ok(default),
        Some(v) => v
            .parse::<u32>()
            .map_err(|_| DevcleanError::Config(format!("{key} must be a non-negative integer"))),
    }
}

/// Minimal .env reader: no extra dependency, never overrides real environment variables.
fn load_dotenv() {
    DOTENV_ONCE.call_once(|| {
        let Ok(text) = std::fs::read_to_string(".env") else {
            return;
        };
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim();
                let value = value.trim().trim_matches('"').trim_matches('\'');
                if std::env::var_os(key).is_none() && !value.is_empty() {
                    std::env::set_var(key, value);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanent_delete_is_always_rejected() {
        let mut cfg = Config {
            data_dir: PathBuf::from("."),
            log_level: "info".into(),
            log_json: true,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: false,
            telemetry_url: None,
            allow_permanent_delete: true,
            quarantine_retention_days: 90,
        };
        assert!(matches!(
            cfg.validate(),
            Err(DevcleanError::UnsafeOperation(_))
        ));
        cfg.allow_permanent_delete = false;
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn telemetry_requires_https_endpoint() {
        let cfg = Config {
            data_dir: PathBuf::from("."),
            log_level: "info".into(),
            log_json: true,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: true,
            telemetry_url: Some("http://example.invalid".into()),
            allow_permanent_delete: false,
            quarantine_retention_days: 90,
        };
        assert!(matches!(cfg.validate(), Err(DevcleanError::Config(_))));
    }
}
