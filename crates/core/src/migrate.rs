//! Lossless Migration Engine for developer & AI heavy assets.
//!
//! Moves multi-gigabyte caches, local model weights, package stores and SDKs
//! off the system drive (C:) to a secondary drive without deleting a single
//! byte of data, then links the original path transparently via an NTFS
//! Directory Junction (`mklink /J`).
//!
//! Safety guarantees:
//! - Never kills running processes; blocks migration if locking processes exist.
//! - Verifies target drive has enough free space (source size + safety buffer).
//! - Persists a SHA-256 verified manifest before mutating the filesystem.
//! - Transactional switchover: copies first, stages original path, creates and
//!   verifies the junction, and only removes staging after verification.
//! - Full one-click rollback restores the directory back to its original drive.

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::platform;
use chrono::Utc;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

const MIGRATE_FOLDER_NAME: &str = "DevClean-Migrated";
const DEFAULT_SPACE_BUFFER_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub type MigrateProgressFn = Arc<dyn Fn(MigrationProgress) + Send + Sync>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub letter: String,
    pub root: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub used_percent: f64,
    pub is_system: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationCategory {
    AiModels,
    PackageStore,
    SdkAndIde,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationStatus {
    Ready,
    Migrated,
    Locked,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationAsset {
    pub id: String,
    pub name: String,
    pub category: MigrationCategory,
    pub description: String,
    pub source_path: String,
    pub display_path: String,
    pub env_hint: Option<String>,
    pub size_bytes: u64,
    pub file_count: u64,
    pub status: MigrationStatus,
    pub is_junction: bool,
    pub target_path: Option<String>,
    pub locking_processes: Vec<String>,
    pub migration_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationManifest {
    pub id: String,
    pub asset_id: String,
    pub asset_name: String,
    pub source_path: String,
    pub target_path: String,
    pub bytes_migrated: u64,
    pub files_migrated: u64,
    pub created_at: String,
    pub state: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationProgress {
    pub asset_id: String,
    pub phase: String,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current_item: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationOverview {
    pub drives: Vec<DriveInfo>,
    pub assets: Vec<MigrationAsset>,
    pub total_migratable_bytes: u64,
    pub total_migrated_bytes: u64,
    pub recommended_target_drive: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationHealthStatus {
    Healthy,
    TargetOffline,
    LinkMissing,
    LinkReplaced,
    TargetMismatch,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationHealthEntry {
    pub migration_id: String,
    pub asset_id: String,
    pub asset_name: String,
    pub source_path: String,
    pub target_path: String,
    pub bytes_migrated: u64,
    pub status: MigrationHealthStatus,
    pub can_auto_repair: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MigrationHealthReport {
    pub total_active: usize,
    pub healthy_count: usize,
    pub issue_count: usize,
    pub entries: Vec<MigrationHealthEntry>,
}

struct KnownAssetSpec {
    id: &'static str,
    name: &'static str,
    category: MigrationCategory,
    description: &'static str,
    pattern: &'static str,
    env_hint: Option<&'static str>,
    process_names: &'static [&'static str],
}

#[cfg(windows)]
static KNOWN_ASSETS: &[KnownAssetSpec] = &[
    // --- AI Models & Frameworks ---
    KnownAssetSpec {
        id: "hf_cache",
        name: "HuggingFace 模型与数据集缓存",
        category: MigrationCategory::AiModels,
        description: "Transformers / Diffusers 下载的本地权重与分片缓存",
        pattern: "%USERPROFILE%\\.cache\\huggingface",
        env_hint: Some("HF_HOME"),
        process_names: &["python.exe", "pythonw.exe", "ollama.exe"],
    },
    KnownAssetSpec {
        id: "ollama_models",
        name: "Ollama 本地大模型仓库",
        category: MigrationCategory::AiModels,
        description: "Ollama 拉取的 GGUF / blobs 模型文件，通常占 20–150 GB",
        pattern: "%USERPROFILE%\\.ollama\\models",
        env_hint: Some("OLLAMA_MODELS"),
        process_names: &["ollama.exe", "ollama app.exe"],
    },
    KnownAssetSpec {
        id: "modelscope_cache",
        name: "ModelScope 魔搭模型缓存",
        category: MigrationCategory::AiModels,
        description: "魔搭社区本地下载的模型权重与配置",
        pattern: "%USERPROFILE%\\.cache\\modelscope",
        env_hint: Some("MODELSCOPE_CACHE"),
        process_names: &["python.exe", "pythonw.exe"],
    },
    KnownAssetSpec {
        id: "lmstudio_models",
        name: "LM Studio 本地模型库",
        category: MigrationCategory::AiModels,
        description: "LM Studio 下载的量化模型权重目录",
        pattern: "%USERPROFILE%\\.cache\\lm-studio\\models",
        env_hint: None,
        process_names: &["LM Studio.exe"],
    },
    KnownAssetSpec {
        id: "torch_cache",
        name: "PyTorch / Hub 预训练缓存",
        category: MigrationCategory::AiModels,
        description: "PyTorch Hub 与预训练 checkpoint 缓存",
        pattern: "%USERPROFILE%\\.cache\\torch",
        env_hint: Some("TORCH_HOME"),
        process_names: &["python.exe", "pythonw.exe"],
    },
    // --- Package Manager Stores ---
    KnownAssetSpec {
        id: "pnpm_store",
        name: "pnpm 全局内容寻址仓库",
        category: MigrationCategory::PackageStore,
        description: "pnpm 硬链接全局 store，搬家后不影响跨盘硬链接策略提示",
        pattern: "%LOCALAPPDATA%\\pnpm\\store",
        env_hint: Some("PNPM_HOME"),
        process_names: &["node.exe", "pnpm.exe"],
    },
    KnownAssetSpec {
        id: "cargo_home",
        name: "Cargo 依赖与注册表缓存",
        category: MigrationCategory::PackageStore,
        description: "Rust crate 源码与索引缓存（~/.cargo）",
        pattern: "%USERPROFILE%\\.cargo",
        env_hint: Some("CARGO_HOME"),
        process_names: &["cargo.exe", "rustc.exe", "rust-analyzer.exe"],
    },
    KnownAssetSpec {
        id: "rustup_home",
        name: "Rustup 工具链仓库",
        category: MigrationCategory::PackageStore,
        description: "多版本 Rust toolchain 与文档组件（~/.rustup）",
        pattern: "%USERPROFILE%\\.rustup",
        env_hint: Some("RUSTUP_HOME"),
        process_names: &["cargo.exe", "rustc.exe", "rustup.exe", "rust-analyzer.exe"],
    },
    KnownAssetSpec {
        id: "uv_cache",
        name: "uv Python 极速包缓存",
        category: MigrationCategory::PackageStore,
        description: "uv 下载的 wheel 与解压归档缓存",
        pattern: "%LOCALAPPDATA%\\uv\\cache",
        env_hint: Some("UV_CACHE_DIR"),
        process_names: &["uv.exe", "python.exe"],
    },
    KnownAssetSpec {
        id: "gradle_home",
        name: "Gradle 全局依赖缓存",
        category: MigrationCategory::PackageStore,
        description: "Java / Android Gradle 依赖包与 wrapper 发行版",
        pattern: "%USERPROFILE%\\.gradle",
        env_hint: Some("GRADLE_USER_HOME"),
        process_names: &["java.exe", "javaw.exe", "gradle.exe"],
    },
    KnownAssetSpec {
        id: "maven_repo",
        name: "Maven 本地仓库 (.m2)",
        category: MigrationCategory::PackageStore,
        description: "Maven 下载的 JAR 依赖仓库",
        pattern: "%USERPROFILE%\\.m2\\repository",
        env_hint: None,
        process_names: &["java.exe", "javaw.exe"],
    },
    KnownAssetSpec {
        id: "nuget_packages",
        name: "NuGet 全局包缓存",
        category: MigrationCategory::PackageStore,
        description: ".NET / C# 全局 NuGet 包目录",
        pattern: "%USERPROFILE%\\.nuget\\packages",
        env_hint: Some("NUGET_PACKAGES"),
        process_names: &["dotnet.exe", "devenv.exe"],
    },
    KnownAssetSpec {
        id: "go_mod_cache",
        name: "Go Module 全局缓存",
        category: MigrationCategory::PackageStore,
        description: "Go 模块下载缓存（~/go/pkg/mod）",
        pattern: "%USERPROFILE%\\go\\pkg\\mod",
        env_hint: Some("GOMODCACHE"),
        process_names: &["go.exe", "gopls.exe"],
    },
    KnownAssetSpec {
        id: "conda_pkgs",
        name: "Conda / Mamba 包缓存",
        category: MigrationCategory::PackageStore,
        description: "Conda 解压与归档包缓存目录",
        pattern: "%USERPROFILE%\\.conda\\pkgs",
        env_hint: Some("CONDA_PKGS_DIRS"),
        process_names: &["python.exe", "conda.exe"],
    },
    // --- Heavy SDKs & IDE Workspaces ---
    KnownAssetSpec {
        id: "android_sdk",
        name: "Android SDK 与模拟器镜像",
        category: MigrationCategory::SdkAndIde,
        description: "Android SDK、NDK 与系统镜像，常占 15–60 GB",
        pattern: "%LOCALAPPDATA%\\Android\\Sdk",
        env_hint: Some("ANDROID_HOME"),
        process_names: &["studio64.exe", "adb.exe", "qemu-system-x86_64.exe"],
    },
    KnownAssetSpec {
        id: "vscode_workspace",
        name: "VS Code 工作区存储",
        category: MigrationCategory::SdkAndIde,
        description: "VS Code 历史项目索引与插件工作区状态",
        pattern: "%APPDATA%\\Code\\User\\workspaceStorage",
        env_hint: None,
        process_names: &["Code.exe"],
    },
    KnownAssetSpec {
        id: "cursor_workspace",
        name: "Cursor AI 工作区存储",
        category: MigrationCategory::SdkAndIde,
        description: "Cursor 项目索引、AI 补全缓存与工作区状态",
        pattern: "%APPDATA%\\Cursor\\User\\workspaceStorage",
        env_hint: None,
        process_names: &["Cursor.exe"],
    },
];

#[cfg(target_os = "macos")]
static KNOWN_ASSETS: &[KnownAssetSpec] = &[
    KnownAssetSpec {
        id: "hf_cache",
        name: "HuggingFace 模型与数据集缓存",
        category: MigrationCategory::AiModels,
        description: "Transformers / Diffusers 下载的本地权重与分片缓存",
        pattern: "~/.cache/huggingface",
        env_hint: Some("HF_HOME"),
        process_names: &["python3", "python", "ollama"],
    },
    KnownAssetSpec {
        id: "ollama_models",
        name: "Ollama 本地大模型仓库",
        category: MigrationCategory::AiModels,
        description: "Ollama 拉取的 GGUF / blobs 模型文件，通常占 20–150 GB",
        pattern: "~/.ollama/models",
        env_hint: Some("OLLAMA_MODELS"),
        process_names: &["ollama", "Ollama"],
    },
    KnownAssetSpec {
        id: "modelscope_cache",
        name: "ModelScope 魔搭模型缓存",
        category: MigrationCategory::AiModels,
        description: "魔搭社区本地下载的模型权重与配置",
        pattern: "~/.cache/modelscope",
        env_hint: Some("MODELSCOPE_CACHE"),
        process_names: &["python3", "python"],
    },
    KnownAssetSpec {
        id: "lmstudio_models",
        name: "LM Studio 本地模型库",
        category: MigrationCategory::AiModels,
        description: "LM Studio 下载的量化模型权重目录",
        pattern: "~/.cache/lm-studio/models",
        env_hint: None,
        process_names: &["LM Studio"],
    },
    KnownAssetSpec {
        id: "torch_cache",
        name: "PyTorch / Hub 预训练缓存",
        category: MigrationCategory::AiModels,
        description: "PyTorch Hub 与预训练 checkpoint 缓存",
        pattern: "~/.cache/torch",
        env_hint: Some("TORCH_HOME"),
        process_names: &["python3", "python"],
    },
    KnownAssetSpec {
        id: "xcode_derived",
        name: "Xcode DerivedData 编译产物",
        category: MigrationCategory::SdkAndIde,
        description: "Xcode 索引与中间构建产物，常占 20–80 GB",
        pattern: "~/Library/Developer/Xcode/DerivedData",
        env_hint: None,
        process_names: &["Xcode", "xcodebuild"],
    },
    KnownAssetSpec {
        id: "xcode_simulators",
        name: "iOS CoreSimulator 模拟器设备",
        category: MigrationCategory::SdkAndIde,
        description: "iOS / watchOS 模拟器镜像与运行数据",
        pattern: "~/Library/Developer/CoreSimulator/Devices",
        env_hint: None,
        process_names: &["Simulator", "Xcode"],
    },
    KnownAssetSpec {
        id: "pnpm_store",
        name: "pnpm 全局内容寻址仓库",
        category: MigrationCategory::PackageStore,
        description: "pnpm 全局 store（macOS Library/pnpm/store）",
        pattern: "~/Library/pnpm/store",
        env_hint: Some("PNPM_HOME"),
        process_names: &["node", "pnpm"],
    },
    KnownAssetSpec {
        id: "cargo_home",
        name: "Cargo 依赖与注册表缓存",
        category: MigrationCategory::PackageStore,
        description: "Rust crate 源码与索引缓存（~/.cargo）",
        pattern: "~/.cargo",
        env_hint: Some("CARGO_HOME"),
        process_names: &["cargo", "rustc", "rust-analyzer"],
    },
    KnownAssetSpec {
        id: "rustup_home",
        name: "Rustup 工具链仓库",
        category: MigrationCategory::PackageStore,
        description: "多版本 Rust toolchain 与文档组件（~/.rustup）",
        pattern: "~/.rustup",
        env_hint: Some("RUSTUP_HOME"),
        process_names: &["cargo", "rustc", "rustup", "rust-analyzer"],
    },
    KnownAssetSpec {
        id: "uv_cache",
        name: "uv Python 极速包缓存",
        category: MigrationCategory::PackageStore,
        description: "uv 下载的 wheel 与解压归档缓存",
        pattern: "~/Library/Caches/uv",
        env_hint: Some("UV_CACHE_DIR"),
        process_names: &["uv", "python3"],
    },
    KnownAssetSpec {
        id: "gradle_home",
        name: "Gradle 全局依赖缓存",
        category: MigrationCategory::PackageStore,
        description: "Java / Android Gradle 依赖包与 wrapper 发行版",
        pattern: "~/.gradle",
        env_hint: Some("GRADLE_USER_HOME"),
        process_names: &["java", "gradle"],
    },
    KnownAssetSpec {
        id: "android_sdk",
        name: "Android SDK 与模拟器镜像",
        category: MigrationCategory::SdkAndIde,
        description: "Android SDK、NDK 与系统镜像",
        pattern: "~/Library/Android/sdk",
        env_hint: Some("ANDROID_HOME"),
        process_names: &["studio", "adb"],
    },
    KnownAssetSpec {
        id: "vscode_workspace",
        name: "VS Code 工作区存储",
        category: MigrationCategory::SdkAndIde,
        description: "VS Code 历史项目索引与插件工作区状态",
        pattern: "~/Library/Application Support/Code/User/workspaceStorage",
        env_hint: None,
        process_names: &["Code", "Electron"],
    },
    KnownAssetSpec {
        id: "cursor_workspace",
        name: "Cursor AI 工作区存储",
        category: MigrationCategory::SdkAndIde,
        description: "Cursor 项目索引与工作区状态",
        pattern: "~/Library/Application Support/Cursor/User/workspaceStorage",
        env_hint: None,
        process_names: &["Cursor"],
    },
];

#[cfg(all(not(windows), not(target_os = "macos")))]
static KNOWN_ASSETS: &[KnownAssetSpec] = &[
    KnownAssetSpec {
        id: "hf_cache",
        name: "HuggingFace 模型与数据集缓存",
        category: MigrationCategory::AiModels,
        description: "Transformers / Diffusers 下载的本地权重与分片缓存",
        pattern: "~/.cache/huggingface",
        env_hint: Some("HF_HOME"),
        process_names: &["python3", "python", "ollama"],
    },
    KnownAssetSpec {
        id: "ollama_models",
        name: "Ollama 本地大模型仓库",
        category: MigrationCategory::AiModels,
        description: "Ollama 拉取的 GGUF / blobs 模型文件",
        pattern: "~/.ollama/models",
        env_hint: Some("OLLAMA_MODELS"),
        process_names: &["ollama"],
    },
    KnownAssetSpec {
        id: "modelscope_cache",
        name: "ModelScope 魔搭模型缓存",
        category: MigrationCategory::AiModels,
        description: "魔搭社区本地下载的模型权重与配置",
        pattern: "~/.cache/modelscope",
        env_hint: Some("MODELSCOPE_CACHE"),
        process_names: &["python3", "python"],
    },
    KnownAssetSpec {
        id: "torch_cache",
        name: "PyTorch / Hub 预训练缓存",
        category: MigrationCategory::AiModels,
        description: "PyTorch Hub 与预训练 checkpoint 缓存",
        pattern: "~/.cache/torch",
        env_hint: Some("TORCH_HOME"),
        process_names: &["python3", "python"],
    },
    KnownAssetSpec {
        id: "pnpm_store",
        name: "pnpm 全局内容寻址仓库",
        category: MigrationCategory::PackageStore,
        description: "pnpm 全局 store（~/.local/share/pnpm/store）",
        pattern: "~/.local/share/pnpm/store",
        env_hint: Some("PNPM_HOME"),
        process_names: &["node", "pnpm"],
    },
    KnownAssetSpec {
        id: "cargo_home",
        name: "Cargo 依赖与注册表缓存",
        category: MigrationCategory::PackageStore,
        description: "Rust crate 源码与索引缓存（~/.cargo）",
        pattern: "~/.cargo",
        env_hint: Some("CARGO_HOME"),
        process_names: &["cargo", "rustc", "rust-analyzer"],
    },
    KnownAssetSpec {
        id: "rustup_home",
        name: "Rustup 工具链仓库",
        category: MigrationCategory::PackageStore,
        description: "多版本 Rust toolchain 与文档组件（~/.rustup）",
        pattern: "~/.rustup",
        env_hint: Some("RUSTUP_HOME"),
        process_names: &["cargo", "rustc", "rustup", "rust-analyzer"],
    },
    KnownAssetSpec {
        id: "uv_cache",
        name: "uv Python 极速包缓存",
        category: MigrationCategory::PackageStore,
        description: "uv 下载的 wheel 与解压归档缓存",
        pattern: "~/.cache/uv",
        env_hint: Some("UV_CACHE_DIR"),
        process_names: &["uv", "python3"],
    },
    KnownAssetSpec {
        id: "gradle_home",
        name: "Gradle 全局依赖缓存",
        category: MigrationCategory::PackageStore,
        description: "Java / Android Gradle 依赖包",
        pattern: "~/.gradle",
        env_hint: Some("GRADLE_USER_HOME"),
        process_names: &["java", "gradle"],
    },
    KnownAssetSpec {
        id: "android_sdk",
        name: "Android SDK 与模拟器镜像",
        category: MigrationCategory::SdkAndIde,
        description: "Android SDK、NDK 与系统镜像",
        pattern: "~/Android/Sdk",
        env_hint: Some("ANDROID_HOME"),
        process_names: &["studio.sh", "adb"],
    },
    KnownAssetSpec {
        id: "vscode_workspace",
        name: "VS Code 工作区存储",
        category: MigrationCategory::SdkAndIde,
        description: "VS Code 历史项目索引与插件工作区状态",
        pattern: "~/.config/Code/User/workspaceStorage",
        env_hint: None,
        process_names: &["code"],
    },
    KnownAssetSpec {
        id: "cursor_workspace",
        name: "Cursor AI 工作区存储",
        category: MigrationCategory::SdkAndIde,
        description: "Cursor 项目索引与工作区状态",
        pattern: "~/.config/Cursor/User/workspaceStorage",
        env_hint: None,
        process_names: &["cursor"],
    },
];

/// Enumerate fixed local drives and their real free/total space.
pub fn list_drives() -> Vec<DriveInfo> {
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};

        const DRIVE_FIXED: u32 = 3;
        let system_drive = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".to_string())
            .to_ascii_uppercase();

        let mut drives = Vec::new();
        for ch in b'A'..=b'Z' {
            let letter = format!("{}:", ch as char);
            let root = format!("{}\\", letter);
            let wide: Vec<u16> = OsStr::new(&root)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            let drive_type = unsafe { GetDriveTypeW(wide.as_ptr()) };
            if drive_type != DRIVE_FIXED {
                continue;
            }

            let mut free_avail: u64 = 0;
            let mut total_bytes: u64 = 0;
            let mut total_free: u64 = 0;
            let ok = unsafe {
                GetDiskFreeSpaceExW(
                    wide.as_ptr(),
                    &mut free_avail,
                    &mut total_bytes,
                    &mut total_free,
                )
            };
            if ok == 0 || total_bytes == 0 {
                continue;
            }

            let used_bytes = total_bytes.saturating_sub(free_avail);
            let used_percent = ((used_bytes as f64 / total_bytes as f64) * 1000.0).round() / 10.0;
            drives.push(DriveInfo {
                is_system: letter == system_drive,
                letter,
                root,
                total_bytes,
                free_bytes: free_avail,
                used_bytes,
                used_percent,
            });
        }
        drives
    }
    #[cfg(not(windows))]
    {
        let Ok(out) = std::process::Command::new("df").args(["-Pk"]).output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        parse_df_pk_output(
            &String::from_utf8_lossy(&out.stdout),
            cfg!(target_os = "macos"),
        )
    }
}

/// Parse POSIX `df -Pk` output into `DriveInfo` entries. Separated so it is
/// unit-testable on every OS (including Windows CI).
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn parse_df_pk_output(text: &str, is_macos: bool) -> Vec<DriveInfo> {
    let mut drives = Vec::new();
    let mut seen_mounts = HashSet::new();

    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        let fs_name = cols[0];
        if !fs_name.starts_with('/') {
            continue;
        }
        let Ok(total_kb) = cols[1].parse::<u64>() else {
            continue;
        };
        let Ok(avail_kb) = cols[3].parse::<u64>() else {
            continue;
        };
        if total_kb == 0 {
            continue;
        }
        let mount = cols[5..].join(" ");
        let is_system = mount == "/";
        let is_external = if is_macos {
            mount.starts_with("/Volumes/")
        } else {
            mount.starts_with("/mnt/") || mount.starts_with("/media/") || mount.starts_with("/data")
        };
        if !is_system && !is_external {
            continue;
        }
        if !seen_mounts.insert(mount.clone()) {
            continue;
        }
        let total_bytes = total_kb.saturating_mul(1024);
        let free_bytes = avail_kb.saturating_mul(1024);
        let used_bytes = total_bytes.saturating_sub(free_bytes);
        let used_percent = ((used_bytes as f64 / total_bytes as f64) * 1000.0).round() / 10.0;
        let label = if is_system {
            "/".to_string()
        } else {
            mount.clone()
        };
        drives.push(DriveInfo {
            letter: label,
            root: mount,
            total_bytes,
            free_bytes,
            used_bytes,
            used_percent,
            is_system,
        });
    }
    drives
}

/// Snapshot all currently running process image names (lowercase) in a single
/// OS call instead of spawning `tasklist` per asset.
fn snapshot_running_processes() -> HashSet<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let Ok(out) = std::process::Command::new("tasklist")
            .args(["/FO", "CSV", "/NH"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        else {
            return HashSet::new();
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let mut set = HashSet::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix('"') {
                if let Some(end) = rest.find('"') {
                    set.insert(rest[..end].to_ascii_lowercase());
                }
            }
        }
        set
    }
    #[cfg(not(windows))]
    {
        let Ok(out) = std::process::Command::new("ps")
            .args(["-A", "-o", "comm="])
            .output()
        else {
            return HashSet::new();
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let mut set = HashSet::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(base) = Path::new(trimmed).file_name().and_then(|n| n.to_str()) {
                set.insert(base.to_ascii_lowercase());
            } else {
                set.insert(trimmed.to_ascii_lowercase());
            }
        }
        set
    }
}

/// Scan all known developer & AI heavy assets and combine with real drive stats.
pub fn scan_migration_overview(cfg: &Config) -> MigrationOverview {
    let drives = list_drives();
    let manifests = load_manifests(cfg);
    let active_by_asset: HashMap<String, MigrationManifest> = manifests
        .into_iter()
        .filter(|m| m.state == "Migrated")
        .map(|m| (m.asset_id.clone(), m))
        .collect();
    let running_procs = snapshot_running_processes();

    let mut assets: Vec<MigrationAsset> = KNOWN_ASSETS
        .par_iter()
        .filter_map(|spec| {
            let source = platform::expand_pattern(spec.pattern)?;
            let meta = fs::symlink_metadata(&source).ok()?;
            let is_junction = platform::is_reparse_point(&meta);

            let target_path = if is_junction {
                fs::read_link(&source)
                    .ok()
                    .map(|p| platform::display_path(&p).to_string_lossy().into_owned())
            } else {
                None
            };

            let measure_target = if is_junction {
                target_path
                    .as_deref()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| source.clone())
            } else {
                source.clone()
            };

            let (size_bytes, file_count) = measure_dir(&measure_target);
            if size_bytes == 0 && !is_junction {
                return None;
            }

            let locking_processes: Vec<String> = spec
                .process_names
                .iter()
                .filter(|name| running_procs.contains(&name.to_ascii_lowercase()))
                .map(|s| (*s).to_string())
                .collect();

            let status = if is_junction {
                MigrationStatus::Migrated
            } else if !locking_processes.is_empty() {
                MigrationStatus::Locked
            } else {
                MigrationStatus::Ready
            };

            let migration_id = active_by_asset.get(spec.id).map(|m| m.id.clone());

            Some(MigrationAsset {
                id: spec.id.to_string(),
                name: spec.name.to_string(),
                category: spec.category,
                description: spec.description.to_string(),
                source_path: source.to_string_lossy().into_owned(),
                display_path: spec.pattern.to_string(),
                env_hint: spec.env_hint.map(|s| s.to_string()),
                size_bytes,
                file_count,
                status,
                is_junction,
                target_path,
                locking_processes,
                migration_id,
            })
        })
        .collect();

    let mut total_migratable_bytes: u64 = 0;
    let mut total_migrated_bytes: u64 = 0;
    for a in &assets {
        if a.status == MigrationStatus::Migrated {
            total_migrated_bytes = total_migrated_bytes.saturating_add(a.size_bytes);
        } else {
            total_migratable_bytes = total_migratable_bytes.saturating_add(a.size_bytes);
        }
    }

    // Largest first so the biggest pain points surface immediately.
    assets.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));

    let recommended_target_drive = drives
        .iter()
        .filter(|d| !d.is_system)
        .max_by_key(|d| d.free_bytes)
        .map(|d| d.letter.clone());

    let overview = MigrationOverview {
        drives,
        assets,
        total_migratable_bytes,
        total_migrated_bytes,
        recommended_target_drive,
    };
    save_cached_overview(cfg, &overview);
    overview
}

/// Fast startup read (<1ms): loads the last persisted migration snapshot while
/// refreshing real-time fixed drive capacities so C:/D: bars are always live.
pub fn load_cached_migration_overview(cfg: &Config) -> Option<MigrationOverview> {
    let path = cfg.data_dir.join("migration-cache.json");
    let text = fs::read_to_string(path).ok()?;
    let mut overview: MigrationOverview = serde_json::from_str(&text).ok()?;
    let live_drives = list_drives();
    if !live_drives.is_empty() {
        overview.recommended_target_drive = live_drives
            .iter()
            .filter(|d| !d.is_system)
            .max_by_key(|d| d.free_bytes)
            .map(|d| d.letter.clone());
        overview.drives = live_drives;
    }
    Some(overview)
}

fn save_cached_overview(cfg: &Config, overview: &MigrationOverview) {
    let path = cfg.data_dir.join("migration-cache.json");
    if let Ok(json) = serde_json::to_string(overview) {
        let _ = fs::create_dir_all(&cfg.data_dir);
        let _ = fs::write(path, json);
    }
}

/// Migrate a known asset by id to `target_drive` (e.g. `"D:"` or `"D:\\"`).
pub fn migrate_asset(
    cfg: &Config,
    asset_id: &str,
    target_drive: &str,
    progress: Option<MigrateProgressFn>,
) -> Result<MigrationManifest> {
    let spec = KNOWN_ASSETS
        .iter()
        .find(|s| s.id == asset_id)
        .ok_or_else(|| DevcleanError::Migration(format!("未知资产 ID: {asset_id}")))?;

    let source = platform::expand_pattern(spec.pattern)
        .ok_or_else(|| DevcleanError::Migration(format!("无法解析路径: {}", spec.pattern)))?;

    let locking: Vec<String> = spec
        .process_names
        .iter()
        .filter(|name| platform::process_running(name))
        .map(|s| (*s).to_string())
        .collect();
    if !locking.is_empty() {
        return Err(DevcleanError::UnsafeOperation(format!(
            "检测到正在运行的关联进程 ({})，请先退出后再执行无损搬家",
            locking.join(", ")
        )));
    }

    let drive_letter = normalize_drive_letter(target_drive)?;
    let target_root = if cfg!(windows) {
        PathBuf::from(format!("{drive_letter}\\{MIGRATE_FOLDER_NAME}"))
    } else {
        PathBuf::from(&drive_letter).join(MIGRATE_FOLDER_NAME)
    };
    let target = target_root.join(asset_id);

    // Check target drive free space.
    let drives = list_drives();
    let target_drive_info = drives
        .iter()
        .find(|d| d.letter.eq_ignore_ascii_case(&drive_letter))
        .ok_or_else(|| DevcleanError::Migration(format!("目标磁盘 {drive_letter} 不可用")))?;

    if let Some(src_drive) = drive_prefix(&source) {
        if src_drive.eq_ignore_ascii_case(&drive_letter) {
            return Err(DevcleanError::UnsafeOperation(format!(
                "源目录已在 {drive_letter} 盘，请选择其他目标磁盘"
            )));
        }
    }

    let (size_bytes, file_count) = measure_dir(&source);
    let required = size_bytes.saturating_add(DEFAULT_SPACE_BUFFER_BYTES);
    if target_drive_info.free_bytes < required {
        return Err(DevcleanError::UnsafeOperation(format!(
            "目标磁盘 {drive_letter} 剩余空间不足（需要至少 {:.1} GB，当前可用 {:.1} GB）",
            required as f64 / 1024.0 / 1024.0 / 1024.0,
            target_drive_info.free_bytes as f64 / 1024.0 / 1024.0 / 1024.0,
        )));
    }

    execute_transactional_migration(
        cfg, spec.id, spec.name, &source, &target, size_bytes, file_count, progress,
    )
}

/// Pro Deep Governance: losslessly migrate ANY user-specified non-system
/// directory (e.g. ComfyUI, WeChat Files, custom model folders) via NTFS
/// Junction / POSIX symlink with full safety guards.
pub fn migrate_custom_dir(
    cfg: &Config,
    source_dir: &Path,
    target_drive: &str,
    progress: Option<MigrateProgressFn>,
) -> Result<MigrationManifest> {
    if !source_dir.is_absolute() || !source_dir.is_dir() {
        return Err(DevcleanError::Migration(
            "自定义源路径必须是存在的绝对目录路径".into(),
        ));
    }
    if is_forbidden_custom_source(source_dir) {
        return Err(DevcleanError::UnsafeOperation(
            "安全拦截：禁止对系统根目录、Windows/Program Files 或 L3 硬保护目录执行搬家".into(),
        ));
    }

    let drive_letter = normalize_drive_letter(target_drive)?;
    if let Some(src_drive) = drive_prefix(source_dir) {
        if src_drive.eq_ignore_ascii_case(&drive_letter) {
            return Err(DevcleanError::UnsafeOperation(format!(
                "源目录已在 {drive_letter} 盘，请选择其他目标磁盘"
            )));
        }
    }

    let folder_name = source_dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("custom");
    let sanitized: String = folder_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let short_tag = &Uuid::new_v4().to_string()[..6];
    let asset_id = format!("custom_{sanitized}_{short_tag}");

    let target_root = if cfg!(windows) {
        PathBuf::from(format!("{drive_letter}\\{MIGRATE_FOLDER_NAME}"))
    } else {
        PathBuf::from(&drive_letter).join(MIGRATE_FOLDER_NAME)
    };
    let target = target_root.join(&asset_id);

    let drives = list_drives();
    let target_drive_info = drives
        .iter()
        .find(|d| d.letter.eq_ignore_ascii_case(&drive_letter))
        .ok_or_else(|| DevcleanError::Migration(format!("目标磁盘 {drive_letter} 不可用")))?;

    let (size_bytes, file_count) = measure_dir(source_dir);
    if size_bytes == 0 {
        return Err(DevcleanError::Migration("所选目录为空，无需搬家".into()));
    }
    let required = size_bytes.saturating_add(DEFAULT_SPACE_BUFFER_BYTES);
    if target_drive_info.free_bytes < required {
        return Err(DevcleanError::UnsafeOperation(format!(
            "目标磁盘 {drive_letter} 剩余空间不足（需要至少 {:.1} GB）",
            required as f64 / 1024.0 / 1024.0 / 1024.0
        )));
    }

    execute_transactional_migration(
        cfg,
        &asset_id,
        &format!("自定义目录 · {folder_name}"),
        source_dir,
        &target,
        size_bytes,
        file_count,
        progress,
    )
}

/// Detect any migration manifest left in `InProgress` state after a crash or
/// power loss so the user can trigger 1-click self-healing recovery.
pub fn detect_interrupted_migrations(cfg: &Config) -> Vec<MigrationManifest> {
    load_manifests(cfg)
        .into_iter()
        .filter(|m| m.state == "InProgress")
        .collect()
}

/// Self-heal an interrupted migration: if the original path was moved to
/// staging before crash, restore staging back to `source_path`, remove any
/// partial target copy, and mark the manifest `Recovered`.
pub fn recover_interrupted_migration(
    cfg: &Config,
    migration_id: &str,
) -> Result<MigrationManifest> {
    let mut manifest = load_manifest_by_id(cfg, migration_id)?;
    if manifest.state != "InProgress" {
        return Err(DevcleanError::Migration(format!(
            "该清单状态为 {}，无需异常修复",
            manifest.state
        )));
    }
    let source = PathBuf::from(&manifest.source_path);
    let target = PathBuf::from(&manifest.target_path);
    let short_id = &manifest.id[..8.min(manifest.id.len())];
    let staging = staging_path(&source, "devclean-staging", short_id)?;

    // If source is a broken junction, remove only the link first.
    if let Ok(meta) = fs::symlink_metadata(&source) {
        if platform::is_reparse_point(&meta) {
            let _ = remove_directory_junction(&source);
        }
    }
    // Restore original staging directory if present and source does not exist.
    if staging.is_dir() && !source.exists() {
        fs::rename(&staging, &source)?;
    }
    // Clean up incomplete target copy only if source is confirmed intact.
    if source.is_dir() && target.exists() {
        let _ = fs::remove_dir_all(&target);
    }

    manifest.state = "Recovered".into();
    manifest.sha256 = compute_manifest_hash(&manifest);
    save_manifest(cfg, &manifest)?;
    Ok(manifest)
}

/// Inspect every active (`Migrated`) NTFS Junction / POSIX symlink manifest and
/// detect offline external drives, missing links, or links overwritten by app updates.
pub fn check_migration_health(cfg: &Config) -> MigrationHealthReport {
    let active: Vec<MigrationManifest> = load_manifests(cfg)
        .into_iter()
        .filter(|m| m.state == "Migrated")
        .collect();

    let entries: Vec<MigrationHealthEntry> = active.iter().map(evaluate_migration_health).collect();
    let total_active = entries.len();
    let healthy_count = entries
        .iter()
        .filter(|e| e.status == MigrationHealthStatus::Healthy)
        .count();
    let issue_count = total_active.saturating_sub(healthy_count);

    MigrationHealthReport {
        total_active,
        healthy_count,
        issue_count,
        entries,
    }
}

fn evaluate_migration_health(m: &MigrationManifest) -> MigrationHealthEntry {
    let source = PathBuf::from(&m.source_path);
    let target = PathBuf::from(&m.target_path);
    let target_online = target.is_dir();

    let (status, can_auto_repair, detail) = match fs::symlink_metadata(&source) {
        Ok(meta) if platform::is_reparse_point(&meta) => {
            if !target_online {
                (
                    MigrationHealthStatus::TargetOffline,
                    false,
                    "目标盘或外接存储当前离线，接入后将自动恢复访问".into(),
                )
            } else {
                let src_canon = fs::canonicalize(&source).ok();
                let dst_canon = fs::canonicalize(&target).ok();
                if src_canon.is_some() && src_canon == dst_canon {
                    (
                        MigrationHealthStatus::Healthy,
                        false,
                        "联接正常，指向目标存储".into(),
                    )
                } else {
                    (
                        MigrationHealthStatus::TargetMismatch,
                        true,
                        "联接指向与清单记录不一致，可一键重新绑定".into(),
                    )
                }
            }
        }
        Ok(meta) if meta.is_dir() => {
            let is_empty = fs::read_dir(&source)
                .map(|mut rd| rd.next().is_none())
                .unwrap_or(false);
            if !target_online {
                (
                    MigrationHealthStatus::LinkReplaced,
                    false,
                    "原路径已被重建为普通目录，且目标存储当前离线".into(),
                )
            } else if is_empty {
                (
                    MigrationHealthStatus::LinkReplaced,
                    true,
                    "原路径被应用更新覆盖为空目录，可一键恢复无损联接".into(),
                )
            } else {
                (
                    MigrationHealthStatus::LinkReplaced,
                    false,
                    "原路径被应用重建为非空目录，为防数据丢失需先手工合并后再修复".into(),
                )
            }
        }
        _ => {
            if target_online {
                (
                    MigrationHealthStatus::LinkMissing,
                    true,
                    "目标数据完好但原路径联接缺失，可一键重建联接".into(),
                )
            } else {
                (
                    MigrationHealthStatus::TargetOffline,
                    false,
                    "原路径联接缺失且目标盘离线，请先接入目标存储".into(),
                )
            }
        }
    };

    MigrationHealthEntry {
        migration_id: m.id.clone(),
        asset_id: m.asset_id.clone(),
        asset_name: m.asset_name.clone(),
        source_path: m.source_path.clone(),
        target_path: m.target_path.clone(),
        bytes_migrated: m.bytes_migrated,
        status,
        can_auto_repair,
        detail,
    }
}

/// Pro 1-click link repair for an active migration whose target directory is
/// intact on disk, while the junction/symlink at `source_path` is missing,
/// mismatched, or replaced by an empty folder.
pub fn repair_migration_link(cfg: &Config, migration_id: &str) -> Result<MigrationHealthEntry> {
    let manifest = load_manifest_by_id(cfg, migration_id)?;
    let expected_hash = compute_manifest_hash(&manifest);
    if expected_hash != manifest.sha256 {
        return Err(DevcleanError::Manifest(
            "搬家清单 SHA-256 校验失败，已中止联接修复".into(),
        ));
    }
    if manifest.state != "Migrated" {
        return Err(DevcleanError::Migration(format!(
            "该清单状态为 {}，无需修复联接",
            manifest.state
        )));
    }

    let source = PathBuf::from(&manifest.source_path);
    let target = PathBuf::from(&manifest.target_path);
    if !target.is_dir() {
        return Err(DevcleanError::Migration(format!(
            "目标目录当前不可访问（可能外接盘未连接）: {}",
            target.display()
        )));
    }

    match fs::symlink_metadata(&source) {
        Ok(meta) if platform::is_reparse_point(&meta) => {
            let src_canon = fs::canonicalize(&source).ok();
            let dst_canon = fs::canonicalize(&target).ok();
            if src_canon.is_some() && src_canon == dst_canon {
                return Ok(evaluate_migration_health(&manifest));
            }
            remove_directory_junction(&source)?;
        }
        Ok(meta) if meta.is_dir() => {
            // fs::remove_dir only succeeds when the directory is strictly empty.
            fs::remove_dir(&source).map_err(|_| {
                DevcleanError::UnsafeOperation(
                    "安全拦截：原路径已被应用写入新文件，拒绝覆盖，请先手动合并内容".into(),
                )
            })?;
        }
        Ok(_) => {
            return Err(DevcleanError::UnsafeOperation(
                "安全拦截：原路径存在普通文件，拒绝覆盖".into(),
            ));
        }
        Err(_) => {
            if let Some(parent) = source.parent() {
                fs::create_dir_all(parent)?;
            }
        }
    }

    create_directory_junction(&source, &target)?;
    Ok(evaluate_migration_health(&manifest))
}

fn is_forbidden_custom_source(path: &Path) -> bool {
    let norm = path
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    let trimmed = norm.trim_end_matches('\\');
    if trimmed.len() <= 2 || trimmed.is_empty() || trimmed == "/" {
        return true;
    }
    const FORBIDDEN_EXACT: [&str; 10] = [
        "c:\\windows",
        "c:\\program files",
        "c:\\program files (x86)",
        "c:\\programdata",
        "c:\\users",
        "\\system",
        "\\usr",
        "\\etc",
        "\\bin",
        "\\var",
    ];
    if FORBIDDEN_EXACT.contains(&trimmed) {
        return true;
    }
    trimmed
        .split('\\')
        .filter(|seg| !seg.is_empty())
        .any(crate::rules::is_protected_component)
}

/// Core transactional migration engine, separated from drive discovery so it
/// can be thoroughly unit-tested in isolated temporary directories.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_transactional_migration(
    cfg: &Config,
    asset_id: &str,
    asset_name: &str,
    source: &Path,
    target: &Path,
    size_bytes: u64,
    file_count: u64,
    progress: Option<MigrateProgressFn>,
) -> Result<MigrationManifest> {
    let meta = fs::symlink_metadata(source)
        .map_err(|_| DevcleanError::Migration(format!("源目录不存在: {}", source.display())))?;
    if !meta.is_dir() {
        return Err(DevcleanError::Migration("源路径不是目录".into()));
    }
    if platform::is_reparse_point(&meta) {
        return Err(DevcleanError::UnsafeOperation(
            "源目录已经是目录联接/符号链接，无需重复搬家".into(),
        ));
    }

    if target.exists() {
        let has_entries = fs::read_dir(target)
            .map(|mut rd| rd.next().is_some())
            .unwrap_or(true);
        if has_entries {
            return Err(DevcleanError::Migration(format!(
                "目标目录已存在且非空: {}",
                target.display()
            )));
        }
    }

    emit_progress(
        &progress,
        MigrationProgress {
            asset_id: asset_id.to_string(),
            phase: "preflight".into(),
            files_done: 0,
            files_total: file_count,
            bytes_done: 0,
            bytes_total: size_bytes,
            current_item: source.display().to_string(),
        },
    );

    let migration_id = Uuid::new_v4().to_string();
    let short_id = &migration_id[..8];
    let now = Utc::now().to_rfc3339();

    // 1. Copy source -> target
    fs::create_dir_all(target)?;
    let mut copied_files: u64 = 0;
    let mut copied_bytes: u64 = 0;
    if let Err(err) = copy_dir_recursive(
        source,
        target,
        asset_id,
        file_count,
        size_bytes,
        &mut copied_files,
        &mut copied_bytes,
        &progress,
    ) {
        // Clean up partial target on copy failure; original source is completely untouched.
        let _ = fs::remove_dir_all(target);
        return Err(err);
    }

    // 2. Persist manifest before switchover
    let mut manifest = MigrationManifest {
        id: migration_id.clone(),
        asset_id: asset_id.to_string(),
        asset_name: asset_name.to_string(),
        source_path: source.to_string_lossy().into_owned(),
        target_path: target.to_string_lossy().into_owned(),
        bytes_migrated: copied_bytes,
        files_migrated: copied_files,
        created_at: now,
        state: "InProgress".into(),
        sha256: String::new(),
    };
    manifest.sha256 = compute_manifest_hash(&manifest);
    save_manifest(cfg, &manifest)?;

    // 3. Atomic switchover: rename source -> staging, create junction source -> target
    emit_progress(
        &progress,
        MigrationProgress {
            asset_id: asset_id.to_string(),
            phase: "linking".into(),
            files_done: copied_files,
            files_total: file_count,
            bytes_done: copied_bytes,
            bytes_total: size_bytes,
            current_item: format!("创建目录联接 → {}", target.display()),
        },
    );

    let staging = staging_path(source, "devclean-staging", short_id)?;
    if let Err(err) = fs::rename(source, &staging) {
        let _ = fs::remove_dir_all(target);
        manifest.state = "Failed".into();
        manifest.sha256 = compute_manifest_hash(&manifest);
        let _ = save_manifest(cfg, &manifest);
        return Err(DevcleanError::Migration(format!(
            "无法锁定并暂存源目录（可能有程序正在占用文件）: {err}"
        )));
    }

    if let Err(err) = create_directory_junction(source, target) {
        // Immediate rollback of staging rename
        let _ = fs::rename(&staging, source);
        let _ = fs::remove_dir_all(target);
        manifest.state = "Failed".into();
        manifest.sha256 = compute_manifest_hash(&manifest);
        let _ = save_manifest(cfg, &manifest);
        return Err(err);
    }

    // Verify junction exists and resolves cleanly
    let verified = fs::symlink_metadata(source)
        .map(|m| platform::is_reparse_point(&m))
        .unwrap_or(false)
        && target.exists();
    if !verified {
        let _ = remove_directory_junction(source);
        let _ = fs::rename(&staging, source);
        let _ = fs::remove_dir_all(target);
        manifest.state = "Failed".into();
        manifest.sha256 = compute_manifest_hash(&manifest);
        let _ = save_manifest(cfg, &manifest);
        return Err(DevcleanError::Migration(
            "目录联接校验失败，已自动回滚至原状态".into(),
        ));
    }

    // 4. Remove staging backup to actually reclaim C: space
    emit_progress(
        &progress,
        MigrationProgress {
            asset_id: asset_id.to_string(),
            phase: "cleanup".into(),
            files_done: copied_files,
            files_total: file_count,
            bytes_done: copied_bytes,
            bytes_total: size_bytes,
            current_item: "释放源盘空间".into(),
        },
    );
    if let Err(err) = fs::remove_dir_all(&staging) {
        tracing::warn!(
            event = "migration_staging_cleanup_warn",
            staging = %staging.display(),
            error = %err,
            "Staging directory could not be fully removed immediately"
        );
    }

    manifest.state = "Migrated".into();
    manifest.sha256 = compute_manifest_hash(&manifest);
    save_manifest(cfg, &manifest)?;

    emit_progress(
        &progress,
        MigrationProgress {
            asset_id: asset_id.to_string(),
            phase: "done".into(),
            files_done: copied_files,
            files_total: file_count,
            bytes_done: copied_bytes,
            bytes_total: size_bytes,
            current_item: "无损搬家完成".into(),
        },
    );

    Ok(manifest)
}

/// Roll back a previously migrated asset back to its original path.
pub fn rollback_migration(
    cfg: &Config,
    migration_id: &str,
    progress: Option<MigrateProgressFn>,
) -> Result<MigrationManifest> {
    let mut manifest = load_manifest_by_id(cfg, migration_id)?;
    let expected = compute_manifest_hash(&manifest);
    if manifest.sha256 != expected {
        return Err(DevcleanError::Manifest(
            "搬家清单 SHA-256 校验不通过，拒绝执行回迁".into(),
        ));
    }
    if manifest.state != "Migrated" {
        return Err(DevcleanError::Migration(format!(
            "当前状态为 {}，无法回迁",
            manifest.state
        )));
    }

    if let Some(spec) = KNOWN_ASSETS.iter().find(|s| s.id == manifest.asset_id) {
        let locking: Vec<String> = spec
            .process_names
            .iter()
            .filter(|name| platform::process_running(name))
            .map(|s| (*s).to_string())
            .collect();
        if !locking.is_empty() {
            return Err(DevcleanError::UnsafeOperation(format!(
                "检测到关联进程正在运行 ({})，请先关闭后再一键回迁",
                locking.join(", ")
            )));
        }
    }

    let source = PathBuf::from(&manifest.source_path);
    let target = PathBuf::from(&manifest.target_path);

    let meta = fs::symlink_metadata(&source)
        .map_err(|_| DevcleanError::Migration("源路径联接点不存在".into()))?;
    if !platform::is_reparse_point(&meta) {
        return Err(DevcleanError::UnsafeOperation(
            "源路径已不是目录联接，为防止覆盖真实数据已中止回迁".into(),
        ));
    }
    if !target.is_dir() {
        return Err(DevcleanError::Migration("目标迁移目录已丢失".into()));
    }

    let (size_bytes, file_count) = measure_dir(&target);
    let short_id = &manifest.id[..8.min(manifest.id.len())];
    let restore_staging = staging_path(&source, "devclean-restore", short_id)?;
    fs::create_dir_all(&restore_staging)?;

    let mut copied_files: u64 = 0;
    let mut copied_bytes: u64 = 0;
    if let Err(err) = copy_dir_recursive(
        &target,
        &restore_staging,
        &manifest.asset_id,
        file_count,
        size_bytes,
        &mut copied_files,
        &mut copied_bytes,
        &progress,
    ) {
        let _ = fs::remove_dir_all(&restore_staging);
        return Err(err);
    }

    // Remove junction (only removes the reparse link, never target data)
    remove_directory_junction(&source)?;

    if let Err(err) = fs::rename(&restore_staging, &source) {
        // Restore the junction so the user's app continues working seamlessly.
        let _ = create_directory_junction(&source, &target);
        let _ = fs::remove_dir_all(&restore_staging);
        return Err(DevcleanError::Migration(format!(
            "回迁切换失败，已保持原联接不变: {err}"
        )));
    }

    // Remove the migrated copy on the secondary drive
    let _ = fs::remove_dir_all(&target);

    manifest.state = "RolledBack".into();
    manifest.sha256 = compute_manifest_hash(&manifest);
    save_manifest(cfg, &manifest)?;

    emit_progress(
        &progress,
        MigrationProgress {
            asset_id: manifest.asset_id.clone(),
            phase: "done".into(),
            files_done: copied_files,
            files_total: file_count,
            bytes_done: copied_bytes,
            bytes_total: size_bytes,
            current_item: "已无损回迁至原位置".into(),
        },
    );

    Ok(manifest)
}

pub fn list_manifests(cfg: &Config) -> Vec<MigrationManifest> {
    load_manifests(cfg)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn emit_progress(cb: &Option<MigrateProgressFn>, p: MigrationProgress) {
    if let Some(f) = cb {
        f(p);
    }
}

fn normalize_drive_letter(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(DevcleanError::Migration("目标盘符/挂载点不能为空".into()));
    }
    // Unix mount point (e.g. "/Volumes/ExternalSSD" or "/mnt/data")
    if trimmed.starts_with('/') {
        let cleaned = trimmed.trim_end_matches('/');
        if cleaned.is_empty() {
            return Err(DevcleanError::UnsafeOperation(
                "不能选择系统根目录 / 作为无损搬家目标".into(),
            ));
        }
        return Ok(cleaned.to_string());
    }
    // Windows drive letter (e.g. "D", "D:", "D:\")
    let clean_win = trimmed.trim_end_matches('\\').trim_end_matches('/');
    let Some(first) = clean_win.chars().next() else {
        return Err(DevcleanError::Migration("目标盘符不能为空".into()));
    };
    if !first.is_ascii_alphabetic() {
        return Err(DevcleanError::Migration(format!("无效的目标盘符: {input}")));
    }
    Ok(format!("{}:", first.to_ascii_uppercase()))
}

fn drive_prefix(path: &Path) -> Option<String> {
    let text = path.to_string_lossy();
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(format!("{}:", (bytes[0] as char).to_ascii_uppercase()))
    } else {
        None
    }
}

fn staging_path(source: &Path, tag: &str, short_id: &str) -> Result<PathBuf> {
    let parent = source
        .parent()
        .ok_or_else(|| DevcleanError::Migration("无法解析源目录父路径".into()))?;
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| DevcleanError::Migration("无法解析源目录名".into()))?;
    Ok(parent.join(format!("{name}.{tag}-{short_id}")))
}

/// Fast directory measurement using `DirEntry::metadata()` (zero extra syscalls
/// on Windows because `FindNextFileW` already carries file size and attributes)
/// plus Rayon parallelism on top-level subdirectories.
fn measure_dir(root: &Path) -> (u64, u64) {
    let Ok(entries) = fs::read_dir(platform::long_path(root)) else {
        return (0, 0);
    };
    let mut top_dirs = Vec::new();
    let mut top_bytes: u64 = 0;
    let mut top_files: u64 = 0;

    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if platform::is_reparse_point(&meta) {
            continue;
        }
        if meta.is_dir() {
            top_dirs.push(entry.path());
        } else if meta.is_file() {
            top_bytes = top_bytes.saturating_add(meta.len());
            top_files = top_files.saturating_add(1);
        }
    }

    let (sub_bytes, sub_files) = top_dirs
        .into_par_iter()
        .map(|dir| measure_dir_serial(&dir))
        .reduce(
            || (0, 0),
            |a, b| (a.0.saturating_add(b.0), a.1.saturating_add(b.1)),
        );

    (
        top_bytes.saturating_add(sub_bytes),
        top_files.saturating_add(sub_files),
    )
}

fn measure_dir_serial(root: &Path) -> (u64, u64) {
    let mut total_bytes: u64 = 0;
    let mut file_count: u64 = 0;
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(platform::long_path(&dir)) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if platform::is_reparse_point(&meta) {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total_bytes = total_bytes.saturating_add(meta.len());
                file_count = file_count.saturating_add(1);
            }
        }
    }
    (total_bytes, file_count)
}

#[allow(clippy::too_many_arguments)]
fn copy_dir_recursive(
    src: &Path,
    dst: &Path,
    asset_id: &str,
    files_total: u64,
    bytes_total: u64,
    files_done: &mut u64,
    bytes_done: &mut u64,
    progress: &Option<MigrateProgressFn>,
) -> Result<()> {
    fs::create_dir_all(platform::long_path(dst))?;
    let entries = fs::read_dir(platform::long_path(src))?;

    for entry in entries {
        let entry = entry?;
        let src_path = platform::display_path(&entry.path());
        let meta = fs::symlink_metadata(platform::long_path(&src_path))?;
        if platform::is_reparse_point(&meta) {
            continue;
        }
        let dst_path = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(
                &src_path,
                &dst_path,
                asset_id,
                files_total,
                bytes_total,
                files_done,
                bytes_done,
                progress,
            )?;
        } else if meta.is_file() {
            let copied = fs::copy(
                platform::long_path(&src_path),
                platform::long_path(&dst_path),
            )?;
            *files_done = files_done.saturating_add(1);
            *bytes_done = bytes_done.saturating_add(copied);
            if *files_done % 32 == 0 || *files_done == files_total {
                emit_progress(
                    progress,
                    MigrationProgress {
                        asset_id: asset_id.to_string(),
                        phase: "copying".into(),
                        files_done: *files_done,
                        files_total,
                        bytes_done: *bytes_done,
                        bytes_total,
                        current_item: entry.file_name().to_string_lossy().into_owned(),
                    },
                );
            }
        }
    }
    Ok(())
}

/// Create an NTFS Directory Junction (`mklink /J`) on Windows without UAC.
fn create_directory_junction(link: &Path, target: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let output = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &link.to_string_lossy(),
                &target.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| DevcleanError::Migration(format!("无法调用 mklink: {e}")))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            return Err(DevcleanError::Migration(format!(
                "创建 NTFS 目录联接失败: {} {}",
                stderr.trim(),
                stdout.trim()
            )));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::os::unix::fs::symlink(target, link)
            .map_err(|e| DevcleanError::Migration(format!("创建符号链接失败: {e}")))
    }
}

fn remove_directory_junction(link: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        // On Windows, RemoveDirectoryW (used by fs::remove_dir) removes only
        // the junction reparse point without touching the target directory.
        fs::remove_dir(link).map_err(|e| {
            DevcleanError::Migration(format!("移除目录联接失败 ({}): {e}", link.display()))
        })
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(link).map_err(|e| {
            DevcleanError::Migration(format!("移除符号链接失败 ({}): {e}", link.display()))
        })
    }
}

fn compute_manifest_hash(m: &MigrationManifest) -> String {
    let mut hasher = Sha256::new();
    hasher.update(m.id.as_bytes());
    hasher.update(b"|");
    hasher.update(m.asset_id.as_bytes());
    hasher.update(b"|");
    hasher.update(m.source_path.as_bytes());
    hasher.update(b"|");
    hasher.update(m.target_path.as_bytes());
    hasher.update(b"|");
    hasher.update(m.bytes_migrated.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(m.state.as_bytes());
    hex::encode(hasher.finalize())
}

fn save_manifest(cfg: &Config, manifest: &MigrationManifest) -> Result<()> {
    let dir = cfg.migrations_dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{}.json", manifest.id));
    let json = serde_json::to_string_pretty(manifest)?;
    fs::write(path, json)?;
    Ok(())
}

fn load_manifests(cfg: &Config) -> Vec<MigrationManifest> {
    let dir = cfg.migrations_dir();
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(manifest) = serde_json::from_str::<MigrationManifest>(&text) {
                out.push(manifest);
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

fn load_manifest_by_id(cfg: &Config, id: &str) -> Result<MigrationManifest> {
    let path = cfg.migrations_dir().join(format!("{id}.json"));
    let text = fs::read_to_string(&path)
        .map_err(|_| DevcleanError::Manifest(format!("未找到搬家清单: {id}")))?;
    let manifest: MigrationManifest = serde_json::from_str(&text)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_config(root: &Path) -> Config {
        Config {
            data_dir: root.join("data"),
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
    fn transactional_migrate_and_rollback_preserves_every_byte() {
        let tmp = tempdir().unwrap();
        let cfg = test_config(tmp.path());
        let src = tmp.path().join("src_cache");
        let dst = tmp.path().join("dst_drive").join("src_cache");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::write(src.join("weights.bin"), b"model-weights-payload-123456").unwrap();
        fs::write(src.join("nested").join("meta.json"), b"{\"ok\":true}").unwrap();

        let (size, count) = measure_dir(&src);
        assert_eq!(count, 2);
        assert!(size > 0);

        let manifest = execute_transactional_migration(
            &cfg,
            "test_asset",
            "Test Asset",
            &src,
            &dst,
            size,
            count,
            None,
        )
        .unwrap();

        assert_eq!(manifest.state, "Migrated");
        assert!(platform::is_reparse_point(
            &fs::symlink_metadata(&src).unwrap()
        ));
        // Transparent access through the junction still works!
        assert_eq!(
            fs::read(src.join("weights.bin")).unwrap(),
            b"model-weights-payload-123456"
        );
        assert_eq!(
            fs::read(dst.join("nested").join("meta.json")).unwrap(),
            b"{\"ok\":true}"
        );

        // Now roll back and verify source is a real directory again and target is gone.
        let rolled = rollback_migration(&cfg, &manifest.id, None).unwrap();
        assert_eq!(rolled.state, "RolledBack");
        assert!(!platform::is_reparse_point(
            &fs::symlink_metadata(&src).unwrap()
        ));
        assert!(!dst.exists());
        assert_eq!(
            fs::read(src.join("weights.bin")).unwrap(),
            b"model-weights-payload-123456"
        );
    }

    #[test]
    fn tampered_manifest_rejects_rollback() {
        let tmp = tempdir().unwrap();
        let cfg = test_config(tmp.path());
        let src = tmp.path().join("src2");
        let dst = tmp.path().join("dst2");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), b"hello").unwrap();

        let manifest =
            execute_transactional_migration(&cfg, "a", "A", &src, &dst, 5, 1, None).unwrap();

        // Tamper manifest on disk
        let path = cfg.migrations_dir().join(format!("{}.json", manifest.id));
        let tampered = fs::read_to_string(&path)
            .unwrap()
            .replace("Migrated", "Migrated ");
        fs::write(&path, tampered).unwrap();

        let err = rollback_migration(&cfg, &manifest.id, None).unwrap_err();
        assert_eq!(err.code(), "MANIFEST_ERROR");
    }

    #[test]
    fn normalize_drive_letter_accepts_common_forms() {
        assert_eq!(normalize_drive_letter("d").unwrap(), "D:");
        assert_eq!(normalize_drive_letter("E:\\").unwrap(), "E:");
        assert_eq!(
            normalize_drive_letter("/Volumes/ExternalSSD/").unwrap(),
            "/Volumes/ExternalSSD"
        );
        assert!(normalize_drive_letter("/").is_err());
        assert!(normalize_drive_letter("123").is_err());
    }

    #[test]
    fn parses_macos_and_linux_df_pk_volumes() {
        let mac_df = "\
Filesystem     1024-blocks      Used Available Capacity Mounted on
/dev/disk3s1s1   482797652 380000000 102797652    79%   /
devfs                  200       200         0   100%   /dev
/dev/disk4s1    1953506644 400000000 1553506644    21%   /Volumes/Dev SSD
";
        let drives = parse_df_pk_output(mac_df, true);
        assert_eq!(drives.len(), 2);
        assert!(drives[0].is_system);
        assert_eq!(drives[0].letter, "/");
        assert!(!drives[1].is_system);
        assert_eq!(drives[1].letter, "/Volumes/Dev SSD");
        assert!(drives[1].free_bytes > 1_000_000_000_000);
    }

    #[test]
    fn forbidden_custom_sources_are_blocked() {
        assert!(is_forbidden_custom_source(Path::new(r"C:\")));
        assert!(is_forbidden_custom_source(Path::new(r"C:\Windows")));
        assert!(is_forbidden_custom_source(Path::new(r"C:\repos\app\.git")));
        assert!(!is_forbidden_custom_source(Path::new(
            r"C:\Users\dev\ComfyUI\models"
        )));
    }

    #[test]
    fn recovers_interrupted_in_progress_migration_from_staging() {
        let tmp = tempdir().unwrap();
        let cfg = test_config(tmp.path());
        let src = tmp.path().join("my_models");
        let dst = tmp.path().join("dst_partial");
        let mid = "11111111-2222-3333-4444-555555555555";
        let staging = staging_path(&src, "devclean-staging", &mid[..8]).unwrap();

        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("model.gguf"), b"precious-weights").unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("partial.bin"), b"half").unwrap();

        let mut manifest = MigrationManifest {
            id: mid.into(),
            asset_id: "custom_my_models".into(),
            asset_name: "Custom Models".into(),
            source_path: src.to_string_lossy().into_owned(),
            target_path: dst.to_string_lossy().into_owned(),
            bytes_migrated: 16,
            files_migrated: 1,
            created_at: Utc::now().to_rfc3339(),
            state: "InProgress".into(),
            sha256: String::new(),
        };
        manifest.sha256 = compute_manifest_hash(&manifest);
        save_manifest(&cfg, &manifest).unwrap();

        assert_eq!(detect_interrupted_migrations(&cfg).len(), 1);
        let recovered = recover_interrupted_migration(&cfg, mid).unwrap();
        assert_eq!(recovered.state, "Recovered");
        assert_eq!(
            fs::read(src.join("model.gguf")).unwrap(),
            b"precious-weights"
        );
        assert!(!dst.exists());
    }

    #[test]
    fn cached_overview_roundtrips_cleanly() {
        let tmp = tempdir().unwrap();
        let cfg = test_config(tmp.path());
        assert!(load_cached_migration_overview(&cfg).is_none());
        let sample = MigrationOverview {
            drives: vec![],
            assets: vec![],
            total_migratable_bytes: 1024 * 1024 * 500,
            total_migrated_bytes: 0,
            recommended_target_drive: Some("D:".into()),
        };
        save_cached_overview(&cfg, &sample);
        let loaded = load_cached_migration_overview(&cfg).unwrap();
        assert_eq!(loaded.total_migratable_bytes, 1024 * 1024 * 500);
    }

    #[test]
    fn migration_health_check_detects_missing_and_repairs_link() {
        let tmp = tempdir().unwrap();
        let cfg = test_config(tmp.path());
        let src = tmp.path().join("src_health");
        let dst = tmp.path().join("dst_health");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("weights.bin"), b"data-ok").unwrap();

        let manifest =
            execute_transactional_migration(&cfg, "h1", "Health Asset", &src, &dst, 7, 1, None)
                .unwrap();

        // Initially healthy.
        let report = check_migration_health(&cfg);
        assert_eq!(report.total_active, 1);
        assert_eq!(report.healthy_count, 1);
        assert_eq!(report.issue_count, 0);
        assert_eq!(report.entries[0].status, MigrationHealthStatus::Healthy);

        // Simulate missing junction.
        remove_directory_junction(&src).unwrap();
        let broken = check_migration_health(&cfg);
        assert_eq!(broken.issue_count, 1);
        assert_eq!(broken.entries[0].status, MigrationHealthStatus::LinkMissing);
        assert!(broken.entries[0].can_auto_repair);

        // 1-click repair restores link and transparent reads.
        let repaired = repair_migration_link(&cfg, &manifest.id).unwrap();
        assert_eq!(repaired.status, MigrationHealthStatus::Healthy);
        assert_eq!(fs::read(src.join("weights.bin")).unwrap(), b"data-ok");

        // Simulate app update replacing junction with a NON-EMPTY dir -> must refuse auto-repair.
        remove_directory_junction(&src).unwrap();
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("new_file.txt"), b"do-not-lose").unwrap();
        let replaced = check_migration_health(&cfg);
        assert_eq!(
            replaced.entries[0].status,
            MigrationHealthStatus::LinkReplaced
        );
        assert!(!replaced.entries[0].can_auto_repair);
        assert!(repair_migration_link(&cfg, &manifest.id).is_err());
    }
}
