<#
.SYNOPSIS
    Compila e empacota o QuotaDesk Desktop para Windows em dist\:
    - Executavel standalone (QuotaDesk.exe) e leitor de cotas para agentes (quotadesk-cli.exe)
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

$readerManifest = Join-Path $desktopRoot 'quota-reader\Cargo.toml'
$readerVersion = [regex]::Match((Get-Content -LiteralPath $readerManifest -Raw), '(?m)^version = "([^"]+)"').Groups[1].Value
if ($readerVersion -ne $version) {
    throw "O leitor de cotas esta na versao '$readerVersion' e o aplicativo na '$version'."
}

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

# Duas builds da mesma versao so se distinguem pelo commit mostrado em Configuracoes > Sobre.
$originalCommit = $env:GIT_COMMIT
$originalChannel = $env:QDESK_CHANNEL
$originalIdentifier = $env:QUOTADESK_IDENTIFIER
$commit = $env:GIT_COMMIT
$modified = $false
if (-not $commit) {
    $commit = [string](git -C $repoRoot rev-parse HEAD 2>$null)
    if ($LASTEXITCODE -ne 0) { $commit = '' }
    elseif (git -C $repoRoot status --porcelain) { $modified = $true }
}
$channel = if ($env:QDESK_CHANNEL) { $env:QDESK_CHANNEL } else { 'local' }
if ($modified) { $channel += '-modificada' }

Push-Location $desktopRoot
try {
    $env:CARGO_TARGET_DIR = $targetDir
    $env:GIT_COMMIT = $commit
    $env:QDESK_CHANNEL = $channel
    # O leitor procura os dados do aplicativo que vai no mesmo pacote.
    $env:QUOTADESK_IDENTIFIER = [string]$conf.identifier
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

    Write-Host 'Compilando o leitor de cotas para agentes...' -ForegroundColor Cyan
    cargo build --release --locked --manifest-path $readerManifest
    if ($LASTEXITCODE -ne 0) { throw 'Falha na compilacao do leitor de cotas.' }
    $sidecars = Join-Path $tauriRoot 'binaries'
    New-Item -ItemType Directory -Force $sidecars | Out-Null
    Copy-Item -LiteralPath (Join-Path $releaseDir 'quotadesk-cli.exe') -Destination (Join-Path $sidecars 'quotadesk-cli-x86_64-pc-windows-msvc.exe') -Force

    Write-Host 'Compilando Release Windows (exe, NSIS e MSI)...' -ForegroundColor Cyan
    $buildStarted = [DateTime]::UtcNow
    npm run build:windows -- --bundles 'nsis,msi' --config 'src-tauri/tauri.package.conf.json'
    if ($LASTEXITCODE -ne 0) { throw 'Falha no build Windows Tauri.' }
}
finally {
    $env:CARGO_TARGET_DIR = $originalTargetDir
    $env:GIT_COMMIT = $originalCommit
    $env:QDESK_CHANNEL = $originalChannel
    $env:QUOTADESK_IDENTIFIER = $originalIdentifier
    Pop-Location
}

$exePath = Join-Path $releaseDir 'QuotaDesk.exe'
if (-not (Test-Path $exePath)) { throw "Executavel nao encontrado em $exePath." }
$readerPath = Join-Path $releaseDir 'quotadesk-cli.exe'
if (-not (Test-Path $readerPath)) { throw "Leitor de cotas nao encontrado em $readerPath." }
$nsisInstaller = Get-CurrentInstaller (Join-Path $bundleDir 'nsis') "QuotaDesk_${version}_x64-setup.exe" $buildStarted
$msiInstaller = Get-CurrentInstaller (Join-Path $bundleDir 'msi') "QuotaDesk_${version}_x64_*.msi" $buildStarted

$distDir = Join-Path $repoRoot 'dist'
$portableStage = Join-Path $distDir ('portable-staging-' + [Guid]::NewGuid().ToString('N'))
if ([IO.Path]::GetDirectoryName([IO.Path]::GetFullPath($portableStage)) -ne $distDir) {
    throw 'Diretorio temporario fora de dist.'
}
New-Item -ItemType Directory -Force $distDir, $portableStage | Out-Null

try {
    foreach ($file in @($exePath, $readerPath)) {
        Copy-Item -LiteralPath $file -Destination $portableStage -Force
        Copy-Item -LiteralPath $file -Destination $distDir -Force
    }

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

    $artifacts = Get-Item -LiteralPath @((Join-Path $distDir 'QuotaDesk.exe'), (Join-Path $distDir 'quotadesk-cli.exe'), $versionedZip, $latestZip, $nsisOutput, $msiOutput) | Sort-Object Name
    $checksums = foreach ($file in $artifacts) {
        $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $($file.Name)"
    }
    $checksums | Set-Content -LiteralPath (Join-Path $distDir 'SHA256SUMS.txt') -Encoding UTF8
    @(
        "versao: $version"
        "canal: $channel"
        "commit: $(if ($commit) { $commit } else { 'indisponivel' })"
        "gerado em: $([DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'))"
    ) | Set-Content -LiteralPath (Join-Path $distDir 'BUILD-INFO.txt') -Encoding UTF8

    Write-Host ''
    Write-Host "Pacotes gerados em $distDir`:" -ForegroundColor Green
    $artifacts | ForEach-Object {
        $mb = [math]::Round($_.Length / 1MB, 2)
        Write-Host ("  - {0} ({1} MB)" -f $_.Name, $mb)
    }
    Write-Host '  - SHA256SUMS.txt'
    Write-Host '  - BUILD-INFO.txt'
}
finally {
    if (Test-Path $portableStage) { Remove-Item -LiteralPath $portableStage -Recurse -Force }
}
