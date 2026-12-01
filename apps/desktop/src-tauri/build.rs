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

    println!("cargo:rerun-if-env-changed=QDESK_TAURI_TEST_MANIFEST");
    if cfg!(target_os = "windows") && std::env::var_os("QDESK_TAURI_TEST_MANIFEST").is_some() {
        // Unit-test harnesses lack the Common Controls v6 app manifest embedded by Tauri CLI.
        let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("windows/test.manifest");
        println!("cargo:rerun-if-changed={}", manifest.display());
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    }
}
