//! Read-only environment probes for heavy developer runtimes (WSL2 & Docker).
//!
//! Safety contract:
//! - Strictly read-only: never modifies, stops, compacts or prunes anything.
//! - Never escalates privileges.
//! - Never mixes virtual-disk figures into the cache cleanup "expected release"
//!   total; these numbers are presented separately with manual guidance.

use crate::platform::display_path;
#[cfg(windows)]
use crate::platform::long_path;
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslDistro {
    pub name: String,
    pub vhdx_path: PathBuf,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WslProbeResult {
    pub detected: bool,
    pub total_bytes: u64,
    pub distros: Vec<WslDistro>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerSpaceItem {
    pub kind: String,
    pub total_count: String,
    pub size_text: String,
    pub reclaimable_text: String,
    pub size_bytes: u64,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DockerProbeResult {
    pub detected: bool,
    pub running: bool,
    pub total_bytes: u64,
    pub reclaimable_bytes: u64,
    pub items: Vec<DockerSpaceItem>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentReport {
    pub wsl: WslProbeResult,
    pub docker: DockerProbeResult,
}

pub fn probe_all() -> EnvironmentReport {
    EnvironmentReport {
        wsl: probe_wsl(),
        docker: probe_docker(),
    }
}

/// Read-only probe of WSL2 distributions via `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`.
pub fn probe_wsl() -> WslProbeResult {
    #[cfg(not(windows))]
    {
        WslProbeResult {
            detected: false,
            total_bytes: 0,
            distros: Vec::new(),
            note: "WSL2 仅适用于 Windows 平台".into(),
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let output = Command::new("reg.exe")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss",
                "/s",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        let Ok(out) = output else {
            return WslProbeResult {
                detected: false,
                total_bytes: 0,
                distros: Vec::new(),
                note: "无法查询 Lxss 注册表项".into(),
            };
        };
        if !out.status.success() {
            return WslProbeResult {
                detected: false,
                total_bytes: 0,
                distros: Vec::new(),
                note: "未检测到 WSL 发行版".into(),
            };
        }

        let text = String::from_utf8_lossy(&out.stdout);
        let parsed = parse_lxss_reg_output(&text);
        let mut distros = Vec::new();
        let mut total_bytes = 0u64;

        for (name, base_path) in parsed {
            let vhdx = base_path.join("ext4.vhdx");
            if let Ok(meta) = fs::metadata(long_path(&vhdx)) {
                let size = meta.len();
                total_bytes = total_bytes.saturating_add(size);
                distros.push(WslDistro {
                    name,
                    vhdx_path: display_path(&vhdx),
                    size_bytes: size,
                });
            }
        }

        distros.sort_by_key(|a| std::cmp::Reverse(a.size_bytes));

        if distros.is_empty() {
            WslProbeResult {
                detected: false,
                total_bytes: 0,
                distros,
                note: "未发现 WSL2 ext4.vhdx 虚拟盘文件".into(),
            }
        } else {
            WslProbeResult {
                detected: true,
                total_bytes,
                note: format!(
                    "检测到 {} 个 WSL2 虚拟盘（物理磁盘占用，需关机压缩才真正释放）",
                    distros.len()
                ),
                distros,
            }
        }
    }
}

/// Parse `reg query HKCU\...\Lxss /s` output into `(DistributionName, BasePath)` pairs.
pub fn parse_lxss_reg_output(output: &str) -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_base: Option<PathBuf> = None;

    let flush = |name: &mut Option<String>,
                 base: &mut Option<PathBuf>,
                 out: &mut Vec<(String, PathBuf)>| {
        if let (Some(n), Some(b)) = (name.take(), base.take()) {
            out.push((n, b));
        } else {
            *name = None;
            *base = None;
        }
    };

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("HKEY_") {
            flush(&mut current_name, &mut current_base, &mut results);
            continue;
        }
        if let Some(val) = extract_reg_sz(line, "DistributionName") {
            current_name = Some(val.to_string());
        } else if let Some(val) = extract_reg_sz(line, "BasePath") {
            let cleaned = val.strip_prefix(r"\\?\").unwrap_or(val);
            current_base = Some(display_path(Path::new(cleaned)));
        }
    }
    flush(&mut current_name, &mut current_base, &mut results);
    results
}

fn extract_reg_sz<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let rest = rest
        .strip_prefix("REG_SZ")
        .or_else(|| rest.strip_prefix("REG_EXPAND_SZ"))?;
    let val = rest.trim();
    (!val.is_empty()).then_some(val)
}

/// Read-only probe of Docker space usage via `docker system df --format "{{json .}}"`.
pub fn probe_docker() -> DockerProbeResult {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("docker");
        c.creation_flags(0x0800_0000);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("docker");

    let output = cmd
        .args(["system", "df", "--format", "{{json .}}"])
        .output();
    let Ok(out) = output else {
        return DockerProbeResult {
            detected: false,
            running: false,
            total_bytes: 0,
            reclaimable_bytes: 0,
            items: Vec::new(),
            note: "未检测到 docker CLI".into(),
        };
    };

    if !out.status.success() {
        return DockerProbeResult {
            detected: true,
            running: false,
            total_bytes: 0,
            reclaimable_bytes: 0,
            items: Vec::new(),
            note: "已安装 Docker，但引擎当前未运行（启动后可读取精确占用）".into(),
        };
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let items = parse_docker_df_jsonl(&text);
    let total_bytes = items
        .iter()
        .map(|i| i.size_bytes)
        .fold(0u64, u64::saturating_add);
    let reclaimable_bytes = items
        .iter()
        .map(|i| i.reclaimable_bytes)
        .fold(0u64, u64::saturating_add);

    DockerProbeResult {
        detected: true,
        running: true,
        total_bytes,
        reclaimable_bytes,
        note: if items.is_empty() {
            "Docker 引擎运行中，未返回空间条目".into()
        } else {
            "数据来自 docker system df（引擎内部口径，不含 VHDX 收缩）".into()
        },
        items,
    }
}

#[derive(Deserialize)]
struct RawDockerDfRow {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "TotalCount", default)]
    total_count: String,
    #[serde(rename = "Size", default)]
    size: String,
    #[serde(rename = "Reclaimable", default)]
    reclaimable: String,
}

pub fn parse_docker_df_jsonl(output: &str) -> Vec<DockerSpaceItem> {
    let mut items = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(row) = serde_json::from_str::<RawDockerDfRow>(trimmed) {
            let size_bytes = parse_human_size(&row.size);
            let reclaimable_bytes = parse_human_size(&row.reclaimable);
            items.push(DockerSpaceItem {
                kind: row.kind,
                total_count: row.total_count,
                size_text: row.size,
                reclaimable_text: row.reclaimable,
                size_bytes,
                reclaimable_bytes,
            });
        }
    }
    items
}

/// Parse Docker-formatted sizes such as `"4.48GB"`, `"12.3MB (80%)"`, `"512kB"`, `"0B"`.
pub fn parse_human_size(raw: &str) -> u64 {
    let token = raw.split_whitespace().next().unwrap_or("").trim();
    if token.is_empty() {
        return 0;
    }
    let split_idx = token
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(token.len());
    let (num_part, unit_part) = token.split_at(split_idx);
    let Ok(val) = num_part.parse::<f64>() else {
        return 0;
    };
    if !val.is_finite() || val <= 0.0 {
        return 0;
    }
    let mult: f64 = match unit_part.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kb" => 1_000.0,
        "kib" => 1_024.0,
        "mb" => 1_000_000.0,
        "mib" => 1_048_576.0,
        "gb" => 1_000_000_000.0,
        "gib" => 1_073_741_824.0,
        "tb" => 1_000_000_000_000.0,
        "tib" => 1_099_511_627_776.0,
        _ => 1.0,
    };
    (val * mult) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lxss_registry_output() {
        let sample = r#"
HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Lxss
    DefaultDistribution    REG_SZ    {1111}

HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Lxss\{1111}
    DistributionName    REG_SZ    Ubuntu-24.04
    BasePath    REG_SZ    \\?\C:\Users\dev\AppData\Local\Packages\Ubuntu\LocalState

HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Lxss\{2222}
    DistributionName    REG_SZ    docker-desktop-data
    BasePath    REG_SZ    D:\wsl\docker-data
"#;
        let parsed = parse_lxss_reg_output(sample);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].0, "Ubuntu-24.04");
        assert_eq!(
            parsed[0].1,
            PathBuf::from(r"C:\Users\dev\AppData\Local\Packages\Ubuntu\LocalState")
        );
        assert_eq!(parsed[1].0, "docker-desktop-data");
        assert_eq!(parsed[1].1, PathBuf::from(r"D:\wsl\docker-data"));
    }

    #[test]
    fn parses_docker_df_jsonl_and_human_sizes() {
        let sample = r#"
{"Active":"1","Reclaimable":"4.12GB (92%)","Size":"4.48GB","TotalCount":"5","Type":"Images"}
{"Active":"0","Reclaimable":"12.5MB (100%)","Size":"12.5MB","TotalCount":"2","Type":"Build Cache"}
{"Active":"0","Reclaimable":"0B","Size":"0B","TotalCount":"0","Type":"Containers"}
"#;
        let items = parse_docker_df_jsonl(sample);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].kind, "Images");
        assert_eq!(items[0].size_bytes, 4_480_000_000);
        assert_eq!(items[0].reclaimable_bytes, 4_120_000_000);
        assert_eq!(items[1].size_bytes, 12_500_000);
        assert_eq!(items[2].size_bytes, 0);
    }
}
