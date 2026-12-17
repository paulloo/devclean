use std::fs;
use std::path::{Path, PathBuf};

fn ensure_sidecar_binary() {
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.is_empty() {
        return;
    }
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());
    let ext = if target.contains("windows") {
        ".exe"
    } else {
        ""
    };

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let binaries_dir = manifest_dir.join("binaries");
    let sidecar_path = binaries_dir.join(format!("devclean-{target}{ext}"));

    // If a non-empty staged binary already exists (e.g. prepared by release CI), keep it.
    if sidecar_path
        .metadata()
        .map(|m| m.len() > 0)
        .unwrap_or(false)
    {
        return;
    }

    let _ = fs::create_dir_all(&binaries_dir);

    // Try copying a locally compiled `devclean-cli` binary from workspace target dir.
    let workspace_target = manifest_dir.join("..").join("..").join("target");
    let candidates = [
        workspace_target
            .join(&target)
            .join(&profile)
            .join(format!("devclean{ext}")),
        workspace_target
            .join(&profile)
            .join(format!("devclean{ext}")),
    ];

    for src in &candidates {
        if src.is_file() && fs::copy(src, &sidecar_path).is_ok() {
            return;
        }
    }

    // Fallback: create a 0-byte placeholder so `cargo check` / `cargo clippy` / `cargo test`
    // succeed even when `devclean-cli` has not been built yet. Release workflows always
    // build and stage the real binary before invoking `cargo tauri build`.
    if !Path::new(&sidecar_path).exists() {
        let _ = fs::write(&sidecar_path, b"");
    }
}

fn main() {
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/32x32.png");
    println!("cargo:rerun-if-changed=icons/128x128.png");
    println!("cargo:rerun-if-changed=icons/128x128@2x.png");
    println!("cargo:rerun-if-changed=windows/hooks.nsh");
    println!("cargo:rerun-if-changed=binaries");
    ensure_sidecar_binary();
    tauri_build::build()
}
