//! Path resolution. The golden rule (FR-01): ask the tool, then check the
//! environment, and only then fall back to a platform default. A hard-coded
//! path alone is never enough to produce a cleanable candidate.
//!
//! One rule can legitimately resolve to several directories (for example an
//! Electron app has `Cache`, `Code Cache`, `GPUCache`, `logs` ...). Resolving
//! only the first match used to hide most of the reclaimable space, so every
//! existing fallback is returned and measured.

use crate::error::Result;
use crate::model::{Rule, ScanWarning};
use crate::platform::{expand_pattern, long_path};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeSource {
    Command,
    EnvVar,
    Fallback,
    NotFound,
}

#[derive(Debug, Clone)]
pub struct ProbeOutcome {
    pub rule_id: String,
    pub tool: String,
    /// All confirmed locations for this rule. Empty means "tool not present".
    pub paths: Vec<PathBuf>,
    pub source: ProbeSource,
    pub detail: String,
    pub warning: Option<ScanWarning>,
}

/// Only these commands may ever be executed. A ruleset can name a tool key but
/// can never inject an arbitrary command line (PRD 11.2).
fn allowed_probe(tool: &str) -> Option<(&'static str, &'static [&'static str])> {
    match tool {
        "npm" => Some(("npm.cmd", &["config", "get", "cache"])),
        "pnpm" => Some(("pnpm.cmd", &["store", "path"])),
        "yarn" => Some(("yarn.cmd", &["cache", "dir"])),
        "bun" => Some(("bun.exe", &["pm", "cache"])),
        "go-cache" => Some(("go.exe", &["env", "GOCACHE"])),
        "go-mod" => Some(("go.exe", &["env", "GOMODCACHE"])),
        "uv" => Some(("uv.exe", &["cache", "dir"])),
        "pip" => Some(("pip.exe", &["cache", "dir"])),
        "brew" => Some(("brew", &["--cache"])),
        _ => None,
    }
}

fn run_probe_command(tool: &str) -> Option<PathBuf> {
    let (program, args) = allowed_probe(tool)?;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new(program);
        c.args(args).creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let unix_prog = program
            .strip_suffix(".cmd")
            .or_else(|| program.strip_suffix(".exe"))
            .unwrap_or(program);
        let mut c = std::process::Command::new(unix_prog);
        c.args(args);
        c
    };
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() || text.contains('\n') {
        return None;
    }
    let path = PathBuf::from(text);
    path.is_dir().then_some(path)
}

fn outcome(
    rule: &Rule,
    paths: Vec<PathBuf>,
    source: ProbeSource,
    detail: String,
) -> ProbeOutcome {
    ProbeOutcome {
        rule_id: rule.id.clone(),
        tool: rule.tool.clone(),
        paths,
        source,
        detail,
        warning: None,
    }
}

pub fn resolve(rule: &Rule) -> ProbeOutcome {
    // 1. The tool itself is authoritative. When it answers, fallbacks are not
    //    added: a custom cache location replaces the default, it does not
    //    extend it (otherwise we could clean a stale default directory).
    if let Some(tool) = rule.probe.command.first().map(String::as_str) {
        if let Some(path) = run_probe_command(tool) {
            return outcome(
                rule,
                vec![path],
                ProbeSource::Command,
                format!("{tool} reported its own cache location"),
            );
        }
    }

    // 2. Environment variables pointing exactly at the cache directory.
    let mut env_paths = Vec::new();
    for key in &rule.probe.env_keys {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if path.is_dir() && !env_paths.contains(&path) {
                env_paths.push(path);
            }
        }
    }
    // 3. Environment variables pointing at a parent directory: append the
    //    declared suffix so we never expose the parent itself as cleanable.
    for (key, suffix) in &rule.probe.env_suffix {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value).join(suffix);
            if path.is_dir() && !env_paths.contains(&path) {
                env_paths.push(path);
            }
        }
    }
    if !env_paths.is_empty() {
        return outcome(
            rule,
            env_paths,
            ProbeSource::EnvVar,
            "resolved from an environment variable".into(),
        );
    }

    // 4. Platform defaults. Every existing path is returned, not just the
    //    first one, so multi-directory rules produce complete estimates.
    let mut fallback = Vec::new();
    for pattern in &rule.paths {
        if let Some(path) = expand_pattern(pattern) {
            if path.is_dir() && !fallback.contains(&path) {
                fallback.push(path);
            }
        }
    }
    if !fallback.is_empty() {
        return outcome(
            rule,
            fallback,
            ProbeSource::Fallback,
            "matched the platform default path".into(),
        );
    }

    let mut result = outcome(
        rule,
        Vec::new(),
        ProbeSource::NotFound,
        "no location could be confirmed; excluded from cleanable results".into(),
    );
    // Only warn when we actively asked a tool and it did not answer. Rules
    // that merely list optional fallback paths are expected to be absent on
    // most machines; emitting a warning for each of them drowns out the
    // diagnostics that actually matter.
    if !rule.probe.command.is_empty() {
        result.warning = Some(ScanWarning {
            code: "PROBE_NOT_FOUND".into(),
            tool: rule.tool.clone(),
            message: format!("{} was not detected on this machine", rule.tool),
        });
    }
    result
}

pub fn resolve_all(rules: &[Rule]) -> (Vec<ProbeOutcome>, Vec<ScanWarning>) {
    let outcomes: Vec<ProbeOutcome> = rules.iter().map(resolve).collect();
    let warnings = outcomes.iter().filter_map(|o| o.warning.clone()).collect();
    (outcomes, warnings)
}

/// A path is only usable for cleanup once it has been normalised for long-path IO.
pub fn for_io(path: &Path) -> PathBuf {
    long_path(path)
}

/// Sanity check used by the CLI smoke test: resolution never returns a path that
/// does not exist on disk.
pub fn assert_resolved_paths_exist(outcomes: &[ProbeOutcome]) -> Result<()> {
    for outcome in outcomes {
        for path in &outcome.paths {
            if !path.exists() {
                return Err(crate::error::DevcleanError::Probe {
                    tool: outcome.tool.clone(),
                    reason: "resolved path does not exist".into(),
                });
            }
        }
    }
    Ok(())
}
