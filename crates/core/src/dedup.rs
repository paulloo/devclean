//! Duplicate local AI model weight detector (Pro Deep Governance).
//!
//! Developers frequently download the same 7B–70B GGUF / Safetensors weights
//! across Ollama, LM Studio, HuggingFace Hub, and ModelScope. This module
//! scans known local model roots and identifies exact duplicates in milliseconds
//! using a 2-stage filter:
//!   1. Exact file size grouping (eliminates unique sizes without reading bytes).
//!   2. Fast SHA-256 head + mid + tail fingerprint (64 KiB each + total size).
//!
//! Strictly read-only: never deletes any model weight automatically.

use crate::config::Config;
use crate::platform;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Ignore files smaller than 64 MiB so small tokenizer/config JSON files never
/// pollute duplicate model weight reports.
pub const DEFAULT_MIN_MODEL_BYTES: u64 = 64 * 1024 * 1024;
const SAMPLE_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFileCopy {
    pub provider: String,
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateModelGroup {
    pub fingerprint: String,
    pub size_bytes: u64,
    pub wasted_bytes: u64,
    pub copies: Vec<ModelFileCopy>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DuplicateModelsReport {
    pub groups: Vec<DuplicateModelGroup>,
    pub total_wasted_bytes: u64,
    pub files_scanned: u64,
    #[serde(default)]
    pub roots_scanned: Vec<String>,
}

struct ModelRootSpec {
    provider: &'static str,
    pattern: &'static str,
}

static MODEL_ROOTS: &[ModelRootSpec] = &[
    ModelRootSpec {
        provider: "Ollama",
        pattern: "~/.ollama/models/blobs",
    },
    ModelRootSpec {
        provider: "HuggingFace",
        pattern: "~/.cache/huggingface/hub",
    },
    ModelRootSpec {
        provider: "ModelScope",
        pattern: "~/.cache/modelscope",
    },
    ModelRootSpec {
        provider: "LM Studio",
        pattern: "~/.cache/lm-studio/models",
    },
    ModelRootSpec {
        provider: "LM Studio",
        pattern: "~/.lmstudio/models",
    },
    ModelRootSpec {
        provider: "PyTorch",
        pattern: "~/.cache/torch",
    },
];

#[cfg(windows)]
static DRIVE_MODEL_SUBDIRS: &[(&str, &str)] = &[
    ("Ollama", r"ollama\models\blobs"),
    ("Ollama", r".ollama\models\blobs"),
    ("Ollama", r"OllamaModels\blobs"),
    ("Ollama", r"OllamaModels"),
    ("Ollama", r"AI\ollama\models\blobs"),
    ("HuggingFace", r"huggingface\hub"),
    ("HuggingFace", r".cache\huggingface\hub"),
    ("HuggingFace", r"hf_cache\hub"),
    ("HuggingFace", r"AI\huggingface\hub"),
    ("HuggingFace", r"models\huggingface"),
    ("ModelScope", r"modelscope"),
    ("ModelScope", r".cache\modelscope"),
    ("ModelScope", r"AI\modelscope"),
    ("LM Studio", r"lm-studio\models"),
    ("LM Studio", r"LMStudio\models"),
    ("LM Studio", r".lmstudio\models"),
    ("LM Studio", r".cache\lm-studio\models"),
    ("LM Studio", r"AI\lm-studio\models"),
    ("PyTorch", r".cache\torch"),
    ("PyTorch", r"torch"),
    ("PyTorch", r"AI\torch"),
    ("ComfyUI", r"ComfyUI\models"),
    ("ComfyUI", r"AI\ComfyUI\models"),
    ("Local Models", r"models"),
    ("Local Models", r"AI\models"),
    ("Local Models", r"LLM\models"),
    ("Local Models", r"LLMs"),
    // DevClean lossless-migrated stores on non-system drives
    ("Ollama", r"DevClean-Migrated\ollama_models\blobs"),
    ("HuggingFace", r"DevClean-Migrated\hf_cache\hub"),
    ("ModelScope", r"DevClean-Migrated\modelscope_cache"),
    ("LM Studio", r"DevClean-Migrated\lmstudio_models"),
    ("PyTorch", r"DevClean-Migrated\torch_cache"),
];

fn canonical_key(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| platform::display_path(path))
}

fn push_unique_root(
    out: &mut Vec<(String, PathBuf)>,
    seen: &mut HashSet<PathBuf>,
    provider: &str,
    path: PathBuf,
) {
    if !path.is_dir() {
        return;
    }
    let key = canonical_key(&path);
    if seen.insert(key) {
        out.push((provider.to_string(), platform::display_path(&path)));
    }
}

fn env_dir(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// Extract custom `downloadsFolder` from LM Studio's `settings.json` when present.
fn discover_lmstudio_config_root() -> Option<PathBuf> {
    for pattern in ["~/.lmstudio/settings.json", "~/.cache/lm-studio/settings.json"] {
        let Some(cfg_path) = platform::expand_pattern(pattern) else {
            continue;
        };
        let Ok(text) = fs::read_to_string(&cfg_path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        if let Some(folder) = val.get("downloadsFolder").and_then(|v| v.as_str()) {
            let p = PathBuf::from(folder.trim());
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    None
}

/// Discover all local AI model roots across:
/// 1. Explicit environment variables (`OLLAMA_MODELS`, `HF_HOME`, `HUGGINGFACE_HUB_CACHE`,
///    `MODELSCOPE_CACHE`, `TORCH_HOME`, `LMSTUDIO_MODELS_DIR`) & LM Studio config.
/// 2. Default user-home model stores.
/// 3. DevClean-migrated model targets (when `cfg` is supplied).
/// 4. Well-known model directories across all fixed local drives (e.g. `D:\`, `E:\`).
/// 5. User-configured custom model roots.
pub fn discover_model_roots(
    cfg: Option<&Config>,
    extra_roots: &[PathBuf],
) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    // 1. Environment variables (highest accuracy, covers any drive).
    if let Some(p) = env_dir("OLLAMA_MODELS") {
        let blobs = p.join("blobs");
        if blobs.is_dir() {
            push_unique_root(&mut out, &mut seen, "Ollama", blobs);
        } else {
            push_unique_root(&mut out, &mut seen, "Ollama", p);
        }
    }
    if let Some(p) = env_dir("HUGGINGFACE_HUB_CACHE") {
        push_unique_root(&mut out, &mut seen, "HuggingFace", p);
    }
    if let Some(p) = env_dir("HF_HOME") {
        let hub = p.join("hub");
        if hub.is_dir() {
            push_unique_root(&mut out, &mut seen, "HuggingFace", hub);
        } else {
            push_unique_root(&mut out, &mut seen, "HuggingFace", p);
        }
    }
    if let Some(p) = env_dir("MODELSCOPE_CACHE") {
        push_unique_root(&mut out, &mut seen, "ModelScope", p);
    }
    if let Some(p) = env_dir("TORCH_HOME") {
        push_unique_root(&mut out, &mut seen, "PyTorch", p);
    }
    if let Some(p) = env_dir("LMSTUDIO_MODELS_DIR") {
        push_unique_root(&mut out, &mut seen, "LM Studio", p);
    }
    if let Some(p) = discover_lmstudio_config_root() {
        push_unique_root(&mut out, &mut seen, "LM Studio", p);
    }

    // 2. Default user-home model directories.
    for spec in MODEL_ROOTS {
        if let Some(p) = platform::expand_pattern(spec.pattern) {
            push_unique_root(&mut out, &mut seen, spec.provider, p);
        }
    }

    // 3. DevClean migrated AI model targets (on D:/E:/etc.).
    if let Some(cfg) = cfg {
        for m in crate::migrate::list_manifests(cfg) {
            if m.state != "Migrated" {
                continue;
            }
            let target = PathBuf::from(&m.target_path);
            let provider = match m.asset_id.as_str() {
                "ollama_models" => {
                    let blobs = target.join("blobs");
                    if blobs.is_dir() {
                        push_unique_root(&mut out, &mut seen, "Ollama", blobs);
                        continue;
                    }
                    "Ollama"
                }
                "hf_cache" => {
                    let hub = target.join("hub");
                    if hub.is_dir() {
                        push_unique_root(&mut out, &mut seen, "HuggingFace", hub);
                        continue;
                    }
                    "HuggingFace"
                }
                "modelscope_cache" => "ModelScope",
                "lmstudio_models" => "LM Studio",
                "torch_cache" => "PyTorch",
                _ => continue,
            };
            push_unique_root(&mut out, &mut seen, provider, target);
        }
    }

    // 4. Targeted multi-drive probe across all fixed drives (non-recursive).
    #[cfg(windows)]
    {
        for drive in crate::migrate::list_drives() {
            let root = PathBuf::from(&drive.root);
            for (provider, rel) in DRIVE_MODEL_SUBDIRS {
                push_unique_root(&mut out, &mut seen, provider, root.join(rel));
            }
        }
    }

    // 5. User-configured custom model roots.
    for custom in extra_roots {
        push_unique_root(&mut out, &mut seen, "Custom", custom.clone());
    }

    out
}

/// Scan default local AI model directories (plus env vars & fixed drives) for duplicates.
pub fn scan_default_model_duplicates() -> DuplicateModelsReport {
    let roots = discover_model_roots(None, &[]);
    scan_roots_for_duplicates(&roots, DEFAULT_MIN_MODEL_BYTES)
}

/// Scan all discovered local AI model directories (env vars, defaults, migrated
/// targets, multi-drive known folders, and user custom roots) for duplicates.
pub fn scan_model_duplicates(cfg: &Config, extra_roots: &[PathBuf]) -> DuplicateModelsReport {
    let roots = discover_model_roots(Some(cfg), extra_roots);
    scan_roots_for_duplicates(&roots, DEFAULT_MIN_MODEL_BYTES)
}

/// Check whether `target` lies inside one of the known local AI model roots.
pub fn is_known_model_path(target: &Path) -> bool {
    is_known_model_path_with_extras(target, None, &[])
}

/// Check whether `target` lies inside any discovered or user-configured AI model root.
pub fn is_known_model_path_with_extras(
    target: &Path,
    cfg: Option<&Config>,
    extra_roots: &[PathBuf],
) -> bool {
    let Ok(canon_target) = fs::canonicalize(target) else {
        return false;
    };
    discover_model_roots(cfg, extra_roots)
        .into_iter()
        .any(|(_, root)| {
            fs::canonicalize(root)
                .map(|canon_root| canon_target.starts_with(&canon_root))
                .unwrap_or(false)
        })
}

/// Core 2-stage duplicate detector over arbitrary `(provider, root)` pairs.
pub fn scan_roots_for_duplicates(
    roots: &[(String, PathBuf)],
    min_bytes: u64,
) -> DuplicateModelsReport {
    let mut candidates: Vec<ModelFileCopy> = Vec::new();
    let mut seen_files: HashSet<PathBuf> = HashSet::new();
    let mut files_scanned: u64 = 0;
    let roots_scanned: Vec<String> = roots
        .iter()
        .map(|(_, p)| platform::display_path(p).to_string_lossy().into_owned())
        .collect();

    for (provider, root) in roots {
        let mut stack = vec![root.clone()];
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
                let path = platform::display_path(&entry.path());
                if meta.is_dir() {
                    stack.push(path);
                } else if meta.is_file() {
                    let canon = canonical_key(&path);
                    if !seen_files.insert(canon) {
                        continue;
                    }
                    files_scanned = files_scanned.saturating_add(1);
                    let len = meta.len();
                    if len >= min_bytes && is_weight_file(&path) {
                        let file_name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("model")
                            .to_string();
                        candidates.push(ModelFileCopy {
                            provider: provider.clone(),
                            path: path.to_string_lossy().into_owned(),
                            file_name,
                            size_bytes: len,
                        });
                    }
                }
            }
        }
    }

    // Stage 1: Group by exact file size.
    let mut by_size: HashMap<u64, Vec<ModelFileCopy>> = HashMap::new();
    for item in candidates {
        by_size.entry(item.size_bytes).or_default().push(item);
    }

    let same_size_files: Vec<ModelFileCopy> = by_size
        .into_values()
        .filter(|group| group.len() >= 2)
        .flatten()
        .collect();

    // Stage 2: Parallel fast head+mid+tail SHA-256 fingerprint.
    let fingerprinted: Vec<(String, ModelFileCopy)> = same_size_files
        .into_par_iter()
        .filter_map(|copy| {
            let fp = fast_file_fingerprint(Path::new(&copy.path), copy.size_bytes)?;
            Some((fp, copy))
        })
        .collect();

    let mut by_fp: HashMap<String, Vec<ModelFileCopy>> = HashMap::new();
    for (fp, copy) in fingerprinted {
        by_fp.entry(fp).or_default().push(copy);
    }

    let mut groups: Vec<DuplicateModelGroup> = by_fp
        .into_iter()
        .filter(|(_, copies)| copies.len() >= 2)
        .map(|(fingerprint, copies)| {
            let size_bytes = copies[0].size_bytes;
            let wasted_bytes = size_bytes.saturating_mul((copies.len() - 1) as u64);
            DuplicateModelGroup {
                fingerprint,
                size_bytes,
                wasted_bytes,
                copies,
            }
        })
        .collect();

    groups.sort_by_key(|a| std::cmp::Reverse(a.wasted_bytes));
    let total_wasted_bytes = groups.iter().map(|g| g.wasted_bytes).sum();

    DuplicateModelsReport {
        groups,
        total_wasted_bytes,
        files_scanned,
        roots_scanned,
    }
}

fn is_weight_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.starts_with("sha256-") || name.ends_with(".gguf") || name.ends_with(".safetensors") {
        return true;
    }
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("gguf" | "safetensors" | "bin" | "pt" | "pth" | "onnx" | "ckpt")
    ) || path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("blobs"))
        .unwrap_or(false)
}

fn fast_file_fingerprint(path: &Path, size_bytes: u64) -> Option<String> {
    let mut file = File::open(platform::long_path(path)).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(size_bytes.to_le_bytes());

    let mut buf = vec![0u8; SAMPLE_CHUNK_BYTES];
    // Head
    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);

    // Middle
    if size_bytes > (SAMPLE_CHUNK_BYTES as u64) * 2 {
        let mid = size_bytes / 2;
        if file.seek(SeekFrom::Start(mid)).is_ok() {
            if let Ok(m) = file.read(&mut buf) {
                hasher.update(&buf[..m]);
            }
        }
    }

    // Tail
    if size_bytes > SAMPLE_CHUNK_BYTES as u64 {
        let tail_pos = size_bytes.saturating_sub(SAMPLE_CHUNK_BYTES as u64);
        if file.seek(SeekFrom::Start(tail_pos)).is_ok() {
            if let Ok(t) = file.read(&mut buf) {
                hasher.update(&buf[..t]);
            }
        }
    }

    Some(hex::encode(&hasher.finalize()[..12]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn detects_exact_duplicate_model_weights_across_providers() {
        let tmp = tempdir().unwrap();
        let ollama = tmp.path().join("ollama");
        let lmstudio = tmp.path().join("lmstudio");
        fs::create_dir_all(&ollama).unwrap();
        fs::create_dir_all(&lmstudio).unwrap();

        let payload = vec![0x42u8; 256 * 1024];
        let diff_payload = vec![0x99u8; 256 * 1024];
        fs::write(ollama.join("sha256-abcdef123456"), &payload).unwrap();
        fs::write(lmstudio.join("qwen-7b-q4.gguf"), &payload).unwrap();
        fs::write(lmstudio.join("other-7b.gguf"), &diff_payload).unwrap();

        let report = scan_roots_for_duplicates(
            &[("Ollama".into(), ollama), ("LM Studio".into(), lmstudio)],
            128 * 1024,
        );
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].copies.len(), 2);
        assert_eq!(report.total_wasted_bytes, 256 * 1024);
        assert_eq!(report.roots_scanned.len(), 2);
    }

    #[test]
    fn overlapping_roots_do_not_report_self_duplicates() {
        let tmp = tempdir().unwrap();
        let parent = tmp.path().join("ai");
        let child = parent.join("models");
        fs::create_dir_all(&child).unwrap();

        let payload = vec![0x55u8; 256 * 1024];
        fs::write(child.join("llama-8b.gguf"), &payload).unwrap();

        let report = scan_roots_for_duplicates(
            &[
                ("Local Models".into(), parent),
                ("Custom".into(), child),
            ],
            128 * 1024,
        );
        assert_eq!(report.files_scanned, 1);
        assert_eq!(report.groups.len(), 0);
        assert_eq!(report.total_wasted_bytes, 0);
    }

    #[test]
    fn custom_extra_roots_are_included_and_authorized() {
        let tmp = tempdir().unwrap();
        let custom_dir = tmp.path().join("d-drive-models");
        fs::create_dir_all(&custom_dir).unwrap();
        let weight = custom_dir.join("qwen-14b.gguf");
        fs::write(&weight, vec![0x11u8; 64]).unwrap();

        let roots = discover_model_roots(None, std::slice::from_ref(&custom_dir));
        assert!(roots.iter().any(|(p, r)| p == "Custom" && r == &custom_dir));
        assert!(is_known_model_path_with_extras(
            &weight,
            None,
            std::slice::from_ref(&custom_dir)
        ));
    }
}
