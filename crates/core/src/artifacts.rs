//! Rebuildable artifacts inside project directories (node_modules, target,
//! dist, ...). This is usually the largest reclaimable space on a dev machine.
//!
//! Safety rules:
//! - A directory is only considered rebuildable when a matching manifest file
//!   exists in the same project root.
//! - Every candidate is L2 and never selected by default.
//! - Only directory sizes are measured; no file is opened, no identity probe,
//!   which keeps this fast even across hundreds of projects.

use crate::config::Config;
use crate::model::{Candidate, CandidateState, Level, ScanProgress, ScanWarning};
use crate::platform::{display_path, is_reparse_point, long_path};
use crate::rules::is_protected_component;
use crate::scan::normalize;
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;
use walkdir::WalkDir;

pub type ProgressFn = Arc<dyn Fn(ScanProgress) + Send + Sync>;

const MAX_PROJECTS: usize = 300;
const MAX_CANDIDATES: usize = 500;

/// manifest file -> rebuildable directories and the consequence of deleting them.
struct ArtifactKind {
    manifest: &'static str,
    dirs: &'static [&'static str],
    consequence: &'static str,
}

const KINDS: [ArtifactKind; 10] = [
    ArtifactKind {
        manifest: "package.json",
        dirs: &[
            "node_modules", ".next", "dist", "build", ".turbo",
            ".parcel-cache", ".vite", "coverage", ".nuxt", ".output",
            ".svelte-kit", ".angular",
        ],
        consequence: "下次 npm/pnpm/yarn install 需重新下载依赖或重新构建，首次安装与构建明显变慢；项目源码与锁文件不受影响",
    },
    ArtifactKind {
        manifest: "Cargo.toml",
        dirs: &["target"],
        consequence: "下次 cargo build 会全量重新编译，耗时较长；源码与 Cargo.lock 不受影响",
    },
    ArtifactKind {
        manifest: "pom.xml",
        dirs: &["target"],
        consequence: "下次 Maven 构建会全量重新编译；源码不受影响",
    },
    ArtifactKind {
        manifest: "build.gradle",
        dirs: &["build", ".gradle"],
        consequence: "下次 Gradle 构建会全量重新编译并重新生成缓存；源码不受影响",
    },
    ArtifactKind {
        manifest: "build.gradle.kts",
        dirs: &["build", ".gradle"],
        consequence: "下次 Gradle 构建会全量重新编译并重新生成缓存；源码不受影响",
    },
    ArtifactKind {
        manifest: "pyproject.toml",
        dirs: &[
            ".venv", "venv", "__pycache__", ".pytest_cache",
            ".mypy_cache", ".ruff_cache", ".tox", "build", "dist",
        ],
        consequence: "下次运行或测试需重建虚拟环境（uv sync / pip install）或重新生成字节码缓存；源码与依赖清单不受影响",
    },
    ArtifactKind {
        manifest: "requirements.txt",
        dirs: &[".venv", "venv", "__pycache__", ".pytest_cache"],
        consequence: "下次运行需重新创建虚拟环境并 pip install -r requirements.txt；源码不受影响",
    },
    ArtifactKind {
        manifest: "composer.json",
        dirs: &["vendor"],
        consequence: "需重新执行 composer install；若 vendor 内有手工改动会丢失",
    },
    ArtifactKind {
        manifest: "pubspec.yaml",
        dirs: &[".dart_tool", "build"],
        consequence: "需重新执行 pub get 与构建；源码不受影响",
    },
    ArtifactKind {
        manifest: "go.mod",
        dirs: &["vendor"],
        consequence: "需重新执行 go mod vendor；离线构建会受影响",
    },
];

fn dotnet_manifest(project: &Path) -> bool {
    fs::read_dir(long_path(project))
        .ok()
        .map(|entries| {
            entries.flatten().any(|e| {
                matches!(
                    e.path().extension().and_then(|x| x.to_str()),
                    Some("sln") | Some("csproj") | Some("fsproj")
                )
            })
        })
        .unwrap_or(false)
}

fn discover_projects(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut projects = Vec::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(long_path(root)) else {
            continue;
        };
        for entry in entries.flatten() {
            // read_dir on a `\\?\` path returns prefixed children. Store the
            // user-facing form so whitelist matching and the UI stay correct.
            let path = display_path(&entry.path());
            if !path.is_dir() || is_hidden(&path) || is_reparse(&path) {
                continue;
            }
            // Monorepo layouts: descend one more level only for known containers.
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if matches!(name.as_str(), "packages" | "apps" | "modules" | "libs") {
                if let Ok(children) = fs::read_dir(long_path(&path)) {
                    for child in children.flatten() {
                        let sub = display_path(&child.path());
                        if sub.is_dir() && !is_hidden(&sub) && projects.len() < MAX_PROJECTS {
                            projects.push(sub);
                        }
                    }
                }
            } else if projects.len() < MAX_PROJECTS {
                projects.push(path);
            }
        }
    }
    projects
}

fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .map(|n| n.to_string_lossy().starts_with('.'))
        .unwrap_or(false)
}

fn is_reparse(path: &Path) -> bool {
    fs::symlink_metadata(long_path(path))
        .map(|m| is_reparse_point(&m))
        .unwrap_or(false)
}

/// Cheap recursive size: one metadata call per file, no handle opens.
pub fn dir_size(path: &Path, cancel: &AtomicBool) -> u64 {
    let mut total = 0u64;
    for (index, entry) in WalkDir::new(long_path(path))
        .follow_links(false)
        .into_iter()
        .enumerate()
    {
        if index & 0x0FFF == 0 && cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_file() {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            total += meta.len();
        }
    }
    total
}

pub fn scan_artifacts(
    cfg: &Config,
    roots: &[PathBuf],
    excluded: &[PathBuf],
    progress: &ProgressFn,
    cancel: &AtomicBool,
) -> (Vec<Candidate>, Vec<ScanWarning>) {
    let projects = discover_projects(roots);
    let total = projects.len();
    let done = AtomicUsize::new(0);

    let mut raw: Vec<(PathBuf, String, &'static str)> = Vec::new();
    for project in &projects {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let current = done.fetch_add(1, Ordering::Relaxed) + 1;
        progress(ScanProgress {
            phase: "artifacts".into(),
            current,
            total,
            label: project
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        });
        if raw.len() >= MAX_CANDIDATES {
            break;
        }
        let has_dotnet = dotnet_manifest(project);
        for kind in &KINDS {
            if !project.join(kind.manifest).is_file() {
                continue;
            }
            for dir in kind.dirs {
                let path = project.join(dir);
                if path.is_dir() && !is_reparse(&path) {
                    raw.push((path, kind.manifest.to_string(), kind.consequence));
                }
            }
        }
        if has_dotnet {
            for dir in ["bin", "obj"] {
                let path = project.join(dir);
                if path.is_dir() && !is_reparse(&path) {
                    raw.push((
                        path,
                        "dotnet".into(),
                        "下次 dotnet build 会重新编译并还原包；源码不受影响",
                    ));
                }
            }
        }
    }

    let measured: Vec<(PathBuf, String, &'static str, u64)> = raw
        .par_iter()
        .map(|(path, manifest, consequence)| {
            let size = if cancel.load(Ordering::Relaxed) {
                0
            } else {
                dir_size(path, cancel)
            };
            (path.clone(), manifest.clone(), *consequence, size)
        })
        .collect();

    let mut candidates = Vec::new();
    for (path, manifest, consequence, size) in measured {
        if size == 0 {
            continue;
        }
        let lower = normalize(&path);
        if excluded.iter().any(|p| lower.starts_with(&normalize(p)))
            || lower.starts_with(&normalize(&cfg.data_dir))
        {
            continue;
        }
        if path
            .components()
            .any(|c| is_protected_component(&c.as_os_str().to_string_lossy()))
        {
            continue;
        }
        let dir_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let project_name = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();

        candidates.push(Candidate {
            id: Uuid::new_v4().to_string(),
            path: path.clone(),
            rule_id: format!("artifacts.{dir_name}"),
            tool: format!("项目 · {project_name}"),
            level: Level::L2,
            reason: format!("检测到 {manifest}，{dir_name} 为可重建产物"),
            rebuild_hint: consequence.into(),
            size_logical: size,
            size_physical: size,
            file_count: 0,
            modified: None,
            state: CandidateState::Candidate,
            blocked_reason: None,
        });
    }

    candidates.sort_by(|a, b| b.size_physical.cmp(&a.size_physical));
    candidates.truncate(MAX_CANDIDATES);

    let mut warnings = Vec::new();
    if !candidates.is_empty() {
        warnings.push(ScanWarning {
            code: "ARTIFACT_ESTIMATE".into(),
            tool: "项目产物".into(),
            message:
                "项目内产物仅按目录大小累加，未做跨目录硬链接去重，预计释放为上限估计；这些项目需重新 install / build"
                    .into(),
        });
    }
    (candidates, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn config_at(dir: &Path) -> Config {
        Config {
            data_dir: dir.join("appdata"),
            log_level: "info".into(),
            log_json: true,
            update_url: None,
            update_pubkey: None,
            telemetry_enabled: false,
            telemetry_url: None,
            allow_permanent_delete: false,
            quarantine_retention_days: 90,
        }
    }

    #[test]
    fn only_projects_with_manifest_produce_candidates() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repos");
        fs::create_dir_all(root.join("with-manifest").join("node_modules")).unwrap();
        fs::write(root.join("with-manifest").join("package.json"), b"{}").unwrap();
        let mut f =
            fs::File::create(root.join("with-manifest").join("node_modules").join("a.js")).unwrap();
        f.write_all(b"console.log(1)").unwrap();
        drop(f);
        fs::create_dir_all(root.join("no-manifest").join("node_modules")).unwrap();

        let cfg = config_at(tmp.path());
        let progress: ProgressFn = Arc::new(|_| {});
        let cancel = AtomicBool::new(false);
        let (candidates, _) = scan_artifacts(&cfg, &[root], &[], &progress, &cancel);
        assert_eq!(candidates.len(), 1, "a manifest is required");
        assert_eq!(candidates[0].level, Level::L2);
        assert!(candidates[0].size_physical > 0);
        assert!(candidates[0].rebuild_hint.contains("install"));
    }
}
