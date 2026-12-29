mod build_metadata;

use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    tauri_build::build();
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-env-changed=QDESK_CHANNEL");
    println!("cargo:rerun-if-env-changed=GIT_COMMIT");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");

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

    let git_commit = std::env::var("GIT_COMMIT").unwrap_or_default();
    let github_sha = std::env::var("GITHUB_SHA").unwrap_or_default();
    let commit = build_metadata::short_commit(&git_commit)
        .or_else(|| build_metadata::short_commit(&github_sha))
        .unwrap_or_default();
    let channel_value = std::env::var("QDESK_CHANNEL").unwrap_or_default();
    let channel = build_metadata::channel(&channel_value).unwrap_or_default();
    println!("cargo:rustc-env=QDESK_COMMIT={commit}");
    println!("cargo:rustc-env=QDESK_CHANNEL={channel}");
}
