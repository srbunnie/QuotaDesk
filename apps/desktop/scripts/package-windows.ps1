<#
.SYNOPSIS
    Compila e empacota o QuotaDesk Desktop para Windows em dist\:
    - Executavel standalone (QuotaDesk.exe)
    - Pacote portatil ZIP (QuotaDesk-<versao>-win-x64.zip e QuotaDesk-win-x64.zip)
    - Instaladores NSIS (.exe) e WiX (.msi)
    - Checksums SHA256SUMS.txt

.EXAMPLE
    powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\package-windows.ps1
#>
param([switch]$SkipTests)

$ErrorActionPreference = 'Stop'

$desktopRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$repoRoot = [IO.Path]::GetFullPath((Join-Path $desktopRoot '..\..'))
$tauriRoot = Join-Path $desktopRoot 'src-tauri'
$conf = Get-Content (Join-Path $tauriRoot 'tauri.conf.json') -Raw | ConvertFrom-Json
$version = [string]$conf.version
if (-not $version) { throw 'Versao nao encontrada em tauri.conf.json.' }

$originalTargetDir = $env:CARGO_TARGET_DIR
$targetDir = if (-not $originalTargetDir) {
    Join-Path $tauriRoot 'target'
} elseif ([IO.Path]::IsPathRooted($originalTargetDir)) {
    $originalTargetDir
} else {
    [IO.Path]::GetFullPath((Join-Path $desktopRoot $originalTargetDir))
}
$releaseDir = Join-Path $targetDir 'release'
$bundleDir = Join-Path $releaseDir 'bundle'

function Get-CurrentInstaller($Folder, $Pattern, $NotBefore) {
    $installers = @(Get-ChildItem -LiteralPath $Folder -Filter $Pattern -File -ErrorAction SilentlyContinue |
        Where-Object { $_.LastWriteTimeUtc -ge $NotBefore })
    if ($installers.Count -ne 1) {
        throw "Esperado um instalador novo '$Pattern' em '$Folder'; encontrados: $($installers.Count)."
    }
    $installers[0]
}

Push-Location $desktopRoot
try {
    $env:CARGO_TARGET_DIR = $targetDir
    Write-Host "Preparando assets do QuotaDesk $version..." -ForegroundColor Cyan
    node prepare-assets.mjs
    if ($LASTEXITCODE -ne 0) { throw 'Falha em prepare-assets.mjs.' }

    if (-not $SkipTests) {
        Write-Host 'Executando testes Rust...' -ForegroundColor Cyan
        powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'test-windows.ps1')
        if ($LASTEXITCODE -ne 0) { throw 'Falha nos testes Rust.' }

        Write-Host 'Executando testes de UI...' -ForegroundColor Cyan
        npm run test:ui
        if ($LASTEXITCODE -ne 0) { throw 'Falha nos testes de UI.' }
    }

    Write-Host 'Compilando Release Windows (exe, NSIS e MSI)...' -ForegroundColor Cyan
    $buildStarted = [DateTime]::UtcNow
    npm run build:windows -- --bundles 'nsis,msi'
    if ($LASTEXITCODE -ne 0) { throw 'Falha no build Windows Tauri.' }
}
finally {
    $env:CARGO_TARGET_DIR = $originalTargetDir
    Pop-Location
}

$exePath = Join-Path $releaseDir 'QuotaDesk.exe'
if (-not (Test-Path $exePath)) { throw "Executavel nao encontrado em $exePath." }
$nsisInstaller = Get-CurrentInstaller (Join-Path $bundleDir 'nsis') "QuotaDesk_${version}_x64-setup.exe" $buildStarted
$msiInstaller = Get-CurrentInstaller (Join-Path $bundleDir 'msi') "QuotaDesk_${version}_x64_*.msi" $buildStarted

$distDir = Join-Path $repoRoot 'dist'
$portableStage = Join-Path $distDir ('portable-staging-' + [Guid]::NewGuid().ToString('N'))
if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($portableStage)) -ne $distDir) {
    throw 'Diretorio temporario fora de dist.'
}
New-Item -ItemType Directory -Force $distDir, $portableStage | Out-Null

try {
    Copy-Item -LiteralPath $exePath -Destination (Join-Path $portableStage 'QuotaDesk.exe') -Force
    Copy-Item -LiteralPath $exePath -Destination (Join-Path $distDir 'QuotaDesk.exe') -Force

    $webviewLoader = Join-Path $releaseDir 'WebView2Loader.dll'
    if (Test-Path $webviewLoader) {
        Copy-Item -LiteralPath $webviewLoader -Destination (Join-Path $portableStage 'WebView2Loader.dll') -Force
    }
    foreach ($extra in @(
        (Join-Path $desktopRoot 'claude-statusline.ps1'),
        (Join-Path $desktopRoot 'claude-code-hooks.template.json'),
        (Join-Path $repoRoot 'LICENSE')
    )) {
        if (Test-Path $extra) {
            Copy-Item -LiteralPath $extra -Destination $portableStage -Force
        }
    }

    $versionedZip = Join-Path $distDir "QuotaDesk-$version-win-x64.zip"
    $latestZip = Join-Path $distDir 'QuotaDesk-win-x64.zip'
    if (Test-Path $versionedZip) { Remove-Item -LiteralPath $versionedZip -Force }
    Compress-Archive -Path (Join-Path $portableStage '*') -DestinationPath $versionedZip
    Copy-Item -LiteralPath $versionedZip -Destination $latestZip -Force

    $nsisOutput = Join-Path $distDir "QuotaDesk-$version-win-x64-setup.exe"
    $msiOutput = Join-Path $distDir "QuotaDesk-$version-win-x64.msi"
    Copy-Item -LiteralPath $nsisInstaller.FullName -Destination $nsisOutput -Force
    Copy-Item -LiteralPath $msiInstaller.FullName -Destination $msiOutput -Force

    $artifacts = Get-Item -LiteralPath @((Join-Path $distDir 'QuotaDesk.exe'), $versionedZip, $latestZip, $nsisOutput, $msiOutput) | Sort-Object Name
    $checksums = foreach ($file in $artifacts) {
        $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $($file.Name)"
    }
    $checksums | Set-Content -LiteralPath (Join-Path $distDir 'SHA256SUMS.txt') -Encoding UTF8

    Write-Host ''
    Write-Host "Pacotes gerados em $distDir`:" -ForegroundColor Green
    $artifacts | ForEach-Object {
        $mb = [math]::Round($_.Length / 1MB, 2)
        Write-Host ("  - {0} ({1} MB)" -f $_.Name, $mb)
    }
    Write-Host '  - SHA256SUMS.txt'
}
finally {
    if (Test-Path $portableStage) { Remove-Item -LiteralPath $portableStage -Recurse -Force }
}
