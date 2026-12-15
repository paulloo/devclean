//! Anonymous aggregate telemetry. The whitelist is enforced here, at the only
//! place events are created, so a path can never leak into the queue.

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::model::TelemetryEvent;
use crate::platform::long_path;
use chrono::Utc;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;

/// Only these keys may ever be queued or transmitted.
pub const ALLOWED_KEYS: [&str; 9] = [
    "event",
    "app_version",
    "os_build",
    "ruleset_version",
    "rule_id",
    "level",
    "count",
    "duration_bucket",
    "error_code",
];

/// Defensive second layer: even an allowed key must not carry something that
/// looks like a path, a file name or user content.
fn looks_like_path(value: &Value) -> bool {
    match value {
        Value::String(s) => {
            s.contains('\\') || s.contains('/') || s.contains(':') || s.len() > 64
        }
        _ => false,
    }
}

pub struct TelemetryQueue {
    cfg: Config,
}

impl TelemetryQueue {
    pub fn new(cfg: Config) -> Self {
        Self { cfg }
    }

    pub fn enabled(&self) -> bool {
        self.cfg.telemetry_enabled
    }

    pub fn record(&self, event: &str, props: BTreeMap<String, Value>) -> Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        let mut clean = BTreeMap::new();
        for (key, value) in props {
            if ALLOWED_KEYS.contains(&key.as_str()) && !looks_like_path(&value) {
                clean.insert(key, value);
            }
        }
        clean.insert("event".into(), Value::String(event.to_string()));
        clean.insert(
            "app_version".into(),
            Value::String(crate::APP_VERSION.to_string()),
        );
        clean.insert(
            "os_build".into(),
            Value::String(std::env::consts::OS.to_string()),
        );

        let record = TelemetryEvent {
            event: event.to_string(),
            ts: Utc::now(),
            props: clean,
        };
        let line = serde_json::to_string(&record)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(long_path(&self.cfg.telemetry_queue_path()))?;
        writeln!(file, "{line}")?;
        Ok(())
    }

    pub fn pending(&self) -> Result<Vec<TelemetryEvent>> {
        let path = self.cfg.telemetry_queue_path();
        let Ok(text) = fs::read_to_string(long_path(&path)) else {
            return Ok(Vec::new());
        };
        Ok(text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| serde_json::from_str::<TelemetryEvent>(l).ok())
            .collect())
    }

    pub fn clear(&self) -> Result<()> {
        let path = self.cfg.telemetry_queue_path();
        if path.exists() {
            fs::remove_file(long_path(&path))?;
        }
        Ok(())
    }

    /// Best effort upload. A disabled switch produces zero network requests.
    /// Failures keep the queue intact for a later attempt and never block the UI.
    pub fn flush(&self) -> Result<usize> {
        if !self.enabled() {
            return Ok(0);
        }
        let Some(url) = self.cfg.telemetry_url.clone() else {
            return Err(DevcleanError::Telemetry("telemetry URL is missing".into()));
        };
        let events = self.pending()?;
        if events.is_empty() {
            return Ok(0);
        }
        let payload = serde_json::to_string(&events)?;
        let tmp = self.cfg.data_dir.join("telemetry-payload.json");
        fs::write(long_path(&tmp), payload)?;

        #[cfg(windows)]
        let mut command = {
            use std::os::windows::process::CommandExt;
            let mut c = std::process::Command::new("curl.exe");
            c.creation_flags(0x0800_0000);
            c
        };
        #[cfg(not(windows))]
        let mut command = std::process::Command::new("curl");

        let ok = command
            .args([
                "--silent",
                "--show-error",
                "--fail",
                "--max-time",
                "5",
                "--retry",
                "2",
                "-H",
                "Content-Type: application/json",
                "--data-binary",
            ])
            .arg(format!("@{}", tmp.display()))
            .arg(&url)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        let _ = fs::remove_file(&tmp);
        if ok {
            self.clear()?;
            Ok(events.len())
        } else {
            Err(DevcleanError::Telemetry(
                "upload failed; events remain in the local queue".into(),
            ))
        }
    }

    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({
            "enabled": self.enabled(),
            "pending": self.pending().map(|v| v.len()).unwrap_or(0),
            "allowed_keys": ALLOWED_KEYS,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::path::PathBuf;

    fn cfg(enabled: bool) -> Config {
        Config {
            data_dir: PathBuf::from("."),
            log_level: "info".into(),
            log_json: true,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: enabled,
            telemetry_url: None,
            allow_permanent_delete: false,
            quarantine_retention_days: 90,
        }
    }

    #[test]
    fn path_like_values_are_stripped() {
        assert!(looks_like_path(&Value::String("C:\\Users\\me".into())));
        assert!(looks_like_path(&Value::String("very/long/path".into())));
        assert!(!looks_like_path(&Value::String("L1".into())));
        assert!(!looks_like_path(&Value::from(12u64)));
    }

    #[test]
    fn disabled_queue_never_writes() {
        let queue = TelemetryQueue::new(cfg(false));
        assert!(queue.flush().is_ok());
        assert_eq!(queue.flush().unwrap(), 0);
    }
}
