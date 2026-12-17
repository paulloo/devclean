//! Cross-platform bundled CLI (`devclean`) discovery and PATH registration.
//!
//! When DevClean is installed via the desktop bundle (`.exe` / `.msi` / `.dmg` /
//! `.AppImage`), the `devclean` CLI sidecar lives right beside the desktop
//! executable. This module inspects whether it is reachable on `PATH` and
//! provides one-click install/uninstall without requiring elevated privileges.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
pub struct CliInstallStatus {
    /// Whether the bundled `devclean` binary was found on disk.
    pub bundled: bool,
    /// Absolute path to the bundled `devclean` binary, if found.
    pub binary_path: Option<String>,
    /// Whether the bundled CLI is currently registered on PATH (or symlinked in a PATH dir).
    pub in_path: bool,
    /// Where it is registered (`"user"`, `"machine"`, symlink path on Unix, or `None`).
    pub install_target: Option<String>,
    /// Human-readable diagnostic note (safe, no secrets).
    pub note: String,
}

/// Locate the bundled `devclean` CLI binary next to the current desktop executable.
pub fn find_bundled_cli() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let bin_name = if cfg!(windows) {
        "devclean.exe"
    } else {
        "devclean"
    };

    let beside = dir.join(bin_name);
    if is_real_binary(&beside) {
        return Some(beside);
    }

    None
}

fn is_real_binary(path: &Path) -> bool {
    path.is_file() && path.metadata().map(|m| m.len() > 0).unwrap_or(false)
}

#[cfg(any(windows, test))]
fn normalize_win_path_entry(entry: &str) -> String {
    entry
        .trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

#[cfg(any(windows, test))]
fn path_list_contains(path_env: &str, target_dir: &str) -> bool {
    let needle = normalize_win_path_entry(target_dir);
    if needle.is_empty() {
        return false;
    }
    path_env
        .split(';')
        .any(|entry| normalize_win_path_entry(entry) == needle)
}

#[cfg(any(windows, test))]
fn path_list_add(path_env: &str, target_dir: &str) -> String {
    let clean_target = target_dir.trim().trim_end_matches(['\\', '/']);
    let mut parts: Vec<&str> = path_env
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let needle = normalize_win_path_entry(clean_target);
    if !parts.iter().any(|p| normalize_win_path_entry(p) == needle) {
        parts.push(clean_target);
    }
    parts.join(";")
}

#[cfg(any(windows, test))]
fn path_list_remove(path_env: &str, target_dir: &str) -> String {
    let needle = normalize_win_path_entry(target_dir);
    let parts: Vec<&str> = path_env
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty() && normalize_win_path_entry(s) != needle)
        .collect();
    parts.join(";")
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn read_env_path(scope: &str) -> Result<String, String> {
        let script = format!("[Environment]::GetEnvironmentVariable('Path', '{scope}')");
        let out = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                &script,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("failed to query Windows {scope} PATH: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "PowerShell exited with status {} while reading {scope} PATH",
                out.status
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    fn write_user_path(new_path: &str) -> Result<(), String> {
        // Pass value through environment variable to avoid quoting/escaping issues.
        let out = Command::new("powershell.exe")
            .env("DEVCLEAN_NEW_USER_PATH", new_path)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                "[Environment]::SetEnvironmentVariable('Path', $env:DEVCLEAN_NEW_USER_PATH, 'User')",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("failed to update Windows User PATH: {e}"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(format!("failed to update User PATH: {}", stderr.trim()));
        }
        Ok(())
    }

    pub fn cli_status() -> CliInstallStatus {
        let Some(bin) = find_bundled_cli() else {
            return CliInstallStatus {
                bundled: false,
                binary_path: None,
                in_path: false,
                install_target: None,
                note: "Bundled devclean.exe was not found next to DevClean.exe".to_string(),
            };
        };

        let dir_str = bin
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();

        let user_path = read_env_path("User").unwrap_or_default();
        let machine_path = read_env_path("Machine").unwrap_or_default();

        let in_user = path_list_contains(&user_path, &dir_str);
        let in_machine = path_list_contains(&machine_path, &dir_str);

        let (in_path, install_target, note) = if in_user {
            (
                true,
                Some("user".to_string()),
                "devclean CLI is registered in your Windows User PATH.".to_string(),
            )
        } else if in_machine {
            (
                true,
                Some("machine".to_string()),
                "devclean CLI is registered in Windows System PATH.".to_string(),
            )
        } else {
            (
                false,
                None,
                "devclean.exe is bundled, but its directory is not in PATH yet.".to_string(),
            )
        };

        CliInstallStatus {
            bundled: true,
            binary_path: Some(bin.to_string_lossy().to_string()),
            in_path,
            install_target,
            note,
        }
    }

    pub fn install_cli_to_path() -> Result<CliInstallStatus, String> {
        let bin = find_bundled_cli()
            .ok_or_else(|| "Bundled devclean.exe was not found next to DevClean.exe".to_string())?;
        let dir_str = bin
            .parent()
            .ok_or_else(|| "Unable to determine DevClean install directory".to_string())?
            .to_string_lossy()
            .to_string();

        let user_path = read_env_path("User")?;
        if !path_list_contains(&user_path, &dir_str) {
            let updated = path_list_add(&user_path, &dir_str);
            write_user_path(&updated)?;
        }

        let mut st = cli_status();
        st.note =
            "Added DevClean directory to User PATH. Open a new terminal and run `devclean --help`."
                .to_string();
        Ok(st)
    }

    pub fn uninstall_cli_from_path() -> Result<CliInstallStatus, String> {
        let bin = find_bundled_cli()
            .ok_or_else(|| "Bundled devclean.exe was not found next to DevClean.exe".to_string())?;
        let dir_str = bin
            .parent()
            .ok_or_else(|| "Unable to determine DevClean install directory".to_string())?
            .to_string_lossy()
            .to_string();

        let user_path = read_env_path("User")?;
        if path_list_contains(&user_path, &dir_str) {
            let updated = path_list_remove(&user_path, &dir_str);
            write_user_path(&updated)?;
        }

        let mut st = cli_status();
        if st.in_path && st.install_target.as_deref() == Some("machine") {
            st.note = "Removed from User PATH, but DevClean is still in System PATH (managed by installer).".to_string();
        } else {
            st.note = "Removed DevClean CLI from User PATH.".to_string();
        }
        Ok(st)
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    fn candidate_link_paths() -> Vec<PathBuf> {
        let mut out = vec![PathBuf::from("/usr/local/bin/devclean")];
        if let Ok(home) = std::env::var("HOME") {
            out.push(PathBuf::from(home).join(".local/bin/devclean"));
        }
        out
    }

    fn points_to(link: &Path, target: &Path) -> bool {
        fs::read_link(link).map(|p| p == target).unwrap_or(false)
    }

    pub fn cli_status() -> CliInstallStatus {
        let Some(bin) = find_bundled_cli() else {
            return CliInstallStatus {
                bundled: false,
                binary_path: None,
                in_path: false,
                install_target: None,
                note: "Bundled devclean binary was not found next to the desktop app.".to_string(),
            };
        };

        for link in candidate_link_paths() {
            if points_to(&link, &bin) {
                return CliInstallStatus {
                    bundled: true,
                    binary_path: Some(bin.to_string_lossy().to_string()),
                    in_path: true,
                    install_target: Some(link.to_string_lossy().to_string()),
                    note: format!("Symlinked at {}.", link.display()),
                };
            }
        }

        CliInstallStatus {
            bundled: true,
            binary_path: Some(bin.to_string_lossy().to_string()),
            in_path: false,
            install_target: None,
            note: "devclean binary is bundled, but not symlinked into PATH yet.".to_string(),
        }
    }

    pub fn install_cli_to_path() -> Result<CliInstallStatus, String> {
        let bin = find_bundled_cli()
            .ok_or_else(|| "Bundled devclean binary was not found.".to_string())?;

        // Prefer /usr/local/bin if writable; otherwise fall back to ~/.local/bin.
        let targets = candidate_link_paths();
        let mut last_err = String::new();
        for link in &targets {
            if let Some(parent) = link.parent() {
                if !parent.exists() && fs::create_dir_all(parent).is_err() {
                    continue;
                }
            }
            if link.symlink_metadata().is_ok() {
                if points_to(link, &bin) {
                    return Ok(cli_status());
                }
                if let Err(e) = fs::remove_file(link) {
                    last_err = e.to_string();
                    continue;
                }
            }
            match symlink(&bin, link) {
                Ok(()) => {
                    let mut st = cli_status();
                    st.note = format!(
                        "Installed `devclean` symlink at {}. Open a new terminal to use it.",
                        link.display()
                    );
                    return Ok(st);
                }
                Err(e) => {
                    last_err = e.to_string();
                }
            }
        }

        Err(format!("Failed to install devclean symlink: {last_err}"))
    }

    pub fn uninstall_cli_from_path() -> Result<CliInstallStatus, String> {
        let bin = find_bundled_cli()
            .ok_or_else(|| "Bundled devclean binary was not found.".to_string())?;

        for link in candidate_link_paths() {
            if points_to(&link, &bin) {
                fs::remove_file(&link)
                    .map_err(|e| format!("Failed to remove {}: {e}", link.display()))?;
            }
        }

        let mut st = cli_status();
        st.note = "Removed devclean CLI symlink from PATH.".to_string();
        Ok(st)
    }
}

pub fn cli_status() -> CliInstallStatus {
    platform::cli_status()
}

pub fn install_cli_to_path() -> Result<CliInstallStatus, String> {
    platform::install_cli_to_path()
}

pub fn uninstall_cli_from_path() -> Result<CliInstallStatus, String> {
    platform::uninstall_cli_from_path()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_path_helpers_are_case_insensitive_and_idempotent() {
        let initial = r"C:\Windows\System32;C:\Program Files\DevClean\";
        assert!(path_list_contains(initial, r"c:\program files\devclean"));

        let added_again = path_list_add(initial, r"C:\Program Files\DevClean");
        assert_eq!(
            added_again,
            r"C:\Windows\System32;C:\Program Files\DevClean\"
        );

        let added_new = path_list_add(r"C:\Windows\System32;", r"D:\Tools\DevClean\");
        assert_eq!(added_new, r"C:\Windows\System32;D:\Tools\DevClean");

        let removed = path_list_remove(&added_new, r"d:\tools\devclean");
        assert_eq!(removed, r"C:\Windows\System32");
    }
}
