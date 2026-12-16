use thiserror::Error;

/// Typed error taxonomy.Every error maps to a stable machine-readable code so the
/// UI and structured logs never need to parse human-readable messages.
#[derive(Debug, Error)]
pub enum DevcleanError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("path probe failed for {tool}: {reason}")]
    Probe { tool: String, reason: String },

    #[error("scan failed: {0}")]
    Scan(String),

    #[error("unsafe operation blocked: {0}")]
    UnsafeOperation(String),

    #[error("cleanup failed: {0}")]
    Cleanup(String),

    #[error("manifest error: {0}")]
    Manifest(String),

    #[error("restore failed: {0}")]
    Restore(String),

    #[error("migration failed: {0}")]
    Migration(String),

    #[error("ruleset error: {0}")]
    Ruleset(String),

    #[error("telemetry error: {0}")]
    Telemetry(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}

impl DevcleanError {
    /// Stable code for logs, telemetry and UI error mapping. Never contains paths or PII.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Config(_) => "CONFIG_INVALID",
            Self::Probe { .. } => "PROBE_FAILED",
            Self::Scan(_) => "SCAN_FAILED",
            Self::UnsafeOperation(_) => "UNSAFE_BLOCKED",
            Self::Cleanup(_) => "CLEANUP_FAILED",
            Self::Manifest(_) => "MANIFEST_ERROR",
            Self::Restore(_) => "RESTORE_FAILED",
            Self::Migration(_) => "MIGRATION_FAILED",
            Self::Ruleset(_) => "RULESET_ERROR",
            Self::Telemetry(_) => "TELEMETRY_ERROR",
            Self::Io(_) => "IO_ERROR",
            Self::Serde(_) => "SERIALIZATION_ERROR",
        }
    }

    /// Whether the caller may retry automatically. Config/validation errors must not be retried.
    pub fn retryable(&self) -> bool {
        matches!(self, Self::Io(_) | Self::Telemetry(_))
    }
}

pub type Result<T> = std::result::Result<T, DevcleanError>;
