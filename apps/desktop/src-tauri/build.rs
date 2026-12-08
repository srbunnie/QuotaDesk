use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    tauri_build::build();
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let build_epoch = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs()
        });
    println!("cargo:rustc-env=QDESK_BUILD_EPOCH={build_epoch}");
}
