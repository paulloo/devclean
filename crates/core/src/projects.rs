//! Read-only project discovery and health profiles.
//!
//! By product decision this module never offers a delete action: it only
//! surfaces "worth reviewing" signals. A "project" is a directory that
//! actually contains a recognised manifest file — not merely an immediate
//! child of a configured root. Discovery is bounded (depth, directory visits,
//! project count) and never follows symlinks / junctions / reparse points.

use crate::artifacts::ProgressFn;
use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::model::{ProjectProfile, ProjectScanResult, ProjectSuggestion, ScanProgress};
use crate::platform::{display_path, is_reparse_point, long_path};
use chrono::{DateTime, TimeZone, Utc};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use walkdir::WalkDir;

/// Hard ceilings. Discovering projects must never turn into a full-disk walk.
const MAX_DEPTH: usize = 5;
const MAX_DIR_VISITS: usize = 20_000;
const MAX_PROJECTS: usize = 300;
const MAX_FILES_PER_PROJECT: usize = 250_000;

/// Manifest -> toolchain label. Entries starting with `*.` match a suffix.
const MANIFESTS: &[(&str, &str)] = &[
    ("package.json", "Node.js"),
    ("Cargo.toml", "Rust"),
    ("pyproject.toml", "Python"),
    ("setup.py", "Python"),
    ("requirements.txt", "Python"),
    ("pom.xml", "Java/Maven"),
    ("build.gradle", "Java/Gradle"),
    ("build.gradle.kts", "Java/Gradle"),
    ("go.mod", "Go"),
    ("pubspec.yaml", "Dart/Flutter"),
    ("composer.json", "PHP"),
    ("*.sln", ".NET"),
    ("*.csproj", ".NET"),
    ("*.fsproj", ".NET"),
];

/// Directories that are never worth descending into. Cache and dependency
/// trees can hold hundreds of thousands of files; walking them would freeze
/// the UI and produce bogus nested "projects".
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "bin",
    "obj",
    ".git",
    ".svn",
    ".hg",
    "vendor",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".gradle",
    ".idea",
    ".vs",
    ".vscode",
    "appdata",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "packages",
    ".cache",
    "temp",
    "tmp",
    "quarantine",
    "deriveddata",
    "pods",
    ".dart_tool",
    ".turbo",
    ".parcel-cache",
    "coverage",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    "site-packages",
];

/// Directories that can be rebuilt from the manifest. Kept in sync with
/// `artifacts.rs` so the project view and the cleanable candidates agree.
const REBUILDABLE: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".gradle",
    "bin",
    "obj",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".turbo",
    ".parcel-cache",
    ".vite",
    "coverage",
    ".nuxt",
    ".output",
    ".svelte-kit",
    ".angular",
    "vendor",
    ".dart_tool",
];

pub struct ProjectService<'a> {
    _cfg: &'a Config,
    pub threshold_days: i64,
    pub retained: Vec<PathBuf>,
}

struct Found {
    path: PathBuf,
    root: PathBuf,
    kind: String,
    manifests: Vec<String>,
}

impl<'a> ProjectService<'a> {
    pub fn new(cfg: &'a Config) -> Self {
        Self {
            _cfg: cfg,
            threshold_days: 180,
            retained: Vec::new(),
        }
    }

    pub fn with_threshold(mut self, days: i64) -> Self {
        self.threshold_days = days.max(1);
        self
    }

    pub fn with_retained(mut self, retained: Vec<PathBuf>) -> Self {
        self.retained = retained;
        self
    }

    /// Compatibility wrapper used by the CLI and by artifact scanning.
    pub fn scan_roots(&self, roots: &[PathBuf]) -> Result<Vec<ProjectProfile>> {
        let noop: ProgressFn = std::sync::Arc::new(|_| {});
        Ok(self
            .discover(roots, &[], &noop, &AtomicBool::new(false))?
            .projects)
    }

    /// Bounded, recursive, manifest-based discovery. `excluded` is the user's
    /// whitelist and takes priority over every root.
    pub fn discover(
        &self,
        roots: &[PathBuf],
        excluded: &[PathBuf],
        progress: &ProgressFn,
        cancel: &AtomicBool,
    ) -> Result<ProjectScanResult> {
        self.discover_with_limits(
            roots,
            excluded,
            progress,
            cancel,
            MAX_DIR_VISITS,
            MAX_PROJECTS,
        )
    }

    fn discover_with_limits(
        &self,
        roots: &[PathBuf],
        excluded: &[PathBuf],
        progress: &ProgressFn,
        cancel: &AtomicBool,
        max_dirs: usize,
        max_projects: usize,
    ) -> Result<ProjectScanResult> {
        let cleaned_roots: Vec<PathBuf> = roots
            .iter()
            .map(|r| display_path(r))
            .filter(|r| r.is_dir() && !is_excluded(r, excluded))
            .collect();
        let mut seen_roots = BTreeSet::new();
        let unique_roots: Vec<PathBuf> = cleaned_roots
            .into_iter()
            .filter(|r| seen_roots.insert(normalize(r)))
            .collect();

        let mut found: Vec<Found> = Vec::new();
        let mut seen_paths = BTreeSet::new();
        let mut dirs_visited = 0usize;
        let mut truncated = false;
        let mut warnings = Vec::new();

        for (root_idx, root) in unique_roots.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(DevcleanError::Scan("project scan cancelled by user".into()));
            }
            progress(ScanProgress {
                phase: "projects".into(),
                current: root_idx,
                total: unique_roots.len(),
                label: format!("正在发现项目：{}", root.display()),
            });

            let walker = WalkDir::new(long_path(root))
                .max_depth(MAX_DEPTH)
                .follow_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    if !entry.file_type().is_dir() {
                        return false;
                    }
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name.starts_with('.') && entry.depth() > 0 {
                        return false;
                    }
                    if SKIP_DIRS.contains(&name.as_str()) {
                        return false;
                    }
                    if entry
                        .metadata()
                        .map(|m| is_reparse_point(&m))
                        .unwrap_or(true)
                    {
                        return false;
                    }
                    !is_excluded(&display_path(entry.path()), excluded)
                });

            for entry in walker {
                if cancel.load(Ordering::Relaxed) {
                    return Err(DevcleanError::Scan("project scan cancelled by user".into()));
                }
                if dirs_visited >= max_dirs {
                    truncated = true;
                    warnings.push(format!(
                        "已达到目录遍历上限 {max_dirs}，结果可能不完整；请在设置中收窄项目根目录"
                    ));
                    break;
                }
                let Ok(entry) = entry else { continue };
                if !entry.file_type().is_dir() {
                    continue;
                }
                dirs_visited += 1;
                let path = display_path(entry.path());
                let (manifests, mut kind) = detect_manifests(&path);
                let is_linked_worktree = parse_worktree_gitfile(&path).is_some();
                if manifests.is_empty() && !is_linked_worktree {
                    continue;
                }
                if manifests.is_empty() && is_linked_worktree {
                    kind = "Git Worktree".into();
                }
                if found.len() >= max_projects {
                    truncated = true;
                    warnings.push(format!("已达到项目数量上限 {max_projects}，结果可能不完整"));
                    break;
                }
                if seen_paths.insert(normalize(&path)) {
                    found.push(Found {
                        path,
                        root: root.clone(),
                        kind,
                        manifests,
                    });
                }
            }
            if truncated {
                break;
            }
        }

        let total = found.len();
        let mut projects = Vec::with_capacity(total);
        for (i, item) in found.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(DevcleanError::Scan("project scan cancelled by user".into()));
            }
            progress(ScanProgress {
                phase: "projects".into(),
                current: i,
                total,
                label: format!("正在分析：{}", item.path.display()),
            });
            projects.push(self.profile(item));
        }
        projects.sort_by(|a, b| {
            b.activity_days
                .unwrap_or(-1)
                .cmp(&a.activity_days.unwrap_or(-1))
        });

        Ok(ProjectScanResult {
            projects,
            roots_scanned: unique_roots.len(),
            dirs_visited,
            truncated,
            warnings,
        })
    }

    fn profile(&self, item: &Found) -> ProjectProfile {
        let path = &item.path;
        let total_size = dir_size(path);
        let rebuildable_size = REBUILDABLE
            .iter()
            .map(|name| dir_size(&path.join(name)))
            .sum::<u64>();

        // Only git repositories need the external `git` calls. Running them
        // for every directory dominated scan time on machines with many repos.
        let worktree_main_repo = parse_worktree_gitfile(path);
        let is_worktree = worktree_main_repo.is_some();
        let is_git_repo = is_worktree || path.join(".git").exists();
        let last_commit = if is_git_repo {
            git_output(path, &["log", "-1", "--format=%ct"])
                .and_then(|s| s.trim().parse::<i64>().ok())
                .and_then(|ts| Utc.timestamp_opt(ts, 0).single())
        } else {
            None
        };
        let has_uncommitted_changes = if is_git_repo {
            git_output(path, &["status", "--porcelain"])
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        } else {
            false
        };
        let worktree_branch = if is_worktree {
            git_output(path, &["rev-parse", "--abbrev-ref", "HEAD"])
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let worktree_merged = match &worktree_main_repo {
            Some(main_repo) if main_repo.is_dir() => is_worktree_merged(path, main_repo),
            _ => false,
        };
        let dir_modified = fs::metadata(long_path(path))
            .and_then(|m| m.modified())
            .ok()
            .map(DateTime::<Utc>::from);

        let latest = match (last_commit, dir_modified) {
            (Some(a), Some(b)) => Some(if a > b { a } else { b }),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let activity_days = latest.map(|t| (Utc::now() - t).num_days());
        let retained = self
            .retained
            .iter()
            .any(|p| normalize(p) == normalize(path));

        let main_repo_missing = worktree_main_repo
            .as_ref()
            .map(|p| !p.is_dir())
            .unwrap_or(false);
        let stale_worktree = is_worktree
            && (main_repo_missing
                || worktree_merged
                || activity_days.map(|d| d >= 14).unwrap_or(false));

        let suggestion = if retained {
            ProjectSuggestion::ExcludedRetained
        } else if has_uncommitted_changes {
            ProjectSuggestion::ExcludedDirty
        } else if !is_git_repo {
            ProjectSuggestion::ExcludedUnversioned
        } else if stale_worktree {
            ProjectSuggestion::OrphanWorktree
        } else if activity_days
            .map(|d| d >= self.threshold_days)
            .unwrap_or(false)
        {
            ProjectSuggestion::ReviewRecommended
        } else {
            ProjectSuggestion::Active
        };

        ProjectProfile {
            path: path.clone(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            kind: item.kind.clone(),
            manifests: item.manifests.clone(),
            is_git_repo,
            is_worktree,
            worktree_main_repo,
            worktree_branch,
            worktree_merged,
            root: item.root.to_string_lossy().to_string(),
            last_commit,
            dir_modified,
            activity_days,
            total_size,
            rebuildable_size,
            has_uncommitted_changes,
            suggestion,
            retained,
        }
    }
}

/// Only direct children of a directory count as its manifests. Nested
/// dependency folders are filtered out by `SKIP_DIRS` before we get here.
fn detect_manifests(dir: &Path) -> (Vec<String>, String) {
    let Ok(entries) = fs::read_dir(long_path(dir)) else {
        return (Vec::new(), "Unknown".into());
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();

    let mut hits = Vec::new();
    let mut kinds = Vec::new();
    for (pattern, kind) in MANIFESTS {
        for name in &names {
            let matched = if let Some(suffix) = pattern.strip_prefix("*.") {
                name.to_ascii_lowercase().ends_with(&format!(".{suffix}"))
            } else {
                name.eq_ignore_ascii_case(pattern)
            };
            if matched && !hits.contains(name) {
                hits.push(name.clone());
                if !kinds.contains(kind) {
                    kinds.push(kind);
                }
            }
        }
    }
    let kind = if kinds.len() > 1 {
        "多语言".into()
    } else {
        kinds.first().copied().unwrap_or("Unknown").to_string()
    };
    (hits, kind)
}

fn is_excluded(path: &Path, excluded: &[PathBuf]) -> bool {
    let candidate = normalize(path);
    excluded.iter().any(|e| {
        let prefix = normalize(e).trim_end_matches('\\').to_string();
        candidate == prefix || candidate.starts_with(&format!("{prefix}\\"))
    })
}

pub fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
        .to_string()
}

fn dir_size(path: &Path) -> u64 {
    if !path.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut files = 0usize;
    for entry in WalkDir::new(long_path(path))
        .follow_links(false)
        .into_iter()
    {
        if files >= MAX_FILES_PER_PROJECT {
            break;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        files += 1;
        if let Ok(meta) = fs::symlink_metadata(long_path(entry.path())) {
            total += meta.len();
        }
    }
    total
}

fn git_output(project: &Path, args: &[&str]) -> Option<String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("git");
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut command = Command::new("git");

    let output = command
        .arg("-C")
        .arg(long_path(project))
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Detect a linked Git worktree by inspecting its `.git` file (which contains
/// `gitdir: <main_repo>/.git/worktrees/<name>`). Returns the resolved main
/// repository root when confirmed, or `None` for normal repos / non-repos.
pub fn parse_worktree_gitfile(project: &Path) -> Option<PathBuf> {
    let dot_git = project.join(".git");
    let meta = fs::symlink_metadata(long_path(&dot_git)).ok()?;
    if !meta.file_type().is_file() || meta.len() > 4096 {
        return None;
    }
    let content = fs::read_to_string(long_path(&dot_git)).ok()?;
    let first_line = content.lines().next()?.trim();
    let raw_gitdir = first_line.strip_prefix("gitdir:")?.trim();
    if raw_gitdir.is_empty() {
        return None;
    }
    let gitdir_path = {
        let p = PathBuf::from(raw_gitdir);
        if p.is_absolute() {
            p
        } else {
            project.join(p)
        }
    };
    // Linked worktree gitdir ends with `.git/worktrees/<name>`.
    let worktrees_dir = gitdir_path.parent()?;
    if !worktrees_dir
        .file_name()?
        .to_string_lossy()
        .eq_ignore_ascii_case("worktrees")
    {
        return None;
    }
    let dot_git_dir = worktrees_dir.parent()?;
    if !dot_git_dir
        .file_name()?
        .to_string_lossy()
        .eq_ignore_ascii_case(".git")
    {
        return None;
    }
    let main_repo = dot_git_dir.parent()?;
    Some(display_path(main_repo))
}

/// True when `worktree`'s HEAD commit is already an ancestor of `main_repo`'s HEAD.
fn is_worktree_merged(worktree: &Path, main_repo: &Path) -> bool {
    let Some(main_head) = git_output(main_repo, &["rev-parse", "HEAD"]) else {
        return false;
    };
    let main_head = main_head.trim();
    if main_head.is_empty() {
        return false;
    }
    git_output(
        worktree,
        &["merge-base", "--is-ancestor", "HEAD", main_head],
    )
    .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn no_cancel() -> AtomicBool {
        AtomicBool::new(false)
    }

    fn noop() -> ProgressFn {
        Arc::new(|_| {})
    }

    fn cfg() -> Config {
        Config {
            data_dir: std::env::temp_dir().join("devclean-projects-test"),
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

    fn touch(path: &Path) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, b"test").unwrap();
    }

    #[test]
    fn rebuildable_directories_are_recognised() {
        assert!(REBUILDABLE.contains(&"node_modules"));
        assert!(REBUILDABLE.contains(&"target"));
    }

    #[test]
    fn discovers_nested_manifest_projects_but_skips_dependency_trees() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path();
        touch(&base.join("app/package.json"));
        touch(&base.join("group/api/Cargo.toml"));
        touch(&base.join("app/node_modules/leftover/package.json"));
        touch(&base.join("notes/readme.txt"));

        let config = cfg();
        let svc = ProjectService::new(&config);
        let result = svc
            .discover(&[base.to_path_buf()], &[], &noop(), &no_cancel())
            .unwrap();
        let names: Vec<&str> = result.projects.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"app"), "found: {names:?}");
        assert!(names.contains(&"api"), "found: {names:?}");
        assert!(
            !names.contains(&"leftover"),
            "dependency tree was walked: {names:?}"
        );
        assert_eq!(result.projects.len(), 2);
    }

    #[test]
    fn kind_and_manifests_are_detected() {
        let root = tempfile::tempdir().unwrap();
        touch(&root.path().join("rusty/Cargo.toml"));
        touch(&root.path().join("dotnet/App.csproj"));
        let config = cfg();
        let svc = ProjectService::new(&config);
        let result = svc
            .discover(&[root.path().to_path_buf()], &[], &noop(), &no_cancel())
            .unwrap();
        let rust = result.projects.iter().find(|p| p.name == "rusty").unwrap();
        assert_eq!(rust.kind, "Rust");
        assert_eq!(rust.manifests, vec!["Cargo.toml"]);
        let dotnet = result.projects.iter().find(|p| p.name == "dotnet").unwrap();
        assert_eq!(dotnet.kind, ".NET");
    }

    #[test]
    fn excluded_prefixes_take_priority() {
        let root = tempfile::tempdir().unwrap();
        let keep = root.path().join("keep");
        let skip = root.path().join("skip");
        touch(&keep.join("package.json"));
        touch(&skip.join("package.json"));
        let config = cfg();
        let svc = ProjectService::new(&config);
        let result = svc
            .discover(
                &[root.path().to_path_buf()],
                std::slice::from_ref(&skip),
                &noop(),
                &no_cancel(),
            )
            .unwrap();
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.projects[0].name, "keep");
    }

    #[test]
    fn duplicate_roots_do_not_duplicate_projects() {
        let root = tempfile::tempdir().unwrap();
        touch(&root.path().join("one/package.json"));
        let config = cfg();
        let svc = ProjectService::new(&config);
        let result = svc
            .discover(
                &[root.path().to_path_buf(), root.path().to_path_buf()],
                &[],
                &noop(),
                &no_cancel(),
            )
            .unwrap();
        assert_eq!(result.projects.len(), 1);
        assert_eq!(result.roots_scanned, 1);
    }

    #[test]
    fn limits_are_reported_instead_of_silently_dropping() {
        let root = tempfile::tempdir().unwrap();
        for i in 0..4 {
            touch(&root.path().join(format!("p{i}/package.json")));
        }
        let config = cfg();
        let svc = ProjectService::new(&config);
        let result = svc
            .discover_with_limits(
                &[root.path().to_path_buf()],
                &[],
                &noop(),
                &no_cancel(),
                10_000,
                2,
            )
            .unwrap();
        assert!(result.truncated);
        assert_eq!(result.projects.len(), 2);
        assert!(!result.warnings.is_empty());
    }

    #[test]
    fn cancellation_stops_discovery() {
        let root = tempfile::tempdir().unwrap();
        touch(&root.path().join("one/package.json"));
        let cancel = AtomicBool::new(true);
        let config = cfg();
        let svc = ProjectService::new(&config);
        let err = svc
            .discover(&[root.path().to_path_buf()], &[], &noop(), &cancel)
            .unwrap_err();
        assert_eq!(err.code(), "SCAN_FAILED");
    }

    #[test]
    fn normalize_is_case_and_separator_insensitive() {
        assert_eq!(
            normalize(Path::new(r"C:\Repos\App")),
            normalize(Path::new("c:/repos/app/"))
        );
    }

    #[test]
    fn detects_linked_worktree_and_protects_dirty_worktrees() {
        let root = tempfile::tempdir().unwrap();
        let main_repo = root.path().join("main-app");
        let wt_clean = root.path().join("wt-clean");
        let wt_dirty = root.path().join("wt-dirty");
        fs::create_dir_all(&main_repo).unwrap();
        touch(&main_repo.join("package.json"));

        // Initialise a real git repo + two linked worktrees (skipped if git is absent).
        if git_output(&main_repo, &["init"]).is_none() {
            return;
        }
        let _ = git_output(&main_repo, &["config", "user.email", "dev@example.com"]);
        let _ = git_output(&main_repo, &["config", "user.name", "Dev"]);
        let _ = git_output(&main_repo, &["add", "."]);
        if git_output(&main_repo, &["commit", "-m", "init"]).is_none() {
            return;
        }
        let _ = git_output(
            &main_repo,
            &[
                "worktree",
                "add",
                "-b",
                "agent/task-1",
                &wt_clean.to_string_lossy(),
            ],
        );
        let _ = git_output(
            &main_repo,
            &[
                "worktree",
                "add",
                "-b",
                "agent/task-2",
                &wt_dirty.to_string_lossy(),
            ],
        );
        // Dirty worktree has an untracked file and must NEVER be flagged as orphan.
        touch(&wt_dirty.join("wip.txt"));

        let expected_main = fs::canonicalize(&main_repo).unwrap_or_else(|_| main_repo.clone());
        let actual_main = parse_worktree_gitfile(&wt_clean)
            .map(|p| fs::canonicalize(&p).unwrap_or(p))
            .map(|p| normalize(&p));
        assert_eq!(actual_main, Some(normalize(&expected_main)));
        assert!(parse_worktree_gitfile(&main_repo).is_none());

        let config = cfg();
        let svc = ProjectService::new(&config);
        let result = svc
            .discover(&[root.path().to_path_buf()], &[], &noop(), &no_cancel())
            .unwrap();

        let clean = result
            .projects
            .iter()
            .find(|p| p.name == "wt-clean")
            .unwrap();
        assert!(clean.is_worktree);
        assert!(clean.worktree_merged);
        assert_eq!(clean.worktree_branch.as_deref(), Some("agent/task-1"));
        assert_eq!(clean.suggestion, ProjectSuggestion::OrphanWorktree);

        let dirty = result
            .projects
            .iter()
            .find(|p| p.name == "wt-dirty")
            .unwrap();
        assert!(dirty.is_worktree);
        assert!(dirty.has_uncommitted_changes);
        assert_eq!(dirty.suggestion, ProjectSuggestion::ExcludedDirty);
    }
}
