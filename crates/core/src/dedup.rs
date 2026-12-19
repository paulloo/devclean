//! Duplicate local AI model weight detector & lossless hardlink deduplication
//! engine (Pro Deep Governance).
//!
//! Developers frequently download the same 7B–70B GGUF / Safetensors weights
//! across Ollama, LM Studio, HuggingFace Hub, ModelScope, and ComfyUI.
//!
//! 1. Discovery (strictly read-only):
//!    - Stage 1: Exact file size grouping (eliminates unique sizes without I/O).
//!    - Stage 2: Fast SHA-256 head + mid + tail fingerprint (64 KiB each).
//!    - File-identity aware: copies that are already hardlinked to the same
//!      physical blocks are never double-counted as wasted space.
//!    - Semantic identification: parses GGUF header metadata (`general.name`),
//!      HuggingFace `models--org--repo` directories, and quantization tags.
//!
//! 2. Lossless Hardlink Deduplication (Pro):
//!    - Computes FULL streaming SHA-256 on both primary and target copies before
//!      mutating anything to guarantee 100% byte-for-byte identity.
//!    - Same-volume transactional replacement (backup rename -> `fs::hard_link`
//!      -> verify file identity -> delete backup; restores backup on any error).
//!    - Persists a JSON manifest in `dedup-manifests/` supporting 1-click
//!      rollback back to independent physical files.

use crate::config::Config;
use crate::error::{DevcleanError, Result};
use crate::platform;
use chrono::{DateTime, Utc};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Ignore files smaller than 64 MiB so small tokenizer/config JSON files never
/// pollute duplicate model weight reports.
pub const DEFAULT_MIN_MODEL_BYTES: u64 = 64 * 1024 * 1024;
const SAMPLE_CHUNK_BYTES: usize = 64 * 1024;
const FULL_HASH_BUF_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFileCopy {
    pub provider: String,
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub volume: String,
    #[serde(default)]
    pub modified_at: Option<String>,
    /// Stable per-file physical identity (volume+index / dev+ino), used to avoid
    /// counting already-hardlinked copies as wasted space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_identity: Option<String>,
    /// True when this copy already shares physical storage with the group's primary copy.
    #[serde(default)]
    pub already_linked: bool,
    /// True when this copy lives on the same volume as the recommended primary copy
    /// and can be losslessly hardlinked immediately.
    #[serde(default)]
    pub same_volume_as_primary: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateModelGroup {
    pub fingerprint: String,
    /// Human-readable model name (parsed from GGUF header, HF repo, or filename).
    #[serde(default)]
    pub model_label: String,
    /// Detected quantization tag such as `Q4_K_M`, `Q8_0`, `FP16`, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantization: Option<String>,
    /// Recommended canonical copy to preserve as the hardlink source.
    #[serde(default)]
    pub recommended_primary_path: String,
    pub size_bytes: u64,
    pub wasted_bytes: u64,
    /// Portion of `wasted_bytes` immediately reclaimable via same-volume hardlink.
    #[serde(default)]
    pub same_volume_reclaimable_bytes: u64,
    pub copies: Vec<ModelFileCopy>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DuplicateModelsReport {
    pub groups: Vec<DuplicateModelGroup>,
    pub total_wasted_bytes: u64,
    #[serde(default)]
    pub total_reclaimable_same_volume_bytes: u64,
    pub files_scanned: u64,
    #[serde(default)]
    pub roots_scanned: Vec<String>,
    #[serde(default)]
    pub paths_redacted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DedupManifest {
    pub id: String,
    pub model_label: String,
    pub primary_path: String,
    pub linked_paths: Vec<String>,
    pub file_size_bytes: u64,
    pub bytes_reclaimed: u64,
    pub full_sha256: String,
    pub created_at: String,
    /// `"InProgress"`, `"Linked"`, or `"RolledBack"`.
    pub state: String,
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
    for pattern in [
        "~/.lmstudio/settings.json",
        "~/.cache/lm-studio/settings.json",
    ] {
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

/// Redact exact paths and filenames for Community tier responses while keeping
/// semantic model labels, sizes, providers, and reclaimable totals visible.
pub fn redact_report_for_community(report: &mut DuplicateModelsReport) {
    report.paths_redacted = true;
    for group in &mut report.groups {
        group.recommended_primary_path.clear();
        for (idx, copy) in group.copies.iter_mut().enumerate() {
            copy.path = format!("[Pro] {} #{}", copy.provider, idx + 1);
            copy.file_name = format!("model-copy-{}", idx + 1);
            copy.file_identity = None;
        }
    }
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

fn volume_label(path: &Path) -> String {
    platform::volume_root(path)
        .map(|v| {
            let s = v.to_string_lossy().into_owned();
            let trimmed = s.trim_end_matches('\\');
            if trimmed.is_empty() {
                "/".to_string()
            } else {
                trimmed.to_string()
            }
        })
        .unwrap_or_else(|| "/".to_string())
}

fn format_modified(meta: &fs::Metadata) -> Option<String> {
    let mtime = meta.modified().ok()?;
    let dt: DateTime<Utc> = mtime.into();
    Some(dt.to_rfc3339())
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
                            volume: volume_label(&path),
                            modified_at: format_modified(&meta),
                            file_identity: None,
                            already_linked: false,
                            same_volume_as_primary: false,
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

    // Stage 2: Parallel fast head+mid+tail SHA-256 fingerprint + physical file identity.
    let fingerprinted: Vec<(String, ModelFileCopy)> = same_size_files
        .into_par_iter()
        .filter_map(|mut copy| {
            let p = Path::new(&copy.path);
            let fp = fast_file_fingerprint(p, copy.size_bytes)?;
            copy.file_identity = platform::file_identity(p);
            Some((fp, copy))
        })
        .collect();

    let mut by_fp: HashMap<String, Vec<ModelFileCopy>> = HashMap::new();
    for (fp, copy) in fingerprinted {
        by_fp.entry(fp).or_default().push(copy);
    }

    let mut groups: Vec<DuplicateModelGroup> = by_fp
        .into_iter()
        .filter_map(|(fingerprint, copies)| build_duplicate_group(fingerprint, copies))
        .collect();

    groups.sort_by_key(|a| std::cmp::Reverse(a.wasted_bytes));
    let total_wasted_bytes = groups.iter().map(|g| g.wasted_bytes).sum();
    let total_reclaimable_same_volume_bytes =
        groups.iter().map(|g| g.same_volume_reclaimable_bytes).sum();

    DuplicateModelsReport {
        groups,
        total_wasted_bytes,
        total_reclaimable_same_volume_bytes,
        files_scanned,
        roots_scanned,
        paths_redacted: false,
    }
}

fn build_duplicate_group(
    fingerprint: String,
    mut copies: Vec<ModelFileCopy>,
) -> Option<DuplicateModelGroup> {
    if copies.len() < 2 {
        return None;
    }

    // Count distinct physical files (ignoring copies that are already hardlinked together).
    let mut unique_physical: HashSet<String> = HashSet::new();
    let mut physical_by_volume: HashMap<String, HashSet<String>> = HashMap::new();
    for c in &copies {
        let key = c
            .file_identity
            .clone()
            .unwrap_or_else(|| format!("path:{}", c.path));
        unique_physical.insert(key.clone());
        physical_by_volume
            .entry(c.volume.to_ascii_uppercase())
            .or_default()
            .insert(key);
    }

    // If all copies already point to the same physical inode, 0 bytes are wasted.
    if unique_physical.len() < 2 {
        return None;
    }

    // Choose the best volume (one with the most distinct physical copies so hardlinking
    // immediately reclaims the maximum space), then pick the cleanest primary copy on it.
    let best_volume = physical_by_volume
        .iter()
        .max_by_key(|(_, set)| set.len())
        .map(|(v, _)| v.clone())
        .unwrap_or_default();

    let primary_idx = copies
        .iter()
        .enumerate()
        .max_by_key(|(_, c)| {
            let on_best_vol = c.volume.eq_ignore_ascii_case(&best_volume) as u8;
            let readable_name = (!c.file_name.to_ascii_lowercase().starts_with("sha256-")) as u8;
            let provider_rank: u8 = match c.provider.as_str() {
                "LM Studio" => 4,
                "HuggingFace" => 3,
                "ModelScope" => 2,
                "Ollama" => 1,
                _ => 0,
            };
            (on_best_vol, readable_name, provider_rank)
        })
        .map(|(i, _)| i)
        .unwrap_or(0);

    // Move recommended primary copy to index 0 for predictable display.
    if primary_idx != 0 {
        copies.swap(0, primary_idx);
    }

    let primary_path = copies[0].path.clone();
    let primary_vol = copies[0].volume.clone();
    let primary_id = copies[0].file_identity.clone();

    let mut seen_same_vol_physical: HashSet<String> = HashSet::new();
    if let Some(pid) = &primary_id {
        seen_same_vol_physical.insert(pid.clone());
    } else {
        seen_same_vol_physical.insert(format!("path:{primary_path}"));
    }

    let mut same_vol_reclaimable_copies: u64 = 0;
    for (idx, c) in copies.iter_mut().enumerate() {
        let same_vol = c.volume.eq_ignore_ascii_case(&primary_vol);
        c.same_volume_as_primary = same_vol;
        if idx == 0 {
            c.already_linked = false;
            continue;
        }
        let is_linked = match (&primary_id, &c.file_identity) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        };
        c.already_linked = is_linked;
        if same_vol && !is_linked {
            let key = c
                .file_identity
                .clone()
                .unwrap_or_else(|| format!("path:{}", c.path));
            if seen_same_vol_physical.insert(key) {
                same_vol_reclaimable_copies = same_vol_reclaimable_copies.saturating_add(1);
            }
        }
    }

    let (model_label, quantization) = identify_model_semantics(&copies);
    let size_bytes = copies[0].size_bytes;
    let wasted_bytes = size_bytes.saturating_mul((unique_physical.len() - 1) as u64);
    let same_volume_reclaimable_bytes = size_bytes.saturating_mul(same_vol_reclaimable_copies);

    Some(DuplicateModelGroup {
        fingerprint,
        model_label,
        quantization,
        recommended_primary_path: primary_path,
        size_bytes,
        wasted_bytes,
        same_volume_reclaimable_bytes,
        copies,
    })
}

/// Extract a human-readable model name & quantization tag from GGUF header
/// metadata, HuggingFace `models--org--repo` directories, or weight filenames.
pub fn identify_model_semantics(copies: &[ModelFileCopy]) -> (String, Option<String>) {
    let mut quant: Option<String> = None;

    // 1. Check filenames and HuggingFace / ModelScope parent folders first for quantization.
    for c in copies {
        if quant.is_none() {
            quant = detect_quantization(&c.file_name).or_else(|| detect_quantization(&c.path));
        }
    }

    // 2. Try reading GGUF `general.name` directly from the weight header (works even on
    //    opaque Ollama `sha256-...` blobs!).
    for c in copies {
        if let Some(gguf_name) = read_gguf_general_name(Path::new(&c.path)) {
            if quant.is_none() {
                quant = detect_quantization(&gguf_name);
            }
            return (gguf_name, quant);
        }
    }

    // 3. Prefer a readable filename over opaque `sha256-` blob names.
    for c in copies {
        let lower = c.file_name.to_ascii_lowercase();
        if !lower.starts_with("sha256-") && !is_hex_hash_name(&lower) {
            let stem = Path::new(&c.file_name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&c.file_name);
            if !stem.eq_ignore_ascii_case("model") && !stem.starts_with("model-000") {
                return (stem.to_string(), quant);
            }
        }
    }

    // 4. Extract HuggingFace cache folder `models--org--repo` if present.
    for c in copies {
        for comp in Path::new(&c.path).components() {
            let s = comp.as_os_str().to_string_lossy();
            if let Some(rest) = s.strip_prefix("models--") {
                return (rest.replace("--", "/"), quant);
            }
        }
    }

    // 5. Fallback to first copy filename.
    let fallback = copies
        .first()
        .map(|c| c.file_name.clone())
        .unwrap_or_else(|| "Unknown Model".into());
    (fallback, quant)
}

fn is_hex_hash_name(lower: &str) -> bool {
    lower.len() >= 32 && lower.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// Detect common LLM quantization tags in a filename or path.
pub fn detect_quantization(text: &str) -> Option<String> {
    const TAGS: &[&str] = &[
        "IQ1_S", "IQ1_M", "IQ2_XXS", "IQ2_XS", "IQ2_S", "IQ2_M", "IQ3_XXS", "IQ3_XS", "IQ3_S",
        "IQ3_M", "IQ4_NL", "IQ4_XS", "Q2_K_L", "Q2_K", "Q3_K_XL", "Q3_K_L", "Q3_K_M", "Q3_K_S",
        "Q4_K_L", "Q4_K_M", "Q4_K_S", "Q4_0", "Q4_1", "Q5_K_L", "Q5_K_M", "Q5_K_S", "Q5_0", "Q5_1",
        "Q6_K_L", "Q6_K", "Q8_0", "BF16", "FP16", "FP32", "F16", "F32", "INT4", "INT8", "AWQ",
        "GPTQ", "EXL2",
    ];
    let upper = text.to_ascii_uppercase();
    for &tag in TAGS {
        if let Some(pos) = upper.find(tag) {
            let before_ok = pos == 0 || !upper.as_bytes()[pos - 1].is_ascii_alphanumeric();
            let after_idx = pos + tag.len();
            let after_ok =
                after_idx >= upper.len() || !upper.as_bytes()[after_idx].is_ascii_alphanumeric();
            if before_ok && after_ok {
                return Some(tag.to_string());
            }
        }
    }
    None
}

/// Minimal bounds-checked GGUF v2/v3 header reader to extract `general.name`
/// (or `general.architecture`) from the first 64 KiB of a GGUF binary.
fn read_gguf_general_name(path: &Path) -> Option<String> {
    let mut f = File::open(platform::long_path(path)).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    parse_gguf_name_from_bytes(&buf)
}

fn parse_gguf_name_from_bytes(buf: &[u8]) -> Option<String> {
    if buf.len() < 24 || &buf[0..4] != b"GGUF" {
        return None;
    }
    let version = u32::from_le_bytes(buf[4..8].try_into().ok()?);
    if !(2..=3).contains(&version) {
        return None;
    }
    let _tensor_count = u64::from_le_bytes(buf[8..16].try_into().ok()?);
    let kv_count = u64::from_le_bytes(buf[16..24].try_into().ok()?).min(64);
    let mut off = 24usize;
    let mut arch_fallback: Option<String> = None;

    for _ in 0..kv_count {
        let key = read_gguf_str(buf, &mut off)?;
        if off + 4 > buf.len() {
            break;
        }
        let val_type = u32::from_le_bytes(buf[off..off + 4].try_into().ok()?);
        off += 4;
        if val_type == 8 {
            // GGUF_TYPE_STRING
            let val = read_gguf_str(buf, &mut off)?;
            if key == "general.name" && !val.trim().is_empty() {
                return Some(val.trim().to_string());
            }
            if key == "general.architecture" && !val.trim().is_empty() {
                arch_fallback = Some(val.trim().to_string());
            }
        } else if !skip_gguf_value(buf, &mut off, val_type, 0) {
            break;
        }
    }
    arch_fallback
}

fn read_gguf_str(buf: &[u8], off: &mut usize) -> Option<String> {
    if *off + 8 > buf.len() {
        return None;
    }
    let len = u64::from_le_bytes(buf[*off..*off + 8].try_into().ok()?) as usize;
    *off += 8;
    if len > 4096 || *off + len > buf.len() {
        return None;
    }
    let s = std::str::from_utf8(&buf[*off..*off + len])
        .ok()?
        .to_string();
    *off += len;
    Some(s)
}

fn skip_gguf_value(buf: &[u8], off: &mut usize, val_type: u32, depth: u8) -> bool {
    if depth > 2 {
        return false;
    }
    let scalar_len = match val_type {
        0 | 1 | 7 => 1, // UINT8 / INT8 / BOOL
        2 | 3 => 2,     // UINT16 / INT16
        4..=6 => 4,     // UINT32 / INT32 / FLOAT32
        10..=12 => 8,   // UINT64 / INT64 / FLOAT64
        8 => {
            return read_gguf_str(buf, off).is_some();
        }
        9 => {
            // ARRAY: elem_type(u32) + count(u64)
            if *off + 12 > buf.len() {
                return false;
            }
            let elem_type = u32::from_le_bytes(buf[*off..*off + 4].try_into().unwrap_or([0; 4]));
            let count = u64::from_le_bytes(buf[*off + 4..*off + 12].try_into().unwrap_or([0; 8]));
            *off += 12;
            if count > 2048 {
                return false;
            }
            for _ in 0..count {
                if !skip_gguf_value(buf, off, elem_type, depth + 1) {
                    return false;
                }
            }
            return true;
        }
        _ => return false,
    };
    if *off + scalar_len > buf.len() {
        return false;
    }
    *off += scalar_len;
    true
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

/// Compute full streaming SHA-256 of a file (1 MiB buffer) before any hardlink
/// mutation so byte-for-byte identity is cryptographically guaranteed.
pub fn compute_full_sha256(path: &Path) -> Result<String> {
    let mut file = File::open(platform::long_path(path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; FULL_HASH_BUF_BYTES];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn save_dedup_manifest(cfg: &Config, manifest: &DedupManifest) -> Result<()> {
    let dir = cfg.dedup_manifests_dir();
    fs::create_dir_all(&dir)?;
    let target = dir.join(format!("{}.json", manifest.id));
    let tmp = dir.join(format!("{}.json.tmp", manifest.id));
    let body = serde_json::to_string_pretty(manifest)?;
    fs::write(&tmp, body)?;
    fs::rename(&tmp, &target)?;
    Ok(())
}

/// List all persisted lossless hardlink deduplication manifests (newest first).
pub fn list_dedup_manifests(cfg: &Config) -> Vec<DedupManifest> {
    let dir = cfg.dedup_manifests_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(m) = serde_json::from_str::<DedupManifest>(&raw) {
                out.push(m);
            }
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

fn load_dedup_manifest_by_id(cfg: &Config, id: &str) -> Result<DedupManifest> {
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(DevcleanError::UnsafeOperation("无效的去重清单 ID".into()));
    }
    let path = cfg.dedup_manifests_dir().join(format!("{id}.json"));
    let raw = fs::read_to_string(&path)
        .map_err(|_| DevcleanError::Config(format!("未找到去重清单: {id}")))?;
    Ok(serde_json::from_str(&raw)?)
}

/// Pro Deep Governance: losslessly replace same-volume duplicate model weight
/// copies with OS hardlinks pointing to `primary_path`.
///
/// Safety contract:
/// 1. Every path must live inside an authorized discovered or custom model root.
/// 2. Full streaming SHA-256 is verified on both primary and every duplicate copy
///    before touching any file.
/// 3. Each replacement is transactional: rename duplicate to sibling backup ->
///    create hardlink -> verify file identity -> delete backup (restores backup
///    immediately if linking fails).
/// 4. Writes a rollback manifest to `dedup-manifests/` so the user can restore
///    independent files at any time.
pub fn deduplicate_model_group(
    cfg: &Config,
    primary_path: &Path,
    target_paths: &[PathBuf],
    model_label: &str,
    extra_roots: &[PathBuf],
) -> Result<DedupManifest> {
    if !is_known_model_path_with_extras(primary_path, Some(cfg), extra_roots) {
        return Err(DevcleanError::UnsafeOperation(
            "安全拦截：主模型路径不在受信任的本地 AI 模型目录内".into(),
        ));
    }
    for target in target_paths {
        if !is_known_model_path_with_extras(target, Some(cfg), extra_roots) {
            return Err(DevcleanError::UnsafeOperation(format!(
                "安全拦截：目标路径不在受信任的本地 AI 模型目录内: {}",
                target.display()
            )));
        }
    }

    deduplicate_files_unchecked_roots(cfg, primary_path, target_paths, model_label)
}

/// Core hardlink deduplication engine (separated from model-root authorization so
/// unit tests can exercise transactional safety and rollback in temp directories).
pub(crate) fn deduplicate_files_unchecked_roots(
    cfg: &Config,
    primary_path: &Path,
    target_paths: &[PathBuf],
    model_label: &str,
) -> Result<DedupManifest> {
    let primary_meta = fs::symlink_metadata(platform::long_path(primary_path))
        .map_err(|_| DevcleanError::Config("主模型文件不存在".into()))?;
    if !primary_meta.is_file() || platform::is_reparse_point(&primary_meta) {
        return Err(DevcleanError::UnsafeOperation(
            "主模型路径必须是普通文件（不支持符号链接或目录）".into(),
        ));
    }
    let expected_size = primary_meta.len();
    if expected_size == 0 {
        return Err(DevcleanError::UnsafeOperation("拒绝去重 0 字节文件".into()));
    }

    let primary_canon = canonical_key(primary_path);
    let primary_identity = platform::file_identity(primary_path);

    // Filter eligible same-volume, non-linked duplicate targets.
    let mut eligible: Vec<PathBuf> = Vec::new();
    let mut seen_targets: HashSet<PathBuf> = HashSet::new();
    for raw_target in target_paths {
        let canon = canonical_key(raw_target);
        if canon == primary_canon || !seen_targets.insert(canon) {
            continue;
        }
        let meta = fs::symlink_metadata(platform::long_path(raw_target)).map_err(|_| {
            DevcleanError::Config(format!("重复模型文件不存在: {}", raw_target.display()))
        })?;
        if !meta.is_file() || platform::is_reparse_point(&meta) {
            continue;
        }
        if !platform::same_volume(primary_path, raw_target) {
            continue;
        }
        if meta.len() != expected_size {
            return Err(DevcleanError::UnsafeOperation(format!(
                "文件大小不一致，已中止去重: {}",
                raw_target.display()
            )));
        }
        if let (Some(pid), Some(tid)) = (&primary_identity, platform::file_identity(raw_target)) {
            if pid == &tid {
                // Already hardlinked to the primary copy.
                continue;
            }
        }
        eligible.push(platform::display_path(raw_target));
    }

    if eligible.is_empty() {
        return Err(DevcleanError::Config(
            "没有可同卷无损硬链接的重复副本（可能已链接或跨磁盘）".into(),
        ));
    }

    // Full SHA-256 verification before any filesystem mutation.
    let primary_sha256 = compute_full_sha256(primary_path)?;
    for target in &eligible {
        let target_sha256 = compute_full_sha256(target)?;
        if target_sha256 != primary_sha256 {
            return Err(DevcleanError::UnsafeOperation(format!(
                "全量 SHA-256 校验不一致，已安全中止去重: {}",
                target.display()
            )));
        }
    }

    let id = Uuid::new_v4().to_string();
    let short_id = &id[..8];
    let mut manifest = DedupManifest {
        id: id.clone(),
        model_label: model_label.to_string(),
        primary_path: platform::display_path(primary_path)
            .to_string_lossy()
            .into_owned(),
        linked_paths: Vec::new(),
        file_size_bytes: expected_size,
        bytes_reclaimed: 0,
        full_sha256: primary_sha256,
        created_at: Utc::now().to_rfc3339(),
        state: "InProgress".into(),
    };
    save_dedup_manifest(cfg, &manifest)?;

    for (idx, target) in eligible.iter().enumerate() {
        let parent = target
            .parent()
            .ok_or_else(|| DevcleanError::UnsafeOperation("无法解析重复文件父目录".into()))?;
        let fname = target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("model");
        let backup = parent.join(format!(".{fname}.devclean-dedup-bak-{short_id}-{idx}"));

        // Step A: Move original duplicate to sibling backup (atomic same-dir rename).
        fs::rename(platform::long_path(target), platform::long_path(&backup))?;

        // Step B: Create hardlink from primary -> target. Restore backup on any error.
        if let Err(link_err) = fs::hard_link(
            platform::long_path(primary_path),
            platform::long_path(target),
        ) {
            let _ = fs::rename(platform::long_path(&backup), platform::long_path(target));
            return Err(DevcleanError::Io(link_err));
        }

        // Step C: Verify linked target shares exact physical file identity with primary.
        if let (Some(pid), Some(tid)) = (&primary_identity, platform::file_identity(target)) {
            if pid != &tid {
                let _ = fs::remove_file(platform::long_path(target));
                let _ = fs::rename(platform::long_path(&backup), platform::long_path(target));
                return Err(DevcleanError::UnsafeOperation(
                    "硬链接物理身份校验未通过，已自动恢复原文件".into(),
                ));
            }
        }

        // Step D: Remove sibling backup to reclaim disk blocks.
        if let Err(rm_err) = fs::remove_file(platform::long_path(&backup)) {
            tracing::warn!(
                backup = %backup.display(),
                error = %rm_err,
                "failed to remove temporary dedup backup after hardlink"
            );
        }

        manifest
            .linked_paths
            .push(target.to_string_lossy().into_owned());
        manifest.bytes_reclaimed = manifest.bytes_reclaimed.saturating_add(expected_size);
    }

    manifest.state = "Linked".into();
    save_dedup_manifest(cfg, &manifest)?;
    Ok(manifest)
}

/// Restore every hardlinked copy in a `DedupManifest` back into an independent
/// physical file (copy -> SHA-256 verify -> atomic replace).
pub fn rollback_dedup(cfg: &Config, manifest_id: &str) -> Result<DedupManifest> {
    let mut manifest = load_dedup_manifest_by_id(cfg, manifest_id)?;
    if manifest.state != "Linked" {
        return Err(DevcleanError::Config(format!(
            "该去重记录状态为 {}，无法回滚",
            manifest.state
        )));
    }

    let primary = PathBuf::from(&manifest.primary_path);
    if !primary.is_file() {
        return Err(DevcleanError::Config(format!(
            "主模型文件不存在，无法恢复独立副本: {}",
            primary.display()
        )));
    }

    let current_sha = compute_full_sha256(&primary)?;
    if current_sha != manifest.full_sha256 {
        return Err(DevcleanError::UnsafeOperation(
            "主模型文件 SHA-256 与清单不一致，已中止回滚以防数据异常".into(),
        ));
    }

    let primary_id = platform::file_identity(&primary);
    let short_id = &manifest.id[..8.min(manifest.id.len())];

    for (idx, linked_str) in manifest.linked_paths.iter().enumerate() {
        let linked = PathBuf::from(linked_str);
        if !linked.is_file() {
            continue;
        }
        // Only split files that are still hardlinked to the primary file.
        if let (Some(pid), Some(lid)) = (&primary_id, platform::file_identity(&linked)) {
            if pid != &lid {
                continue;
            }
        }
        let parent = linked
            .parent()
            .ok_or_else(|| DevcleanError::UnsafeOperation("无法解析链接文件父目录".into()))?;
        let fname = linked
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("model");
        let temp_copy = parent.join(format!(".{fname}.devclean-restore-{short_id}-{idx}"));

        fs::copy(
            platform::long_path(&primary),
            platform::long_path(&temp_copy),
        )?;
        let restored_sha = compute_full_sha256(&temp_copy)?;
        if restored_sha != manifest.full_sha256 {
            let _ = fs::remove_file(platform::long_path(&temp_copy));
            return Err(DevcleanError::UnsafeOperation(
                "回滚副本 SHA-256 校验失败，原硬链接保持不变".into(),
            ));
        }

        fs::remove_file(platform::long_path(&linked))?;
        if let Err(rename_err) = fs::rename(
            platform::long_path(&temp_copy),
            platform::long_path(&linked),
        ) {
            // Restore hardlink so we never leave the path missing.
            let _ = fs::hard_link(platform::long_path(&primary), platform::long_path(&linked));
            let _ = fs::remove_file(platform::long_path(&temp_copy));
            return Err(DevcleanError::Io(rename_err));
        }
    }

    manifest.state = "RolledBack".into();
    save_dedup_manifest(cfg, &manifest)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_cfg(dir: &Path) -> Config {
        Config {
            data_dir: dir.to_path_buf(),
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
    fn detects_exact_duplicate_model_weights_across_providers() {
        let tmp = tempdir().unwrap();
        let ollama = tmp.path().join("ollama");
        let lmstudio = tmp.path().join("lmstudio");
        fs::create_dir_all(&ollama).unwrap();
        fs::create_dir_all(&lmstudio).unwrap();

        let payload = vec![0x42u8; 256 * 1024];
        let diff_payload = vec![0x99u8; 256 * 1024];
        fs::write(ollama.join("sha256-abcdef123456"), &payload).unwrap();
        fs::write(lmstudio.join("Qwen2.5-Coder-7B-Q4_K_M.gguf"), &payload).unwrap();
        fs::write(lmstudio.join("other-7b.gguf"), &diff_payload).unwrap();

        let report = scan_roots_for_duplicates(
            &[("Ollama".into(), ollama), ("LM Studio".into(), lmstudio)],
            128 * 1024,
        );
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.groups[0].copies.len(), 2);
        assert_eq!(report.groups[0].model_label, "Qwen2.5-Coder-7B-Q4_K_M");
        assert_eq!(report.groups[0].quantization.as_deref(), Some("Q4_K_M"));
        assert_eq!(report.total_wasted_bytes, 256 * 1024);
        assert_eq!(report.total_reclaimable_same_volume_bytes, 256 * 1024);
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
            &[("Local Models".into(), parent), ("Custom".into(), child)],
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

    #[test]
    fn lossless_hardlink_dedup_reclaims_space_and_rolls_back_cleanly() {
        let tmp = tempdir().unwrap();
        let cfg = test_cfg(&tmp.path().join("data"));
        let ollama = tmp.path().join("ollama");
        let lmstudio = tmp.path().join("lmstudio");
        fs::create_dir_all(&ollama).unwrap();
        fs::create_dir_all(&lmstudio).unwrap();

        let payload = vec![0x7Au8; 256 * 1024];
        let copy_a = lmstudio.join("DeepSeek-R1-Distill-Q8_0.gguf");
        let copy_b = ollama.join("sha256-1234567890abcdef");
        fs::write(&copy_a, &payload).unwrap();
        fs::write(&copy_b, &payload).unwrap();

        // Before dedup: 1 duplicate group with 256 KiB wasted.
        let before = scan_roots_for_duplicates(
            &[
                ("LM Studio".into(), lmstudio.clone()),
                ("Ollama".into(), ollama.clone()),
            ],
            128 * 1024,
        );
        assert_eq!(before.groups.len(), 1);
        assert_eq!(before.total_wasted_bytes, 256 * 1024);

        // Execute lossless hardlink dedup.
        let manifest = deduplicate_files_unchecked_roots(
            &cfg,
            &copy_a,
            std::slice::from_ref(&copy_b),
            "DeepSeek-R1-Distill-Q8_0",
        )
        .unwrap();
        assert_eq!(manifest.state, "Linked");
        assert_eq!(manifest.bytes_reclaimed, 256 * 1024);
        assert_eq!(manifest.linked_paths.len(), 1);
        assert_eq!(
            platform::file_identity(&copy_a),
            platform::file_identity(&copy_b)
        );
        assert_eq!(fs::read(&copy_b).unwrap(), payload);

        // After dedup: rescanning reports 0 wasted bytes!
        let after = scan_roots_for_duplicates(
            &[
                ("LM Studio".into(), lmstudio.clone()),
                ("Ollama".into(), ollama.clone()),
            ],
            128 * 1024,
        );
        assert_eq!(after.groups.len(), 0);
        assert_eq!(after.total_wasted_bytes, 0);

        // Rollback splits hardlink back into independent physical files.
        let rolled = rollback_dedup(&cfg, &manifest.id).unwrap();
        assert_eq!(rolled.state, "RolledBack");
        assert_ne!(
            platform::file_identity(&copy_a),
            platform::file_identity(&copy_b)
        );
        assert_eq!(fs::read(&copy_b).unwrap(), payload);
    }

    #[test]
    fn parses_gguf_general_name_from_header_bytes() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"GGUF");
        buf.extend_from_slice(&3u32.to_le_bytes()); // v3
        buf.extend_from_slice(&0u64.to_le_bytes()); // tensors
        buf.extend_from_slice(&1u64.to_le_bytes()); // 1 kv
        let key = b"general.name";
        buf.extend_from_slice(&(key.len() as u64).to_le_bytes());
        buf.extend_from_slice(key);
        buf.extend_from_slice(&8u32.to_le_bytes()); // string type
        let val = b"Qwen2.5-Coder-32B-Instruct";
        buf.extend_from_slice(&(val.len() as u64).to_le_bytes());
        buf.extend_from_slice(val);

        assert_eq!(
            parse_gguf_name_from_bytes(&buf).as_deref(),
            Some("Qwen2.5-Coder-32B-Instruct")
        );
        assert_eq!(
            detect_quantization("Qwen2.5-Coder-32B-Q4_K_M.gguf").as_deref(),
            Some("Q4_K_M")
        );
    }

    #[test]
    fn redact_for_community_hides_paths_but_preserves_summary() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join("models");
        fs::create_dir_all(&dir).unwrap();
        let payload = vec![0x33u8; 256 * 1024];
        fs::write(dir.join("a-Q4_K_M.gguf"), &payload).unwrap();
        fs::write(dir.join("b-Q4_K_M.gguf"), &payload).unwrap();

        let mut report = scan_roots_for_duplicates(&[("Custom".into(), dir)], 128 * 1024);
        redact_report_for_community(&mut report);
        assert!(report.paths_redacted);
        assert_eq!(report.total_wasted_bytes, 256 * 1024);
        assert!(report.groups[0].recommended_primary_path.is_empty());
        assert!(report.groups[0].copies[0].path.starts_with("[Pro]"));
    }
}
