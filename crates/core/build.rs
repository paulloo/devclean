use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-env-changed=DEVCLEAN_BUILD_UNIX");
    let unix_secs = std::env::var("DEVCLEAN_BUILD_UNIX")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0)
        });
    println!("cargo:rustc-env=DEVCLEAN_BUILD_UNIX={unix_secs}");
}
