use crate::config::Config;
use crate::error::Result;
use std::sync::Once;
use tracing_subscriber::EnvFilter;

static INIT: Once = Once::new();

/// Structured JSON logs by default. Log records carry an event name and an error
/// code, never a file path, never telemetry payloads, never secrets.
pub fn init_logging(cfg: &Config) -> Result<()> {
    INIT.call_once(|| {
        let filter = EnvFilter::try_new(cfg.log_level.clone())
            .unwrap_or_else(|_| EnvFilter::new("info"));
        // Logs must never pollute stdout: `devclean scan --json` is piped into
        // other tools, so diagnostics go to stderr only.
        let builder = tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_writer(std::io::stderr);
        if cfg.log_json {
            builder.json().flatten_event(true).init();
        } else {
            builder.init();
        }
    });
    Ok(())
}

pub fn log_error(event: &str, err: &crate::error::DevcleanError) {
    tracing::error!(
        event = event,
        error_code = err.code(),
        retryable = err.retryable(),
        "operation failed"
    );
}
