$ErrorActionPreference = "Stop"

$oldPath = $env:PATH
$oldManifestFlag = $env:QDESK_TAURI_TEST_MANIFEST
$oldTargetDir = $env:CARGO_TARGET_DIR
try {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $env:QDESK_TAURI_TEST_MANIFEST = "1"
    $env:CARGO_TARGET_DIR = Join-Path $env:TEMP "quotadesk-tauri-test-windows"
    cargo test --manifest-path (Join-Path $PSScriptRoot "..\src-tauri\Cargo.toml") --lib --features windows-autostart
    if ($LASTEXITCODE -ne 0) {
        throw "Windows Tauri unit tests failed with exit code $LASTEXITCODE"
    }
}
finally {
    $env:PATH = $oldPath
    if ($null -eq $oldManifestFlag) {
        Remove-Item Env:QDESK_TAURI_TEST_MANIFEST -ErrorAction SilentlyContinue
    }
    else {
        $env:QDESK_TAURI_TEST_MANIFEST = $oldManifestFlag
    }
    if ($null -eq $oldTargetDir) {
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    }
    else {
        $env:CARGO_TARGET_DIR = $oldTargetDir
    }
}
