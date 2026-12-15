use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// L1 = official cache, L2 = rebuildable artifact, L3 = never delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Level {
    L1,
    L2,
    L3,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
            Self::L3 => "L3",
        }
    }

    pub fn is_deletable(self) -> bool {
        matches!(self, Self::L1 | Self::L2)
    }

    /// True when a level change makes a rule more aggressive and therefore
    /// requires an explicit user confirmation (FR-09 rule 4).
    pub fn is_escalation(from: Option<Self>, to: Option<Self>) -> bool {
        match (from, to) {
            (Some(a), Some(b)) => b < a,
            (None, Some(b)) => b.is_deletable(),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProbeSpec {
    /// Command and arguments used to ask the tool for its real cache path.
    /// Only commands from the built-in allow-list may be executed.
    #[serde(default)]
    pub command: Vec<String>,
    /// Environment variables that point directly at the cache directory.
    #[serde(default)]
    pub env_keys: Vec<String>,
    /// Environment variables that point at a *parent* directory. The suffix is
    /// appended before the path is used, e.g. CARGO_HOME -> registry\cache.
    /// Without this, probing CARGO_HOME would expose the whole .cargo tree
    /// (config.toml, credentials, bin) as a cleanable candidate.
    #[serde(default)]
    pub env_suffix: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    pub tool: String,
    pub level: Level,
    #[serde(default)]
    pub probe: ProbeSpec,
    /// Fallback path patterns; `%LOCALAPPDATA%` and friends are expanded at runtime.
    #[serde(default)]
    pub paths: Vec<String>,
    pub reason: String,
    #[serde(default)]
    pub rebuild_hint: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// AI-tool rule groups are opt-in because their directory layout changes often.
    #[serde(default)]
    pub opt_in: bool,
    #[serde(default)]
    pub builtin: bool,
    /// Protected L3 entries cannot be overridden by an online ruleset.
    #[serde(default)]
    pub protected: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RulePackage {
    pub version: String,
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub signature: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CandidateState {
    Candidate,
    Selected,
    Trashed,
    Restored,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    pub id: String,
    pub path: PathBuf,
    pub rule_id: String,
    pub tool: String,
    pub level: Level,
    /// Human-readable justification shown in the UI ("why is this safe?").
    pub reason: String,
    pub rebuild_hint: String,
    /// Raw sum of file sizes; inflated by hard links / junctions.
    pub size_logical: u64,
    /// Contribution to the deduplicated physical footprint.
    pub size_physical: u64,
    pub file_count: u64,
    pub modified: Option<DateTime<Utc>>,
    pub state: CandidateState,
    pub blocked_reason: Option<String>,
}

impl Candidate {
    pub fn selectable(&self) -> bool {
        self.level.is_deletable()
            && self.state == CandidateState::Candidate
            && self.blocked_reason.is_none()
    }
}

/// A single line in the second-confirmation dialog (FR-05).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmItem {
    pub candidate_id: String,
    pub path: PathBuf,
    pub size: u64,
    pub level: Level,
    pub rule_id: String,
    pub reason: String,
    /// What the user will have to rebuild after this item is cleaned.
    #[serde(default)]
    pub rebuild_hint: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Totals {
    pub candidate_count: usize,
    pub size_logical: u64,
    pub expected_release: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanWarning {
    pub code: String,
    pub tool: String,
    /// Diagnostic text. Never logged to telemetry, never sent anywhere.
    pub message: String,
}

/// Emitted while a scan runs so the UI never looks frozen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanProgress {
    pub phase: String,
    pub current: usize,
    pub total: usize,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub id: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub ruleset_version: String,
    pub platform: String,
    pub candidates: Vec<Candidate>,
    pub totals: Totals,
    pub warnings: Vec<ScanWarning>,
}

impl ScanReport {
    pub fn selectable_ids(&self) -> Vec<String> {
        self.candidates
            .iter()
            .filter(|c| c.selectable())
            .map(|c| c.id.clone())
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemStatus {
    Trashed,
    Restored,
    Skipped,
    PurgedByOs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchItem {
    pub candidate_id: String,
    pub original_path: PathBuf,
    /// Present when the item was moved into the app quarantine (restorable).
    pub quarantined_path: Option<PathBuf>,
    pub size: u64,
    pub rule_id: String,
    pub level: Level,
    pub status: ItemStatus,
    pub failure_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatchStatus {
    Completed,
    PartiallyCompleted,
    Failed,
    RolledBack,
    /// The quarantine copy was explicitly purged; space is now reclaimed and
    /// the batch can no longer be restored.
    Purged,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BatchTotals {
    pub items: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub expected_release: u64,
}

/// The manifest is the sole source of truth for recovery (FR-06).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanBatch {
    pub batch_id: String,
    pub created_at: DateTime<Utc>,
    pub app_version: String,
    pub ruleset_version: String,
    pub platform: String,
    pub items: Vec<BatchItem>,
    pub totals: BatchTotals,
    pub status: BatchStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectSuggestion {
    Active,
    ReviewRecommended,
    OrphanWorktree,
    ExcludedDirty,
    ExcludedRetained,
    ExcludedUnversioned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectProfile {
    pub path: PathBuf,
    pub name: String,
    /// Detected toolchain, e.g. "Node.js" / "Rust" / "Python". "Unknown" when
    /// the directory itself has no manifest but a parent root required it.
    #[serde(default)]
    pub kind: String,
    /// Manifest files that proved this directory is a project.
    #[serde(default)]
    pub manifests: Vec<String>,
    #[serde(default)]
    pub is_git_repo: bool,
    /// True when `.git` is a file pointing to a linked Git worktree (common
    /// with parallel AI coding agents such as Claude Code, Codex or Orca).
    #[serde(default)]
    pub is_worktree: bool,
    #[serde(default)]
    pub worktree_main_repo: Option<PathBuf>,
    #[serde(default)]
    pub worktree_branch: Option<String>,
    #[serde(default)]
    pub worktree_merged: bool,
    /// Root directory this project was discovered under.
    #[serde(default)]
    pub root: String,
    pub last_commit: Option<DateTime<Utc>>,
    pub dir_modified: Option<DateTime<Utc>>,
    pub activity_days: Option<i64>,
    pub total_size: u64,
    pub rebuildable_size: u64,
    pub has_uncommitted_changes: bool,
    pub suggestion: ProjectSuggestion,
    pub retained: bool,
}

/// Wrapper returned by the GUI so it can show *why* a project list is short.
/// `truncated` must be surfaced: silently dropping projects would be dishonest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectScanResult {
    pub projects: Vec<ProjectProfile>,
    pub roots_scanned: usize,
    pub dirs_visited: usize,
    pub truncated: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetryEvent {
    pub event: String,
    pub ts: DateTime<Utc>,
    /// Only whitelisted keys. Never a path, file name, project name or content.
    pub props: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
    Escalated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleChange {
    pub rule_id: String,
    pub kind: ChangeKind,
    pub from_level: Option<Level>,
    pub to_level: Option<Level>,
    pub needs_confirmation: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l3_is_never_selectable() {
        assert!(!Level::L3.is_deletable());
        assert!(Level::L1.is_deletable());
    }

    #[test]
    fn escalation_detects_more_aggressive_rules() {
        assert!(Level::is_escalation(Some(Level::L3), Some(Level::L1)));
        assert!(Level::is_escalation(Some(Level::L2), Some(Level::L1)));
        assert!(!Level::is_escalation(Some(Level::L1), Some(Level::L2)));
        assert!(Level::is_escalation(None, Some(Level::L1)));
    }
}
