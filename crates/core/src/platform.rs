//! Repository-layer adapter for Windows file-system specifics.
//! Keeping this isolated lets the rest of the domain logic stay testable.

use crate::config::Config;
use crate::error::Result;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Expand `%LOCALAPPDATA%`, `%APPDATA%`, `%USERPROFILE%`, `%CACHES%`,
/// `%APP_SUPPORT%`, `%TEMP%` and `~`.
/// Returns None when the placeholder is unknown or the user profile cannot be resolved.
pub fn expand_pattern(pattern: &str) -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    let vars: [(&str, PathBuf); 7] = [
        ("%LOCALAPPDATA%", base.data_local_dir().to_path_buf()),
        ("%APPDATA%", base.data_dir().to_path_buf()),
        ("%APP_SUPPORT%", base.data_dir().to_path_buf()),
        ("%CACHES%", base.cache_dir().to_path_buf()),
        ("%USERPROFILE%", base.home_dir().to_path_buf()),
        ("%HOME%", base.home_dir().to_path_buf()),
        ("%TEMP%", std::env::temp_dir()),
    ];
    let mut out = pattern.to_string();
    for (key, value) in &vars {
        if out.contains(key) {
            out = out.replace(key, &value.to_string_lossy());
        }
    }
    if out.starts_with('~') {
        out = out.replacen('~', &base.home_dir().to_string_lossy(), 1);
    }
    if out.contains('%') {
        return None;
    }
    Some(PathBuf::from(out))
}

/// Prefix an absolute path with `\\?\` so Windows APIs accept paths longer than
/// MAX_PATH (260 chars). UNC paths need the `\\?\UNC\` form.
#[cfg(windows)]
pub fn long_path(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    // Hot path: scan walks hundreds of thousands of entries. Avoid allocating
    // and re-escaping when the path is already in extended-length form.
    if text.starts_with(r"\\?\") {
        return path.to_path_buf();
    }
    let raw = text.replace('/', "\\");
    let absolute = if path.is_absolute() {
        PathBuf::from(raw.as_str())
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("C:\\"))
            .join(path)
            .to_string_lossy()
            .replace('/', "\\")
            .into()
    };
    let text = absolute.to_string_lossy().to_string();
    if let Some(stripped) = text.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{stripped}"))
    } else {
        PathBuf::from(format!(r"\\?\{text}"))
    }
}

#[cfg(not(windows))]
pub fn long_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

/// Convert a `\\?\`-prefixed path back to a normal user-facing path. Paths
/// obtained from `read_dir` on an extended-length directory inherit the prefix;
/// keeping it would break whitelist prefix checks and look wrong in the UI.
pub fn display_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            PathBuf::from(format!(r"\\{rest}"))
        } else if let Some(rest) = text.strip_prefix(r"\\?\") {
            PathBuf::from(rest)
        } else {
            path.to_path_buf()
        }
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// A stable per-file identity used to deduplicate hard links. On Windows this
/// is volume serial number + file index, obtained through GetFileInformationByHandle.
/// `std`'s `windows_by_handle` MetadataExt methods are still unstable, so we go
/// through windows-sys directly. Returns None when the handle cannot be opened.
pub fn file_identity(path: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let file = fs::File::open(long_path(path)).ok()?;
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
        if ok == 0 {
            return None;
        }
        let index = ((info.nFileIndexHigh as u64) << 32) | (info.nFileIndexLow as u64);
        Some(format!("{:08x}:{:016x}", info.dwVolumeSerialNumber, index))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::symlink_metadata(path).ok()?;
        Some(format!("{:016x}:{:016x}", meta.dev(), meta.ino()))
    }
}

pub fn is_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

/// Best-effort check for a running process by image name. Uses the built-in
/// tasklist command so no extra native dependency is required, and suppresses
/// the console window on GUI builds.
pub fn process_running(image_name: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let filter = format!("IMAGENAME eq {image_name}");
        match std::process::Command::new("tasklist")
            .args(["/FI", &filter, "/NH", "/FO", "CSV"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .to_ascii_lowercase()
                .contains(&image_name.to_ascii_lowercase()),
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        let clean_name = image_name.strip_suffix(".exe").unwrap_or(image_name);
        std::process::Command::new("pgrep")
            .args(["-ix", clean_name])
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    }
}

/// Create all application-owned directories. Called once at startup; a failure
/// here is a hard error because manifests and quarantine must always be writable.
pub fn ensure_dirs(cfg: &Config) -> Result<()> {
    for dir in [
        cfg.data_dir.clone(),
        cfg.batches_dir(),
        cfg.quarantine_dir(),
        cfg.rules_dir(),
        cfg.migrations_dir(),
        cfg.dedup_manifests_dir(),
    ] {
        fs::create_dir_all(&dir)?;
    }
    Ok(())
}

pub fn platform_name() -> &'static str {
    std::env::consts::OS
}

/// Extract the volume root of an absolute path (e.g. `D:\` or `\\server\share\`
/// on Windows, `/` on Unix). Used to place quarantine directories on the same
/// volume as the target so `fs::rename` stays atomic and zero-copy.
pub fn volume_root(path: &Path) -> Option<PathBuf> {
    let shown = display_path(path);
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        match shown.components().next()? {
            Component::Prefix(prefix) => match prefix.kind() {
                Prefix::Disk(drive) | Prefix::VerbatimDisk(drive) => {
                    let letter = (drive as char).to_ascii_uppercase();
                    Some(PathBuf::from(format!(r"{letter}:\")))
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
                    Some(PathBuf::from(format!(
                        r"\\{}\{}\",
                        server.to_string_lossy(),
                        share.to_string_lossy()
                    )))
                }
                _ => None,
            },
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        shown.is_absolute().then(|| PathBuf::from("/"))
    }
}

/// Whether two paths live on the same volume/filesystem so `fs::rename` can
/// move between them without copying.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        match (volume_root(a), volume_root(b)) {
            (Some(va), Some(vb)) => va
                .to_string_lossy()
                .eq_ignore_ascii_case(&vb.to_string_lossy()),
            _ => false,
        }
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::MetadataExt;
        let dev_of = |p: &Path| {
            fs::symlink_metadata(p)
                .or_else(|_| {
                    p.parent()
                        .map(fs::symlink_metadata)
                        .transpose()
                        .and_then(|o| {
                            o.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
                        })
                })
                .map(|m| m.dev())
                .ok()
        };
        match (dev_of(a), dev_of(b)) {
            (Some(da), Some(db)) => da == db,
            _ => true,
        }
    }
}

/// Reveal a directory in the OS file manager. The caller must validate the
/// path against the discovered-project whitelist first; this function itself
/// never shells out through a command interpreter, so spaces and `&` in paths
/// cannot be reinterpreted as arguments.
pub fn open_in_file_manager(path: &Path) -> Result<()> {
    let shown = display_path(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(&shown).creation_flags(CREATE_NO_WINDOW);
        command.spawn()?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&shown).spawn()?;
        Ok(())
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open").arg(&shown).spawn()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_windows_variables() {
        let p = expand_pattern("%LOCALAPPDATA%\\npm-cache").unwrap();
        assert!(p.to_string_lossy().ends_with("npm-cache"));
        assert!(!p.to_string_lossy().contains('%'));
    }

    #[test]
    fn unknown_variable_is_not_silently_accepted() {
        assert!(expand_pattern("%NOT_A_REAL_VAR%\\x").is_none());
    }

    #[test]
    #[cfg(windows)]
    fn display_path_strips_extended_length_prefix() {
        let original = PathBuf::from(r"C:\temp\cache");
        let extended = long_path(&original);
        assert!(extended.to_string_lossy().starts_with(r"\\?\"));
        assert_eq!(display_path(&extended), original);
    }

    #[test]
    #[cfg(windows)]
    fn volume_root_handles_drive_long_and_unc_paths() {
        assert_eq!(
            volume_root(Path::new(r"d:\repos\app\node_modules")),
            Some(PathBuf::from(r"D:\"))
        );
        assert_eq!(
            volume_root(Path::new(r"\\?\c:\Users\dev\cache")),
            Some(PathBuf::from(r"C:\"))
        );
        assert_eq!(
            volume_root(Path::new(r"\\fileserver\code\proj")),
            Some(PathBuf::from(r"\\fileserver\code\"))
        );
        assert!(same_volume(Path::new(r"c:\a"), Path::new(r"C:\b\c")));
        assert!(!same_volume(Path::new(r"C:\a"), Path::new(r"D:\a")));
    }
}
