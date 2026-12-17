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

use crate::platform;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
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
        provider: "PyTorch",
        pattern: "~/.cache/torch",
    },
];

/// Scan default local AI model directories for duplicate weight files.
pub fn scan_default_model_duplicates() -> DuplicateModelsReport {
    let roots: Vec<(String, PathBuf)> = MODEL_ROOTS
        .iter()
        .filter_map(|spec| {
            let p = platform::expand_pattern(spec.pattern)?;
            p.is_dir().then(|| (spec.provider.to_string(), p))
        })
        .collect();
    scan_roots_for_duplicates(&roots, DEFAULT_MIN_MODEL_BYTES)
}

/// Check whether `target` lies inside one of the known local AI model roots.
pub fn is_known_model_path(target: &Path) -> bool {
    let Ok(canon_target) = fs::canonicalize(target) else {
        return false;
    };
    MODEL_ROOTS.iter().any(|spec| {
        platform::expand_pattern(spec.pattern)
            .and_then(|root| fs::canonicalize(root).ok())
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
    let mut files_scanned: u64 = 0;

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

    groups.sort_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));
    let total_wasted_bytes = groups.iter().map(|g| g.wasted_bytes).sum();

    DuplicateModelsReport {
        groups,
        total_wasted_bytes,
        files_scanned,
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
    }
}
