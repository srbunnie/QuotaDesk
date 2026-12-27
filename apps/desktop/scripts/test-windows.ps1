$ErrorActionPreference = "Stop"

$oldPath = $env:PATH
$oldTargetDir = $env:CARGO_TARGET_DIR
try {
    $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
    $env:CARGO_TARGET_DIR = Join-Path $env:TEMP "quotadesk-tauri-test-windows"
    cargo test --manifest-path (Join-Path $PSScriptRoot "..\src-tauri\Cargo.toml") --lib --features windows-autostart
    if ($LASTEXITCODE -ne 0) {
        throw "Windows Tauri unit tests failed with exit code $LASTEXITCODE"
    }

    cargo test --locked --manifest-path (Join-Path $PSScriptRoot "..\quota-reader\Cargo.toml")
    if ($LASTEXITCODE -ne 0) {
        throw "Quota reader contract tests failed with exit code $LASTEXITCODE"
    }
}
finally {
    $env:PATH = $oldPath
    if ($null -eq $oldTargetDir) {
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    }
    else {
        $env:CARGO_TARGET_DIR = $oldTargetDir
    }
}
