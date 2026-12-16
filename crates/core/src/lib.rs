//! DevClean core domain logic.
//!
//! Layering (mirrors a three-tier service architecture):
//! - `service` / `scan` / `clean` / `projects`: business rules, no UI types.
//! - `platform` / `probe`: file-system and Windows API access (repository layer).
//! - `commands` in the CLI and Tauri crates: request parsing and response formatting only.
//!
//! Nothing in this crate depends on a GUI toolkit, so all rules are unit-testable.

pub mod artifacts;
pub mod clean;
pub mod config;
pub mod dedup;
pub mod env_probe;
pub mod error;
pub mod history;
pub mod license;
pub mod logging;
pub mod migrate;
pub mod model;
pub mod platform;
pub mod probe;
pub mod projects;
pub mod rules;
pub mod scan;
pub mod service;
pub mod telemetry;
pub mod update;

pub use error::{DevcleanError, Result};
pub use model::Level;
pub use service::AppService;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
