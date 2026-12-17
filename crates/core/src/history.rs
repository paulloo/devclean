//! Privacy-preserving local scan history & trend snapshots.
//!
//! Safety contract:
//! - Stores only aggregate category totals and timestamps (`history.jsonl`).
//! - Never persists file paths, project names, or file contents.

use crate::config::Config;
use crate::error::Result;
use crate::model::{Level, ScanReport};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const MAX_SNAPSHOTS: usize = 90;
const RETENTION_DAYS: i64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistorySnapshot {
    pub ts: DateTime<Utc>,
    pub ruleset_version: String,
    pub candidate_count: usize,
    pub size_logical: u64,
    pub expected_release: u64,
    pub by_category: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryTrend {
    pub snapshots: Vec<HistorySnapshot>,
    /// Change in `expected_release` between the earliest snapshot in window
    /// (up to 30 days) and the latest snapshot.
    pub delta_bytes: i64,
    pub fastest_growing_category: Option<String>,
    pub fastest_growing_delta: i64,
}

pub fn history_path(cfg: &Config) -> PathBuf {
    cfg.data_dir.join("history.jsonl")
}

/// Classify a rule id into a stable high-level category for trend reporting.
pub fn category_of(rule_id: &str) -> &'static str {
    let lower = rule_id.to_ascii_lowercase();
    if lower.starts_with("artifacts.") {
        return "artifacts";
    }
    const AI_PREFIXES: [&str; 16] = [
        "claude",
        "codex",
        "gemini",
        "chatgpt",
        "cursor",
        "windsurf",
        "trae",
        "opencode",
        "mcp.",
        "huggingface.",
        "modelscope.",
        "torch.",
        "triton.",
        "whisper.",
        "ollama.",
        "ai.",
    ];
    if AI_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return "ai";
    }
    const PKG_PREFIXES: [&str; 19] = [
        "npm.",
        "pnpm.",
        "yarn.",
        "bun.",
        "cargo.",
        "go.",
        "pip.",
        "uv.",
        "poetry.",
        "conda.",
        "gradle.",
        "maven.",
        "nuget.",
        "deno.",
        "composer.",
        "pub.",
        "node.",
        "scoop.",
        "homebrew.",
    ];
    if PKG_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return "packages";
    }
    const EDITOR_PREFIXES: [&str; 7] = [
        "vscode",
        "electron",
        "jetbrains",
        "visualstudio",
        "vscodium",
        "xcode",
        "cocoapods",
    ];
    if EDITOR_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return "editor";
    }
    "other"
}

pub fn snapshot_from_report(report: &ScanReport) -> HistorySnapshot {
    let mut by_category: BTreeMap<String, u64> = BTreeMap::new();
    for c in &report.candidates {
        if c.level == Level::L3 || c.blocked_reason.is_some() {
            continue;
        }
        let cat = category_of(&c.rule_id).to_string();
        let entry = by_category.entry(cat).or_insert(0);
        *entry = entry.saturating_add(c.size_physical);
    }
    HistorySnapshot {
        ts: report.finished_at,
        ruleset_version: report.ruleset_version.clone(),
        candidate_count: report.totals.candidate_count,
        size_logical: report.totals.size_logical,
        expected_release: report.totals.expected_release,
        by_category,
    }
}

/// Append a new snapshot and compact old entries beyond the retention window.
pub fn append_snapshot(cfg: &Config, report: &ScanReport) -> Result<HistorySnapshot> {
    fs::create_dir_all(&cfg.data_dir)?;
    let snap = snapshot_from_report(report);
    let path = history_path(cfg);

    let mut existing = load_snapshots(cfg)?;
    existing.push(snap.clone());
    let cutoff = Utc::now() - Duration::days(RETENTION_DAYS);
    existing.retain(|s| s.ts >= cutoff);
    if existing.len() > MAX_SNAPSHOTS {
        let start = existing.len() - MAX_SNAPSHOTS;
        existing = existing.split_off(start);
    }

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&path)?;
    for item in &existing {
        let line = serde_json::to_string(item)?;
        writeln!(file, "{line}")?;
    }
    Ok(snap)
}

pub fn load_snapshots(cfg: &Config) -> Result<Vec<HistorySnapshot>> {
    let path = history_path(cfg);
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(snap) = serde_json::from_str::<HistorySnapshot>(trimmed) {
            out.push(snap);
        }
    }
    out.sort_by_key(|s| s.ts);
    Ok(out)
}

pub fn compute_trend(cfg: &Config) -> Result<HistoryTrend> {
    let snapshots = load_snapshots(cfg)?;
    if snapshots.len() < 2 {
        return Ok(HistoryTrend {
            snapshots,
            delta_bytes: 0,
            fastest_growing_category: None,
            fastest_growing_delta: 0,
        });
    }

    let latest = snapshots.last().unwrap();
    let window_start = latest.ts - Duration::days(30);
    let baseline = snapshots
        .iter()
        .find(|s| s.ts >= window_start)
        .unwrap_or(&snapshots[0]);

    let delta_bytes = latest.expected_release as i64 - baseline.expected_release as i64;

    let mut fastest_cat: Option<String> = None;
    let mut fastest_delta: i64 = 0;
    for (cat, &now_val) in &latest.by_category {
        let prev_val = baseline.by_category.get(cat).copied().unwrap_or(0);
        let diff = now_val as i64 - prev_val as i64;
        if diff > fastest_delta {
            fastest_delta = diff;
            fastest_cat = Some(cat.clone());
        }
    }

    Ok(HistoryTrend {
        snapshots,
        delta_bytes,
        fastest_growing_category: fastest_cat,
        fastest_growing_delta: fastest_delta,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Candidate, CandidateState, Totals};

    fn test_cfg(dir: &std::path::Path) -> Config {
        Config {
            data_dir: dir.to_path_buf(),
            log_level: "off".into(),
            log_json: false,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: false,
            telemetry_url: None,
            allow_permanent_delete: false,
            quarantine_retention_days: 90,
        }
    }

    fn report_at(ts: DateTime<Utc>, ai_bytes: u64, npm_bytes: u64) -> ScanReport {
        let c1 = Candidate {
            id: "1".into(),
            path: PathBuf::from(r"C:\Users\dev\.cache\huggingface\hub"),
            rule_id: "huggingface.hub".into(),
            tool: "Hugging Face".into(),
            level: Level::L2,
            reason: "model cache".into(),
            rebuild_hint: "redownload".into(),
            size_logical: ai_bytes,
            size_physical: ai_bytes,
            file_count: 10,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        };
        let c2 = Candidate {
            id: "2".into(),
            path: PathBuf::from(r"C:\Users\dev\npm-cache"),
            rule_id: "npm.cache".into(),
            tool: "npm".into(),
            level: Level::L1,
            reason: "npm cache".into(),
            rebuild_hint: "reinstall".into(),
            size_logical: npm_bytes,
            size_physical: npm_bytes,
            file_count: 5,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        };
        ScanReport {
            id: "s".into(),
            started_at: ts,
            finished_at: ts,
            ruleset_version: "1.3.0".into(),
            platform: "windows".into(),
            candidates: vec![c1, c2],
            totals: Totals {
                candidate_count: 2,
                size_logical: ai_bytes + npm_bytes,
                expected_release: ai_bytes + npm_bytes,
            },
            warnings: Vec::new(),
        }
    }

    #[test]
    fn persists_privacy_safe_snapshots_and_detects_fastest_growing_category() {
        let tmp = tempfile::tempdir().unwrap();
        let cfg = test_cfg(tmp.path());
        let now = Utc::now();

        append_snapshot(&cfg, &report_at(now - Duration::days(3), 1_000, 500)).unwrap();
        append_snapshot(&cfg, &report_at(now, 9_000, 700)).unwrap();

        // Raw file must never contain paths.
        let raw = fs::read_to_string(history_path(&cfg)).unwrap();
        assert!(!raw.contains("Users"));
        assert!(!raw.contains("huggingface"));

        let trend = compute_trend(&cfg).unwrap();
        assert_eq!(trend.snapshots.len(), 2);
        assert_eq!(trend.delta_bytes, 8_200);
        assert_eq!(trend.fastest_growing_category.as_deref(), Some("ai"));
        assert_eq!(trend.fastest_growing_delta, 8_000);
    }
}
